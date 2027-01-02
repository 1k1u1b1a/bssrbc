use std::{
    collections::BTreeMap,
    time::{Duration, Instant},
};

use crate::{
    input::{self, click_client, hold_for_ms, hyper_sleep, mouse_wheel, move_1080},
    ocr::{upscale_bgra, WinOcr},
    roblox::{capture_client_region, scale_point_from_1080, scale_rect_from_1080, RobloxWindow},
};

use super::data::{Nectar, NECTAR_CAP, POLL_MS};

const NECTAR_BAR_HEIGHT: u32 = 38;
const NECTAR_BAR_TOP: i32 = 30;
const NECTAR_STRIP_WIDTH: i32 = 861;
const NECTAR_STRIP_HEIGHT: i32 = 121;

pub fn nectar_levels_from_bgra(bgra: &[u8], width: u32, height: u32) -> BTreeMap<Nectar, f64> {
    let mut best_px = [0u32; 5];
    let colors: [(Nectar, (u8, u8, u8)); 5] = [
        (Nectar::Comforting, Nectar::Comforting.bar_rgb()),
        (Nectar::Refreshing, Nectar::Refreshing.bar_rgb()),
        (Nectar::Satisfying, Nectar::Satisfying.bar_rgb()),
        (Nectar::Motivating, Nectar::Motivating.bar_rgb()),
        (Nectar::Invigorating, Nectar::Invigorating.bar_rgb()),
    ];

    let w = width as usize;
    let h = height as usize;
    for x in 0..w {
        let mut prev_match: Option<usize> = None;
        let mut run = 0u32;
        for y in 0..h {
            let i = (y * w + x) * 4;
            if i + 2 >= bgra.len() {
                break;
            }
            let r = bgra[i + 2];
            let g = bgra[i + 1];
            let b = bgra[i];
            let matched = colors
                .iter()
                .position(|&(_, (cr, cg, cb))| r == cr && g == cg && b == cb);
            if matched == prev_match && matched.is_some() {
                run += 1;
            } else {
                run = u32::from(matched.is_some());
                prev_match = matched;
            }
            if let Some(idx) = matched {
                let clamped = run.min(NECTAR_BAR_HEIGHT);
                if clamped > best_px[idx] {
                    best_px[idx] = clamped;
                }
            }
        }
    }

    let mut out = BTreeMap::new();
    for (idx, (nectar, _)) in colors.iter().enumerate() {
        out.insert(
            *nectar,
            (best_px[idx] as f64) * NECTAR_CAP / (NECTAR_BAR_HEIGHT as f64),
        );
    }
    out
}

pub fn read_nectar_levels(rbx: &RobloxWindow) -> Result<BTreeMap<Nectar, f64>, String> {
    let width = NECTAR_STRIP_WIDTH.min(rbx.width);
    let height = NECTAR_STRIP_HEIGHT.min(rbx.height.saturating_sub(NECTAR_BAR_TOP));
    if width <= 0 || height <= 0 {
        return Err("Roblox window is too small to read nectar bars.".into());
    }
    let img = capture_client_region(rbx.hwnd, 0, NECTAR_BAR_TOP, width, height)?;
    Ok(nectar_levels_from_bgra(&img.bgra, img.width, img.height))
}

fn color_near(bgra: &[u8], i: usize, r: u8, g: u8, b: u8, tol: u8) -> bool {
    i + 2 < bgra.len()
        && bgra[i + 2].abs_diff(r) <= tol
        && bgra[i + 1].abs_diff(g) <= tol
        && bgra[i].abs_diff(b) <= tol
}

