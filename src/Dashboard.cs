using System;
using System.Collections.Generic;
using System.Diagnostics;
using System.Drawing;
using System.IO;
using System.Linq;
using System.Threading;
using System.Threading.Tasks;
using System.Windows.Forms;
using System.Windows.Forms.DataVisualization.Charting;

internal sealed class Dashboard : Form
{
    private static readonly Color Background = ColorTranslator.FromHtml("#0a1320");
    private static readonly Color Surface = ColorTranslator.FromHtml("#111e30");
    private static readonly Color Border = ColorTranslator.FromHtml("#283a52");
    private static readonly Color Ink = ColorTranslator.FromHtml("#e9f1fb");
    private static readonly Color Muted = ColorTranslator.FromHtml("#acbfd5");
    private static readonly Color Mint = ColorTranslator.FromHtml("#8af0ce");
    private static readonly Color Amber = ColorTranslator.FromHtml("#ffcb80");
    private static readonly Color[] SeriesColors = { Mint, Color.CornflowerBlue, Amber, Color.Plum, Color.Salmon };
    private readonly Archive archive;
    private readonly System.Windows.Forms.Timer timer = new System.Windows.Forms.Timer { Interval = 5000 };
    private readonly Label state = LabelOf("IDLE", 20, Mint);
    private readonly Label endpointStatus = LabelOf("Start monitoring before queueing for Warzone.", 11, Ink);
    private readonly Label alert = LabelOf("", 10, Amber);
    private readonly Label footer = LabelOf("", 9, Muted);
    private readonly Chart latency = MakeChart("Latency over time", "ms");
    private readonly Chart loss = MakeChart("Missed probes over time", "%");
    private readonly ListView connections = new ListView();
    private readonly ComboBox method = new ComboBox { DropDownStyle = ComboBoxStyle.DropDownList, Width = 75 };
    private readonly ComboBox captures = new ComboBox { DropDownStyle = ComboBoxStyle.DropDownList, Width = 210 };
    private readonly ComboBox ruleEndpoint = new ComboBox { DropDownStyle = ComboBoxStyle.DropDownList, Width = 160 };
    private readonly TextBox search = new TextBox { Width = 260 };
    private readonly TextBox historyDetail = TextPanel();
    private readonly ListBox historyList = new ListBox { Dock = DockStyle.Fill, BackColor = Surface, ForeColor = Ink };
    private readonly NumericUpDown lossInput = new NumericUpDown { Maximum = 100, DecimalPlaces = 1, Width = 55 };
    private readonly CheckBox clear = new CheckBox { AutoSize = true, Text = "Session felt clear" };
    private readonly CheckBox pin = new CheckBox { AutoSize = true, Text = "Always on top" };
    private readonly List<string> events = new List<string>();
    private readonly HashSet<string> knownEndpoints = new HashSet<string>();
    private readonly HashSet<string> markedEndpoints = new HashSet<string>();
    private readonly Button start, finish, mark;
    private readonly TabControl tabs = new TabControl { Dock = DockStyle.Fill };
    private readonly Mutex captureLock = new Mutex(false, @"Local\PacketBoss.LiveCapture");
    private Capture capture;
    private Entry[] entries = new Entry[0];
    private Probe[] live = new Probe[0], historical = new Probe[0];
    private string candidate, externalStamp;
    private DateTimeOffset lastNotice = DateTimeOffset.MinValue;
    private bool finishing;

