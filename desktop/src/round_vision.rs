use super::*;
use crate::roblox::{capture_client_region, CapturedImage};
use std::sync::atomic::{AtomicBool, AtomicU32, Ordering};

static ACTIVE_ROUND: AtomicU32 = AtomicU32::new(0);

pub(crate) fn set_active_round(round: u32) {
    ACTIVE_ROUND.store(round, Ordering::Release);
}

fn crop_rect(
    frame: &CapturedImage,
    src_x: u32,
    src_y: u32,
    req_w: u32,
    req_h: u32,
) -> Option<CapturedImage> {
    let w = req_w.min(frame.width.saturating_sub(src_x));
    let h = req_h.min(frame.height.saturating_sub(src_y));
    if w < 10 || h < 10 {
        return None;
    }
    let mut bgra = Vec::with_capacity((w * h * 4) as usize);
    for row in 0..h {
        let start = (((src_y + row) * frame.width + src_x) * 4) as usize;
        let end = start + (w * 4) as usize;
        if end > frame.bgra.len() {
            return None;
        }
        bgra.extend_from_slice(&frame.bgra[start..end]);
    }
    Some(CapturedImage {
        bgra,
        width: w,
        height: h,
    })
}

fn crop_quest_panel(frame: &CapturedImage, rbx: &RobloxWindow) -> Option<CapturedImage> {
    if let Some((x, y, w, h)) = objectives::tracker_bounds(frame) {
        if let Some(cropped) = crop_rect(frame, x, y, w, h) {
            return Some(cropped);
        }
    }
    let (panel_w, panel_top) = ((rbx.width / 5).max(340).min(rbx.width), rbx.height / 6);
    let (_, ref_y, ref_w, ref_h) =
        crate::roblox::scale_rect_from_1080(rbx.width, rbx.height, 1665, 395, 255, 245);
    let target_x = (rbx.width - ref_w).max(0);
    let src_x = (target_x - (rbx.width - panel_w)).max(0) as u32;
    let src_y = (ref_y - panel_top).max(0) as u32;
    crop_rect(frame, src_x, src_y, ref_w as u32, ref_h as u32)
}

const LABEL: &[u8; 2548] = include_bytes!("rewards.bin");

fn matches_rewards(frame: &CapturedImage) -> bool {
    let w = frame.width as usize;
    let h = frame.height as usize;
    let pixels = &frame.bgra;
    for y in 1..h.saturating_sub(10) {
        for x in 1..w.saturating_sub(60) {
            let i = (y * w + x) * 4;
            if pixels[i + 1] > 95
                || pixels[i - 4].abs_diff(255) > 30
                || pixels[i - 3].abs_diff(189) > 30
                || pixels[i - 2].abs_diff(124) > 30
                || pixels[i + 1 - w * 4] < 150
            {
                continue;
            }
            let stem = (0..(h - y).min(37))
                .take_while(|dy| pixels[i + dy * w * 4 + 1] < 115)
                .count();
            if !(10..=36).contains(&stem) {
                continue;
            }
            let estimate = stem * 98 / 17;
            for width in estimate.saturating_sub(10).max(60)..=(estimate + 10).min(205) {
                let height = width * 26 / 98;
                let x0 = (2 * width).div_ceil(98);
                let y0 = (4 * height).div_ceil(26);
                if x + width - x0 > w || y + height - y0 > h {
                    continue;
                }
                let cols = (96 * width).div_ceil(98) - x0;
                let rows = (21 * height).div_ceil(26) - y0;
                let limit = cols * rows * 12 / 100;
                let mut errors = 0;
                'rows: for dy in 0..rows {
                    let row = (y + dy) * w + x;
                    let reference_row = (dy + y0) * 26 / height * 98;
                    for dx in 0..cols {
                        let expected = LABEL[reference_row + (dx + x0) * 98 / width];
                        let actual = pixels[(row + dx) * 4 + 1];
                        if actual.abs_diff(expected) > 72 {
                            errors += 1;
                        }
                    }
                    if errors > limit {
                        break 'rows;
                    }
                }
                if errors <= limit {
                    return true;
                }
            }
        }
    }
    false
}

const POLL: Duration = Duration::from_millis(250);

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Signal {
    Label,
    Text,
    Panel,
}