pub fn planter_bar_progress_from_bgra(bgra: &[u8], width: u32, height: u32) -> Option<f64> {
    let w = width as usize;
    let h = height as usize;
    if h < 8 || w < 2 {
        return None;
    }

    for y in 0..=h - 8 {
        for x in 0..w {
            let vertical_fill = (0..8).all(|dy| {
                let i = ((y + dy) * w + x) * 4;
                color_near(bgra, i, 0x86, 0xD5, 0x70, 5)
            });
            if !vertical_fill {
                continue;
            }
            let mut fill_end = x;
            for ex in x..w {
                let ok = (0..2).all(|dy| {
                    let i = ((y + dy) * w + ex) * 4;
                    color_near(bgra, i, 0x86, 0xD5, 0x70, 8)
                });
                if ok {
                    fill_end = ex + 1;
                } else {
                    break;
                }
            }
            let mut bar_end = None;
            for dx in fill_end..w {
                let ok = (0..8).all(|dy| {
                    let i = ((y + dy) * w + dx) * 4;
                    color_near(bgra, i, 0x56, 0x78, 0x48, 8)
                });
                if ok {
                    bar_end = Some(dx + 1);
                } else if bar_end.is_some() {
                    break;
                }
            }
            if let Some(dx2) = bar_end {
                let total = dx2.saturating_sub(x);
                if total > 0 {
                    let frac = (fill_end - x) as f64 / total as f64;
                    if frac > 0.0 && frac <= 1.0 {
                        return Some(frac);
                    }
                }
            }
        }
    }
    None
}

pub fn detect_planter_bar_progress(rbx: &RobloxWindow) -> Option<f64> {
    let img = capture_client_region(rbx.hwnd, 0, 0, rbx.width, rbx.height).ok()?;
    planter_bar_progress_from_bgra(&img.bgra, img.width, img.height)
}

pub fn backpack_is_full(rbx: &RobloxWindow) -> bool {
    let x = rbx.width / 2 + 62;
    let Ok(img) = capture_client_region(rbx.hwnd, x, 0, 1, 48.min(rbx.height)) else {
        return false;
    };
    for y in 0..img.height as usize {
        let i = y * 4;
        if i + 2 < img.bgra.len() {
            let r = img.bgra[i + 2];
            let g = img.bgra[i + 1];
            let b = img.bgra[i];
            if (r >= 0xE0 && g <= 0x24 && b <= 0x27) || (r >= 0xC4 && g <= 0x34 && b <= 0x2E) {
                return true;
            }
        }
    }
    false
}

pub fn open_item_menu(rbx: &RobloxWindow) -> bool {
    if rbx.width < 350 || rbx.height < 172 {
        return false;
    }
    for _ in 0..10 {
        if input::stop_requested() {
            return false;
        }
        let Ok(img) = capture_client_region(rbx.hwnd, 0, 0, 350, 172) else {
            return false;
        };
        if let Some((tx, ty)) = input::hud::active_tab(&img.bgra) {
            if tx == 30 {
                return true;
            }
            click_client(rbx, tx, ty);
            hyper_sleep(350);
        }
        click_client(rbx, 28, 127);
        move_1080(rbx, 960, 300);
        hyper_sleep(450);
    }
    false
}

fn ocr_matches_any(text: &str, queries: &[&str]) -> bool {
    let lower = text.to_ascii_lowercase();
    queries
        .iter()
        .any(|q| lower.contains(&q.to_ascii_lowercase()))
}

const INVENTORY_RESET_STEPS: usize = 80;
const INVENTORY_RESET_TICKS: i32 = 3;

fn scroll_action(
    step: usize,
    prescroll: usize,
    prescroll_up: bool,
    scroll_down: bool,
) -> (i32, usize, u64) {
    if step == prescroll {
        let reset_dir = if scroll_down { 1 } else { -1 };
        (
            reset_dir * INVENTORY_RESET_TICKS,
            INVENTORY_RESET_STEPS,
            350,
        )
    } else {
        let dir = if step < prescroll {
            if prescroll_up {
                1
            } else {
                -1
            }
        } else if scroll_down {
            -1
        } else {
            1
        };
        (dir, 1, 450)
    }
}