    internal Dashboard(string workspace)
    {
        archive = new Archive(workspace);
        Text = "PacketBoss " + Program.Version;
        BackColor = Background;
        ForeColor = Ink;
        Font = new Font("Segoe UI", 10);
        ClientSize = new Size(1140, 800);
        MinimumSize = new Size(870, 690);
        var layout = new TableLayoutPanel { Dock = DockStyle.Fill, Padding = new Padding(18), ColumnCount = 1, RowCount = 6 };
        foreach (int height in new[] { 51, 64, 33, 43 }) layout.RowStyles.Add(new RowStyle(SizeType.Absolute, height));
        layout.RowStyles.Add(new RowStyle(SizeType.Percent, 100));
        layout.RowStyles.Add(new RowStyle(SizeType.Absolute, 28));
        Controls.Add(layout);
        layout.Controls.Add(LabelOf("PacketBoss", 29, Ink), 0, 0);
        var banner = new Panel { Dock = DockStyle.Fill, BackColor = Surface, Padding = new Padding(12, 4, 12, 4) };
        state.Dock = DockStyle.Top;
        state.Height = 35;
        banner.Controls.Add(endpointStatus);
        banner.Controls.Add(state);
        layout.Controls.Add(banner, 0, 1);
        layout.Controls.Add(alert, 0, 2);
        var actions = Row();
        start = AddButton(actions, "Start monitoring", StartCapture);
        start.BackColor = Mint;
        start.ForeColor = Background;
        finish = AddButton(actions, "Finish session", async () => await FinishCapture());
        actions.Controls.Add(lossInput);
        mark = AddButton(actions, "Mark in-game loss %", MarkLoss);
        actions.Controls.Add(clear);
        actions.Controls.Add(pin);
        pin.CheckedChanged += (sender, args) => TopMost = pin.Checked;
        layout.Controls.Add(actions, 0, 3);
        layout.Controls.Add(tabs, 0, 4);
        layout.Controls.Add(footer, 0, 5);
        SetUpCharts();
        SetUpConnections();
        SetUpHistory();
        ReloadArchive();
        RefreshLive();
        timer.Tick += (sender, args) => Guard(RefreshLive);
        timer.Start();
        FormClosing += ClosingDashboard;
    }

    private void SetUpCharts()
    {
        var page = new TabPage("Live dashboard") { BackColor = Background };
        var grid = new TableLayoutPanel { Dock = DockStyle.Fill, ColumnCount = 1, RowCount = 3 };
        grid.RowStyles.Add(new RowStyle(SizeType.Absolute, 39));
        grid.RowStyles.Add(new RowStyle(SizeType.Percent, 50));
        grid.RowStyles.Add(new RowStyle(SizeType.Percent, 50));
        var settings = Row();
        settings.Controls.Add(new Label { Text = "Capture", AutoSize = true, Margin = new Padding(8, 8, 2, 0) });
        settings.Controls.Add(captures);
        settings.Controls.Add(new Label { Text = "Probe type", AutoSize = true, Margin = new Padding(8, 8, 2, 0) });
        settings.Controls.Add(method);
        method.Items.AddRange(new object[] { "ICMP", "TCP" });
        method.SelectedIndex = 0;
        method.SelectedIndexChanged += (sender, args) => Guard(Redraw);
        captures.SelectedIndexChanged += async (sender, args) => {
            string selected = Convert.ToString(captures.SelectedItem);
            try
            {
                if (captures.SelectedIndex > 0)
                {
                    Probe[] loaded = await Task.Run(() => archive.ReadCapture(selected, false));
                    if (Convert.ToString(captures.SelectedItem) != selected) return;
                    historical = loaded;
                }
                Redraw();
            }
            catch (Exception error) { footer.Text = error.Message; }
        };
        grid.Controls.Add(settings, 0, 0);
        grid.Controls.Add(latency, 0, 1);
        grid.Controls.Add(loss, 0, 2);
        page.Controls.Add(grid);
        tabs.TabPages.Add(page);
    }

