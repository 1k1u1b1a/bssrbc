use crate::{
    cogmower_watch::LogFn,
    input,
    ocr::{OcrResult, OcrWord, WinOcr},
    roblox::{
        capture_game_frame, is_game_loaded, ocr_1080_region, ocr_client_region,
        scale_rect_from_1080, CapturedImage, RobloxWindow,
    },
};
use std::time::{Duration, Instant};
use windows::Win32::Foundation::HWND;
use windows::Win32::UI::WindowsAndMessaging::{GetForegroundWindow, IsWindow};

#[derive(Debug, PartialEq, Eq, Clone, Copy)]
enum Action {
    Claim(i32, i32),
    Keep(i32, i32),
    UnclearOffer,
    None,
}

fn center(first: &OcrWord, last: &OcrWord, scale: u32) -> (i32, i32) {
    let factor = 2. * scale as f32;
    (
        ((first.x + last.x + last.width) / factor).round() as i32,
        ((first.y * 2. + first.height) / factor).round() as i32,
    )
}

fn reward_button(text: &str, line: &str) -> bool {
    let lower = text.to_ascii_lowercase();
    let label = line
        .trim_matches(|c: char| !c.is_ascii_alphabetic())
        .to_ascii_lowercase();
    matches!(
        label.as_str(),
        "claim rewards"
            | "claim reward"
            | "collect rewards"
            | "collect reward"
            | "claim your rewards"
    ) || (matches!(
        label.as_str(),
        "claim" | "collect" | "ok" | "close" | "continue" | "done"
    ) && ((lower.contains("reward")
        && (lower.contains("challenge") || lower.contains("robo") || lower.contains("round")))
        || ((lower.contains("robo bear challenge")
            || lower.contains("round summary")
            || lower.contains("challenge summary"))
            && ["failed", "ended", "complete", "finished", "summary", "lost"]
                .iter()
                .any(|s| lower.contains(s)))))
}

fn action(result: &OcrResult, scale: u32) -> Action {
    let compact: String = result
        .text
        .to_ascii_lowercase()
        .chars()
        .filter(char::is_ascii_alphabetic)
        .collect();
    let cog = compact.contains("cogamulet");
    let offer = compact.contains("robobearoffers");
    if cog || offer || (compact.contains("keepold") && compact.contains("replace")) {
        if !cog && !offer {
            return Action::UnclearOffer;
        }
        let words = || result.lines.iter().flat_map(|line| &line.words);
        let same_row = |a: &OcrWord, b: &OcrWord| (a.y - b.y).abs() <= a.height.max(b.height) * 0.6;
        for keep in words() {
            let last = if keep.text.eq_ignore_ascii_case("KeepOld") {
                keep
            } else if keep.text.eq_ignore_ascii_case("Keep") {
                let Some(old) = words().find(|old| {
                    old.text.eq_ignore_ascii_case("Old")
                        && same_row(keep, old)
                        && old.x > keep.x
                        && old.x <= keep.x + keep.width + keep.height
                }) else {
                    continue;
                };
                old
            } else {
                continue;
            };
            if words().any(|other| {
                other.text.eq_ignore_ascii_case("Replace")
                    && other.x > last.x + last.width
                    && same_row(keep, other)
            }) {
                let (x, y) = center(keep, last, scale);
                return Action::Keep(x, y);
            }
        }
        return Action::UnclearOffer;
    }
    for line in &result.lines {
        if reward_button(&result.text, &line.text) {
            if let (Some(a), Some(b)) = (line.words.first(), line.words.last()) {
                let (x, y) = center(a, b, scale);
                return Action::Claim(x, y);
            }
        }
    }
    Action::None
}

pub fn claim_rewards(ocr: &WinOcr, rbx: &RobloxWindow, log: &LogFn) -> bool {
    claim_with_capture(ocr, rbx, log, None)
}

fn reward_view(next: Action, text: &str) -> bool {
    let lower = text.to_ascii_lowercase();
    matches!(next, Action::Claim(..) | Action::Keep(..))
        || lower.contains("challenge rewards")
        || lower.contains("claim rewards")
        || lower.contains("round summary")
        || lower.contains("challenge summary")
        || lower.contains("cog amulet") && lower.contains("robo bear")
}

pub(crate) fn shows_rewards(result: &OcrResult, scale: u32) -> bool {
    reward_view(action(result, scale), &result.text)
}

fn reward_notice(text: &str) -> bool {
    let compact: String = text
        .to_ascii_lowercase()
        .chars()
        .filter(char::is_ascii_alphabetic)
        .collect();
    compact.contains("fromrobobearchallenge") || compact.contains("fromrobobearschallenge")
}

fn usable_frame(img: &CapturedImage) -> bool {
    let mut dark = false;
    let mut light = false;
    for px in img.bgra.chunks_exact(4).step_by(101) {
        dark |= px[..3].iter().all(|&v| v < 130);
        light |= px[..3].iter().all(|&v| v > 200);
        if dark && light {
            return true;
        }
    }
    false
}

