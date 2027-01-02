use crate::{
    cogmower_watch::LogFn,
    input,
    joiner::is_disconnected,
    ocr::WinOcr,
    paths::HivePrompt,
    roblox::{
        capture_game_frame, find_roblox_window, ocr_1080_region, CapturedImage, RobloxWindow,
    },
};
use std::{
    sync::atomic::{AtomicBool, Ordering},
    thread,
    time::{Duration, Instant},
};

fn death_notice(text: &str) -> bool {
    text.lines().any(|line| {
        let line = line.to_ascii_lowercase();
        let mut words = line
            .split(|c: char| !c.is_ascii_alphabetic())
            .filter(|w| !w.is_empty());
        if words.next() != Some("you") {
            return false;
        }
        match words.next() {
            Some("died") => true,
            Some("have") => words.next() == Some("died"),
            Some("were") => matches!(words.next(), Some("defeated" | "killed")),
            _ => false,
        }
    })
}

#[derive(Default)]
struct DeathDetector {
    previous_notice: bool,
    latched: bool,
    last_death: Option<Instant>,
}

impl DeathDetector {
    fn observe(&mut self, notice: bool, gathering: bool, at_hive: bool, reset: bool) -> bool {
        let repeated = std::mem::replace(&mut self.previous_notice, notice);
        if !notice {
            self.latched = false;
        } else if reset {
            self.latched = true;
        }
        let unexpected_hive = gathering && at_hive;
        let alert = notice && !self.latched && (gathering || repeated);
        if !unexpected_hive && !alert {
            return false;
        }
        self.latched = true;
        if !unexpected_hive
            && self
                .last_death
                .is_some_and(|t| t.elapsed() < Duration::from_secs(10))
        {
            return false;
        }
        self.last_death = Some(Instant::now());
        true
    }
}

pub type DeathFn = dyn Fn(String, Option<CapturedImage>) + Sync;

fn monitor(rbx: &RobloxWindow, finished: &AtomicBool, log: &LogFn, on_death: &DeathFn) {
    let ocr = WinOcr::new().ok();
    let mut missing = 0;
    let mut detector = DeathDetector::default();
    while !finished.load(Ordering::Acquire) {
        let interval = if input::GATHERING.load(Ordering::Acquire) {
            300
        } else {
            650
        };
        thread::park_timeout(Duration::from_millis(interval));
        if finished.load(Ordering::Acquire) || input::DISCONNECTED.load(Ordering::Acquire) {
            break;
        }
        let current = find_roblox_window().filter(|w| w.hwnd == rbx.hwnd);
        let exists = unsafe {
            windows::Win32::UI::WindowsAndMessaging::IsWindow(windows::Win32::Foundation::HWND(
                rbx.hwnd as *mut _,
            ))
            .as_bool()
        };
        let dialog = current
            .as_ref()
            .zip(ocr.as_ref())
            .is_some_and(|(w, o)| is_disconnected(o, w));
        missing = if !exists || dialog { missing + 1 } else { 0 };
        if missing >= 2 {
            input::DISCONNECTED.store(true, Ordering::Release);
            break;
        }
        let (Some(w), Some(o)) = (current, ocr.as_ref()) else {
            continue;
        };
        if dialog || input::stop_requested() {
            continue;
        }
        let gathering = input::GATHERING.load(Ordering::Acquire);
        let at_hive = gathering
            && ocr_1080_region(o, &w, 760, 0, 400, 125, 2)
                .is_ok_and(|r| HivePrompt::from_text(&r.text) == HivePrompt::Owned);
        let scale = if w.height < 900 { 2 } else { 1 };
        let notice = !at_hive
            && ocr_1080_region(o, &w, 960, 540, 960, 540, scale).is_ok_and(|r| {
                r.lines.iter().any(|l| death_notice(&l.text)) || death_notice(&r.text)
            });
        let reset = input::LAST_RESET
            .lock()
            .unwrap()
            .is_some_and(|t| t.elapsed() < Duration::from_secs(8));
        if detector.observe(
            notice,
            gathering && input::GATHERING.load(Ordering::Acquire),
            at_hive,
            reset,
        ) && !finished.load(Ordering::Acquire)
            && !input::stop_requested()
        {
            input::DIED.store(true, Ordering::Release);
            let message = if at_hive {
                "Unexpected hive respawn while gathering."
            } else {
                "Death detected. Waiting for respawn."
            };
            let shot = capture_game_frame(&w).ok();
            on_death(message.to_string(), shot);
            log("WARN", message.into());
        }
    }
}

pub fn guarded(rbx: &RobloxWindow, log: &LogFn, task: impl FnOnce() -> bool) -> bool {
    guarded_with_death(rbx, log, &|_, _| {}, task)
}

pub fn guarded_with_death<T>(
    rbx: &RobloxWindow,
    log: &LogFn,
    on_death: &DeathFn,
    task: impl FnOnce() -> T,
) -> T {
    let finished = AtomicBool::new(false);
    thread::scope(|scope| {
        let worker = scope.spawn(|| monitor(rbx, &finished, log, on_death));
        let result = std::panic::catch_unwind(std::panic::AssertUnwindSafe(task));
        finished.store(true, Ordering::Release);
        worker.thread().unpark();
        result.unwrap_or_else(|e| std::panic::resume_unwind(e))
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn distinguish_alerts() {
        assert!(death_notice("You died!"));
        assert!(death_notice("Pollen\n  + YOU   DIED! You lost 500 pollen"));
        assert!(death_notice("You were defeated by a Cogmower!"));
        assert!(death_notice("You were killed by a mob"));
        assert!(!death_notice("Somebody died!"));
        assert!(!death_notice("You defeated a Cogmower!"));
        assert!(!death_notice("You killed a mob"));
        assert!(!death_notice("Player: you died!"));
    }

    #[test]
    fn gathering_catches_short_alerts_and_missed_toasts_once() {
        let mut detector = DeathDetector::default();
        assert!(!detector.observe(false, false, true, false));
        assert!(detector.observe(false, true, true, false));
        assert!(!detector.observe(true, true, false, false));
        let mut detector = DeathDetector::default();
        assert!(detector.observe(true, true, false, false));
        assert!(!detector.observe(true, false, false, false));
    }

    #[test]
    fn ignore_reset_toasts_and_confirm_deaths_during_travel() {
        let mut detector = DeathDetector::default();
        assert!(!detector.observe(true, false, false, true));
        assert!(!detector.observe(true, true, false, false));
        assert!(!detector.observe(false, false, false, false));
        assert!(!detector.observe(true, false, false, false));
        assert!(detector.observe(true, false, false, false));
    }
}