    private void SetUpConnections()
    {
        var page = new TabPage("Active game connections") { BackColor = Surface };
        var grid = new TableLayoutPanel { Dock = DockStyle.Fill, ColumnCount = 1, RowCount = 3 };
        grid.RowStyles.Add(new RowStyle(SizeType.Absolute, 44));
        grid.RowStyles.Add(new RowStyle(SizeType.Percent, 100));
        grid.RowStyles.Add(new RowStyle(SizeType.Absolute, 42));
        grid.Controls.Add(LabelOf("Recently observed bidirectional UDP on local port 3074. Match assignments are estimates.", 10, Muted), 0, 0);
        connections.Dock = DockStyle.Fill;
        connections.View = View.Details;
        connections.FullRowSelect = true;
        connections.BackColor = Surface;
        connections.ForeColor = Ink;
        foreach (var column in new[] { "Endpoint", "Role", "Seen", "Prior spike sessions", "Prior clear sessions" })
            connections.Columns.Add(column, column == "Role" ? 205 : 148);
        connections.SelectedIndexChanged += (sender, args) => {
            if (connections.SelectedItems.Count > 0) ruleEndpoint.SelectedItem = connections.SelectedItems[0].Text;
        };
        grid.Controls.Add(connections, 0, 1);
        var rules = Row();
        rules.Controls.Add(ruleEndpoint);
        AddButton(rules, "Block endpoint", async () => await ChangeRule("block"));
        AddButton(rules, "Unblock endpoint", async () => await ChangeRule("unblock"));
        grid.Controls.Add(rules, 0, 2);
        page.Controls.Add(grid);
        tabs.TabPages.Add(page);
    }

    private void SetUpHistory()
    {
        var page = new TabPage("History and reports") { BackColor = Surface };
        var grid = new TableLayoutPanel { Dock = DockStyle.Fill, ColumnCount = 1, RowCount = 2 };
        grid.RowStyles.Add(new RowStyle(SizeType.Absolute, 44));
        grid.RowStyles.Add(new RowStyle(SizeType.Percent, 100));
        var actions = Row();
        actions.Controls.Add(new Label { Text = "Search sessions", AutoSize = true, Margin = new Padding(8, 8, 2, 0) });
        actions.Controls.Add(search);
        search.TextChanged += (sender, args) => FilterHistory();
        AddButton(actions, "Export matching sessions", async () => await ExportHistory());
        AddButton(actions, "Open capture folder", () => Process.Start(archive.Output));
        grid.Controls.Add(actions, 0, 0);
        var split = new TableLayoutPanel { Dock = DockStyle.Fill, ColumnCount = 2, RowCount = 1 };
        split.ColumnStyles.Add(new ColumnStyle(SizeType.Percent, 34));
        split.ColumnStyles.Add(new ColumnStyle(SizeType.Percent, 66));
        historyList.SelectedIndexChanged += async (sender, args) => {
            var entry = historyList.SelectedItem as Entry;
            if (entry == null) { historyDetail.Clear(); return; }
            try
            {
                var detail = entry.details != null ? entry : await Task.Run(() => archive.Enrich(entry));
                if (historyList.SelectedItem == entry)
                    historyDetail.Text = detail.title + Environment.NewLine + Environment.NewLine + detail.Content;
            }
            catch (Exception error) { footer.Text = error.Message; }
        };
        split.Controls.Add(historyList, 0, 0);
        split.Controls.Add(historyDetail, 1, 0);
        grid.Controls.Add(split, 0, 1);
        page.Controls.Add(grid);
        tabs.TabPages.Add(page);
    }

    private void ReloadArchive()
    {
        entries = archive.Read();
        knownEndpoints.UnionWith(entries.SelectMany(entry => entry.observedEndpoints ?? new string[0]));
        knownEndpoints.UnionWith(entries.Select(entry => entry.gameplayEndpoint).Where(key => !string.IsNullOrEmpty(key)));
        FilterHistory();
        string selected = Convert.ToString(captures.SelectedItem);
        captures.Items.Clear();
        captures.Items.Add("Live or recent");
        captures.Items.AddRange(archive.Stamps().ToArray());
        captures.SelectedIndex = Math.Max(0, captures.Items.IndexOf(selected));
    }

    private IEnumerable<Entry> MatchingEntries()
    {
        string query = search.Text.Trim();
        return entries.Where(entry => (entry.title + " " + entry.gameplayEndpoint + " " + entry.Content)
            .IndexOf(query, StringComparison.OrdinalIgnoreCase) >= 0);
    }

    private void FilterHistory()
    {
        historyList.Items.Clear();
        historyDetail.Clear();
        historyList.Items.AddRange(MatchingEntries().ToArray());
        if (historyList.Items.Count > 0) historyList.SelectedIndex = 0;
    }

