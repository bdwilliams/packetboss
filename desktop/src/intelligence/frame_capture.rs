//! Optional PresentMon console backend. ETW stays outside the game process.

use super::system_perf::FrameMetrics;
#[cfg(any(windows, test))]
use super::system_perf::MetricSample;
#[cfg(any(windows, test))]
use std::collections::{HashMap, VecDeque};
#[cfg(any(windows, test))]
use std::time::{Duration, Instant};

#[cfg(any(windows, test))]
const WINDOW: Duration = Duration::from_secs(5);
#[cfg(any(windows, test))]
const FRESH: Duration = Duration::from_secs(2);
#[cfg(any(windows, test))]
const MAX_FRAMES: usize = 20_000;
#[cfg(any(windows, test))]
const SOURCE: &str = "PresentMon app presents";

#[cfg(any(windows, test))]
struct Frame {
    received: Instant,
    stream_time: f64,
    swapchain: String,
    ms: f64,
}

#[cfg(any(windows, test))]
#[derive(Default)]
struct FrameWindow {
    frames: VecDeque<Frame>,
    newest_time: f64,
}

#[cfg(any(windows, test))]
impl FrameWindow {
    fn push(&mut self, frame: Frame) {
        self.newest_time = self.newest_time.max(frame.stream_time);
        let now = frame.received;
        self.frames.push_back(frame);
        while self.frames.front().is_some_and(|first| {
            now.saturating_duration_since(first.received) > WINDOW
                || self.newest_time - first.stream_time > WINDOW.as_secs_f64()
                || self.frames.len() > MAX_FRAMES
        }) {
            self.frames.pop_front();
        }
    }

    fn metrics(&self, now: Instant) -> Option<FrameMetrics> {
        let last = self.frames.back()?;
        if now.saturating_duration_since(last.received) > FRESH {
            return None;
        }
        let mut counts = HashMap::<&str, usize>::new();
        for frame in &self.frames {
            if now.saturating_duration_since(frame.received) <= WINDOW
                && self.newest_time - frame.stream_time <= WINDOW.as_secs_f64()
            {
                *counts.entry(&frame.swapchain).or_default() += 1;
            }
        }
        // Separate swap chains must never be summed into an inflated game FPS.
        let chain = counts
            .into_iter()
            .max_by(|a, b| a.1.cmp(&b.1).then(a.0.cmp(b.0)))?
            .0;
        let selected: Vec<_> = self
            .frames
            .iter()
            .filter(|frame| {
                frame.swapchain == chain
                    && now.saturating_duration_since(frame.received) <= WINDOW
                    && self.newest_time - frame.stream_time <= WINDOW.as_secs_f64()
            })
            .collect();
        let newest = selected
            .iter()
            .max_by(|a, b| a.stream_time.total_cmp(&b.stream_time))?;
        if now.saturating_duration_since(newest.received) > FRESH || selected.len() < 2 {
            return None;
        }
        let mut sorted: Vec<f64> = selected.iter().map(|frame| frame.ms).collect();
        sorted.sort_by(f64::total_cmp);
        let mean = sorted.iter().sum::<f64>() / sorted.len() as f64;
        let recent: Vec<_> = selected
            .iter()
            .filter(|frame| newest.stream_time - frame.stream_time <= 1.0)
            .collect();
        let recent_mean = recent.iter().map(|frame| frame.ms).sum::<f64>() / recent.len() as f64;
        let threshold = (sorted[sorted.len() / 2] * 2.0).max(33.0);
        let measured = |value, unit| MetricSample::measured(value, unit, SOURCE);
        let low = |fraction: f64, minimum| {
            if sorted.len() < minimum {
                MetricSample::unavailable(
                    "fps",
                    format!("Collecting frames ({}/{minimum})", sorted.len()),
                )
            } else {
                let n = (sorted.len() as f64 * fraction).ceil() as usize;
                measured(
                    1000.0 / (sorted[sorted.len() - n..].iter().sum::<f64>() / n as f64),
                    "fps",
                )
            }
        };
        Some(FrameMetrics {
            fps: measured(1000.0 / recent_mean, "fps"),
            avg_fps: measured(1000.0 / mean, "fps"),
            low_1pct: low(0.01, 100),
            low_01pct: low(0.001, 1000),
            frame_time_ms: measured(recent_mean, "ms"),
            frame_time_max_ms: measured(
                recent.iter().map(|frame| frame.ms).fold(0.0, f64::max),
                "ms",
            ),
            frame_time_p95_ms: measured(
                sorted[(sorted.len() as f64 * 0.95).ceil() as usize - 1],
                "ms",
            ),
            stutter_count: measured(
                recent.iter().filter(|frame| frame.ms > threshold).count() as f64,
                "frames",
            ),
            dropped_frames: MetricSample::unavailable(
                "frames",
                "App present intervals do not measure displayed-frame drops",
            ),
            present_latency_ms: MetricSample::unavailable(
                "ms",
                "App present intervals are not display latency",
            ),
        })
    }
}