pub fn find_inventory_item(
    ocr: &WinOcr,
    rbx: &RobloxWindow,
    queries: &[&str],
    scroll_down: bool,
    prescroll: usize,
    prescroll_up: bool,
    max_scrolls: usize,
) -> Option<(i32, i32)> {
    if !open_item_menu(rbx) {
        return None;
    }
    let panel_w = 306.min(rbx.width);
    let panel_top = 150.min(rbx.height.saturating_sub(1));
    let panel_h = (rbx.height - panel_top - 40)
        .max(120)
        .min(rbx.height - panel_top);

    for step in 0..max_scrolls {
        if input::stop_requested() {
            return None;
        }
        let img = capture_client_region(rbx.hwnd, 0, panel_top, panel_w, panel_h).ok()?;
        let (buf, uw, uh) = upscale_bgra(&img.bgra, img.width, img.height, 2);
        if let Ok(res) = ocr.recognize_bgra(&buf, uw, uh) {
            for line in &res.lines {
                if ocr_matches_any(&line.text, queries) {
                    let word_y = line
                        .words
                        .first()
                        .map(|w| w.y / 2.0)
                        .unwrap_or(panel_h as f32 / 2.0);
                    let click_y = (panel_top + word_y.round() as i32 + 35)
                        .clamp(panel_top + 10, rbx.height - 10);
                    return Some((30, click_y));
                }
            }
        }

        let (mx, my) = scale_point_from_1080(rbx.width, rbx.height, 160, 578);
        let mx = mx.min(panel_w - 20).max(10);
        let my = my.max(panel_top + 20).min(rbx.height - 20);
        move_1080(
            rbx,
            (mx as f64 * 1920.0 / rbx.width as f64) as i32,
            (my as f64 * 1080.0 / rbx.height as f64) as i32,
        );

        let (delta, repeats, settle_ms) = scroll_action(step, prescroll, prescroll_up, scroll_down);
        for _ in 0..repeats {
            if input::stop_requested() {
                return None;
            }
            mouse_wheel(delta);
            if repeats > 1 {
                hold_for_ms(20);
            }
        }
        hyper_sleep(settle_ms);
    }
    None
}