fn window_alive(hwnd: isize) -> bool {
    unsafe { IsWindow(HWND(hwnd as *mut _)).as_bool() }
}

pub fn claim_if_open(ocr: &WinOcr, rbx: &RobloxWindow, log: &LogFn) -> Option<bool> {
    if input::stop_requested() || !window_alive(rbx.hwnd) {
        return None;
    }
    let focused = unsafe { GetForegroundWindow().0 as isize == rbx.hwnd };
    if !focused {
        return None;
    }
    let (x, y, w, h) = scale_rect_from_1080(rbx.width, rbx.height, 540, 210, 840, 690);
    let res = ocr_client_region(ocr, rbx.hwnd, x, y, w, h, 2).ok()?;
    let next = action(&res, 2);
    if !reward_view(next, &res.text) && !matches!(next, Action::UnclearOffer) {
        return None;
    }
    log(
        "INFO",
        "Detected an open RBC rewards dialog. Attempting to claim it.".into(),
    );
    Some(claim_rewards(ocr, rbx, log))
}

pub fn claim_after_hive_claim(
    ocr: &WinOcr,
    rbx: &RobloxWindow,
    log: &LogFn,
    expect_dialog: bool,
) -> bool {
    if expect_dialog {
        log(
            "INFO",
            "Checking for post-rejoin round summary, rewards, and Cog Amulet offer...".into(),
        );
        return claim_rewards(ocr, rbx, log);
    }
    let deadline = Instant::now() + Duration::from_secs(3);
    loop {
        if input::stop_requested() || !window_alive(rbx.hwnd) {
            return false;
        }
        if let Some(ok) = claim_if_open(ocr, rbx, log) {
            return ok;
        }
        if Instant::now() >= deadline {
            return true;
        }
        input::hyper_sleep(450);
    }
}

pub fn claim_with_capture(
    ocr: &WinOcr,
    rbx: &RobloxWindow,
    log: &LogFn,
    mut receive: Option<&dyn Fn(CapturedImage)>,
) -> bool {
    let mut notice_check = Instant::now() + Duration::from_millis(750);
    let (x, y, w, h) = scale_rect_from_1080(rbx.width, rbx.height, 540, 210, 840, 690);
    let mut deadline = Instant::now() + Duration::from_secs(5);
    let mut claims = 0;
    let mut claim_visible = false;
    let mut offer_seen = false;
    let mut attempts = 0;
    let mut cleared = 0;
    let mut waited_for_capture = false;
    let mut saw_ocr = false;
    let mut focus_warned = false;
    let mut scale = 2;
    let focused = || unsafe { GetForegroundWindow().0 as isize == rbx.hwnd };
    while Instant::now() < deadline {
        let tick_start = Instant::now();
        input::hyper_sleep(200);
        if input::stop_requested() || !window_alive(rbx.hwnd) {
            return false;
        }
        if !focused() {
            let elapsed = tick_start.elapsed();
            deadline += elapsed;
            notice_check += elapsed;
            cleared = 0;
            if !focus_warned {
                focus_warned = true;
                log(
                    "WARN",
                    "Roblox is unfocused while checking rewards. Waiting for focus...".into(),
                );
            }
            continue;
        }
        focus_warned = false;
        let Ok(res) = ocr_client_region(ocr, rbx.hwnd, x, y, w, h, scale) else {
            cleared = 0;
            continue;
        };
        let next = action(&res, scale);
        scale = 3 - scale;
        if input::stop_requested() {
            return false;
        }
        if !focused() {
            cleared = 0;
            continue;
        }
        saw_ocr |= !res.text.trim().is_empty();
        if let Some(send) = receive {
            let visible = reward_view(next, &res.text)
                || (Instant::now() >= notice_check && {
                    notice_check = Instant::now() + Duration::from_millis(500);
                    ocr_1080_region(ocr, rbx, 1260, 500, 660, 580, 2)
                        .is_ok_and(|r| reward_notice(&r.text))
                });
            if visible && !input::stop_requested() {
                if !waited_for_capture {
                    waited_for_capture = true;
                    for _ in 0..10 {
                        input::hyper_sleep(100);
                        if input::stop_requested() {
                            return false;
                        }
                        if !focused() {
                            break;
                        }
                    }
                    deadline += Duration::from_secs(1);
                }
                if focused() {
                    for _ in 0..2 {
                        if let Ok(frame) = capture_game_frame(rbx) {
                            if usable_frame(&frame) {
                                send(frame);
                                receive = None;
                                break;
                            }
                        }
                        input::hyper_sleep(50);
                    }
                }
            }
            if input::stop_requested() {
                return false;
            }
            if !focused() {
                cleared = 0;
                continue;
            }
        }
        let readable = !res.text.trim().is_empty()
            || ((attempts > 0 || claim_visible) && is_game_loaded(ocr, rbx));
        if readable {
            claim_visible = matches!(next, Action::Claim(_, _));
        }
        if next != Action::None || !readable {
            cleared = 0;
        }
        match next {
            Action::Keep(cx, cy) => {
                offer_seen = true;
                if attempts < 2 {
                    attempts += 1;
                    input::click_client_careful(rbx, x + cx, y + cy);
                    log(
                        "INFO",
                        "Cog Amulet offer detected. Clicked Keep Old.".into(),
                    );
                    deadline = Instant::now() + Duration::from_secs(3);
                    input::hyper_sleep(500);
                }
            }
            Action::UnclearOffer => offer_seen = true,
            Action::Claim(cx, cy) if claims < 2 && !offer_seen => {
                input::click_client_careful(rbx, x + cx, y + cy);
                log("INFO", "Clicked the RBC rewards button.".into());
                claims += 1;
                deadline = Instant::now() + Duration::from_secs(5);
                input::hyper_sleep(700);
            }
            Action::None if attempts > 0 && readable => {
                cleared += 1;
                if cleared >= 2 {
                    log("SUCCESS", "Kept the existing Cog Amulet.".into());
                    return true;
                }
            }
            _ => {}
        }
    }
    if offer_seen {
        log(
            "WARN",
            "Could not confirm Keep Old. Stopping before the next run.".into(),
        );
        return false;
    }
    if claim_visible {
        log(
            "WARN",
            "The rewards dialog is still open. Stopping before the next run.".into(),
        );
        return false;
    }
    if !saw_ocr && !is_game_loaded(ocr, rbx) {
        log(
            "WARN",
            "Could not read the rewards screen. Stopping before the next run.".into(),
        );
        return false;
    }
    !input::stop_requested()
}