    private async Task ExportHistory()
    {
        var matching = MatchingEntries().ToArray();
        if (matching.Length == 0) { footer.Text = "No matching sessions to export."; return; }
        try
        {
            using (var dialog = new SaveFileDialog { Filter = "Markdown report (*.md)|*.md", FileName = "PacketBoss connection report.md" })
                if (dialog.ShowDialog(this) == DialogResult.OK)
                {
                    string path = dialog.FileName;
                    await Task.Run(() => File.WriteAllText(path, Archive.Report(matching.Select(archive.Enrich))));
                    footer.Text = "Report saved.";
                }
        }
        catch (Exception error) { footer.Text = error.Message; }
    }

    private string FindExternal()
    {
        var file = new DirectoryInfo(archive.Output).GetFiles("Expanded ICMP - *.csv")
            .OrderByDescending(item => item.LastWriteTimeUtc).FirstOrDefault();
        return file != null && (DateTime.UtcNow - file.LastWriteTimeUtc).TotalSeconds < 12 ?
            Path.GetFileNameWithoutExtension(file.Name).Substring("Expanded ICMP - ".Length) : null;
    }

    private void StartCapture()
    {
        if (capture != null || finishing || FindExternal() != null) return;
        try { if (!captureLock.WaitOne(0)) return; } catch (AbandonedMutexException) { }
        try { capture = new Capture(archive.Workspace); }
        catch { captureLock.ReleaseMutex(); throw; }
        captures.SelectedIndex = 0;
        events.Clear();
        markedEndpoints.Clear();
        lastNotice = DateTimeOffset.MinValue;
        clear.Checked = false;
        alert.Text = "";
        RefreshLive();
    }

    private async Task FinishCapture()
    {
        if (capture == null || finishing) return;
        finishing = true;
        var recording = capture;
        var stopped = DateTimeOffset.Now;
        bool marked = events.Any(item => item.Contains("Player reported "));
        string outcome = marked ? "spike" : clear.Checked ? "clear" : "unknown";
        string endpoint = markedEndpoints.Count == 1 ? markedEndpoints.First() : outcome == "clear" ? candidate : null;
        string[] recordedEvents = events.ToArray();
        RefreshLive();
        try
        {
            await recording.Stop();
            await Task.Run(() => archive.Save(recording, stopped, recordedEvents, outcome, endpoint));
            ReloadArchive();
            capture = null;
            footer.Text = "Session archived. Updating the HTML dashboard...";
            footer.Text = await Task.Run(() => archive.UpdateHtml());
        }
        catch (Exception error) { footer.Text = "Capture files kept. " + error.Message; }
        finally
        {
            capture = null;
            captureLock.ReleaseMutex();
            finishing = false;
            RefreshLive();
        }
    }

    private void MarkLoss()
    {
        if (capture == null || finishing) return;
        if (candidate != null) markedEndpoints.Add(candidate);
        RecordEvent("Player reported " + lossInput.Value + "% in-game loss" +
            (candidate == null ? "." : " with candidate " + candidate + "."));
        alert.Text = events.Last();
    }

    private void RecordEvent(string message)
    {
        var now = DateTimeOffset.Now;
        if (capture == null || finishing) return;
        if (!File.Exists(capture.EventsPath)) File.WriteAllText(capture.EventsPath, "Timestamp,Event" + Environment.NewLine);
        File.AppendAllText(capture.EventsPath, Csv.Quote(Csv.Time(now)) + "," + Csv.Quote(message) + Environment.NewLine);
        events.Add(now.ToString("HH:mm:ss zzz") + " · " + message);
    }

