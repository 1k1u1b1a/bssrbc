use super::*;
use std::sync::{atomic::AtomicU32, Arc};

fn mask(index: usize) -> (usize, usize, &'static [u8]) {
    let mut bytes = &include_bytes!("hud_masks.bin")[..];
    for _ in 0..index {
        bytes = &bytes[3 + 2 * bytes[2] as usize..];
    }
    (
        bytes[0] as usize,
        bytes[1] as usize,
        &bytes[3..3 + 2 * bytes[2] as usize],
    )
}

fn rgb(img: &[u8], w: usize, x: usize, y: usize) -> [u8; 3] {
    let i = (y * w + x) * 4;
    [img[i + 2], img[i + 1], img[i]]
}

fn matches(img: &[u8], w: usize, x: usize, y: usize, pts: &[u8], shade: u8, tolerance: u8) -> bool {
    pts.chunks_exact(2).all(|p| {
        rgb(img, w, x + p[0] as usize, y + p[1] as usize)
            .iter()
            .all(|v| v.abs_diff(shade) <= tolerance)
    })
}

pub(crate) fn active_tab(img: &[u8]) -> Option<(i32, i32)> {
    for i in 0..6 {
        let (w, h, pts) = mask(i);
        let cx = 30 + 55 * i;
        for y in 72..=172 - h {
            for x in (cx - w / 2).saturating_sub(6)..=(cx - w / 2 + 6).min(350 - w) {
                let visible = if i == 0 {
                    pts.chunks_exact(2)
                        .filter(|p| {
                            rgb(img, 350, x + p[0] as usize, y + p[1] as usize)
                                .iter()
                                .any(|&v| v < 253)
                        })
                        .take(3)
                        .count()
                        <= 2
                } else {
                    matches(img, 350, x, y, pts, 255, 2)
                };
                if visible {
                    return Some((cx as i32, (y + h / 2) as i32));
                }
            }
        }
    }
    None
}

pub fn close_menu(rbx: &RobloxWindow) {
    if rbx.width < 350 || rbx.height < 172 {
        return;
    }
    for _ in 0..10 {
        if stop_requested() || unsafe { GetForegroundWindow().0 as isize } != rbx.hwnd {
            break;
        }
        let Ok(img) = capture_client_region(rbx.hwnd, 0, 0, 350, 172) else {
            break;
        };
        let Some((x, y)) = active_tab(&img.bgra) else {
            break;
        };
        click_client(rbx, x, y);
        move_1080(rbx, 960, 300);
        hyper_sleep(500);
    }
}

#[path = "digit_match.rs"]
mod digit_match;

fn stack(img: &[u8], w: usize, left: usize, bottom: usize) -> u32 {
    if let Some(value) = digit_match::multiplier(img, w, left, bottom) {
        return if (2..=10).contains(&value) { value } else { 1 };
    }
    for digit in (1..=9).rev() {
        let (dw, dh, pts) = mask(5 + digit);
        for y in bottom - 18..=bottom - dh {
            for x in left + 8..=left + 38 - dw {
                if matches(img, w, x, y, pts, 243, 0) {
                    return if digit == 1 { 10 } else { digit as u32 };
                }
            }
        }
    }
    1
}

