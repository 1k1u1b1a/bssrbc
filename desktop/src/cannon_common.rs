pub fn goto_ramp(hive_slot: u8, movespeed: f64) {
    let slot = hive_slot.clamp(1, 6) as f64;
    walk(5.0, &[Key::W], movespeed);
    walk(10.0 * slot - 4.0, &[Key::D], movespeed);
}

 pub fn goto_cannon(movespeed: f64) {
    key_down(Key::Space);
    key_down(Key::D);
    hyper_sleep(100);
    key_up(Key::Space);
    let sideways_ms = crate::input::walk_duration_ms(2.0, movespeed)
        + crate::input::walk_duration_ms(1.5, movespeed);
    key_down(Key::W);
    hyper_sleep(sideways_ms.min(250));
    if sideways_ms >= 250 {
        key_up(Key::W);
        hyper_sleep(sideways_ms - 250);
        key_up(Key::D);
    } else {
        key_up(Key::D);
        hyper_sleep(250 - sideways_ms);
        key_up(Key::W);
    }
}

  pub fn top_prompt_contains(ocr: &WinOcr, rbx: &RobloxWindow, keyword: &str) -> bool {
    let Ok(res) = ocr_1080_region(ocr, rbx, 760, 0, 400, 125, 2) else {
        return false;
    };
    res.text
        .to_ascii_lowercase()
        .contains(&keyword.to_ascii_lowercase())
}

fn cannon_text(text: &str) -> bool {
    let compact: String = text
        .to_ascii_lowercase()
        .replace('0', "o")
        .replace(['1', 'l', '|'], "i")
        .chars()
        .filter(char::is_ascii_alphabetic)
        .collect();
    compact.contains("cannon")
        || compact.contains("firered")
        || compact.contains("redcanon")
        || compact.contains("redcarmon")
        || compact.contains("redcarnon")
        || compact == "fire"
        || compact == "efire"
}

fn cannon_prompt(ocr: &WinOcr, rbx: &RobloxWindow) -> bool {
    if crate::input::stop_requested() {
        return false;
    }
    ocr_1080_region(ocr, rbx, 760, 0, 400, 125, 2).is_ok_and(|res| cannon_text(&res.text))
        || crate::roblox::top_center_ocr(ocr, rbx).is_ok_and(|res| cannon_text(&res.text))
}

const CANNON_STEPS: [usize; 3] = [6, 12, 24];

fn approach_cannon(window: &RobloxWindow, movespeed: f64, steps: usize) {
    use crate::input;
    use std::sync::atomic::{AtomicBool, Ordering};
    let distance = 18.0 / steps as f64;
    if steps != CANNON_STEPS[0] {
        walk(distance, &[Key::D], movespeed);
        return;
    }
    let done = AtomicBool::new(false);
    std::thread::scope(|scope| {
        let reader = scope.spawn(|| {
            while !done.load(Ordering::Acquire) && !input::stop_requested() {
                if interaction_frame(window) {
                    done.store(true, Ordering::Release);
                    return;
                }
                std::thread::park_timeout(std::time::Duration::from_millis(16));
            }
        });
        if !input::stop_requested() {
            key_down(Key::D);
            input::walk_while(distance, movespeed, || !done.load(Ordering::Acquire));
            key_up(Key::D);
        }
        done.store(true, Ordering::Release);
        reader.thread().unpark();
    });
}

fn scan_cannon(
    steps: usize,
    mut read: impl FnMut() -> bool,
    mut advance: impl FnMut(),
    mut settle: impl FnMut(),
    stopped: impl Fn() -> bool,
) -> bool {
    for step in 0..=steps {
        if stopped() {
            return false;
        }
        if step != 0 {
            advance();
        }
        settle();
        if stopped() {
            return false;
        }
        if read() {
            for _ in 0..2 {
                settle();
                if stopped() {
                    return false;
                }
                if read() {
                    return true;
                }
            }
        }
    }
    false
}

pub fn goto_cannon_verified(
    ocr: &WinOcr,
    rbx: &RobloxWindow,
    movespeed: f64,
    hive_slot: u8,
) -> bool {
    for (attempt, steps) in CANNON_STEPS.into_iter().enumerate() {
        if crate::input::stop_requested() {
            return false;
        }
        goto_cannon(movespeed);
        let current = crate::roblox::find_roblox_window().filter(|w| w.hwnd == rbx.hwnd);
        let window = current.as_ref().unwrap_or(rbx);
        if scan_cannon(
            steps,
            || cannon_prompt(ocr, window),
            || approach_cannon(window, movespeed, steps),
            || hyper_sleep([30, 55, 110][attempt]),
            crate::input::stop_requested,
        ) {
            return true;
        }

        if attempt == 2 || crate::input::stop_requested() {
            return false;
        }
        reset_character();
        hyper_sleep(5200);
        tap_key_times(Key::O, 8, 25, 30);
        goto_ramp(hive_slot, movespeed);
    }
    false
}

 pub fn reset_character() {
    reset_with_delay(50);
}

fn reset_with_delay(delay_ms: u64) {
    if crate::input::stop_requested() {
        return;
    }
    *crate::input::LAST_RESET.lock().unwrap() = Some(std::time::Instant::now());
    tap_key(Key::Escape, 60);
    hyper_sleep(delay_ms);
    tap_key(Key::R, 60);
    hyper_sleep(delay_ms);
    tap_key(Key::Enter, 60);
}

#[path = "prompt_frame.rs"]
mod prompt_frame;

pub fn interaction_frame(rbx: &RobloxWindow) -> bool {
    let width = rbx.width.min(640);
    let height = rbx.height.min(200);
    crate::roblox::capture_client_region(rbx.hwnd, (rbx.width - width) / 2, 0, width, height)
        .is_ok_and(|image| prompt_frame::matches(&image))
}
