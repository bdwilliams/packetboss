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
    std::thread::spawn(|| {
        use windows_sys::Win32::System::Diagnostics::Debug::{Beep, MessageBeep};
        use windows_sys::Win32::UI::WindowsAndMessaging::MB_ICONEXCLAMATION;
        // Windows sends Beep to the session audio device. Run off the UI thread.
        unsafe {
            if Beep(1040, 140) == 0 {
                MessageBeep(MB_ICONEXCLAMATION);
                return;
            }
        }
        std::thread::sleep(Duration::from_millis(65));
        unsafe {
            Beep(720, 200);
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