const BEAR_ROWS: &[&[u32]] = &[
    &[
        0xa17d55, 0xa17d55, 0xd0bca4, 0xb3a596, 0x524c48, 0x302e2d, 0x302e2d, 0x524c48, 0xb3a596,
        0xd0bca4, 0xa17d55, 0xa17d55,
    ],
    &[
        0x656c73, 0x666d73, 0x797a75, 0xd0b982, 0xb9a171, 0x534c3f, 0x302e2d, 0x302e2d, 0x534c3f,
        0xb9a171, 0xd0b982, 0x797a75, 0x666d73, 0x656c73,
    ],
    &[
        0xc0bdb6, 0xbfbcb5, 0xcfcdc5, 0xe0ddd7, 0xeae8e5, 0xbdbbb9, 0x555351, 0x302e2d, 0x302e2d,
        0x555351, 0xbdbbb9, 0xeae8e5, 0xe0ddd7, 0xcfcdc5, 0xbfbcb5, 0xc0bdb6,
    ],
    &[
        0xdcdcdb, 0xdcdcdb, 0xd8d9d9, 0xb4bcc6, 0x8e959c, 0x49494a, 0x302e2d, 0x302e2d, 0x49494a,
        0x8e959c, 0xb4bcc6, 0xd8d9d9, 0xdcdcdb, 0xdcdcdb,
    ],
    &[
        0xa2b1df, 0xa1b2df, 0x9cb4db, 0x98a6b1, 0x83aca5, 0x45c89e, 0x31cf9b, 0x31cf9b, 0x45c89e,
        0x83aca5, 0x98a6b1, 0x9cb4db, 0xa1b2df, 0xa2b1df,
    ],
    &[
        0xb38d4c, 0xb48e4c, 0xbc9755, 0xdebe7c, 0xb9a171, 0x534c3f, 0x302e2d, 0x302e2d, 0x534c3f,
        0xb9a171, 0xdebe7c, 0xbc9755, 0xb48e4c, 0xb38d4c,
    ],
    &[
        0xbdaf6d, 0xbdaf6d, 0xbeb06e, 0xd1c384, 0xe6d99e, 0xded096, 0x7c6f46, 0x43371b, 0x413519,
        0x534627, 0xafa06e, 0xe4d79d, 0xd0c383, 0xbeb06e, 0xbdaf6d, 0xbdaf6d,
    ],
];
const BEAR_MORPH: u32 = 1 << 7;

fn bear_morph(img: &[u8], w: usize) -> bool {
    if w < 12 {
        return false;
    }
    let near = |pixel: &[u8], color: u32| {
        let [b, g, r, _] = color.to_le_bytes();
        pixel[0].abs_diff(b) <= 8 && pixel[1].abs_diff(g) <= 8 && pixel[2].abs_diff(r) <= 8
    };
    for row in img.chunks_exact(4 * w).skip(25) {
        for (x, pixel) in row.chunks_exact(4).enumerate() {
            if !near(pixel, 0x302e2d) && !near(pixel, 0x31cf9b) && !near(pixel, 0x413519) {
                continue;
            }
            for &pattern in BEAR_ROWS {
                let half = pattern.len() / 2;
                if x < half || x + half > w {
                    continue;
                }
                if row[4 * (x - half)..4 * (x + half)]
                    .chunks_exact(4)
                    .zip(pattern)
                    .all(|(p, &color)| near(p, color))
                {
                    return true;
                }
            }
        }
    }
    false
}

fn buffs(img: &[u8], w: usize) -> u32 {
    let mut haste = 0;
    let mut coconut = false;
    let mut plus = false;
    let mut toxin = 0u32;
    for left in (0..w / 38).map(|i| i * 38) {
        for y in (18..img.len() / (4 * w)).rev() {
            let stripe_near = |len: usize, color: [u8; 3], tol: u8| {
                let mut n = 0;
                for x in left..left + 38 {
                    let c = rgb(img, w, x, y);
                    if c[0].abs_diff(color[0]) <= tol
                        && c[1].abs_diff(color[1]) <= tol
                        && c[2].abs_diff(color[2]) <= tol
                    {
                        n += 1;
                    } else {
                        n = 0;
                    }
                    if n >= len {
                        return true;
                    }
                }
                false
            };
            let stripe = |len: usize, color: [u8; 3]| stripe_near(len, color, 0);
            if stripe(20, [237, 219, 76]) {
                plus = true;
                break;
            }
            if stripe_near(14, [255, 204, 0], 8) {
                toxin = toxin.max(stack(img, w, left, y));
                break;
            }
            if !stripe(10, [240; 3]) {
                continue;
            }
            let melody = (y - 18..y - 1).any(|ty| {
                (left + 2..left + 28).any(|tx| {
                    (ty..ty + 2).all(|yy| {
                        (tx..tx + 3)
                            .all(|xx| rgb(img, w, xx, yy).iter().all(|v| v.abs_diff(36) <= 12))
                    })
                })
            });
            if !melody {
                if haste == 0 {
                    haste = stack(img, w, left, y);
                } else {
                    coconut = true;
                }
            }
            break;
        }
    }
    let morph = if bear_morph(img, w) { BEAR_MORPH } else { 0 };
    haste
        | ((coconut as u32) << 4)
        | ((plus as u32) << 5)
        | (((toxin > 0) as u32) << 6)
        | (toxin.min(10) << 8)
        | morph
}

