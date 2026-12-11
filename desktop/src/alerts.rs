use crate::monitor::Burst;
use std::time::{Duration, Instant};

#[derive(Default)]
pub struct AudioGate {
    last_sound: Option<Instant>,
}

impl AudioGate {
    pub fn allow(&mut self, enabled: bool, in_session: bool, burst: Burst, now: Instant) -> bool {
        if !enabled
            || !in_session
            || !burst.is_loss()
            || self.last_sound.is_some_and(|previous| {
                now.saturating_duration_since(previous) < Duration::from_secs(30)
            })
        {
            return false;
        }
        self.last_sound = Some(now);
        true
    }
}

#[cfg(windows)]
pub fn play_loss_alert() {
    use windows_sys::Win32::Media::Audio::{PlaySoundW, SND_ASYNC, SND_MEMORY, SND_NODEFAULT};

    static CHIME: &[u8] = include_bytes!("../assets/loss-chime.wav");

    // WinMM retains this static WAV buffer until asynchronous playback ends.
    unsafe {
        PlaySoundW(
            CHIME.as_ptr().cast(),
            std::ptr::null_mut(),
            SND_ASYNC | SND_MEMORY | SND_NODEFAULT,
        );
    }
}

#[cfg(not(windows))]
pub fn play_loss_alert() {
    static CHIME: &[u8] = include_bytes!("../assets/loss-chime.wav");
    std::thread::spawn(|| {
        let path = std::env::temp_dir().join("packetboss-loss-chime.wav");
        if std::fs::write(&path, CHIME).is_err() {
            return;
        }
        #[cfg(target_os = "macos")]
        let players = [("afplay", vec![path.to_string_lossy().into_owned()])];
        #[cfg(target_os = "linux")]
        let players = [
            (
                "paplay",
                vec![path.to_string_lossy().into_owned()],
            ),
            (
                "aplay",
                vec!["-q".into(), path.to_string_lossy().into_owned()],
            ),
            (
                "ffplay",
                vec![
                    "-nodisp".into(),
                    "-autoexit".into(),
                    "-loglevel".into(),
                    "quiet".into(),
                    path.to_string_lossy().into_owned(),
                ],
            ),
        ];
        for (program, args) in players {
            if std::process::Command::new(program)
                .args(&args)
                .stdout(std::process::Stdio::null())
                .stderr(std::process::Stdio::null())
                .status()
                .is_ok_and(|status| status.success())
            {
                break;
            }
        }
    });
}

#[cfg(test)]
#[test]
fn sounds_for_loss_only_during_a_session_with_a_cooldown() {
    let mut gate = AudioGate::default();
    let now = Instant::now();
    assert!(!gate.allow(false, true, Burst::MultipleTargetsLost, now));
    assert!(!gate.allow(true, false, Burst::RepeatedMisses, now));
    assert!(!gate.allow(true, true, Burst::LatencyIncrease, now));
    assert!(gate.allow(true, true, Burst::RepeatedMisses, now));
    assert!(!gate.allow(
        true,
        true,
        Burst::MultipleTargetsLost,
        now + Duration::from_secs(10)
    ));
    assert!(gate.allow(
        true,
        true,
        Burst::MultipleTargetsLost,
        now + Duration::from_secs(30)
    ));
}
