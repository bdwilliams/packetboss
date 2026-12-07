using System;
using System.Collections.Generic;
using System.Diagnostics;
using System.Globalization;
using System.IO;
using System.Linq;
using System.Net.NetworkInformation;
using System.Net.Sockets;
using System.Text.RegularExpressions;
using System.Threading;
using System.Threading.Tasks;

internal sealed class Probe
{
    public DateTimeOffset Time;
    public string Method, Target, Address, Status;
    public double? Ms;
    public bool Ok { get { return Status == "Success" || Status == "Connected"; } }
}

internal sealed class Endpoint
{
    public DateTimeOffset Time;
    public string Address;
    public int Port, Ttl;
    public bool Bidirectional;
    public string Key { get { return Address + ":" + Port; } }
    public bool Connectivity { get { return Address == "185.34.107.128" && Port == 3074; } }
}

internal sealed class Capture
{
    private static readonly string[][] PingTargets = {
        new[] {"Router","192.168.50.1"}, new[] {"ISPFirstHop","23.236.20.1"},
        new[] {"ISPUpstream","64.19.97.137"}, new[] {"Cloudflare","1.1.1.1"}, new[] {"Google","8.8.8.8"}
    };
    private static readonly string[][] TcpTargets = {
        new[] {"Google","8.8.8.8"}, new[] {"Dallas-Psychz","108.181.89.251"},
        new[] {"Dallas-InnoScale","208.93.20.22"}
    };
    private readonly object gate = new object();
    private readonly Queue<Probe> recent = new Queue<Probe>();
    private readonly Queue<Endpoint> endpoints = new Queue<Endpoint>();
    private readonly CancellationTokenSource stop = new CancellationTokenSource();
    private readonly Task[] workers;
    internal readonly DateTimeOffset Started = DateTimeOffset.Now;
    internal readonly string Stamp, IcmpPath, TcpPath, EndpointPath, EventsPath;
    internal volatile string RouterStatus = "Waiting for router";
    internal volatile string Error;

    internal Capture(string workspace, string routerWork = null)
    {
        Stamp = Started.ToString("yyyy-MM-dd_HHmmss-fff");
        string output = Path.Combine(workspace, "outputs");
        IcmpPath = Path.Combine(output, "Expanded ICMP - " + Stamp + ".csv");
        TcpPath = Path.Combine(output, "Expanded TCP - " + Stamp + ".csv");
        EndpointPath = Path.Combine(output, "Warzone Endpoints - " + Stamp + ".csv");
        EventsPath = Path.Combine(output, "PacketBoss Events - " + Stamp + ".csv");
        workers = new[] {
            Task.Run(() => RunProbes("ICMP", PingTargets, IcmpPath)),
            Task.Run(() => RunProbes("TCP", TcpTargets, TcpPath)),
            Task.Run(() => RunRouter(routerWork ?? Path.Combine(workspace, "work")))
        };
    }

    internal Probe[] Probes() { lock (gate) return recent.ToArray(); }
    internal Endpoint[] Endpoints() { lock (gate) return endpoints.ToArray(); }
    internal async Task Stop() { stop.Cancel(); await Task.WhenAll(workers); stop.Dispose(); }

    private async Task RunProbes(string method, string[][] targets, string path)
    {
        try
        {
            using (var log = OpenLog(path))
            {
                bool ping = method == "ICMP";
                log.WriteLine(ping ? "Timestamp,Target,Address,Status,RoundTripMs" : "Timestamp,Target,Address,Port,Status,ConnectMs");
                while (!stop.IsCancellationRequested)
                {
                    var clock = Stopwatch.StartNew();
                    var time = DateTimeOffset.Now;
                    Probe[] samples = await Task.WhenAll(targets.Select(target => Measure(method, target, time)));
                    foreach (var sample in samples)
                        log.WriteLine(Csv.Quote(Csv.Time(sample.Time)) + "," + Csv.Quote(sample.Target) + "," +
                            Csv.Quote(sample.Address) + (ping ? "," : ",443,") + Csv.Quote(sample.Status) + "," +
                            (sample.Ms.HasValue ? sample.Ms.Value.ToString("0.##", CultureInfo.InvariantCulture) : ""));
                    log.Flush();
                    lock (gate)
                    {
                        foreach (var sample in samples) recent.Enqueue(sample);
                        while (recent.Count > 520) recent.Dequeue();
                    }
                    await Task.Delay(Math.Max(20, 1000 - (int)clock.ElapsedMilliseconds), stop.Token);
                }
            }
        }
        catch (OperationCanceledException) { }
        catch (Exception error) { Error = method + " logging stopped: " + error.Message; }
    }

