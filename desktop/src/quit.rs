use super::{objectives, say, LogFn};
use crate::{
    input,
    ocr::{upscale_bgra, OcrResult, WinOcr},
    rbc::reward_dialog,
    roblox::{capture_client_region, is_foreground, is_game_loaded, CapturedImage, RobloxWindow},
};
use std::time::{Duration, Instant};

pub(super) fn blocked() -> Result<bool, &'static str> {
    if input::stop_requested() {
        return Ok(false);
    }
    Err("Could not confirm the challenge ended. Stopping before another run.")
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Tracker {
    Unknown,
    Absent,
    Active,
    Button(i32, i32),
}

fn locate_tracker(img: &CapturedImage, origin_x: i32) -> Tracker {
    if img.width < 90 || img.height < 90 || img.is_black() {
        return Tracker::Unknown;
    }
    let header = objectives::find_header_bar(img);
    let button = objectives::find_quit_button(img, header.map_or(0, |h| h.3));
    match (header, button) {
        (Some((left, _, right, bottom)), Some((x, y, end, base))) => {
            let panel = right - left;
            let w = end - x;
            let h = base - y;
            if x >= left + panel / 2
                && end <= right
                && right - end <= panel / 5
                && (panel / 5..=panel / 2).contains(&w)
                && (2 * h..=5 * h).contains(&w)
                && (panel / 4..=2 * panel).contains(&(y - bottom))
            {
                Tracker::Button(origin_x + ((x + end) / 2) as i32, ((y + base) / 2) as i32)
            } else {
                Tracker::Active
            }
        }
        (None, None) => Tracker::Absent,
        _ => Tracker::Active,
    }
}

fn ready(rbx: &RobloxWindow) -> bool {
    !input::stop_requested() && !input::is_paused() && is_foreground(rbx.hwnd)
}

fn tracker(rbx: &RobloxWindow) -> Tracker {
    let w = (rbx.width / 5).max(340).min(rbx.width);
    let x = rbx.width - w;
    capture_client_region(rbx.hwnd, x, 0, w, rbx.height)
        .map_or(Tracker::Unknown, |img| locate_tracker(&img, x))
}

pub(crate) fn active_round_open(rbx: &RobloxWindow) -> bool {
    if !ready(rbx) || !matches!(tracker(rbx), Tracker::Button(..)) {
        return false;
    }
    input::hyper_sleep(180);
    ready(rbx) && matches!(tracker(rbx), Tracker::Button(..))
}

fn quit_question(text: &str) -> bool {
    let lower = text.to_ascii_lowercase();
    let mut words = lower.split(|c: char| !c.is_ascii_alphanumeric());
    let challenge =
        lower.contains("challenge") || lower.contains("round") || lower.contains("robo bear");
    words.any(|w| {
        matches!(w, "quit" | "qu1t" | "qult" | "ouit" | "quitting")
            || (challenge && matches!(w, "leave" | "end" | "exit"))
    })
}

fn button_pair(img: &CapturedImage) -> Option<(i32, i32)> {
    let w = img.width as usize;
    let mid = w / 2;
    let mut rows = 0;
    for (y, row) in img
        .bgra
        .chunks_exact(w * 4)
        .enumerate()
        .skip(img.height as usize / 2)
    {
        let near = |x: usize, r, g, b| {
            row[4 * x + 2].abs_diff(r) < 30
                && row[4 * x + 1].abs_diff(g) < 30
                && row[4 * x].abs_diff(b) < 30
        };
        let mut left = mid;
        let mut right = 0;
        let mut hits = 0;
        if near(mid, 50, 131, 255) {
            for dx in 1..mid {
                if near(mid - dx, 27, 119, 43) && near(mid + dx, 201, 39, 28) {
                    left = left.min(mid - dx);
                    right = right.max(mid - dx);
                    hits += 1;
                }
            }
        }
        rows = if hits >= 65 { rows + 1 } else { 0 };
        if rows >= 20 {
            return Some((((left + right) / 2) as i32, y as i32));
        }
    }
    None
}