#[cfg(any(windows, test))]
struct Columns {
    pid: usize,
    swapchain: usize,
    time: usize,
    interval: usize,
}

#[cfg(any(windows, test))]
impl Columns {
    fn from_header(header: &csv::StringRecord) -> Option<Self> {
        let column = |name| {
            header.iter().position(|h| {
                h.trim_start_matches('\u{feff}')
                    .trim()
                    .eq_ignore_ascii_case(name)
            })
        };
        Some(Self {
            pid: column("ProcessID")?,
            swapchain: column("SwapChainAddress")?,
            time: column("TimeInSeconds")?,
            interval: column("MsBetweenPresents")?,
        })
    }

    fn frame(&self, row: &csv::StringRecord, pid: u32, received: Instant) -> Option<Frame> {
        if row.get(self.pid)?.trim().parse::<u32>().ok()? != pid {
            return None;
        }
        let ms = row.get(self.interval)?.trim().parse::<f64>().ok()?;
        let time = row.get(self.time)?.trim().parse::<f64>().ok()?;
        let chain = row.get(self.swapchain)?.trim();
        if !ms.is_finite() || ms <= 0.0 || !time.is_finite() || time < 0.0 || chain.is_empty() {
            return None;
        }
        Some(Frame {
            received,
            stream_time: time,
            swapchain: chain.into(),
            ms,
        })
    }
}

#[derive(Default)]
pub struct FrameCapture {
    #[cfg(windows)]
    worker: Option<windows::Worker>,
    #[cfg(windows)]
    target: Option<u32>,
    #[cfg(windows)]
    last_attempt: Option<Instant>,
    status: String,
}

impl FrameCapture {
    pub fn sample(&mut self, pid: Option<u32>, active: bool) -> Option<FrameMetrics> {
        #[cfg(windows)]
        {
            return self.sample_windows(pid, active);
        }
        #[cfg(not(windows))]
        {
            let _ = (pid, active);
            self.status = "Frame capture requires Windows and PresentMon 2.x.".into();
            None
        }
    }

    pub fn status(&self) -> &str {
        &self.status
    }
}

#[cfg(windows)]
mod windows {
    use super::*;
    use std::io::BufReader;
    use std::os::windows::process::CommandExt;
    use std::path::PathBuf;
    use std::process::{Child, Command, Stdio};
    use std::sync::{Arc, Mutex};
    use std::thread::{self, JoinHandle};

    #[derive(Default)]
    struct State {
        window: FrameWindow,
        error: Option<String>,
    }

    pub(super) struct Worker {
        session: String,
        child: Child,
        reader: Option<JoinHandle<()>>,
        state: Arc<Mutex<State>>,
    }

    impl Worker {
        fn start(pid: u32) -> Result<Self, String> {
            let exe = find_presentmon().ok_or(
                "PresentMon 2.x not found. Place PresentMon.exe beside PacketBoss or on PATH.",
            )?;
            static NEXT_SESSION: std::sync::atomic::AtomicU64 =
                std::sync::atomic::AtomicU64::new(0);
            let session = format!(
                "PacketBoss-{}-{}",
                std::process::id(),
                NEXT_SESSION.fetch_add(1, std::sync::atomic::Ordering::Relaxed)
            );
            let mut child = Command::new(exe)
                .args([
                    "--process_id",
                    &pid.to_string(),
                    "--output_stdout",
                    "--no_console_stats",
                    "--v1_metrics",
                    "--no_track_gpu",
                    "--no_track_input",
                    "--terminate_on_proc_exit",
                    "--session_name",
                    &session,
                ])
                .creation_flags(0x0800_0000)
                .stdin(Stdio::null())
                .stdout(Stdio::piped())
                .stderr(Stdio::null())
                .spawn()
                .map_err(|err| format!("Cannot start PresentMon: {err}"))?;
            let stdout = child.stdout.take().expect("piped PresentMon stdout");
            let state = Arc::new(Mutex::new(State::default()));
            let output = Arc::clone(&state);
            let reader = thread::spawn(move || {
                let mut csv = csv::ReaderBuilder::new()
                    .trim(csv::Trim::All)
                    .from_reader(BufReader::new(stdout));
                let columns = csv.headers().ok().and_then(Columns::from_header);
                let Some(columns) = columns else {
                    output.lock().unwrap().error = Some("PresentMon CSV schema unsupported; use the 2.x console executable with v1 metrics.".into());
                    return;
                };
                for row in csv.records() {
                    match row {
                        Ok(row) => {
                            if let Some(frame) = columns.frame(&row, pid, Instant::now()) {
                                output.lock().unwrap().window.push(frame);
                            }
                        }
                        Err(err) => {
                            output.lock().unwrap().error =
                                Some(format!("PresentMon CSV read failed: {err}"));
                            return;
                        }
                    }
                }
            });
            Ok(Self {
                session,
                child,
                reader: Some(reader),
                state,
            })
        }
    }

