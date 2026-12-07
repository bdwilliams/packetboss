using System;
using System.Collections.Generic;
using System.Diagnostics;
using System.IO;
using System.Linq;
using System.Reflection;
using System.Text;
using System.Web.Script.Serialization;

internal sealed class Entry
{
    public string title { get; set; }
    public string[] details { get; set; }
    public string outcome { get; set; }
    public string gameplayEndpoint { get; set; }
    public string[] observedEndpoints { get; set; }
    public string capture { get; set; }
    public string stamp { get; set; }

    public override string ToString() { return title; }
    public string Content { get { return string.Join(Environment.NewLine + Environment.NewLine, details ?? new string[0]); } }
}

internal sealed class Archive
{
    private readonly JavaScriptSerializer json = new JavaScriptSerializer();
    internal readonly string Work, Output, Workspace;

    internal Archive(string workspace)
    {
        Workspace = workspace;
        Work = Path.Combine(workspace, "work");
        Output = Path.Combine(workspace, "outputs");
    }

    internal Entry[] Read()
    {
        var entries = Directory.GetFiles(Work, "monitor-entry-*.json").OrderByDescending(path => path)
            .Select(path => json.Deserialize<Entry>(File.ReadAllText(path)))
            .Concat(json.Deserialize<Entry[]>(File.ReadAllText(Path.Combine(Work, "dashboard-history.json")))).ToArray();
        return entries.Concat(Stamps().Where(stamp => !entries.Any(entry => entry.stamp == stamp))
            .Select(stamp => new Entry { title = "Probe capture - " + stamp, stamp = stamp })).ToArray();
    }

    internal IEnumerable<string> Stamps()
    {
        return Directory.GetFiles(Output, "Expanded * - *.csv").Select(Path.GetFileNameWithoutExtension)
            .Select(name => name.Substring(name.IndexOf(" - ", StringComparison.Ordinal) + 3))
            .Distinct().OrderByDescending(name => name);
    }

    internal Entry Enrich(Entry entry)
    {
        if (entry.details != null || entry.stamp == null) return entry;
        var samples = ReadCapture(entry.stamp, false);
        var endpoints = Csv.ReadEndpoints(Path.Combine(Output, "Warzone Endpoints - " + entry.stamp + ".csv"), false)
            .Where(item => item.Bidirectional).GroupBy(item => item.Key);
        var marks = Csv.Rows(Path.Combine(Output, "PacketBoss Events - " + entry.stamp + ".csv"), false)
            .Where(row => row.Length == 2).Select(row => row[0] + " · " + row[1]);
        return new Entry { title = entry.title, stamp = entry.stamp,
            details = Summarize(samples).Concat(endpoints.Select(group => group.Key + ": " + group.Count() +
                " bidirectional router observations.")).Concat(marks).ToArray() };
    }

    internal Probe[] ReadCapture(string stamp, bool tail)
    {
        return Csv.ReadProbes(Path.Combine(Output, "Expanded ICMP - " + stamp + ".csv"), "ICMP", tail)
            .Concat(Csv.ReadProbes(Path.Combine(Output, "Expanded TCP - " + stamp + ".csv"), "TCP", tail))
            .OrderBy(row => row.Time).ToArray();
    }

    internal static IEnumerable<string> Summarize(IEnumerable<Probe> samples)
    {
        foreach (var group in samples.GroupBy(row => row.Method + " " + row.Target))
        {
            var times = group.Where(row => row.Ok && row.Ms.HasValue).Select(row => row.Ms.Value).OrderBy(ms => ms).ToArray();
            string p95 = times.Length == 0 ? "unavailable" : times[(int)Math.Ceiling(times.Length * 0.95) - 1].ToString("0.##") + " ms";
            yield return group.Key + ": " + group.Count(row => !row.Ok) + "/" + group.Count() + " missed, p95 " + p95;
        }
    }

    internal void Save(Capture capture, DateTimeOffset stopped, string[] events, string outcome, string endpoint)
    {
        var rows = ReadCapture(capture.Stamp, false);
        var observations = Csv.ReadEndpoints(capture.EndpointPath, false).Where(row => row.Bidirectional)
            .GroupBy(row => row.Key).OrderByDescending(group => group.Count()).ToArray();
        var entry = new Entry {
            title = "Warzone capture - " + capture.Started.ToString("yyyy-MM-dd HH:mm zzz"), stamp = capture.Stamp,
            details = new[] { "Capture window " + Csv.Time(capture.Started) + " through " + Csv.Time(stopped) + ".",
                "Player outcome: " + outcome + "." }.Concat(events).Concat(Summarize(rows))
                .Concat(observations.Select(group => group.Key + ": " + group.Count() + " bidirectional router observations."))
                .ToArray(),
            outcome = outcome, gameplayEndpoint = endpoint, observedEndpoints = observations.Select(group => group.Key).ToArray(),
            capture = File.Exists(capture.EndpointPath) ? Path.GetFileName(capture.EndpointPath) : null
        };
        string path = Path.Combine(Work, "monitor-entry-" + capture.Stamp + ".json");
        File.WriteAllText(path + ".tmp", json.Serialize(entry));
        File.Move(path + ".tmp", path);
    }

    internal static string Report(IEnumerable<Entry> entries)
    {
        return "# PacketBoss connection report\n\n" + string.Join("\n\n", entries.Select(entry =>
            "## " + entry.title + "\n\n" + string.Join("\n", (entry.details ?? new string[0]).Select(detail => "- " + detail)))) +
            "\n\nSynthetic ICMP and TCP probes measure their own paths. Router endpoint assignments are estimates.\n";
    }

    internal string UpdateHtml()
    {
        string config = Path.Combine(Work, "node-path.txt");
        string node = File.Exists(config) ? File.ReadAllText(config).Trim() : "";
        if (!File.Exists(node)) node = "node.exe";
        string temp = Path.Combine(Path.GetTempPath(), "PacketBoss-report-" + Guid.NewGuid().ToString("N"));
        Directory.CreateDirectory(temp);
        try
        {
            var assembly = Assembly.GetExecutingAssembly();
            foreach (string name in new[] { "build-dashboard.cjs", "dashboard-template.html" })
                using (var source = assembly.GetManifestResourceStream(name))
                using (var destination = File.Create(Path.Combine(temp, name))) source.CopyTo(destination);
            var start = new ProcessStartInfo(node, Csv.Arg(Path.Combine(temp, "build-dashboard.cjs")));
            start.UseShellExecute = false;
            start.CreateNoWindow = true;
            start.WorkingDirectory = Workspace;
            start.RedirectStandardError = true;
            using (var process = Process.Start(start))
            {
                string error = process.StandardError.ReadToEnd();
                process.WaitForExit();
                if (process.ExitCode != 0) return "HTML dashboard rebuild failed: " + error.Trim();
            }
            return "HTML dashboard updated.";
        }
        catch (Exception error) { return "Native archive saved. HTML update unavailable: " + error.Message; }
        finally
        {
            try { Directory.Delete(temp, true); } catch (IOException) { } catch (UnauthorizedAccessException) { }
        }
    }
}