fn unbuffed_speed(configured: f64) -> (f64, f64) {
    let configured = configured.max(1.);
    let milli = (configured * 1000.).round() as u32;
    let combined = (milli as f64 / 1265.).round();
    if (combined * 1265. - milli as f64).abs() <= 5. {
        (combined, 1.265)
    } else if milli % 1100 == 0 {
        ((configured / 1.1).round(), 1.1)
    } else if milli % 1150 == 0 {
        ((configured / 1.15).round(), 1.15)
    } else {
        (configured, 1.)
    }
}

fn speed(configured: f64, flags: u32) -> f64 {
    scaled_speed(configured, flags, 1.)
}

fn scaled_speed(configured: f64, flags: u32, scale: f64) -> f64 {
    let (base, permanent) = unbuffed_speed(configured);
    let active = if permanent == 1. {
        1.
    } else {
        permanent * scale
    };
    let walking = base * permanent * scale;
    let coconut = if flags & 16 != 0 { 10. } else { 0. };
    let bear = if flags & BEAR_MORPH != 0 { 4. } else { 0. };
    let plus = if flags & 32 != 0 { 2. } else { 1. };
    let toxin_stacks = ((flags >> 8) & 15).min(10);
    let toxin = if toxin_stacks > 0 {
        (55.0 - toxin_stacks as f64) / 60.0
    } else if flags & 64 != 0 {
        0.9
    } else {
        1.0
    };
    (walking + (coconut + bear) * active) * (1. + (flags & 15) as f64 * 0.1) * plus * toxin
}

fn read(rbx: &RobloxWindow) -> u32 {
    if unsafe { GetForegroundWindow().0 as isize } != rbx.hwnd {
        return 0;
    }
    capture_client_region(rbx.hwnd, 0, 48, rbx.width, 54)
        .map(|img| buffs(&img.bgra, img.width as usize))
        .unwrap_or_default()
}

#[derive(Debug, Clone, Copy, Default)]
pub struct LiveSpeedInfo {
    pub base: f64,
    pub speed: f64,
    pub haste: u32,
    pub coconut: bool,
    pub haste_plus: bool,
    pub toxin: bool,
    pub bear_morph: bool,
}

pub fn inspect_live_speed(rbx: &RobloxWindow, base: f64) -> LiveSpeedInfo {
    let flags = capture_client_region(rbx.hwnd, 0, 48, rbx.width, 54)
        .map(|img| buffs(&img.bgra, img.width as usize))
        .unwrap_or_default();
    LiveSpeedInfo {
        base,
        speed: speed(base, flags),
        haste: flags & 15,
        coconut: flags & 16 != 0,
        haste_plus: flags & 32 != 0,
        toxin: flags & 64 != 0,
        bear_morph: flags & BEAR_MORPH != 0,
    }
}

pub fn detect_live_movespeed(rbx: &RobloxWindow, base: f64) -> f64 {
    speed(base, read(rbx))
}

pub(crate) fn live_speed_from_frame(bgra: &[u8], width: u32, height: u32, base: f64) -> f64 {
    if height < 102 || width < 64 {
        return base;
    }
    let w = width as usize;
    let start = 48 * w * 4;
    let end = 102 * w * 4;
    if end > bgra.len() {
        return base;
    }
    speed(base, buffs(&bgra[start..end], w))
}

fn is_whiteish(c: [u8; 3]) -> bool {
    let max_c = c[0].max(c[1]).max(c[2]) as u32;
    let min_c = c[0].min(c[1]).min(c[2]) as u32;
    max_c >= 165 && min_c * 100 >= max_c * 65
}

