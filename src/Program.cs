using System;
using System.Diagnostics;
using System.IO;
using System.Linq;
using System.Net;
using System.Reflection;
using System.Windows.Forms;

internal static class Program
{
    internal static string Version
    {
        get
        {
            return ((AssemblyInformationalVersionAttribute)Attribute.GetCustomAttribute(
                Assembly.GetExecutingAssembly(), typeof(AssemblyInformationalVersionAttribute))).InformationalVersion;
        }
    }

    [STAThread]
    private static int Main(string[] args)
    {
        bool captureTest = args.Length == 1 && args[0] == "--capture-test";
        bool selfTest = captureTest || (args.Length == 1 && args[0] == "--self-test");
        try
        {
            if (args.Length == 4 && args[0] == "--firewall")
                return Firewall(args[1], args[2], args[3]);
            Application.EnableVisualStyles();
            Application.SetCompatibleTextRenderingDefault(false);
            string workspace = FindWorkspace();
            if (captureTest) { TestCapture(workspace); return 0; }
            using (var form = new Dashboard(workspace))
            {
                if (selfTest) { form.SelfTest(); return 0; }
                Application.Run(form);
            }
            return 0;
        }
        catch (Exception error)
        {
            if (!selfTest) MessageBox.Show(error.Message, "PacketBoss", MessageBoxButtons.OK, MessageBoxIcon.Error);
            return 1;
        }
    }

    private static void TestCapture(string workspace)
    {
        string temp = Path.Combine(Path.GetTempPath(), "PacketBoss-check-" + Guid.NewGuid().ToString("N"));
        Directory.CreateDirectory(Path.Combine(temp, "outputs"));
        Directory.CreateDirectory(Path.Combine(temp, "work"));
        File.WriteAllText(Path.Combine(temp, "work", "dashboard-history.json"), "[]");
        try
        {
            var archive = new Archive(temp);
            string originalNode = Path.Combine(workspace, "work", "node-path.txt");
            if (File.Exists(originalNode)) File.Copy(originalNode, Path.Combine(archive.Work, "node-path.txt"));
            var capture = new Capture(temp, Path.Combine(workspace, "work"));
            System.Threading.Thread.Sleep(2400);
            capture.Stop().GetAwaiter().GetResult();
            var samples = archive.ReadCapture(capture.Stamp, false);
            if (capture.Error != null || !samples.Any(row => row.Method == "ICMP") ||
                !samples.Any(row => row.Method == "TCP") || !samples.Any(row => row.Ok))
                throw new InvalidOperationException("Native probe recording or CSV round trip failed.");
            bool routerConfigured = File.Exists(Path.Combine(workspace, "work", "routeradmin_ed25519"));
            if (routerConfigured && capture.RouterStatus != "Router connected")
                throw new InvalidOperationException(capture.RouterStatus);
            archive.Save(capture, DateTimeOffset.Now, new[] { "Diagnostic marker." }, "unknown", null);
            if (!Archive.Report(archive.Read()).Contains("Diagnostic marker."))
                throw new InvalidOperationException("Native archive report failed.");
            if (File.Exists(originalNode) && archive.UpdateHtml() != "HTML dashboard updated.")
                throw new InvalidOperationException("Legacy dashboard update failed.");
        }
        finally { Directory.Delete(temp, true); }
    }

    private static string FindWorkspace()
    {
        string workspace = Environment.GetEnvironmentVariable("PACKETBOSS_WORKSPACE");
        DirectoryInfo directory = new DirectoryInfo(AppDomain.CurrentDomain.BaseDirectory);
        for (int depth = 0; string.IsNullOrWhiteSpace(workspace) && directory != null && depth < 3; depth++, directory = directory.Parent)
        {
            string config = Path.Combine(directory.FullName, "workspace.local.txt");
            if (File.Exists(config)) workspace = File.ReadAllText(config).Trim();
        }
        if (string.IsNullOrWhiteSpace(workspace))
            workspace = Path.Combine(Environment.GetFolderPath(Environment.SpecialFolder.LocalApplicationData), "PacketBoss");
        workspace = Path.GetFullPath(workspace);
        Directory.CreateDirectory(Path.Combine(workspace, "work"));
        Directory.CreateDirectory(Path.Combine(workspace, "outputs"));
        string history = Path.Combine(workspace, "work", "dashboard-history.json");
        if (!File.Exists(history)) File.WriteAllText(history, "[]");
        return workspace;
    }

    private static int Firewall(string action, string address, string portText)
    {
        IPAddress ip;
        int port;
        if (!IPAddress.TryParse(address, out ip) || ip.ToString() != address ||
            ip.AddressFamily != System.Net.Sockets.AddressFamily.InterNetwork ||
            !int.TryParse(portText, out port) || port < 1 || port > 65535 ||
            (action != "block" && action != "unblock")) return 2;
        var policy = Activator.CreateInstance(Type.GetTypeFromProgID("HNetCfg.FwPolicy2"));
        dynamic rules = ((dynamic)policy).Rules;
        string name = "Connection Monitor - " + address + " UDP " + port;
        if (action == "unblock")
        {
            rules.Remove(name);
        }
        else
        {
            foreach (dynamic existing in rules)
            {
                if (existing.Name == name) return 0;
            }
            dynamic rule = Activator.CreateInstance(Type.GetTypeFromProgID("HNetCfg.FWRule"));
            rule.Name = name;
            rule.Protocol = 17;
            rule.RemoteAddresses = address;
            rule.RemotePorts = port.ToString();
            rule.Direction = 2;
            rule.Action = 0;
            rule.Profiles = 2147483647;
            rule.Enabled = true;
            rules.Add(rule);
        }
        return 0;
    }
}
