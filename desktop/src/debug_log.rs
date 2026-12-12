use std::{
    fs::{self, OpenOptions},
    io::Write,
    path::PathBuf,
    sync::atomic::{AtomicBool, Ordering},
};

static ENABLED: AtomicBool = AtomicBool::new(false);

pub fn build_id() -> String {
    let version = env!("CARGO_PKG_VERSION");
    let hash = option_env!("PACKETBOSS_GIT_HASH").unwrap_or("unknown");
    format!("v{version} ({hash})")
}

pub fn set_enabled(enabled: bool) {
    ENABLED.store(enabled, Ordering::Relaxed);
    if enabled {
        write("debug logging enabled");
    }
}

pub fn enabled() -> bool {
    ENABLED.load(Ordering::Relaxed)
}

pub fn log_path() -> Option<PathBuf> {
    dirs::data_local_dir().map(|root| root.join("PacketBoss").join("debug.log"))
}

pub fn write(message: &str) {
    if !enabled() {
        return;
    }
    let Some(path) = log_path() else {
        return;
    };
    if let Some(parent) = path.parent() {
        let _ = fs::create_dir_all(parent);
    }
    let stamp = chrono::Local::now().format("%Y-%m-%d %H:%M:%S%.3f");
    let line = format!("[{stamp}] {message}\n");
    if let Ok(mut file) = OpenOptions::new().create(true).append(true).open(path) {
        let _ = file.write_all(line.as_bytes());
    }
}

pub fn tail(max_bytes: usize) -> String {
    let Some(path) = log_path() else {
        return String::new();
    };
    let Ok(data) = fs::read(&path) else {
        return String::new();
    };
    let start = data.len().saturating_sub(max_bytes);
    String::from_utf8_lossy(&data[start..]).into_owned()
}

pub fn dump(extra: &str) -> String {
    format!(
        "PacketBoss {}\nlog: {}\n\n{}\n\n--- recent log ---\n{}",
        build_id(),
        log_path()
            .map(|path| path.display().to_string())
            .unwrap_or_else(|| "(unavailable)".into()),
        extra.trim(),
        tail(24_000).trim_end()
    )
}