    private static async Task<Probe> Measure(string method, string[] target, DateTimeOffset time)
    {
        var sample = new Probe { Time = time, Method = method, Target = target[0], Address = target[1] };
        try
        {
            if (method == "ICMP")
            {
                using (var ping = new Ping())
                {
                    var reply = await ping.SendPingAsync(target[1], 850);
                    sample.Status = reply.Status.ToString();
                    if (reply.Status == IPStatus.Success) sample.Ms = reply.RoundtripTime;
                }
            }
            else
            {
                using (var client = new TcpClient())
                {
                    var clock = Stopwatch.StartNew();
                    Task connection = client.ConnectAsync(target[1], 443);
                    if (await Task.WhenAny(connection, Task.Delay(400)) == connection)
                    {
                        await connection;
                        sample.Status = "Connected";
                        sample.Ms = clock.Elapsed.TotalMilliseconds;
                    }
                    else
                    {
                        sample.Status = "Timeout";
                        var observe = connection.ContinueWith(failed => GC.KeepAlive(failed.Exception),
                            TaskContinuationOptions.OnlyOnFaulted);
                        GC.KeepAlive(observe);
                    }
                }
            }
        }
        catch (SocketException error) { sample.Status = error.SocketErrorCode.ToString(); }
        catch (PingException) { sample.Status = "ProbeError"; }
        return sample;
    }

    private async Task RunRouter(string work)
    {
        string key = Path.Combine(work, "routeradmin_ed25519");
        string hosts = Path.Combine(work, "router_known_hosts");
        if (!File.Exists(key) || !File.Exists(hosts)) { RouterStatus = "Router SSH setup unavailable"; return; }
        try
        {
            using (var log = OpenLog(EndpointPath))
            {
                log.WriteLine("Timestamp,RemoteIP,RemotePort,Bidirectional,SessionTTL,PingStatus,RoundTripMs");
                log.Flush();
                while (!stop.IsCancellationRequested)
                {
                    var time = DateTimeOffset.Now;
                    var entries = ReadRouter(key, hosts, time);
                    if (entries != null)
                    {
                        RouterStatus = "Router connected";
                        foreach (var endpoint in entries)
                            log.WriteLine(Csv.Quote(Csv.Time(endpoint.Time)) + "," + endpoint.Address + "," +
                                endpoint.Port + "," + endpoint.Bidirectional + "," + endpoint.Ttl + ",Skipped,");
                        log.Flush();
                        lock (gate)
                        {
                            foreach (var endpoint in entries) endpoints.Enqueue(endpoint);
                            while (endpoints.Count > 250 || (endpoints.Count > 0 &&
                                (time - endpoints.Peek().Time).TotalSeconds > 30))
                                endpoints.Dequeue();
                        }
                    }
                    await Task.Delay(8000, stop.Token);
                }
            }
        }
        catch (OperationCanceledException) { }
        catch (Exception error) { RouterStatus = "Router logger unavailable: " + error.Message; }
    }

    private Endpoint[] ReadRouter(string key, string hosts, DateTimeOffset time)
    {
        const string command = "for f in /proc/net/nf_conntrack /proc/net/ip_conntrack; do if test -r $f; then grep 'src=192.168.50.23 ' $f | grep 'sport=3074 ' | grep udp; exit 0; fi; done; exit 2";
        string ssh = Path.Combine(Environment.SystemDirectory, @"OpenSSH\ssh.exe");
        if (!File.Exists(ssh)) ssh = "ssh.exe";
        var start = new ProcessStartInfo(ssh, "-i " + Csv.Arg(key) +
            " -o IdentitiesOnly=yes -o BatchMode=yes -o ConnectTimeout=3 -o StrictHostKeyChecking=yes -o " +
            Csv.Arg("UserKnownHostsFile=" + hosts) + " routeradmin@192.168.50.1 " + Csv.Arg(command));
        start.UseShellExecute = false;
        start.CreateNoWindow = true;
        start.RedirectStandardOutput = true;
        using (var process = Process.Start(start))
        {
            var reading = process.StandardOutput.ReadToEndAsync();
            if (!process.WaitForExit(4500))
            {
                try { process.Kill(); } catch (InvalidOperationException) { }
                RouterStatus = "Router SSH timed out";
                return null;
            }
            if (process.ExitCode != 0) { RouterStatus = "Router SSH check failed"; return null; }
            return ParseRouter(reading.GetAwaiter().GetResult(), time);
        }
    }