fn panel_colors(img: &CapturedImage) -> (bool, bool) {
    let w = img.width as usize;
    let mut blue_rows = 0;
    for (y, row) in img.bgra.chunks_exact(w * 4).enumerate() {
        let mut run = 0;
        let mut longest = 0;
        for (x, p) in row.chunks_exact(4).enumerate() {
            if p[0] < 235 || p[1].abs_diff(189) > 17 || p[2].abs_diff(124) > 17 {
                run = 0;
                continue;
            }
            run += 1;
            longest = longest.max(run);
            if run < 16 || y < 7 || y + 8 >= img.height as usize {
                continue;
            }
            let at = |dy: usize, dx: usize| {
                let i = ((y + dy - 7) * w + x + dx - 15) * 4;
                &img.bgra[i..i + 3]
            };
            let body = |p: &[u8]| {
                p[0].abs_diff(210) <= 5 && p[1].abs_diff(174) <= 5 && p[2].abs_diff(115) <= 5
            };
            if !body(at(8, 0)) {
                continue;
            }
            if (0..16).all(|dy| {
                (0..16).all(|dx| {
                    let pixel = at(dy, dx);
                    if dy < 8 {
                        pixel[0] >= 250
                            && pixel[1].abs_diff(189) <= 5
                            && pixel[2].abs_diff(124) <= 5
                    } else {
                        body(pixel)
                    }
                })
            }) {
                return (true, true);
            }
        }
        if longest >= 36 {
            blue_rows += 1;
        }
    }
    (blue_rows >= 3, false)
}

fn panel_signal(frame: &CapturedImage, ocr: Option<&WinOcr>) -> Option<Signal> {
    if matches_rewards(frame) {
        return Some(Signal::Label);
    }
    let (blue, edge) = panel_colors(frame);
    if !blue {
        return None;
    }
    if let Some(engine) = ocr {
        let status = crate::quests::read_tracker(engine, frame);
        if status.active {
            return None;
        }
        if status
            .tracker_text
            .split(|c: char| !c.is_ascii_alphabetic())
            .any(|w| w.eq_ignore_ascii_case("rewards"))
        {
            return Some(Signal::Text);
        }
    }
    edge.then_some(Signal::Panel)
}

fn capture_panel(rbx: &RobloxWindow) -> Option<CapturedImage> {
    let width = (rbx.width / 5).max(340).min(rbx.width);
    let top = rbx.height / 6;
    capture_client_region(rbx.hwnd, rbx.width - width, top, width, rbx.height * 2 / 3).ok()
}

fn scan(
    rbx: &RobloxWindow,
    panel: &CapturedImage,
    ocr: Option<&WinOcr>,
    wide: bool,
) -> Option<Signal> {
    let signal = panel_signal(panel, ocr);
    if signal.is_none()
        && wide
        && capture_client_region(rbx.hwnd, 0, 0, rbx.width, rbx.height)
            .is_ok_and(|img| matches_rewards(&img))
    {
        return Some(Signal::Label);
    }
    signal
}

fn confirmed(previous: Option<Signal>, now: Option<Signal>) -> bool {
    matches!(now, Some(Signal::Label | Signal::Text))
        || (now == Some(Signal::Panel) && previous == now)
}

#[derive(Default)]
struct QuestPoll {
    last: Option<Instant>,
    positive: bool,
}

impl QuestPoll {
    fn check(&mut self, now: Instant, read: impl FnOnce() -> bool) -> bool {
        let delay = if self.positive {
            Duration::from_millis(300)
        } else {
            Duration::from_secs(2)
        };
        let elapsed = self.last.map(|t| now.saturating_duration_since(t));
        if elapsed.is_some_and(|dt| dt < delay) {
            return false;
        }
        let previous = self.positive && elapsed.is_some_and(|dt| dt < Duration::from_secs(2));
        self.last = Some(now);
        self.positive = read();
        previous && self.positive
    }
}