fn detect_y_offset(img: &[u8], w: usize, h: usize) -> Option<i32> {
    if w < 20 || h < 2 {
        return None;
    }
    let mut left_edges = Vec::with_capacity(h + 1);
    let mut right_edges = Vec::with_capacity(h + 1);
    let mut top_row: Option<usize> = None;
    for row_y in 0..=h {
        let mut left_edge: i32 = -1;
        let mut right_edge: i32 = -1;
        let mut matching = 0usize;
        if row_y < h {
            for x in 0..w {
                if is_whiteish(rgb(img, w, x, row_y)) {
                    if left_edge < 0 {
                        left_edge = x as i32;
                    }
                    right_edge = x as i32;
                    matching += 1;
                }
            }
        }
        left_edges.push(left_edge);
        right_edges.push(right_edge);

        let span = if left_edge >= 0 && right_edge >= left_edge {
            (right_edge - left_edge + 1) as usize
        } else {
            0
        };
        if span >= 20 && matching * 100 >= span * 60 {
            if top_row.is_none() {
                top_row = Some(row_y);
            }
            continue;
        }
        if let Some(top) = top_row {
            let shape_height = row_y - top;
            if row_y < h && (2..=10).contains(&shape_height) {
                let middle_row = (top + row_y - 1) / 2;
                let middle_left = left_edges[middle_row];
                let middle_right = right_edges[middle_row];
                let shape_width = middle_right - middle_left + 1;
                let r1 = (top + 1).min(h - 1);
                let r2 = row_y.saturating_sub(2);
                let corner_inset = (left_edges[r1] - middle_left)
                    .min(middle_right - right_edges[r1])
                    .min(left_edges[r2] - middle_left)
                    .min(middle_right - right_edges[r2]);
                let sample_offset =
                    ((shape_height / 2).saturating_sub(2)).min((shape_height / 8).max(1));
                let lo = middle_row.saturating_sub(sample_offset);
                let hi = (middle_row + sample_offset).min(left_edges.len() - 1);
                let side_drift = (left_edges[lo] - middle_left)
                    .abs()
                    .max((right_edges[lo] - middle_right).abs())
                    .max((left_edges[hi] - middle_left).abs())
                    .max((right_edges[hi] - middle_right).abs());
                if shape_width >= (shape_height as i32) * 2
                    && corner_inset >= -150
                    && side_drift <= 2
                {
                    let scan_left = (middle_left + 2).max(3) as usize;
                    let scan_right = (middle_right - 2).min(w as i32 - 4);
                    if scan_right >= scan_left as i32 {
                        let scan_right = scan_right as usize;
                        let scan_width = scan_right - scan_left + 1;
                        let max_scan = 100usize.min(h - top - 1);
                        for step in 1..=max_scan {
                            let text_row = top + step;
                            let mut dark_count = 0usize;
                            let mut white_count = 0usize;
                            for text_x in scan_left..=scan_right {
                                let c = rgb(img, w, text_x, text_row);
                                if is_whiteish(c) {
                                    white_count += 1;
                                }
                                if c[0].max(c[1]).max(c[2]) > 128 {
                                    continue;
                                }
                                if is_whiteish(rgb(img, w, text_x - 3, text_row))
                                    && is_whiteish(rgb(img, w, text_x + 3, text_row))
                                {
                                    dark_count += 1;
                                }
                            }
                            if text_row > top + shape_height + 4
                                && white_count * 100 >= scan_width * 90
                            {
                                break;
                            }
                            if dark_count >= 3 {
                                return Some((text_row as i32 - 14).max(0));
                            }
                        }
                    }
                }
            }
        }
        top_row = None;
    }
    None
}

fn has_active_honey_pixel(img: &[u8], w: usize, h: usize) -> bool {
    const TARGET: [u8; 3] = [0xFF, 0xE2, 0x80];
    const TOLERANCE: u8 = 20;
    for y in 0..h {
        for x in 0..w {
            let c = rgb(img, w, x, y);
            if c[0].abs_diff(TARGET[0]) <= TOLERANCE
                && c[1].abs_diff(TARGET[1]) <= TOLERANCE
                && c[2].abs_diff(TARGET[2]) <= TOLERANCE
            {
                return true;
            }
        }
    }
    false
}

fn hud_y_offset(rbx: &RobloxWindow) -> i32 {
    static CACHE: std::sync::Mutex<Option<(isize, i32, i32, i32)>> = std::sync::Mutex::new(None);
    if let Ok(guard) = CACHE.lock() {
        if let Some((hwnd, w, h, off)) = *guard {
            if hwnd == rbx.hwnd && w == rbx.width && h == rbx.height {
                return off;
            }
        }
    }
    let x = rbx.width / 2;
    let w = 295.min(rbx.width - x);
    let h = 100.min(rbx.height);
    if w < 20 || h < 2 {
        return 0;
    }
    let Ok(img) = capture_client_region(rbx.hwnd, x, 0, w, h) else {
        return 0;
    };
    if let Some(off) = detect_y_offset(&img.bgra, img.width as usize, img.height as usize) {
        if let Ok(mut guard) = CACHE.lock() {
            *guard = Some((rbx.hwnd, rbx.width, rbx.height, off));
        }
        return off;
    }
    0
}