    private void RefreshLive()
    {
        var now = DateTimeOffset.Now;
        externalStamp = capture == null ? FindExternal() : null;
        var observed = capture != null ? capture.Endpoints() : externalStamp == null ? new Endpoint[0] :
            Csv.ReadEndpoints(Path.Combine(archive.Output, "Warzone Endpoints - " + externalStamp + ".csv"), true).ToArray();
        live = capture != null ? capture.Probes() : externalStamp == null ? new Probe[0] : archive.ReadCapture(externalStamp, true);
        live = live.Where(row => (now - row.Time).TotalSeconds <= 65).ToArray();
        var active = observed.Where(row => row.Bidirectional && (now - row.Time).TotalSeconds <= 25)
            .GroupBy(row => row.Key).OrderByDescending(group => group.Count()).ToArray();
        var possible = active.Where(group => !group.First().Connectivity && group.Count() >= 2).ToArray();
        candidate = possible.Length == 0 || (possible.Length > 1 && possible[0].Count() == possible[1].Count()) ? null : possible[0].Key;
        state.Text = finishing ? "SAVING SESSION" : capture != null ? "RECORDING" : externalStamp != null ? "RECORDING · READ ONLY" : "IDLE";
        state.ForeColor = state.Text == "IDLE" ? Muted : Mint;
        start.Enabled = capture == null && externalStamp == null && !finishing;
        finish.Enabled = mark.Enabled = capture != null && !finishing;
        endpointStatus.Text = candidate != null ? "Likely Warzone endpoint  " + candidate :
            active.Length > 0 ? "Warzone UDP connections observed · assignment uncertain" :
            capture == null && externalStamp == null ? "Start monitoring before queueing for Warzone." : "Waiting for a current game endpoint";
        if (capture != null) endpointStatus.Text += "   |   " + capture.RouterStatus;
        var game = Process.GetProcessesByName("cod");
        if (game.Length > 0) endpointStatus.Text += "   |   Call of Duty running";
        foreach (var process in game) process.Dispose();
        UpdateConnections(active, now);
        string burst = FindBurst(live, now);
        if (burst != null && (now - lastNotice).TotalSeconds >= 15)
        {
            string message = burst + (candidate == null ? "" : " Candidate " + candidate + ".");
            alert.Text = now.ToString("HH:mm:ss") + "   " + message;
            lastNotice = now;
            RecordEvent(message);
        }
        if (capture != null && capture.Error != null) footer.Text = capture.Error;
        else if (capture != null && !finishing) footer.Text = string.Join("   |   ", Archive.Summarize(live)
            .Where(summary => summary.StartsWith("TCP Dallas") || summary.StartsWith("ICMP Router")));
        if (captures.SelectedIndex == 0 && tabs.SelectedIndex == 0) Redraw();
    }

    internal static string FindBurst(IEnumerable<Probe> probes, DateTimeOffset now)
    {
        var recent = probes.Where(row => (now - row.Time).TotalSeconds <= 7 &&
            (row.Method == "TCP" || row.Target == "Google" || row.Target == "Cloudflare")).ToArray();
        var failed = recent.Where(row => !row.Ok).OrderBy(row => row.Time).ToArray();
        if (failed.Any(sample => failed.Where(other => Math.Abs((other.Time - sample.Time).TotalSeconds) <= 2)
            .Select(other => other.Address).Distinct().Count() >= 2))
            return "Probe-loss burst across multiple public targets.";
        if (recent.GroupBy(row => row.Method + row.Target).Any(group =>
            group.OrderByDescending(row => row.Time).Take(3).Count(row => !row.Ok) == 3))
            return "Three consecutive missed probes at one public target.";
        var baselines = probes.Where(row => (now - row.Time).TotalSeconds > 7 && row.Ms.HasValue && row.Ok)
            .GroupBy(row => row.Method + row.Target).ToDictionary(group => group.Key,
                group => group.Select(row => row.Ms.Value).OrderBy(ms => ms).ToArray());
        foreach (var group in recent.GroupBy(row => row.Method + row.Target))
        {
            double[] baseline;
            if (!baselines.TryGetValue(group.Key, out baseline) || baseline.Length < 10) continue;
            double threshold = Math.Max(80, 3 * baseline[baseline.Length / 2]);
            if (group.OrderByDescending(row => row.Time).Take(3).Count(row => row.Ok && row.Ms >= threshold) == 3)
                return "Sustained latency rise to " + group.First().Target + " (" + group.First().Method + ").";
        }
        return null;
    }

