pub fn reset_for_hive() {
    reset_with_delay(100);
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum HivePrompt {
    Claim,
    Owned,
    Other,
}

fn normalize_hive_word(text: &str) -> String {
    text.chars()
        .filter(|c| c.is_ascii_alphanumeric() || matches!(c, '|' | '!'))
        .map(|c| match c.to_ascii_lowercase() {
            '0' => 'o',
            '1' | '|' | '!' | 'l' => 'i',
            '5' => 's',
            other => other,
        })
        .collect()
}

impl HivePrompt {
    pub fn from_text(text: &str) -> Self {
        let compact: String = text.chars().filter(char::is_ascii_alphabetic).collect();
        let compact = compact.to_ascii_lowercase();
        let prompt = normalize_hive_word(text);
        if prompt.contains("ciaimhive") || prompt.contains("ciaimahive") {
            Self::Claim
        } else if [
            "makehoney",
            "makinghoney",
            "makehonev",
            "makinghonev",
            "makchoney",
            "mekehoney",
            "makehony",
            "convertpollen",
            "convertpoilen",
            "stopconverting",
        ]
        .iter()
        .any(|needle| compact.contains(needle) || prompt.contains(needle))
        {
            Self::Owned
        } else {
            Self::Other
        }
    }
}

pub fn hive_prompt(ocr: &WinOcr, rbx: &RobloxWindow) -> HivePrompt {
    let prompt = ocr_1080_region(ocr, rbx, 760, 0, 400, 125, 2)
        .map(|res| HivePrompt::from_text(&res.text))
        .unwrap_or(HivePrompt::Other);
    if prompt != HivePrompt::Other {
        return prompt;
    }
    let prompt = crate::roblox::top_center_ocr(ocr, rbx)
        .map(|res| HivePrompt::from_text(&res.text))
        .unwrap_or(HivePrompt::Other);
    if prompt != HivePrompt::Other {
        return prompt;
    }
    let width = rbx.width.min(760);
    let height = rbx.height.min(185);
    crate::roblox::ocr_client_region(ocr, rbx.hwnd, (rbx.width - width) / 2, 0, width, height, 2)
        .map(|res| HivePrompt::from_text(&res.text))
        .unwrap_or(HivePrompt::Other)
}

pub fn is_on_hive(ocr: &WinOcr, rbx: &RobloxWindow) -> bool {
    hive_prompt(ocr, rbx) == HivePrompt::Owned
}

pub fn resume_after_death(ocr: &WinOcr, rbx: &RobloxWindow) -> bool {
    use crate::input;
    if !input::DIED.swap(false, std::sync::atomic::Ordering::AcqRel) {
        return false;
    }
    input::release_all_keys();
    input::left_button(false);
    wait_for_hive(ocr, rbx, 20) || reset_and_wait_hive(ocr, rbx, 7500)
}

  pub fn reset_and_wait_hive(ocr: &WinOcr, rbx: &RobloxWindow, timeout_ms: u64) -> bool {
    if crate::input::stop_requested() {
        return false;
    }
    reset_for_hive();
    hyper_sleep(4200);
    let steps = (timeout_ms.saturating_sub(2500) / 300).max(4);
    if wait_for_hive(ocr, rbx, steps) {
        return true;
    }
    if crate::input::stop_requested() {
        return false;
    }
    reset_with_delay(160);
    hyper_sleep(4500);
    wait_for_hive(ocr, rbx, steps)
}

fn rgb_to_hsv(r: u8, g: u8, b: u8) -> (f64, f64, f64) {
    let (r, g, b) = (f64::from(r) / 255.0, f64::from(g) / 255.0, f64::from(b) / 255.0);
    let max = r.max(g).max(b);
    let min = r.min(g).min(b);
    let delta = max - min;
    let mut hue = if delta == 0.0 {
        0.0
    } else if max == r {
        60.0 * (((g - b) / delta) % 6.0)
    } else if max == g {
        60.0 * ((b - r) / delta + 2.0)
    } else {
        60.0 * ((r - g) / delta + 4.0)
    };
    if hue < 0.0 {
        hue += 360.0;
    }
    let sat = if max == 0.0 { 0.0 } else { delta / max * 100.0 };
    let val = max * 100.0;
    (hue, sat, val)
}

fn average_rgb(img: &crate::roblox::CapturedImage) -> Option<(u8, u8, u8)> {
    let count = (img.width as usize) * (img.height as usize);
    if count == 0 || img.bgra.len() < count * 4 {
        return None;
    }
    let (mut r, mut g, mut b) = (0u64, 0u64, 0u64);
    for p in img.bgra[..count * 4].chunks_exact(4) {
        b += u64::from(p[0]);
        g += u64::from(p[1]);
        r += u64::from(p[2]);
    }
    let c = count as u64;
    Some((
        ((r + c / 2) / c) as u8,
        ((g + c / 2) / c) as u8,
        ((b + c / 2) / c) as u8,
    ))
}

 fn is_honeycomb_hsv(h: f64, s: f64, v: f64) -> bool {
    (20.0..=55.0).contains(&h) && s >= 50.0 && (20.0..=85.0).contains(&v)
}

pub(crate) fn is_honeycomb_frame(img: &crate::roblox::CapturedImage) -> bool {
    if img.is_black() {
        return false;
    }
    let Some((r, g, b)) = average_rgb(img) else {
        return false;
    };
    let (h, s, v) = rgb_to_hsv(r, g, b);
    is_honeycomb_hsv(h, s, v)
}

  pub fn align_hive_camera(rbx: &RobloxWindow) -> bool {
    let strip_h = rbx.height.min(30);
    if rbx.width == 0 || strip_h == 0 {
        return false;
    }
    let Ok(img) = crate::roblox::capture_client_region(
        rbx.hwnd,
        0,
        rbx.height - strip_h,
        rbx.width,
        strip_h,
    ) else {
        return false;
    };
    if !is_honeycomb_frame(&img) {
        return false;
    }
    tap_key_times(Key::Period, 4, 40, 40);
    true
}

fn wait_for_hive(ocr: &WinOcr, rbx: &RobloxWindow, steps: u64) -> bool {
    for _ in 0..steps {
        if crate::input::stop_requested() {
            return false;
        }
        if is_on_hive(ocr, rbx) {
            hyper_sleep(300);
            align_hive_camera(rbx);
            tap_key_times(Key::O, 8, 25, 30);
            return !crate::input::stop_requested();
        }
        hyper_sleep(350);
    }
    false
}

 pub(crate) fn follow_from_hive(
    ocr: &WinOcr,
    rbx: &RobloxWindow,
    movespeed: f64,
    hive_slot: u8,
    trip: &field_routes::Trip,
) -> Result<(), &'static str> {
    goto_ramp(hive_slot, movespeed);
    if trip.start == field_routes::Start::Cannon
        && !goto_cannon_verified(ocr, rbx, movespeed, hive_slot)
    {
        return Err("Red Cannon not found. Check speed and hive slot.");
    }
    trip.follow(rbx, movespeed)
}