pub fn active_honey(rbx: &RobloxWindow) -> bool {
    let offset_y = hud_y_offset(rbx);
    let x = (rbx.width / 2 - 90).max(0);
    let y = offset_y.max(0);
    let w = 70.min(rbx.width - x);
    let h = 34.min(rbx.height - y);
    if w <= 0 || h <= 0 {
        return false;
    }
    capture_client_region(rbx.hwnd, x, y, w, h)
        .map(|img| has_active_honey_pixel(&img.bgra, img.width as usize, img.height as usize))
        .unwrap_or(false)
}

thread_local! {
    static FLAGS: Arc<AtomicU32> = Arc::new(AtomicU32::new(0));
    static STACK_OVERFLOW: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
    static BASE_SCALE: std::cell::Cell<f64> = const { std::cell::Cell::new(1.0) };
}

pub struct RoundSpeed(bool, f64);

#[allow(dead_code)]
pub fn round_speed(stack_overflow: bool) -> RoundSpeed {
    round_speed_scaled(stack_overflow, 1.0)
}

pub fn round_speed_scaled(stack_overflow: bool, base_scale: f64) -> RoundSpeed {
    RoundSpeed(
        STACK_OVERFLOW.replace(stack_overflow),
        BASE_SCALE.replace(base_scale),
    )
}

impl Drop for RoundSpeed {
    fn drop(&mut self) {
        STACK_OVERFLOW.set(self.0);
        BASE_SCALE.set(self.1);
    }
}

pub fn current_speed(base: f64) -> f64 {
    let live = FLAGS.with(|f| scaled_speed(base, f.load(Ordering::Acquire), BASE_SCALE.get()));
    if STACK_OVERFLOW.get() {
        live * 0.75
    } else {
        live
    }
}