    private void UpdateConnections(IGrouping<string, Endpoint>[] active, DateTimeOffset now)
    {
        string selected = connections.SelectedItems.Count == 0 ? null : connections.SelectedItems[0].Text;
        connections.BeginUpdate();
        connections.Items.Clear();
        foreach (var group in active)
        {
            Endpoint endpoint = group.OrderByDescending(row => row.Time).First();
            string role = endpoint.Connectivity ? "Likely connectivity service" :
                group.Key == candidate ? "Likely gameplay endpoint" : "Other bidirectional endpoint";
            var previous = entries.Where(entry => entry.gameplayEndpoint == endpoint.Key);
            var item = connections.Items.Add(endpoint.Key);
            item.SubItems.Add(role);
            item.SubItems.Add(Math.Max(0, (int)(now - endpoint.Time).TotalSeconds) + " sec ago");
            item.SubItems.Add(previous.Count(entry => entry.outcome == "spike").ToString());
            item.SubItems.Add(previous.Count(entry => entry.outcome == "clear").ToString());
            item.Selected = endpoint.Key == selected;
            knownEndpoints.Add(endpoint.Key);
        }
        connections.EndUpdate();
        if (ruleEndpoint.Items.Count != knownEndpoints.Count)
        {
            string previous = Convert.ToString(ruleEndpoint.SelectedItem);
            ruleEndpoint.Items.Clear();
            ruleEndpoint.Items.AddRange(knownEndpoints.OrderBy(key => key).ToArray());
            ruleEndpoint.SelectedItem = previous;
        }
    }

    private async Task ChangeRule(string action)
    {
        string key = Convert.ToString(ruleEndpoint.SelectedItem);
        if (string.IsNullOrEmpty(key)) { footer.Text = "Select an endpoint first."; return; }
        if (action == "block" && MessageBox.Show(this, "Block outbound UDP to " + key +
            "? Warzone may still assign it and fail to connect.", "Block endpoint", MessageBoxButtons.YesNo,
            MessageBoxIcon.Warning) != DialogResult.Yes) return;
        try
        {
            var startInfo = new ProcessStartInfo(Application.ExecutablePath, "--firewall " + action + " " + key.Replace(':', ' ')) {
                UseShellExecute = true, Verb = "runas"
            };
            int exit = await Task.Run(() => {
                using (var process = Process.Start(startInfo)) { process.WaitForExit(); return process.ExitCode; }
            });
            footer.Text = exit == 0 ? "Firewall updated for " + key + "." : "Firewall change failed.";
        }
        catch (Exception error) { footer.Text = error.Message; }
    }

    private void Redraw()
    {
        var samples = (captures.SelectedIndex > 0 ? historical : live).Where(row => row.Method == (string)method.SelectedItem).ToArray();
        DrawSeries(latency, samples, false);
        DrawSeries(loss, samples, true);
    }

    private static void DrawSeries(Chart chart, Probe[] samples, bool missed)
    {
        chart.Series.Clear();
        if (samples.Length == 0) return;
        var origin = samples.Min(row => row.Time);
        double bucket = Math.Max(5, (samples.Max(row => row.Time) - origin).TotalSeconds / 110);
        int color = 0;
        foreach (var group in samples.GroupBy(row => row.Target))
        {
            var series = new Series(group.Key) { ChartType = SeriesChartType.Line, BorderWidth = 2,
                Color = SeriesColors[color++ % SeriesColors.Length], XValueType = ChartValueType.DateTime, MarkerStyle = MarkerStyle.Circle, MarkerSize = 3 };
            foreach (var slice in group.GroupBy(row => (int)((row.Time - origin).TotalSeconds / bucket)).OrderBy(slice => slice.Key))
            {
                var values = slice.Where(row => row.Ok && row.Ms.HasValue).Select(row => row.Ms.Value).ToArray();
                if (missed || values.Length > 0) series.Points.AddXY(origin.AddSeconds(slice.Key * bucket).LocalDateTime,
                    missed ? 100.0 * slice.Count(row => !row.Ok) / slice.Count() : values.Max());
                else
                {
                    var point = new DataPoint(origin.AddSeconds(slice.Key * bucket).LocalDateTime.ToOADate(), 0) { IsEmpty = true };
                    series.Points.Add(point);
                }
            }
            chart.Series.Add(series);
        }
    }