    impl Drop for Worker {
        fn drop(&mut self) {
            let _ = self.child.kill();
            let _ = self.child.wait();
            if let Some(reader) = self.reader.take() {
                let _ = reader.join();
            }
            // A killed ETW consumer can leave its named session running.
            if let Ok(mut cleanup) = Command::new("logman.exe")
                .args(["stop", &self.session, "-ets"])
                .creation_flags(0x0800_0000)
                .stdout(Stdio::null())
                .stderr(Stdio::null())
                .spawn()
            {
                thread::spawn(move || {
                    let _ = cleanup.wait();
                });
            }
        }
    }

    fn find_presentmon() -> Option<PathBuf> {
        let mut dirs = Vec::new();
        if let Some(dir) = std::env::current_exe()
            .ok()
            .and_then(|exe| exe.parent().map(PathBuf::from))
        {
            dirs.push(dir);
        }
        if let Some(path) = std::env::var_os("PATH") {
            dirs.extend(std::env::split_paths(&path));
        }
        for dir in dirs {
            if dir.join("PresentMon.exe").is_file() {
                return Some(dir.join("PresentMon.exe"));
            }
            let mut versioned: Vec<_> = std::fs::read_dir(&dir)
                .into_iter()
                .flatten()
                .flatten()
                .map(|entry| entry.path())
                .filter(|path| {
                    let name = path
                        .file_name()
                        .unwrap_or_default()
                        .to_string_lossy()
                        .to_ascii_lowercase();
                    name.starts_with("presentmon-2.")
                        && name.ends_with("-x64.exe")
                        && path.is_file()
                })
                .collect();
            versioned.sort();
            if let Some(path) = versioned.pop() {
                return Some(path);
            }
        }
        None
    }