pub struct BuffWatch(std::sync::mpsc::Sender<()>, Option<thread::JoinHandle<()>>);
impl Drop for BuffWatch {
    fn drop(&mut self) {
        let _ = self.0.send(());
        if let Some(worker) = self.1.take() {
            let _ = worker.join();
        }
        FLAGS.with(|f| f.store(0, Ordering::Release));
    }
}
pub fn watch_buffs(rbx: &RobloxWindow) -> BuffWatch {
    let flags = FLAGS.with(Arc::clone);
    let rbx = rbx.clone();
    flags.store(read(&rbx), Ordering::Release);
    let (tx, rx) = std::sync::mpsc::channel();
    let worker = thread::spawn(move || {
        while matches!(
            rx.recv_timeout(Duration::from_millis(80)),
            Err(std::sync::mpsc::RecvTimeoutError::Timeout)
        ) {
            flags.store(read(&rbx), Ordering::Release);
        }
    });
    BuffWatch(tx, Some(worker))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn all_morphs_match_with_natro_tolerance_and_clear_on_loss() {
        for (i, &pattern) in BEAR_ROWS.iter().enumerate() {
            let w = if i % 2 == 0 { 1366 } else { 1920 };
            let y = if i % 2 == 0 { 25 } else { 47 };
            let mut frame = vec![0; w * 54 * 4];
            let start = ((y + 1) * w - pattern.len()) * 4;
            for (p, color) in frame[start..].chunks_exact_mut(4).zip(pattern) {
                p.copy_from_slice(&color.to_le_bytes());
            }
            frame[start] += 8;
            assert_eq!(buffs(&frame, w), BEAR_MORPH, "template {i}");
            frame[start] += 1;
            assert_eq!(buffs(&frame, w), 0);
        }
    }

    #[test]
    fn simultaneous_morph_icons_add_only_one_bonus_and_clear_on_loss() {
        let mut frame = vec![0; 76 * 54 * 4];
        for (x, pattern) in [(12, BEAR_ROWS[1]), (49, BEAR_ROWS[2])] {
            let start = (47 * 76 + x) * 4;
            for (p, color) in frame[start..].chunks_exact_mut(4).zip(pattern) {
                p.copy_from_slice(&color.to_le_bytes());
            }
        }
        assert_eq!(speed(29., buffs(&frame, 76)), 33.);
        frame.fill(0);
        assert_eq!(speed(29., buffs(&frame, 76)), 29.);
    }

    #[test]
    fn bear_and_coconut_apply_before_permanent_and_temporary_multipliers() {
        for (value, bonus) in [
            (29., 1.),
            (31.90, 1.1),
            (33.35, 1.15),
            (36.68, 1.265),
            (36.69, 1.265),
        ] {
            assert!((speed(value, BEAR_MORPH) - 33. * bonus).abs() < 1e-8);
            let combined = speed(value, BEAR_MORPH | 16 | 5 | 32 | 64);
            assert!((combined - 43. * bonus * 1.5 * 2. * 0.9).abs() < 1e-8);
        }
        assert_eq!(speed(29.42, 0), 29.42);
        let _guard = round_speed_scaled(true, 1. / 1.15);
        FLAGS.with(|f| f.store(BEAR_MORPH | 10, Ordering::Release));
        assert!((current_speed(33.35) - 33. * 2. * 0.75).abs() < 1e-8);
        assert!((current_speed(36.68) - 33. * 1.1 * 2. * 0.75).abs() < 1e-8);
        FLAGS.with(|f| f.store(0, Ordering::Release));
    }

    #[test]
    fn stack_overflow_applies_after_buffs_and_only_in_rounds() {
        assert!((current_speed(33.35) - 33.35).abs() < 1e-8);
        {
            let _guard = round_speed(true);
            assert!((current_speed(33.35) - 25.0125).abs() < 1e-8);
            FLAGS.with(|f| f.store(16 | 5, Ordering::Release));
            assert_eq!(current_speed(30.), 45.);
        }
        assert_eq!(current_speed(30.), 60.);
        FLAGS.with(|f| f.store(0, Ordering::Release));
        {
            let _guard = round_speed_scaled(false, 1.0 / 1.15);
            assert!((current_speed(33.35) - 29.0).abs() < 1e-8);
            FLAGS.with(|f| f.store(16, Ordering::Release));
            assert!((current_speed(33.35) - 39.0).abs() < 1e-8);
        }
        FLAGS.with(|f| f.store(0, Ordering::Release));
        assert!((current_speed(33.35) - 33.35).abs() < 1e-8);
    }
    #[test]
    fn only_active_tabs_match() {
        let mut img = vec![0; 350 * 172 * 4];
        assert_eq!(active_tab(&img), None);
        for i in 0..6 {
            let (w, h, pts) = mask(i);
            let x = 30 + i * 55;
            img.fill(0);
            for p in pts.chunks_exact(2) {
                let j = ((126 - h / 2 + p[1] as usize) * 350 + x - w / 2 + p[0] as usize) * 4;
                img[j..j + 3].fill(255);
            }
            assert_eq!(active_tab(&img), Some((x as i32, 126)));
        }
    }
    #[test]
    fn single_haste_coconut_and_melody() {
        let mut frame = vec![0; 76 * 54 * 4];
        for x in 0..38 {
            frame[(47 * 76 + x) * 4..(47 * 76 + x) * 4 + 3].fill(240);
        }
        assert_eq!(buffs(&frame, 76), 1);
        for x in 38..76 {
            frame[(47 * 76 + x) * 4..(47 * 76 + x) * 4 + 3].fill(240);
        }
        assert_eq!(buffs(&frame, 76), 17);
        for y in 35..37 {
            for x in 12..15 {
                frame[(y * 76 + x) * 4..(y * 76 + x) * 4 + 3].fill(36);
            }
        }
        assert_eq!(buffs(&frame, 76), 1);
    }
    #[test]
    fn haste_stacks() {
        for digit in 1..=9 {
            let mut frame = vec![0; 38 * 54 * 4];
            for x in 0..38 {
                frame[(47 * 38 + x) * 4..(47 * 38 + x) * 4 + 3].fill(240);
            }
            for p in mask(5 + digit).2.chunks_exact(2) {
                let i = ((32 + p[1] as usize) * 38 + 18 + p[0] as usize) * 4;
                frame[i..i + 3].fill(243);
            }
            assert_eq!(
                buffs(&frame, 38),
                if digit == 1 { 10 } else { digit as u32 }
            );
        }
        assert!((speed(33.35, 0) - 33.35).abs() < 1e-8);
        assert!((speed(33.35, 10) - 66.7).abs() < 1e-8);
    }

    #[test]
    fn toxin_stacks_scale_linearly_and_keep_tolerance_clear_of_haste_plus() {
        let mut frame = vec![0; 38 * 54 * 4];
        for x in 0..14 {
            let i = (47 * 38 + x) * 4;
            frame[i] = 8;
            frame[i + 1] = 196;
            frame[i + 2] = 247;
        }
        assert_eq!(buffs(&frame, 38), 64 | (1 << 8));
        assert!((speed(29., buffs(&frame, 38)) - 29. * 0.9).abs() < 1e-8);

        for digit in 1..=9 {
            frame.fill(0);
            for x in 0..14 {
                let i = (47 * 38 + x) * 4;
                frame[i] = 0;
                frame[i + 1] = 204;
                frame[i + 2] = 255;
            }
            for p in mask(5 + digit).2.chunks_exact(2) {
                let i = ((32 + p[1] as usize) * 38 + 18 + p[0] as usize) * 4;
                frame[i..i + 3].fill(243);
            }
            let expected = if digit == 1 { 10 } else { digit as u32 };
            let flags = buffs(&frame, 38);
            assert_eq!((flags >> 8) & 15, expected);
            assert_eq!(flags & 64, 64);
            let want_mult = (55.0 - expected as f64) / 60.0;
            assert!((speed(30., flags) - 30. * want_mult).abs() < 1e-8);
        }

        frame.fill(0);
        for x in 0..20 {
            let i = (47 * 38 + x) * 4;
            frame[i] = 76;
            frame[i + 1] = 219;
            frame[i + 2] = 237;
        }
        assert_eq!(buffs(&frame, 38), 32);
    }
    #[test]
    fn active_honey_matches_natro_color_and_tolerance() {
        let mut frame = vec![240; 70 * 34 * 4];
        assert!(!has_active_honey_pixel(&frame, 70, 34));
        let set_px = |buf: &mut [u8], x: usize, y: usize, rgb: [u8; 3]| {
            let i = (y * 70 + x) * 4;
            buf[i] = rgb[2];
            buf[i + 1] = rgb[1];
            buf[i + 2] = rgb[0];
        };
        set_px(&mut frame, 10, 12, [255, 226, 128]);
        assert!(has_active_honey_pixel(&frame, 70, 34));
        set_px(&mut frame, 10, 12, [235, 206, 148]);
        assert!(has_active_honey_pixel(&frame, 70, 34));
        set_px(&mut frame, 10, 12, [234, 226, 128]);
        assert!(!has_active_honey_pixel(&frame, 70, 34));
        set_px(&mut frame, 10, 12, [255, 205, 128]);
        assert!(!has_active_honey_pixel(&frame, 70, 34));
        set_px(&mut frame, 10, 12, [255, 226, 149]);
        assert!(!has_active_honey_pixel(&frame, 70, 34));
    }
    #[test]
    fn y_offset_finds_white_pill_with_dark_text() {
        let (w, h) = (295usize, 100usize);
        let mut frame = vec![50u8; w * h * 4];
        let set_px = |buf: &mut [u8], x: usize, y: usize, rgb: [u8; 3]| {
            let i = (y * w + x) * 4;
            buf[i] = rgb[2];
            buf[i + 1] = rgb[1];
            buf[i + 2] = rgb[0];
        };
        assert_eq!(detect_y_offset(&frame, w, h), None);
        for y in 21..=25 {
            for x in 20..=220 {
                set_px(&mut frame, x, y, [245, 245, 245]);
            }
        }
        for y in 26..=44 {
            for x in 20..=220 {
                set_px(&mut frame, x, y, [110, 110, 110]);
            }
        }
        for tx in [40, 55, 70] {
            set_px(&mut frame, tx - 3, 35, [245, 245, 245]);
            set_px(&mut frame, tx, 35, [20, 20, 20]);
            set_px(&mut frame, tx + 3, 35, [245, 245, 245]);
        }
        assert_eq!(detect_y_offset(&frame, w, h), Some(21));
    }
}