pub fn click_planter_prompt(ocr: &WinOcr, rbx: &RobloxWindow, choice: &str) -> bool {
    let target_lower = choice.to_ascii_lowercase();
    let other_lower = if target_lower == "yes" { "no" } else { "yes" };
    let (rx, ry, rw, rh) = scale_rect_from_1080(rbx.width, rbx.height, 710, 465, 500, 200);
    let mut started = Instant::now();
    let mut clicked = false;
    let mut clear_frames = 0u32;
    let mut retry_at = Instant::now();

    while started.elapsed() < Duration::from_secs(if clicked { 15 } else { 10 }) {
        if input::stop_requested() {
            return false;
        }
        let Ok(img) = capture_client_region(rbx.hwnd, rx, ry, rw, rh) else {
            clear_frames = 0;
            hyper_sleep(POLL_MS);
            continue;
        };
        let (buf, uw, uh) = upscale_bgra(&img.bgra, img.width, img.height, 2);
        let mut found_pos = None;
        let mut other_visible = false;
        if let Ok(res) = ocr.recognize_bgra(&buf, uw, uh) {
            for line in &res.lines {
                for word in &line.words {
                    let wt = word
                        .text
                        .trim_matches(|c: char| !c.is_ascii_alphabetic())
                        .to_ascii_lowercase();
                    if wt == target_lower {
                        let cx = rx + ((word.x + word.width / 2.0) / 2.0).round() as i32;
                        let cy = ry + ((word.y + word.height / 2.0) / 2.0).round() as i32;
                        found_pos = Some((cx, cy));
                    } else if wt == other_lower {
                        other_visible = true;
                    }
                }
            }
        }
        let visible = found_pos.is_some() || (clicked && other_visible);
        if let Some((cx, cy)) = found_pos {
            if Instant::now() >= retry_at {
                click_client(rbx, cx, cy);
                move_1080(rbx, 350, 140);
                if !clicked {
                    started = Instant::now();
                }
                clicked = true;
                retry_at = Instant::now() + Duration::from_millis(750);
            }
        }
        if clicked {
            clear_frames = if visible { 0 } else { clear_frames + 1 };
            if clear_frames >= 2 {
                return true;
            }
        }
        hyper_sleep(POLL_MS);
    }
    false
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PlacementResult {
    Placed,
    Limit,
    Busy,
    Missing,
    Unconfirmed,
    Interrupted,
}

pub fn read_placement_result(ocr: &WinOcr, rbx: &RobloxWindow) -> PlacementResult {
    let half_w = rbx.width / 2;
    let half_h = rbx.height / 2;
    let mut read_ok = false;

    for _ in 0..10 {
        if input::stop_requested() {
            return PlacementResult::Interrupted;
        }
        if let Ok(img) = capture_client_region(rbx.hwnd, half_w, half_h, half_w, half_h) {
            if let Ok(res) = ocr.recognize_bgra(&img.bgra, img.width, img.height) {
                read_ok = true;
                let lower = res.text.to_ascii_lowercase();
                if lower.contains("3 planters") {
                    return PlacementResult::Limit;
                }
                if lower.contains("already in") {
                    return PlacementResult::Busy;
                }
                if lower.contains("already have") {
                    return PlacementResult::Missing;
                }
                if lower.contains("not in a field") {
                    return PlacementResult::Unconfirmed;
                }
            }
        }
        hyper_sleep(POLL_MS);
    }

    if read_ok {
        PlacementResult::Placed
    } else {
        PlacementResult::Unconfirmed
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_exact_natro_nectar_colors_across_resolutions() {
        for (w, h) in [(861u32, 121u32), (680, 96)] {
            let mut bgra = vec![0u8; (w * h * 4) as usize];
            let paint = |buf: &mut [u8], x: u32, y0: u32, len: u32, (r, g, b): (u8, u8, u8)| {
                for y in y0..(y0 + len).min(h) {
                    let i = ((y * w + x) * 4) as usize;
                    buf[i] = b;
                    buf[i + 1] = g;
                    buf[i + 2] = r;
                    buf[i + 3] = 255;
                }
            };
            paint(&mut bgra, 10, 10, 19, Nectar::Comforting.bar_rgb());
            paint(&mut bgra, 60, 10, 38, Nectar::Motivating.bar_rgb());
            paint(&mut bgra, 110, 10, 50, Nectar::Invigorating.bar_rgb());
            let levels = nectar_levels_from_bgra(&bgra, w, h);
            assert!((levels[&Nectar::Comforting] - 50.0).abs() < 0.01);
            assert!((levels[&Nectar::Motivating] - 100.0).abs() < 0.01);
            assert!((levels[&Nectar::Invigorating] - 100.0).abs() < 0.01);
            assert_eq!(levels[&Nectar::Refreshing], 0.0);
        }
    }

    #[test]
    fn detects_planter_bar_progress_ratio() {
        let (w, h) = (120u32, 30u32);
        let mut bgra = vec![0u8; (w * h * 4) as usize];
        for y in 10..18 {
            for x in 20..50 {
                let i = ((y * w + x) * 4) as usize;
                bgra[i] = 0x70;
                bgra[i + 1] = 0xD5;
                bgra[i + 2] = 0x86;
                bgra[i + 3] = 255;
            }
            for x in 50..80 {
                let i = ((y * w + x) * 4) as usize;
                bgra[i] = 0x48;
                bgra[i + 1] = 0x78;
                bgra[i + 2] = 0x56;
                bgra[i + 3] = 255;
            }
        }
        let p = planter_bar_progress_from_bgra(&bgra, w, h).unwrap();
        assert!((p - 0.5).abs() < 0.01);
    }

    #[test]
    fn planter_search_scrolls_deep_to_bottom_before_sweeping_up() {
        assert_eq!(scroll_action(0, 4, true, false), (1, 1, 450));
        assert_eq!(scroll_action(3, 4, true, false), (1, 1, 450));
        let (delta, repeats, settle) = scroll_action(4, 4, true, false);
        assert_eq!((delta, repeats, settle), (-3, 80, 350));
        assert!(delta * (repeats as i32) <= -200);
        assert_eq!(scroll_action(5, 4, true, false), (1, 1, 450));
        assert_eq!(scroll_action(4, 4, false, true), (3, 80, 350));
        assert_eq!(scroll_action(5, 4, false, true), (-1, 1, 450));
    }
}