    private async void ClosingDashboard(object sender, FormClosingEventArgs args)
    {
        if (capture == null && !finishing) { timer.Dispose(); captureLock.Dispose(); return; }
        args.Cancel = true;
        if (finishing) return;
        await FinishCapture();
        Close();
    }

    private void Guard(Action action)
    {
        try { action(); } catch (Exception error) { footer.Text = error.Message; }
    }

    private Button AddButton(Control panel, string text, Action action)
    {
        var button = new Button { Text = text, AutoSize = true, BackColor = Border, ForeColor = Ink, FlatStyle = FlatStyle.Flat };
        button.FlatAppearance.BorderColor = Border;
        button.Click += (sender, args) => Guard(action);
        panel.Controls.Add(button);
        return button;
    }

    private static Label LabelOf(string text, float size, Color color)
    {
        return new Label { Text = text, Font = new Font("Segoe UI", size, FontStyle.Bold), ForeColor = color,
            Dock = DockStyle.Fill, TextAlign = ContentAlignment.MiddleLeft, AutoEllipsis = true };
    }

    private static FlowLayoutPanel Row()
    {
        return new FlowLayoutPanel { Dock = DockStyle.Fill, BackColor = Surface, WrapContents = true, Padding = new Padding(4) };
    }

    private static TextBox TextPanel()
    {
        return new TextBox { ReadOnly = true, Multiline = true, ScrollBars = ScrollBars.Vertical,
            Dock = DockStyle.Fill, ForeColor = Ink, BackColor = Surface, BorderStyle = BorderStyle.None };
    }

    private static Chart MakeChart(string title, string units)
    {
        var chart = new Chart { Dock = DockStyle.Fill, BackColor = Surface, Margin = new Padding(3, 5, 3, 5), Palette = ChartColorPalette.None };
        chart.Titles.Add(new Title(title) { ForeColor = Ink, Font = new Font("Segoe UI", 13, FontStyle.Bold) });
        var area = new ChartArea { BackColor = Surface };
        chart.ChartAreas.Add(area);
        foreach (Axis axis in new[] { area.AxisX, area.AxisY })
        {
            axis.LabelStyle.ForeColor = Muted;
            axis.MajorGrid.LineColor = Border;
            axis.LineColor = Border;
        }
        area.AxisX.LabelStyle.Format = "HH:mm:ss";
        area.AxisY.Minimum = 0;
        area.AxisY.Title = units;
        area.AxisY.TitleForeColor = Muted;
        if (units == "%") area.AxisY.Maximum = 100;
        chart.Legends.Add(new Legend { Docking = Docking.Bottom, BackColor = Surface, ForeColor = Muted });
        return chart;
    }

    internal void SelfTest()
    {
        var now = DateTimeOffset.Now;
        var samples = new[] {
            new Probe { Time = now, Method = "TCP", Target = "A", Address = "1", Status = "Timeout" },
            new Probe { Time = now, Method = "TCP", Target = "B", Address = "2", Status = "Timeout" }
        };
        if (FindBurst(samples, now) == null || FindBurst(samples.Take(1), now) != null) throw new InvalidOperationException("Burst check failed.");
        DrawSeries(loss, samples, true);
        if (loss.Series.Count != 2 || loss.Series[0].Points[0].YValues[0] != 100) throw new InvalidOperationException("Chart check failed.");
        if (global::Capture.ParseRouter("udp 17 95 src=192.168.50.23 dst=144.202.75.26 sport=3074 dport=33791 [ASSURED]", now)
            .Single().Key != "144.202.75.26:33791") throw new InvalidOperationException("Router check failed.");
        if (tabs.TabPages.Count != 3) throw new InvalidOperationException("Dashboard check failed.");
        timer.Dispose();
        captureLock.Dispose();
    }
}