    impl FrameCapture {
        pub(super) fn sample_windows(
            &mut self,
            pid: Option<u32>,
            active: bool,
        ) -> Option<FrameMetrics> {
            let target = pid.filter(|pid| *pid != 0 && active);
            if target != self.target {
                self.worker = None;
                self.target = target;
                self.last_attempt = None;
            }
            let Some(pid) = target else {
                self.status =
                    "Frame capture waiting for an active match and detected game process.".into();
                return None;
            };
            if self.worker.is_none()
                && self
                    .last_attempt
                    .is_none_or(|last| last.elapsed() >= Duration::from_secs(30))
            {
                self.last_attempt = Some(Instant::now());
                match Worker::start(pid) {
                    Ok(worker) => self.worker = Some(worker),
                    Err(err) => self.status = err,
                }
            }
            let worker = self.worker.as_mut()?;
            match worker.child.try_wait() {
                Ok(Some(code)) => {
                    self.status = format!("PresentMon exited ({code}). Check console version and run PacketBoss as administrator; retrying in 30 s.");
                    self.worker = None;
                    self.last_attempt = Some(Instant::now());
                    return None;
                }
                Err(err) => {
                    self.status = format!("Cannot read PresentMon status: {err}");
                    return None;
                }
                Ok(None) => {}
            }
            let state = worker.state.lock().unwrap();
            if let Some(error) = &state.error {
                self.status = error.clone();
                drop(state);
                self.worker = None;
                self.last_attempt = Some(Instant::now());
                return None;
            }
            let metrics = state.window.metrics(Instant::now());
            self.status = if metrics.is_some() {
                "PresentMon · application present intervals · 5 s statistics"
            } else {
                "PresentMon · waiting for fresh game frames"
            }
            .into();
            metrics
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn capture(csv: &str, now: Instant) -> FrameWindow {
        let mut reader = csv::Reader::from_reader(csv.as_bytes());
        let columns = Columns::from_header(reader.headers().unwrap()).unwrap();
        let mut window = FrameWindow::default();
        for row in reader.records() {
            if let Some(frame) = columns.frame(&row.unwrap(), 42, now) {
                window.push(frame);
            }
        }
        window
    }

    const HEADER: &str = "Application,ProcessID,SwapChainAddress,TimeInSeconds,msBetweenPresents\n";

    #[test]
    fn parser_filters_other_processes_invalid_values_and_handles_quoted_names() {
        let csv = format!("{HEADER}\"Game, test.exe\",42,0x1,0.01,10\ngame.exe,99,0x1,0.02,50\ngame.exe,42,0x1,0.03,NaN\ngame.exe,42,0x1,0.04,0\ngame.exe,42,0x1,0.05,10\n");
        let now = Instant::now();
        let window = capture(&csv, now);
        assert_eq!(window.frames.len(), 2);
        assert_eq!(window.metrics(now).unwrap().fps.value, Some(100.0));
        assert!(window
            .metrics(now + FRESH + Duration::from_millis(1))
            .is_none());
    }

    #[test]
    fn measured_stutter_survives_aggregation_and_secondary_swapchain_is_not_counted() {
        let now = Instant::now();
        let mut csv = HEADER.to_owned();
        for i in 1..=100 {
            let ms = if i == 100 { 100.0 } else { 10.0 };
            csv.push_str(&format!("game.exe,42,main,{},{}\n", i as f64 * 0.01, ms));
            if i % 10 == 0 {
                csv.push_str(&format!("game.exe,42,overlay,{},1\n", i as f64 * 0.01));
            }
        }
        let metrics = capture(&csv, now).metrics(now).unwrap();
        assert!((metrics.fps.value.unwrap() - 1000.0 / 10.9).abs() < 0.001);
        assert_eq!(metrics.frame_time_p95_ms.value, Some(10.0));
        assert_eq!(metrics.frame_time_max_ms.value, Some(100.0));
        assert_eq!(metrics.low_1pct.value, Some(10.0));
        assert!(!metrics.low_01pct.available);
        assert_eq!(metrics.stutter_count.value, Some(1.0));
    }

    #[test]
    fn history_is_bounded_and_constant_30fps_is_not_a_stutter() {
        let now = Instant::now();
        let mut window = FrameWindow::default();
        for _ in 0..MAX_FRAMES + 10 {
            window.push(Frame {
                received: now,
                stream_time: 1.0,
                swapchain: "main".into(),
                ms: 1000.0 / 30.0,
            });
        }
        assert_eq!(window.frames.len(), MAX_FRAMES);
        assert_eq!(window.metrics(now).unwrap().stutter_count.value, Some(0.0));
        window.push(Frame {
            received: now,
            stream_time: 7.0,
            swapchain: "main".into(),
            ms: 10.0,
        });
        assert_eq!(window.frames.len(), 1);
        assert!(window.metrics(now).is_none());
    }

    #[test]
    fn percent_lows_use_slowest_frame_means_after_enough_samples() {
        let now = Instant::now();
        let mut window = FrameWindow::default();
        for i in 0..1000 {
            window.push(Frame {
                received: now,
                stream_time: i as f64 * 0.001,
                swapchain: "main".into(),
                ms: if i < 10 { 50.0 } else { 10.0 },
            });
        }
        let metrics = window.metrics(now).unwrap();
        assert_eq!(metrics.low_1pct.value, Some(20.0));
        assert_eq!(metrics.low_01pct.value, Some(20.0));
        assert_eq!(metrics.frame_time_p95_ms.value, Some(10.0));
    }

    #[test]
    fn late_secondary_swapchain_frame_does_not_reset_history() {
        let now = Instant::now();
        let csv = format!("{HEADER}game.exe,42,main,1.0,10\ngame.exe,42,main,1.01,10\ngame.exe,42,overlay,0.99,20\n");
        let window = capture(&csv, now);
        assert_eq!(window.frames.len(), 3);
        assert_eq!(window.metrics(now).unwrap().fps.value, Some(100.0));
    }
}