#[cfg(test)]
mod tests {
    use super::*;
    fn offer(words: &[(&str, f32, f32)]) -> OcrResult {
        let line = crate::ocr::OcrLine {
            text: words.iter().map(|w| w.0).collect::<Vec<_>>().join(" "),
            words: words
                .iter()
                .map(|&(s, x, y)| OcrWord {
                    text: s.into(),
                    x,
                    y,
                    width: 40.,
                    height: 24.,
                })
                .collect(),
        };
        OcrResult {
            text: format!("Robo Bear offers a Bronze Cog Amulet. {}", line.text),
            lines: vec![line],
        }
    }

    #[test]
    fn merged_button_line_targets_only_keep_old() {
        let result = offer(&[
            ("Keep", 300., 380.),
            ("Old", 350., 380.),
            ("Replace", 490., 380.),
        ]);
        assert_eq!(action(&result, 1), Action::Keep(345, 392));
        assert_eq!(action(&result, 2), Action::Keep(173, 196));
    }

    #[test]
    fn missing_misaligned_or_reversed_buttons_never_trigger_clicks() {
        for words in [
            vec![("Replace", 490., 380.)],
            vec![("Keep", 300., 380.), ("Old", 350., 380.)],
            vec![("KeepOld", 300., 380.), ("Replace", 100., 380.)],
            vec![("KeepOld", 300., 380.), ("Replace", 490., 220.)],
        ] {
            assert_eq!(action(&offer(&words), 1), Action::UnclearOffer);
        }
        let mut unrelated = offer(&[("KeepOld", 300., 380.), ("Replace", 490., 380.)]);
        unrelated.text = "Keep Old Replace".into();
        assert_eq!(action(&unrelated, 1), Action::UnclearOffer);
    }

    #[test]
    fn captures_only_rewards_or_a_confirmed_offer() {
        assert!(reward_view(Action::Claim(1, 2), ""));
        assert!(reward_view(Action::Keep(1, 2), ""));
        assert!(reward_view(Action::None, "Robo Bear Challenge Rewards"));
        assert!(!reward_view(Action::None, "Quit round?"));
        assert!(!reward_view(Action::None, "Robo Bear Challenge"));
        assert!(reward_notice("+21 Cogs (from Robo Bear Challenge)"));
        assert!(!reward_notice("+1 Pineapple (from Festive Mark)"));
        let mut frame = CapturedImage {
            width: 32,
            height: 32,
            bgra: vec![0; 32 * 32 * 4],
        };
        assert!(!usable_frame(&frame));
        frame.bgra[..3].fill(250);
        assert!(usable_frame(&frame));
    }

    #[test]
    fn claim_labels_require_reward_context() {
        assert!(reward_button("Challenge Rewards", "Claim"));
        assert!(reward_button("", "Claim Rewards"));
        assert!(reward_button("Round Summary", "Claim"));
        assert!(reward_button("Challenge Summary\nRound Ended", "Continue"));
        assert!(!reward_button("Challenge Rewards", "Claim Hive"));
        assert!(!reward_button("Collect 500 pollen", "Collect"));
        assert!(!reward_button("Cog Amulet", "Replace"));
        assert!(!reward_button("Robo Bear Challenge", "Continue"));
    }
}