    internal static Endpoint[] ParseRouter(string text, DateTimeOffset time)
    {
        return text.Split('\n').Select(line => new { Line = line, Match = Regex.Match(line,
            @"udp\s+17\s+(\d+)\s+src=192\.168\.50\.23 dst=([\d.]+) sport=3074 dport=(\d+)") })
            .Where(item => item.Match.Success).Select(item => new Endpoint {
                Time = time, Address = item.Match.Groups[2].Value, Port = int.Parse(item.Match.Groups[3].Value),
                Ttl = int.Parse(item.Match.Groups[1].Value), Bidirectional = item.Line.Contains("[ASSURED]")
            }).ToArray();
    }

    private static StreamWriter OpenLog(string path)
    {
        return new StreamWriter(new FileStream(path, FileMode.CreateNew, FileAccess.Write, FileShare.ReadWrite));
    }
}

internal static class Csv
{
    internal static string Time(DateTimeOffset time) { return time.ToString("yyyy-MM-dd HH:mm:ss.fff zzz", CultureInfo.InvariantCulture); }
    internal static string Quote(string value) { return "\"" + value.Replace("\"", "\"\"") + "\""; }
    internal static string Arg(string value) { return "\"" + value.Replace("\"", "\\\"") + "\""; }

    internal static IEnumerable<string[]> Rows(string file, bool tail)
    {
        if (!File.Exists(file)) yield break;
        using (var stream = new FileStream(file, FileMode.Open, FileAccess.Read, FileShare.ReadWrite))
        using (var reader = new StreamReader(stream))
        {
            reader.ReadLine();
            if (tail && stream.Length > 16384)
            {
                stream.Seek(-16384, SeekOrigin.End);
                reader.DiscardBufferedData();
                reader.ReadLine();
            }
            string line;
            while ((line = reader.ReadLine()) != null)
                yield return Regex.Matches(line, "(?:^|,)(?:\"((?:[^\"]|\"\")*)\"|([^,]*))")
                    .Cast<Match>().Select(match => match.Groups[1].Success ?
                        match.Groups[1].Value.Replace("\"\"", "\"") : match.Groups[2].Value).ToArray();
        }
    }

    internal static IEnumerable<Probe> ReadProbes(string file, string method, bool tail)
    {
        bool ping = method == "ICMP";
        foreach (var row in Rows(file, tail))
        {
            DateTimeOffset time;
            if (row.Length != (ping ? 5 : 6) || !DateTimeOffset.TryParse(row[0], out time)) continue;
            double ms;
            yield return new Probe { Time = time, Method = method, Target = row[1], Address = row[2],
                Status = row[ping ? 3 : 4], Ms = double.TryParse(row[ping ? 4 : 5], NumberStyles.Float,
                    CultureInfo.InvariantCulture, out ms) ? (double?)ms : null };
        }
    }

    internal static IEnumerable<Endpoint> ReadEndpoints(string file, bool tail)
    {
        foreach (var row in Rows(file, tail))
        {
            DateTimeOffset time;
            int port, ttl;
            bool bidirectional;
            if (row.Length != 7 || !DateTimeOffset.TryParse(row[0], out time) || !int.TryParse(row[2], out port) ||
                !bool.TryParse(row[3], out bidirectional) || !int.TryParse(row[4], out ttl)) continue;
            yield return new Endpoint { Time = time, Address = row[1], Port = port, Ttl = ttl, Bidirectional = bidirectional };
        }
    }
}