fn confirm_point(img: &CapturedImage, result: &OcrResult, scale: u32) -> Option<(i32, i32)> {
    if !quit_question(&result.text) {
        return None;
    }
    let (cx, cy) = button_pair(img)?;
    result.lines.iter().flat_map(|l| &l.words).find_map(|word| {
        let label = word.text.trim_matches(|c: char| !c.is_ascii_alphabetic());
        if !label.eq_ignore_ascii_case("yes") && !label.eq_ignore_ascii_case("confirm") {
            return None;
        }
        let x = ((word.x + word.width * 0.5) / scale as f32).round() as i32;
        let y = ((word.y + word.height * 0.5) / scale as f32).round() as i32;
        (x.abs_diff(cx) < 35 && y.abs_diff(cy) < 22).then_some((x, y))
    })
}

#[derive(Debug, PartialEq, Eq)]
enum Dialog {
    Confirm(i32, i32),
    Rewards,
    Blocked,
    Other,
}

fn dialog(ocr: &WinOcr, rbx: &RobloxWindow) -> Option<Dialog> {
    let (w, h) = (rbx.width.min(620), rbx.height.min(340));
    let (x, y) = ((rbx.width - w) / 2, (rbx.height - h) / 2);
    let img = capture_client_region(rbx.hwnd, x, y, w, h).ok()?;
    if img.is_black() {
        return None;
    }
    for scale in [1, 2] {
        let (mut pixels, width, height) = upscale_bgra(&img.bgra, img.width, img.height, scale);
        if scale == 2 {
            for p in pixels.chunks_exact_mut(4) {
                let white = p[..3].iter().all(|&v| v > 185);
                p[..3].fill(if white { 0 } else { 255 });
            }
        }
        let res = ocr.recognize_bgra(&pixels, width, height).ok()?;
        if reward_dialog::shows_rewards(&res, scale) {
            return Some(Dialog::Rewards);
        }
        if let Some((cx, cy)) = confirm_point(&img, &res, scale) {
            return Some(Dialog::Confirm(x + cx, y + cy));
        }
    }
    Some(if button_pair(&img).is_some() {
        Dialog::Blocked
    } else {
        Dialog::Other
    })
}

fn request(ocr: &WinOcr, rbx: &RobloxWindow, log: &LogFn) -> bool {
    let deadline = Instant::now() + Duration::from_secs(12);
    let mut previous = Tracker::Unknown;
    let (mut clicks, mut confirms) = (0, 0);
    while Instant::now() < deadline {
        input::hyper_sleep(160);
        if !ready(rbx) {
            return false;
        }
        let current = tracker(rbx);
        if clicks > 0 || !matches!(current, Tracker::Button(..)) {
            match dialog(ocr, rbx) {
                Some(Dialog::Rewards) => return true,
                Some(Dialog::Confirm(x, y)) if clicks > 0 && confirms < 3 && ready(rbx) => {
                    say(log, "INFO", format!("Confirming quit at ({x}, {y})."));
                    input::click_client_careful(rbx, x, y);
                    confirms += 1;
                    previous = Tracker::Unknown;
                    input::hyper_sleep(650);
                    continue;
                }
                Some(Dialog::Other) => {}
                _ => {
                    previous = Tracker::Unknown;
                    continue;
                }
            }
        }
        if current == previous && ready(rbx) {
            match current {
                Tracker::Button(x, y) if clicks < 3 => {
                    clicks += 1;
                    say(
                        log,
                        "INFO",
                        format!("Clicking QUIT at ({x}, {y}), attempt {clicks}/3."),
                    );
                    input::click_client_careful(rbx, x, y);
                    if ready(rbx) {
                        input::move_1080(rbx, 1320, 750);
                    }
                    previous = Tracker::Unknown;
                    input::hyper_sleep(450);
                    continue;
                }
                Tracker::Absent if confirms > 0 => return true,
                _ => {}
            }
        }
        previous = current;
    }
    say(
        log,
        "ERROR",
        "Could not verify the QUIT button or its confirmation.",
    );
    false
}

pub(super) fn verified_closed(ocr: &WinOcr, rbx: &RobloxWindow) -> bool {
    let mut clear = 0;
    for _ in 0..10 {
        input::hyper_sleep(180);
        if !ready(rbx) {
            return false;
        }
        if tracker(rbx) == Tracker::Absent
            && dialog(ocr, rbx) == Some(Dialog::Other)
            && is_game_loaded(ocr, rbx)
            && ready(rbx)
        {
            clear += 1;
            if clear == 2 {
                return true;
            }
        } else {
            clear = 0;
        }
    }
    false
}

