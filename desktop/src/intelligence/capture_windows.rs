//! Native Windows gameplay capture backend (Phase 5 scaffold).
//!
//! Evaluates Windows Graphics Capture + Media Foundation / hardware encoders.
//! This module detects encoder availability and records health without silently
//! falling back to heavy software encoding.

#![cfg(windows)]

use super::replay::{CaptureBackend, CaptureHealth, VideoSettings};
use std::path::{Path, PathBuf};
use std::time::Duration;

#[derive(Clone, Debug)]
pub struct EncoderInfo {
    pub id: String,
    pub label: String,
    pub hardware: bool,
}

/// Detect available hardware encoders without starting capture.
///
/// Cached because each probe loads vendor driver DLLs and the UI asks every frame.
pub fn detect_encoders() -> Vec<EncoderInfo> {
    use std::sync::Mutex;
    use std::time::Instant;
    static CACHE: Mutex<Option<(Instant, Vec<EncoderInfo>)>> = Mutex::new(None);
    let mut cache = CACHE
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner());
    if let Some((checked, found)) = cache.as_ref() {
        if checked.elapsed() < Duration::from_secs(60) {
            return found.clone();
        }
    }
    let found = probe_encoders();
    *cache = Some((Instant::now(), found.clone()));
    found
}

fn probe_encoders() -> Vec<EncoderInfo> {
    let mut found = Vec::new();
    // Probe common vendor DLL/API presence. Presence does not guarantee runtime success.
    if dll_present("nvEncodeAPI64.dll") || dll_present("nvEncodeAPI.dll") {
        found.push(EncoderInfo {
            id: "nvenc".into(),
            label: "NVIDIA NVENC".into(),
            hardware: true,
        });
    }
    if dll_present("amfrt64.dll") || dll_present("amfrt32.dll") {
        found.push(EncoderInfo {
            id: "amf".into(),
            label: "AMD AMF".into(),
            hardware: true,
        });
    }
    if dll_present("mfxplugin64_hw.dll")
        || dll_present("libmfxhw64.dll")
        || dll_present("intel_gfx_api-x64.dll")
    {
        found.push(EncoderInfo {
            id: "qsv".into(),
            label: "Intel Quick Sync".into(),
            hardware: true,
        });
    }
    found
}

fn dll_present(name: &str) -> bool {
    use windows_sys::Win32::Foundation::FreeLibrary;
    use windows_sys::Win32::System::LibraryLoader::LoadLibraryA;
    let mut path = name.as_bytes().to_vec();
    path.push(0);
    let handle = unsafe { LoadLibraryA(path.as_ptr()) };
    if handle.is_null() {
        return false;
    }
    unsafe {
        FreeLibrary(handle);
    }
    true
}

/// Windows Graphics Capture + Media Foundation rolling buffer (scaffold).
///
/// Full WGC/MF pipeline lands behind this interface. Until then, the backend
/// reports encoder availability honestly and refuses to start when hardware
/// encoding is required but missing.
#[cfg_attr(not(test), allow(dead_code))]
pub struct WindowsCaptureBackend {
    health: CaptureHealth,
    prefer_hardware: bool,
}

impl Default for WindowsCaptureBackend {
    fn default() -> Self {
        let encoders = detect_encoders();
        let encoder = encoders.first().map(|e| e.label.clone());
        Self {
            health: CaptureHealth {
                rolling: false,
                encoder,
                dropped_frames: 0,
                last_error: None,
                capture_latency_ms: None,
            },
            prefer_hardware: true,
        }
    }
}

impl CaptureBackend for WindowsCaptureBackend {
    fn name(&self) -> &'static str {
        "windows-wgc-mf"
    }

    fn start_rolling(&mut self, settings: &VideoSettings) -> Result<(), String> {
        self.prefer_hardware = settings.hardware_encode;
        let encoders = detect_encoders();
        if settings.hardware_encode && encoders.is_empty() {
            self.health.last_error = Some(
                "No hardware encoder detected (NVENC/AMF/QSV). Software encoding is not enabled by default."
                    .into(),
            );
            return Err(self.health.last_error.clone().unwrap());
        }
        // Native rolling buffer implementation is in progress. Do not pretend to capture.
        self.health.encoder = encoders.first().map(|e| e.label.clone());
        self.health.rolling = false;
        self.health.last_error = Some(
            "Windows Graphics Capture rolling buffer is not fully wired yet. Telemetry bookmarks still work."
                .into(),
        );
        Err(self.health.last_error.clone().unwrap())
    }

    fn stop_rolling(&mut self) -> Result<(), String> {
        self.health.rolling = false;
        Ok(())
    }

    fn save_clip(
        &mut self,
        _pre: Duration,
        _post: Duration,
        _dest: &Path,
    ) -> Result<PathBuf, String> {
        Err("Gameplay video clip saving requires the native capture pipeline.".into())
    }

    fn health(&self) -> CaptureHealth {
        self.health.clone()
    }

    fn encoder_available(&self) -> bool {
        !detect_encoders().is_empty()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn refuses_software_fallback_when_hardware_required() {
        let mut backend = WindowsCaptureBackend {
            health: CaptureHealth::default(),
            prefer_hardware: true,
        };
        let settings = VideoSettings {
            hardware_encode: true,
            ..VideoSettings::default()
        };
        // May succeed in detecting encoders on developer machines; if none, must err.
        if detect_encoders().is_empty() {
            assert!(backend.start_rolling(&settings).is_err());
        }
    }
}