pub(crate) fn field_camera_up() {
    tap_key_times(Key::PageUp, 8, 25, 30);
}

#[cfg(test)]
mod honeycomb_tests {
    use super::*;

    fn solid_strip(width: u32, height: u32, rgb: [u8; 3]) -> crate::roblox::CapturedImage {
        let mut bgra = Vec::with_capacity((width * height * 4) as usize);
        for _ in 0..(width * height) {
            bgra.extend_from_slice(&[rgb[2], rgb[1], rgb[0], 255]);
        }
        crate::roblox::CapturedImage {
            width,
            height,
            bgra,
        }
    }

    #[test]
    fn honeycomb_matches_natro_hsv_and_rejects_fields_sky_and_black() {
        for (w, h) in [(1920, 30), (1366, 30)] {
            assert!(is_honeycomb_frame(&solid_strip(w, h, [0xd2, 0x8f, 0x0c])));
            assert!(is_honeycomb_frame(&solid_strip(w, h, [0xc0, 0x82, 0x00])));
            assert!(is_honeycomb_frame(&solid_strip(w, h, [0xb9, 0x7e, 0x03])));
            assert!(!is_honeycomb_frame(&solid_strip(w, h, [0x4c, 0xa8, 0x3b])));
            assert!(!is_honeycomb_frame(&solid_strip(w, h, [0x6e, 0xb5, 0xf2])));
            assert!(!is_honeycomb_frame(&solid_strip(w, h, [0xf5, 0xf5, 0xf5])));
            assert!(!is_honeycomb_frame(&solid_strip(w, h, [0x00, 0x00, 0x00])));
            assert!(!is_honeycomb_frame(&solid_strip(w, h, [0xff, 0xb3, 0x25])));
        }
    }

    #[test]
    fn rgb_to_hsv_matches_boundary_values() {
        let (h, s, v) = rgb_to_hsv(0xd2, 0x8f, 0x0c);
        assert!(is_honeycomb_hsv(h, s, v), "h={h:.1} s={s:.1} v={v:.1}");
        assert!((h - 39.7).abs() < 0.2);
        assert!((s - 94.3).abs() < 0.2);
        assert!((v - 82.4).abs() < 0.2);
        let (h, s, v) = rgb_to_hsv(255, 0, 0);
        assert!(h.abs() < 0.01 && (s - 100.0).abs() < 0.01 && (v - 100.0).abs() < 0.01);
        let (h, s, v) = rgb_to_hsv(0, 0, 0);
        assert_eq!((h, s, v), (0.0, 0.0, 0.0));
    }
}