pub(super) fn finish(
    ocr: &WinOcr,
    rbx: &RobloxWindow,
    log: &LogFn,
    receive: Option<&dyn Fn(CapturedImage)>,
) -> bool {
    if !request(ocr, rbx, log)
        || !reward_dialog::claim_with_capture(ocr, rbx, log, receive)
        || !verified_closed(ocr, rbx)
    {
        return false;
    }
    say(log, "SUCCESS", "Confirmed the challenge has ended.");
    true
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ocr::{OcrLine, OcrWord};

    fn image(w: usize, h: usize) -> CapturedImage {
        CapturedImage {
            width: w as u32,
            height: h as u32,
            bgra: vec![0; w * h * 4],
        }
    }

    fn fill(img: &mut CapturedImage, x: usize, y: usize, w: usize, h: usize, rgb: [u8; 3]) {
        for row in y..y + h {
            for col in x..x + w {
                let i = (row * img.width as usize + col) * 4;
                img.bgra[i..i + 4].copy_from_slice(&[rgb[2], rgb[1], rgb[0], 255]);
            }
        }
    }

    #[test]
    fn finds_moving_quit_button_below_the_objectives() {
        for (client_w, client_h, top) in [(1920, 1009, 486), (1920, 1080, 384), (1366, 768, 315)] {
            let w = (client_w / 5).max(340);
            let mut img = image(w, client_h);
            let left = (client_w - w) as i32;
            assert_eq!(locate_tracker(&img, left), Tracker::Unknown);
            fill(&mut img, w - 220, top, 220, 41, [74, 213, 83]);
            fill(&mut img, w - 204, top + 69, 192, 27, [244, 108, 85]);
            fill(&mut img, w - 204, top + 100, 192, 27, [244, 108, 85]);
            assert_eq!(locate_tracker(&img, left), Tracker::Active);
            fill(&mut img, w - 88, top + 168, 68, 23, [230, 66, 44]);
            assert_eq!(
                locate_tracker(&img, left),
                Tracker::Button(client_w as i32 - 54, top as i32 + 179)
            );
            fill(&mut img, w - 220, top, 220, 41, [0; 3]);
            assert_eq!(locate_tracker(&img, left), Tracker::Active);
        }
    }

    #[test]
    fn rejects_a_wide_red_bar_even_in_quit_color() {
        let mut img = image(384, 720);
        fill(&mut img, 164, 254, 220, 41, [74, 213, 83]);
        fill(&mut img, 176, 340, 192, 30, [230, 66, 44]);
        assert_eq!(locate_tracker(&img, 1536), Tracker::Active);
    }

    #[test]
    fn confirms_only_quit_on_left_yes_even_if_ocr_drops_no() {
        let mut img = image(620, 340);
        fill(&mut img, 90, 180, 440, 100, [50, 131, 255]);
        fill(&mut img, 129, 195, 166, 50, [27, 119, 43]);
        fill(&mut img, 327, 195, 166, 50, [201, 39, 28]);
        let read = |title: &str, x: f32, scale: u32| {
            let s = scale as f32;
            OcrResult {
                text: format!("{title} Yes"),
                lines: vec![OcrLine {
                    text: "Yes".into(),
                    words: vec![OcrWord {
                        text: "Yes".into(),
                        x: (x - 25.) * s,
                        y: 207. * s,
                        width: 50. * s,
                        height: 24. * s,
                    }],
                }],
            }
        };
        for scale in [1, 2] {
            let question = "Are you sure you want to quit the Robo Bear Challenge?";
            assert_eq!(
                confirm_point(&img, &read(question, 212., scale), scale),
                Some((212, 219))
            );
            assert_eq!(
                confirm_point(&img, &read(question, 410., scale), scale),
                None
            );
            for other in [
                "Use Stinger?",
                "Use Red Drive?",
                "Spend 1 Robo Pass?",
                "Mechsquito",
                "",
            ] {
                assert_eq!(confirm_point(&img, &read(other, 212., scale), scale), None);
            }
        }
        fill(&mut img, 327, 195, 166, 50, [0; 3]);
        assert_eq!(confirm_point(&img, &read("Quit?", 212., 1), 1), None);
    }
}