pub(super) fn watch_rewards(
    rbx: &RobloxWindow,
    progress: &objectives::Progress,
    log: &LogFn,
    mut on_progress: impl FnMut() + Send,
    task: impl FnOnce() -> bool,
) -> bool {
    let done = AtomicBool::new(false);
    let result = std::thread::scope(|scope| {
        let worker = scope.spawn(|| {
            let ocr = WinOcr::new().ok();
            let mut previous = None;
            let mut tracker = objectives::Tracker::default();
            let mut quest = QuestPoll::default();
            let mut failure = QuestPoll::default();
            let active_round = ACTIVE_ROUND.load(Ordering::Acquire);
            let live_quest = (active_round > 0)
                .then(|| {
                    crate::reports::LiveQuestUpdater::spawn(
                        crate::reports::Discord::load(),
                        log.clone(),
                    )
                })
                .flatten();
            let mut tick = 0u32;
            while !done.load(Ordering::Acquire) && !input::round_interrupted() {
                let started = Instant::now();
                let panel = super::gathering::focused(rbx)
                    .then(|| capture_panel(rbx))
                    .flatten();
                if tick % 2 == 0 {
                    if let (Some(updater), Some(frame)) = (live_quest.as_ref(), panel.as_ref()) {
                        let cropped =
                            crop_quest_panel(frame, rbx).unwrap_or_else(|| CapturedImage {
                                width: frame.width,
                                height: frame.height,
                                bgra: frame.bgra.clone(),
                            });
                        updater.push(active_round, cropped, started);
                    }
                }
                let signal = panel
                    .as_ref()
                    .and_then(|frame| scan(rbx, frame, ocr.as_ref(), tick % 4 == 0));
                if confirmed(previous, signal) && !done.load(Ordering::Acquire) {
                    input::REWARDS.store(true, Ordering::Release);
                    let method = match signal {
                        Some(Signal::Label) => "label image",
                        Some(Signal::Text) => "panel text",
                        _ => "panel colors",
                    };
                    say(log, "SUCCESS", format!("Rewards detected by {method}."));
                    break;
                }
                progress.observe(panel.as_ref(), ocr.as_ref(), &mut tracker, log);
                let gathering = progress.gathering.load(Ordering::Acquire);
                if (!gathering && !progress.hunting_mowers())
                    || panel.is_none()
                    || input::is_paused()
                    || input::stop_requested()
                {
                    quest = QuestPoll::default();
                    failure = QuestPoll::default();
                } else if let Some(engine) = ocr.as_ref() {
                    let active = || {
                        !done.load(Ordering::Acquire)
                            && !input::stop_requested()
                            && !input::is_paused()
                            && super::gathering::focused(rbx)
                    };
                    if quest.check(Instant::now(), || {
                        check_quest_completion(engine, rbx).is_complete
                    }) && active()
                    {
                        input::REWARDS.store(true, Ordering::Release);
                        say(log, "SUCCESS", "Quest completion confirmed on two reads.");
                        break;
                    }
                    if gathering
                        && failure
                            .check(Instant::now(), || detect_rbc_failure(engine, rbx).is_some())
                        && active()
                        && progress.gathering.load(Ordering::Acquire)
                    {
                        progress.failed.store(true, Ordering::Release);
                        break;
                    }
                }
                on_progress();
                previous = signal;
                tick = tick.wrapping_add(1);
                std::thread::park_timeout(POLL.saturating_sub(started.elapsed()));
            }
        });
        let result = std::panic::catch_unwind(std::panic::AssertUnwindSafe(task));
        done.store(true, Ordering::Release);
        worker.thread().unpark();
        result
    });
    let seen = input::REWARDS.swap(false, Ordering::AcqRel);
    let completed = result.unwrap_or_else(|e| std::panic::resume_unwind(e));
    seen || completed
}

pub(super) fn detect_rbc_failure(ocr: &WinOcr, rbx: &RobloxWindow) -> Option<String> {
    if let Some(panel) = capture_panel(rbx) {
        let (pixels, w, h) = crate::ocr::upscale_bgra(&panel.bgra, panel.width, panel.height, 2);
        if let Ok(res) = ocr.recognize_bgra(&pixels, w, h) {
            if let Some(reason) = failure_reason_from_text(&res.text) {
                return Some(reason);
            }
        }
    }
    let (x, y, w, h) =
        crate::roblox::scale_rect_from_1080(rbx.width, rbx.height, 540, 210, 840, 690);
    if let Ok(res) = crate::roblox::ocr_client_region(ocr, rbx.hwnd, x, y, w, h, 2) {
        if let Some(reason) = failure_reason_from_text(&res.text) {
            return Some(reason);
        }
    }
    None
}

