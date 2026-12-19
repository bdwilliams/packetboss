//! Dependency discovery and explicit, background readiness checks for Settings.

use serde::Serialize;
use std::io::Read;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::mpsc;
use std::time::{Duration, Instant};

/// A Program Files install running elevated only trusts tools under its own install folder,
/// since LocalAppData and PATH entries can be replaced by any standard process.
pub fn tools_dir() -> Option<PathBuf> {
    #[cfg(windows)]
    if crate::elevation::elevated_protected_install() {
        return exe_dir().map(|dir| dir.join("tools"));
    }
    dirs::data_local_dir().map(|dir| dir.join("PacketBoss").join("tools"))
}

fn exe_dir() -> Option<PathBuf> {
    std::env::current_exe()
        .ok()
        .and_then(|exe| exe.parent().map(PathBuf::from))
}

pub fn tool_directories() -> Vec<PathBuf> {
    let mut dirs = Vec::new();
    if let Some(dir) = tools_dir() {
        dirs.push(dir.clone());
        dirs.push(dir.join("bin"));
    }
    if let Some(dir) = exe_dir() {
        dirs.push(dir);
    }
    #[cfg(windows)]
    if crate::elevation::elevated_protected_install() {
        return dirs;
    }
    if let Some(path) = std::env::var_os("PATH") {
        dirs.extend(std::env::split_paths(&path));
    }
    dirs
}

#[derive(Clone, Serialize)]
pub struct ToolStatus {
    pub key: &'static str,
    pub title: &'static str,
    pub ok: bool,
    pub status: &'static str,
    pub detail: String,
    pub download_label: &'static str,
}

#[derive(Default)]
pub struct Readiness {
    pub tools: Vec<ToolStatus>,
    pub status: String,
    request: Option<mpsc::Receiver<Vec<ToolStatus>>>,
}

impl Readiness {
    pub fn busy(&self) -> bool {
        self.request.is_some()
    }

    pub fn recheck(&mut self) {
        if self.busy() {
            return;
        }
        self.status = "Checking installed tools…".into();
        let (tx, rx) = mpsc::channel();
        self.request = Some(rx);
        std::thread::spawn(move || {
            let _ = tx.send(check_tools());
        });
    }

    pub fn poll(&mut self) {
        match self.request.as_ref().map(mpsc::Receiver::try_recv) {
            Some(Ok(tools)) => {
                self.tools = tools;
                self.status =
                    "Checks complete. Installed tools still need a live game/capture test.".into();
                self.request = None;
            }
            Some(Err(mpsc::TryRecvError::Disconnected)) => {
                self.status = "Tool check stopped unexpectedly. Choose Recheck.".into();
                self.request = None;
            }
            _ => {}
        }
    }
}

fn check_tools() -> Vec<ToolStatus> {
    let specs = [
        ("presentmon", "PresentMon · frame capture", "Download PresentMon console", crate::intelligence::frame_capture::find_presentmon(),
         "Download the 2.x x64 console executable (not the GUI installer). Rename it PresentMon.exe, place it in the tools folder, then Recheck. Optional for measured frame intervals in detected games; OCR/RTSS remain fallbacks."),
        ("ffmpeg", "FFmpeg · gameplay video", "Get FFmpeg for Windows", crate::intelligence::ffmpeg_capture::find_ffmpeg(),
         "Follow the Windows builds link on ffmpeg.org. Extract the package and copy ffmpeg.exe and any required DLLs from its bin folder into the tools folder, then Recheck. Optional: telemetry bookmarks work without video. Hardware encoding also needs a supported GPU/driver."),
    ];
    specs.into_iter().map(|(key, title, download_label, path, instructions)| {
        if !cfg!(windows) {
            return ToolStatus { key, title, download_label, ok: false, status: "Windows feature", detail: "This capture integration is Windows-only. Network path monitoring remains available on this platform.".into() };
        }
        let (ok, status, detail) = match path {
            None => (false, "Missing · optional", instructions.to_owned()),
            Some(path) => match probe(&path, if key == "presentmon" { "--help" } else { "-version" }) {
                Ok(output) if compatible_output(key, &output) => (true, "Installed", format!("{} — {}", path.display(), if key == "presentmon" { "Console options verified. Capture starts with the detected game during a match; ETW permissions are required." } else { "Version verified. Enable gameplay video below when wanted; a supported hardware encoder/driver is also required." })),
                Ok(_) => (false, "Incompatible", format!("{} did not identify as the expected console tool. {instructions}", path.display())),
                Err(error) => (false, "Needs attention", format!("{}: {error}. {instructions}", path.display())),
            },
        };
        ToolStatus { key, title, download_label, ok, status, detail }
    }).collect()
}

