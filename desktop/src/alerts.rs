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