fn failure_reason_from_text(text: &str) -> Option<String> {
    let lower = text.to_ascii_lowercase();
    let compact: String = lower.chars().filter(char::is_ascii_alphanumeric).collect();
    if compact.contains("challengefailed")
        || compact.contains("robobearchallengefailed")
        || compact.contains("roundfailed")
        || compact.contains("youfailed")
    {
        return Some("Challenge failed dialog detected.".into());
    }
    if compact.contains("timesup")
        || (compact.contains("gameover")
            && (compact.contains("robobear") || compact.contains("challenge")))
        || compact.contains("outoftime")
        || compact.contains("timerexpired")
    {
        return Some("Round timer ran out.".into());
    }
    if (lower.contains("time") || lower.contains("round"))
        && lower
            .split(|c: char| !c.is_ascii_digit() && c != ':')
            .any(|tok| tok == "0:00" || tok == "00:00")
    {
        return Some("Round timer reached 0:00.".into());
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn failure_reason_detects_times_up_game_over() {
        assert_eq!(
            failure_reason_from_text("Robo Bear Challenge\nTime's up! Game Over\nCLAIM REWARDS!"),
            Some("Round timer ran out.".into())
        );
        assert_eq!(
            failure_reason_from_text("Time's up!"),
            Some("Round timer ran out.".into())
        );
        assert_eq!(
            failure_reason_from_text("Robo Bear Challenge Game Over"),
            Some("Round timer ran out.".into())
        );
        assert_eq!(failure_reason_from_text("Game Over"), None);
    }

    #[test]
    fn quest_checks_require_two_fresh_reads_without_blocking_the_worker() {
        let mut poll = QuestPoll::default();
        let t = Instant::now();
        let at = |ms| t + Duration::from_millis(ms);
        assert!(!poll.check(t, || false));
        assert!(!poll.check(at(1999), || panic!("too early")));
        assert!(!poll.check(at(2000), || true));
        assert!(!poll.check(at(2250), || panic!("too early")));
        assert!(!poll.check(at(2300), || false));
        assert!(!poll.check(at(4300), || true));
        assert!(!poll.check(at(7000), || true));
        assert!(poll.check(at(7500), || true));
    }
    #[test]
    fn rewards_label_matches_inside_frame() {
        let mut img = CapturedImage {
            width: 160,
            height: 80,
            bgra: vec![0; 160 * 80 * 4],
        };
        for p in img.bgra.chunks_exact_mut(4) {
            p.copy_from_slice(&[255, 189, 124, 255]);
        }
        assert!(!matches_rewards(&img));
        for (i, g) in LABEL.iter().enumerate() {
            img.bgra[((i / 98 + 13) * 160 + i % 98 + 28) * 4 + 1] = *g;
        }
        assert!(matches_rewards(&img));
    }
    #[test]
    fn rewards_label_at_intermediate_sizes() {
        for width in [70, 73, 78, 88, 93, 98, 100, 103, 112, 123, 147, 168, 196] {
            let mut frame = CapturedImage {
                width: 240,
                height: 100,
                bgra: vec![255; 240 * 100 * 4],
            };
            let height = 26 * width / 98;
            for y in 0..height {
                for x in 0..width {
                    let i = ((y + 15) * 240 + x + 10) * 4;
                    let g = LABEL[(y * 26 / height) * 98 + x * 98 / width];
                    frame.bgra[i..i + 4].copy_from_slice(&[255, g, 124, 255]);
                }
            }
            assert!(matches_rewards(&frame), "missed width {width}");
        }
    }

    #[test]
    fn panel_needs_two_matching_frames_and_blank_frames_never_finish() {
        let mut frame = CapturedImage {
            width: 120,
            height: 60,
            bgra: vec![0; 120 * 60 * 4],
        };
        for (i, p) in frame.bgra.chunks_exact_mut(4).enumerate() {
            p.copy_from_slice(if i / 120 < 25 {
                &[255, 189, 123, 255]
            } else {
                &[210, 174, 115, 255]
            });
        }
        let signal = panel_signal(&frame, None);
        assert_eq!(signal, Some(Signal::Panel));
        assert!(!confirmed(None, signal));
        assert!(confirmed(signal, signal));
        assert!(!confirmed(signal, None));
        assert!(!confirmed(None, None));
        frame.bgra.fill(0);
        assert_eq!(panel_signal(&frame, None), None);
    }

    #[test]
    fn failure_detector_catches_failed_dialogs_and_zero_timer() {
        assert!(failure_reason_from_text("Robo Bear Challenge Failed!").is_some());
        assert!(failure_reason_from_text("Challenge Failed").is_some());
        assert!(failure_reason_from_text("Out of time!").is_some());
        assert!(failure_reason_from_text("ROUND 4 TIME 0:00").is_some());
        assert!(failure_reason_from_text("ROUND 4 TIME 1:50").is_none());
        assert!(failure_reason_from_text("Collect 40,000 Red Pollen").is_none());
    }
}