fn compatible_output(key: &str, output: &str) -> bool {
    match key {
        "presentmon" => output.contains("process_id") && output.contains("v1_metrics"),
        "ffmpeg" => output.to_ascii_lowercase().contains("ffmpeg version"),
        _ => false,
    }
}

fn probe(path: &Path, argument: &str) -> Result<String, String> {
    let mut command = Command::new(path);
    command
        .arg(argument)
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        command.creation_flags(0x0800_0000);
    }
    let mut child = command.spawn().map_err(|error| error.to_string())?;
    // Drain both pipes while the child runs so help text cannot fill a pipe and hang Settings.
    let stdout = child.stdout.take().unwrap();
    let stderr = child.stderr.take().unwrap();
    let read = |stream: Box<dyn Read + Send>| {
        std::thread::spawn(move || {
            let mut text = String::new();
            let _ = stream.take(64 * 1024).read_to_string(&mut text);
            text
        })
    };
    let output = read(Box::new(stdout));
    let errors = read(Box::new(stderr));
    let start = Instant::now();
    let result = loop {
        match child.try_wait() {
            Ok(Some(status)) => {
                break if status.success() {
                    Ok(())
                } else {
                    Err(format!("tool exited with {status}"))
                }
            }
            Err(error) => break Err(error.to_string()),
            Ok(None) if start.elapsed() >= Duration::from_secs(4) => {
                break Err("tool check timed out".into())
            }
            Ok(None) => std::thread::sleep(Duration::from_millis(40)),
        }
    };
    let _ = child.kill();
    let _ = child.wait();
    let text = output.join().unwrap_or_default() + &errors.join().unwrap_or_default();
    // PresentMon prints help to stderr and may return a nonzero usage exit code.
    if argument == "--help"
        && text.contains("PresentMon")
        && compatible_output("presentmon", &text)
        && result
            .as_ref()
            .is_err_and(|error| error.starts_with("tool exited"))
    {
        return Ok(text);
    }
    result.map(|()| text)
}

pub fn download_url(tool: &str) -> Result<&'static str, String> {
    match tool {
        "presentmon" => Ok("https://github.com/GameTechDev/PresentMon/releases/tag/v2.3.1"),
        "ffmpeg" => Ok("https://ffmpeg.org/download.html#build-windows"),
        "webview2" => {
            Ok("https://developer.microsoft.com/en-us/microsoft-edge/webview2/#download-section")
        }
        _ => Err("Unknown setup dependency.".into()),
    }
}

pub fn open_tools_dir() -> Result<(), String> {
    let dir = tools_dir().ok_or("Cannot find your local application-data folder.")?;
    std::fs::create_dir_all(&dir).map_err(|error| error.to_string())?;
    #[cfg(windows)]
    let command = "explorer.exe";
    #[cfg(target_os = "linux")]
    let command = "xdg-open";
    #[cfg(target_os = "macos")]
    let command = "open";
    Command::new(command)
        .arg(dir)
        .spawn()
        .map_err(|error| error.to_string())?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn readiness_requires_console_options_not_just_a_presentmon_filename() {
        assert!(!compatible_output("presentmon", "Intel PresentMon GUI"));
        assert!(compatible_output(
            "presentmon",
            "--process_id id --v1_metrics"
        ));
        assert!(compatible_output("ffmpeg", "ffmpeg version 8.0"));
        assert!(download_url("arbitrary-url").is_err());
    }

    #[cfg(unix)]
    #[test]
    fn probe_drains_both_pipes_and_reports_failure() {
        assert_eq!(
            probe(Path::new("/bin/echo"), "fixture").unwrap().trim(),
            "fixture"
        );
        assert!(probe(Path::new("/bin/sh"), "-packetboss-invalid").is_err());
        assert!(probe(Path::new("/nonexistent/packetboss-tool"), "--help").is_err());
    }

    #[cfg(unix)]
    #[test]
    fn slow_dependency_check_times_out() {
        assert_eq!(
            probe(Path::new("/bin/sleep"), "5").unwrap_err(),
            "tool check timed out"
        );
    }
}
