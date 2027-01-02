use std::{os::windows::process::CommandExt, process::Command};

use crate::{
    input::{
        hyper_sleep, key_down, key_up, move_1080, stop_requested, tap_key, tap_key_times,
        walk_spawn_distance, Key,
    },
    ocr::WinOcr,
    paths::{hive_prompt, is_on_hive, reset_and_wait_hive, reset_for_hive, HivePrompt},
    roblox::{
        existing_player, find_roblox_window, focus_roblox_window, ocr_1080_region, RobloxWindow,
    },
};

const CREATE_NO_WINDOW: u32 = 0x0800_0000;
const BSS_PLACE_ID: &str = "1537690962";

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ServerTarget {
    Public,
    LinkCode { code: String, browser_url: String },
    ShareCode { code: String, browser_url: String },
    RawUrl(String),
}

pub fn parse_server_target(raw: &str) -> ServerTarget {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return ServerTarget::Public;
    }

    let lower = trimmed.to_ascii_lowercase();

    if let Some(pos) = lower.find("privateserverlinkcode=") {
        let rest = &trimmed[pos + "privateserverlinkcode=".len()..];
        let code: String = rest
            .chars()
            .take_while(|c| c.is_ascii_alphanumeric() || *c == '-' || *c == '_')
            .collect();
        if !code.is_empty() {
            return ServerTarget::LinkCode {
                code,
                browser_url: trimmed.to_string(),
            };
        }
    }

    if let Some(pos) = lower.find("share?code=") {
        let rest = &trimmed[pos + "share?code=".len()..];
        let code: String = rest
            .chars()
            .take_while(|c| c.is_ascii_alphanumeric() || *c == '-' || *c == '_')
            .collect();
        if !code.is_empty() {
            return ServerTarget::ShareCode {
                code,
                browser_url: trimmed.to_string(),
            };
        }
    }

    ServerTarget::RawUrl(trimmed.to_string())
}

impl ServerTarget {
    pub fn launch_uri(&self, launch_mode: &str) -> String {
        let use_browser = launch_mode.eq_ignore_ascii_case("browser");
        match self {
            ServerTarget::Public => {
                if use_browser {
                    format!("https://www.roblox.com/games/{BSS_PLACE_ID}/Bee-Swarm-Simulator")
                } else {
                    format!("roblox://placeID={BSS_PLACE_ID}")
                }
            }
            ServerTarget::LinkCode { code, browser_url } => {
                if use_browser {
                    browser_url.clone()
                } else {
                    format!("roblox://placeID={BSS_PLACE_ID}&linkcode={code}")
                }
            }
            ServerTarget::ShareCode { code, browser_url } => {
                if use_browser {
                    browser_url.clone()
                } else {
                    format!("roblox://navigation/share_links?code={code}&type=Server")
                }
            }
            ServerTarget::RawUrl(url) => url.clone(),
        }
    }
}

pub fn close_roblox() {
    if crate::input::stop_requested() {
        return;
    }
    let mut session = 0;
    if unsafe {
        windows_sys::Win32::System::RemoteDesktop::ProcessIdToSessionId(
            std::process::id(),
            &mut session,
        )
    } == 0
    {
        return;
    }
    let _ = Command::new("taskkill")
        .args(["/FI", &format!("SESSION eq {session}")])
        .args(["/IM", "RobloxPlayerBeta.exe", "/F"])
        .creation_flags(CREATE_NO_WINDOW)
        .output();
}

fn launch_url(uri: &str) -> Result<Vec<u16>, String> {
    let lower = uri.to_ascii_lowercase();
    if uri.chars().any(char::is_control)
        || !["roblox://", "https://", "http://"]
            .iter()
            .any(|scheme| lower.starts_with(scheme))
    {
        return Err("Expected a Roblox or web link.".into());
    }
    Ok(uri.encode_utf16().chain([0]).collect())
}

pub fn launch_roblox(private_server: &str, launch_mode: &str) -> Result<String, String> {
    use std::ptr::{null, null_mut};
    use windows_sys::Win32::UI::{Shell::ShellExecuteW, WindowsAndMessaging::SW_SHOWNORMAL};

    let target = parse_server_target(private_server);
    let uri = target.launch_uri(launch_mode);
    let url = launch_url(&uri)?;
    let result = unsafe {
        ShellExecuteW(
            null_mut(),
            null(),
            url.as_ptr(),
            null(),
            null(),
            SW_SHOWNORMAL,
        )
    } as isize;
    if result <= 32 {
        return Err(format!(
            "Windows could not open the Roblox link (code {result})."
        ));
    }

    Ok(uri)
}

pub use crate::roblox::is_game_loaded;

fn wait_for_game(ocr: &WinOcr, rbx: &mut RobloxWindow, seconds: u32) -> Result<bool, String> {
    for _ in 0..seconds {
        if stop_requested() {
            return Err("Join stopped.".into());
        }
        if let Some(current) = find_roblox_window() {
            *rbx = current;
        } else if existing_player().is_none() {
            return Ok(false);
        } else {
            hyper_sleep(500);
            continue;
        }
        if is_disconnected(ocr, rbx) {
            return Ok(false);
        }
        if is_game_loaded(ocr, rbx) || hive_prompt(ocr, rbx) != HivePrompt::Other {
            return Ok(true);
        }
        hyper_sleep(1000);
    }
    Err("Roblox is open but the game HUD is unreadable. Check the visible RDP desktop and game window.".into())
}

fn disconnect_text(text: &str) -> bool {
    let lower = text.to_ascii_lowercase();
    lower.contains("disconnected")
        || lower.contains("error code")
        || lower.contains("same account")
        || lower.contains("lost connection")
        || lower.contains("connection lost")
        || lower.contains("timed out")
        || lower.contains("check your internet")
        || lower.contains("idle for 20")
        || lower.contains("server has shut down")
        || lower.contains("please reconnect")
}

pub fn is_disconnected(ocr: &WinOcr, rbx: &RobloxWindow) -> bool {
    let Ok(res) = ocr_1080_region(ocr, rbx, 620, 340, 680, 380, 2) else {
        return false;
    };
    disconnect_text(&res.text)
}

pub fn join_game(
    ocr: &WinOcr,
    private_server: &str,
    launch_mode: &str,
    log: &mut dyn FnMut(&str, String),
) -> Result<RobloxWindow, String> {
    for attempt in 1..=3 {
        if crate::input::stop_requested() {
            return Err("Join stopped.".into());
        }
        if attempt > 1 {
            log(
                "WARN",
                format!("Retrying game join (attempt {attempt}/3)..."),
            );
            close_roblox();
            hyper_sleep(1500);
        }

        if crate::input::stop_requested() {
            return Err("Join stopped.".into());
        }
        if existing_player().is_some() {
            return Err("A Roblox player is already open. Skipping duplicate launch.".into());
        }
        launch_roblox(private_server, launch_mode)?;
        log(
            "INFO",
            format!("Launching Bee Swarm Simulator ({launch_mode})."),
        );

        let mut found = None;
        for _ in 0..90 {
            if crate::input::stop_requested() {
                return Err("Join stopped.".into());
            }
            if let Some(rbx) = find_roblox_window() {
                found = Some(rbx);
                break;
            }
            hyper_sleep(1000);
        }

        let mut rbx = match found {
            Some(w) => w,
            None => {
                log("WARN", "Timed out waiting for Roblox window.".into());
                continue;
            }
        };

        focus_roblox_window(rbx.hwnd);
        log(
            "INFO",
            format!(
                "Roblox window detected ({}x{}). Waiting for BSS to load...",
                rbx.width, rbx.height
            ),
        );

        let mut loaded = false;
        let mut disconnected = false;
        for _ in 0..120 {
            if crate::input::stop_requested() {
                return Err("Join stopped.".into());
            }
            if let Some(updated) = find_roblox_window() {
                rbx = updated;
            } else {
                log("WARN", "Roblox disconnected during load.".into());
                disconnected = true;
                break;
            }

            if is_disconnected(ocr, &rbx) {
                log(
                    "WARN",
                    "Detected Roblox disconnect dialog during load.".into(),
                );
                disconnected = true;
                break;
            }
            if is_game_loaded(ocr, &rbx) {
                loaded = true;
                break;
            }
            hyper_sleep(1000);
        }

        if loaded {
            hyper_sleep(1500);
            log("SUCCESS", "Bee Swarm Simulator loaded.".into());
            return Ok(rbx);
        }

        if !disconnected {
            return Err("Roblox is open but the game HUD is unreadable. Check RDP visibility before retrying.".into());
        }
    }

    Err("Failed to join Bee Swarm Simulator after 3 attempts.".to_string())
}

fn walk_hive_step(key: Key, tiles: f64, movespeed: f64) {
    key_down(key);
    walk_spawn_distance(tiles, movespeed);
    key_up(key);
}

fn scan_hives(
    preferred: u8,
    mut shift: impl FnMut(Key, f64),
    mut claimable: impl FnMut(u8) -> bool,
) -> Option<u8> {
    const SPACING: f64 = 9.2;
    let mut first_free = None;
    for slot in 1..=6 {
        if stop_requested() {
            return None;
        }
        if slot > 1 {
            shift(Key::A, SPACING);
        }
        if !stop_requested() && claimable(slot) {
            if slot >= preferred {
                return Some(slot);
            }
            first_free.get_or_insert(slot);
        }
        if slot == preferred {
            if let Some(earlier) = first_free {
                shift(Key::D, f64::from(preferred - earlier) * SPACING);
                return (!stop_requested() && claimable(earlier)).then_some(earlier);
            }
        }
    }
    None
}

fn claim_strokes(img: &crate::roblox::CapturedImage) -> bool {
    const INK: [i32; 12] = [-75, -45, -33, -19, -7, 5, 20, 35, 60, 79, 91, 129];
    const GAPS: [i32; 12] = [-64, -52, -39, -25, -13, -1, 13, 28, 46, 69, 85, 100];
    let (w, h) = (img.width as i32, img.height as i32);
    for scale in [100, 67, 75, 80, 90, 110, 125, 133, 150] {
        let offset = |x: i32| (x * scale) / 100;
        if w / 2 <= offset(129) + 3 {
            continue;
        }
        for y in 35..h - offset(16) {
            for center in w / 2 - 3..=w / 2 + 3 {
                let pixel = |dx, dy| {
                    let i = (((y + offset(dy)) * w + center + offset(dx)) * 4) as usize;
                    &img.bgra[i..i + 3]
                };
                let white = |x, y| pixel(x, y).iter().all(|&v| v >= 205);
                let blue = |x, y| {
                    let p = pixel(x, y);
                    p[0] >= 140 && p[0].saturating_sub(p[2]) >= 65 && p[1] > p[2]
                };
                if !white(-45, 0) || !white(60, 0) || !blue(46, 0) || !blue(60, 16) {
                    continue;
                }
                if [0, 4].into_iter().all(|dy| {
                    INK.iter().filter(|&&x| white(x, dy)).count() >= 11
                        && GAPS.iter().filter(|&&x| blue(x, dy)).count() >= 11
                }) {
                    return true;
                }
            }
        }
    }
    false
}

fn visible_claim(rbx: &RobloxWindow) -> bool {
    let width = rbx.width.min(480);
    crate::roblox::capture_client_region(
        rbx.hwnd,
        (rbx.width - width) / 2,
        0,
        width,
        rbx.height.min(185),
    )
    .is_ok_and(|img| claim_strokes(&img))
}

fn join_banner_y(img: &crate::roblox::CapturedImage) -> Option<i32> {
    let w = img.width as usize;
    let h = img.height as usize;
    if w < 100 || h < 4 {
        return None;
    }
    let left = w / 2 - 50;
    for y in 0..=80.min(h - 4) {
        for color in [[61, 59, 57], [48, 41, 39]] {
            let matches = (y..y + 4).all(|row| {
                let start = (row * w + left) * 4;
                img.bgra[start..start + 400]
                    .chunks_exact(4)
                    .all(|px| (0..3).all(|i| px[i].abs_diff(color[i]) <= 6))
            });
            if matches {
                return Some(y as i32 + 3);
            }
        }
    }
    None
}

fn join_notice(text: &str) -> bool {
    let compact: String = text.chars().filter(char::is_ascii_alphabetic).collect();
    let lower = compact.to_ascii_lowercase();
    lower.contains("youvejoined") || lower.contains("youjoined")
}

fn join_banner(ocr: &WinOcr, img: &crate::roblox::CapturedImage) -> Option<i32> {
    let y = join_banner_y(img)?;
    let (pixels, w, h) = crate::ocr::upscale_bgra(&img.bgra, img.width, img.height, 2);
    let text = ocr.recognize_bgra(&pixels, w, h).ok()?.text;
    join_notice(&text).then_some(y)
}

fn clear_join_banner(ocr: &WinOcr, rbx: &RobloxWindow, log: &mut dyn FnMut(&str, String)) {
    use crate::{input, roblox::capture_client_region};
    let width = rbx.width.min(480);
    let height = rbx.height.min(125);
    let capture =
        || capture_client_region(rbx.hwnd, (rbx.width - width) / 2, 0, width, height).ok();
    for _ in 0..2 {
        if stop_requested() || input::is_paused() {
            return;
        }
        let Some(y) = capture().and_then(|img| join_banner(ocr, &img)) else {
            return;
        };
        if capture().and_then(|img| join_banner_y(&img)) != Some(y)
            || stop_requested()
            || input::is_paused()
            || unsafe { windows::Win32::UI::WindowsAndMessaging::GetForegroundWindow().0 as isize }
                != rbx.hwnd
        {
            return;
        }
        log(
            "INFO",
            "Clearing Roblox join notice before reading the hive prompt.".into(),
        );
        input::click_client_quick(rbx, rbx.width / 2 - 3, y);
        if stop_requested() {
            return;
        }
        move_1080(rbx, 350, 100);
        hyper_sleep(500);
    }
}

fn claim_hive(
    ocr: &WinOcr,
    rbx: &mut RobloxWindow,
    preferred_slot: u8,
    movespeed: f64,
    log: &mut dyn FnMut(&str, String),
) -> Option<u8> {
    let preferred = preferred_slot.clamp(1, 6);
    let mut pending = None;
    for attempt in 1..=5 {
        if stop_requested() || !focus_roblox_window(rbx.hwnd) {
            return None;
        }
        *rbx = find_roblox_window().filter(|w| w.hwnd == rbx.hwnd)?;
        move_1080(rbx, 350, 100);
        if attempt > 1 {
            log("WARN", format!("Retrying hive scan (attempt {attempt}/5)."));
            if let Some(slot) = pending.take() {
                if is_on_hive(ocr, rbx) {
                    tap_key_times(Key::O, 8, 25, 30);
                    return Some(slot);
                }
            } else {
                reset_for_hive();
                hyper_sleep(4200);
            }
        }
        if stop_requested() {
            return None;
        }
        log(
            "INFO",
            format!("Scanning from Hive Slot 1 for preferred slot {preferred}."),
        );
        tap_key_times(Key::O, 8, 25, 30);
        key_down(Key::D);
        walk_spawn_distance(4.0, movespeed);
        walk_hive_step(Key::W, 20.0, movespeed);
        key_up(Key::D);
        let target = scan_hives(
            preferred,
            |key, tiles| walk_hive_step(key, tiles, movespeed),
            |slot| {
                let mut previous_strokes = false;
                for delay in [500, 220, 220] {
                    hyper_sleep(delay);
                    if stop_requested() {
                        return false;
                    }
                    clear_join_banner(ocr, rbx, log);
                    if stop_requested() {
                        return false;
                    }
                    match hive_prompt(ocr, rbx) {
                        HivePrompt::Claim => return true,
                        HivePrompt::Owned => return false,
                        HivePrompt::Other => {
                            let strokes = visible_claim(rbx);
                            if strokes && previous_strokes {
                                log(
                                    "INFO",
                                    format!("Claim Hive confirmed visually at slot {slot}."),
                                );
                                return true;
                            }
                            previous_strokes = strokes;
                        }
                    }
                }
                log(
                    "INFO",
                    format!("No Claim Hive prompt confirmed at slot {slot}."),
                );
                false
            },
        );

        let Some(slot) = target else { continue };
        if stop_requested() || !focus_roblox_window(rbx.hwnd) {
            return None;
        }
        tap_key(Key::E, 100);
        log("INFO", format!("Verifying claim at Hive Slot {slot}."));
        for _ in 0..3 {
            hyper_sleep(500);
            if stop_requested() {
                return None;
            }
            if is_on_hive(ocr, rbx) {
                log("SUCCESS", format!("Claimed Hive Slot {slot}."));
                return Some(slot);
            }
        }
        if reset_and_wait_hive(ocr, rbx, 8000) {
            log("SUCCESS", format!("Spawned on Hive Slot {slot}."));
            return Some(slot);
        }
        pending = Some(slot);
    }

    log(
        "ERROR",
        "Could not verify a hive claim after 5 attempts.".into(),
    );
    None
}

#[derive(Debug, PartialEq, Eq)]
pub enum StartPosition {
    Hive(u8),
    Quests(Option<u32>),
}

fn pending_quests(ocr: &WinOcr, rbx: &RobloxWindow) -> Option<StartPosition> {
    let title = crate::quests::visible_quest_title(ocr, rbx)?;
    let round = crate::quests::read_quest_title(ocr, title);
    Some(StartPosition::Quests(round))
}

pub fn ensure_in_game_and_hive(
    ocr: &WinOcr,
    private_server: &str,
    launch_mode: &str,
    preferred_slot: u8,
    movespeed: f64,
    reset_first: bool,
    is_alt: bool,
    log: &mut dyn FnMut(&str, String),
) -> Result<(RobloxWindow, StartPosition), String> {
    let mut rbx = if let Some(hwnd) = existing_player() {
        if stop_requested() || !focus_roblox_window(hwnd) {
            return Err("Cannot focus Roblox for hive check.".into());
        }
        hyper_sleep(300);
        let mut w = find_roblox_window()
            .filter(|w| w.hwnd == hwnd)
            .ok_or("Roblox is open but could not be restored. Skipping duplicate launch.")?;
        log(
            "INFO",
            format!("Using existing Roblox player ({}x{}).", w.width, w.height),
        );
        if !is_alt {
            if let Some(position) = pending_quests(ocr, &w) {
                return Ok((w, position));
            }
        }
        if !wait_for_game(ocr, &mut w, 60)? {
            if stop_requested() {
                return Err("Join stopped.".into());
            }
            log("WARN", "Roblox disconnected. Rejoining...".into());
            close_roblox();
            hyper_sleep(1500);
            join_game(ocr, private_server, launch_mode, log)?
        } else if is_alt {
            let slot = preferred_slot.clamp(1, 6);
            log(
                "INFO",
                format!("Existing alt session. Using claimed Hive Slot {slot}."),
            );
            if !is_on_hive(ocr, &w) {
                reset_for_hive();
                hyper_sleep(4500);
                tap_key_times(Key::O, 8, 25, 30);
            }
            if stop_requested() {
                return Err("Join stopped.".into());
            }
            return Ok((w, StartPosition::Hive(slot)));
        } else {
            if reset_first {
                crate::input::hud::close_menu(&w);
                log("INFO", "In-game hotkey start. Resetting character.".into());
            }
            if (!reset_first && is_on_hive(ocr, &w)) || reset_and_wait_hive(ocr, &w, 7500) {
                log("SUCCESS", "Confirmed standing on claimed hive.".into());
                return Ok((w, StartPosition::Hive(preferred_slot.clamp(1, 6))));
            }
            w
        }
    } else {
        join_game(ocr, private_server, launch_mode, log)?
    };

    if !is_alt {
        if let Some(position) = pending_quests(ocr, &rbx) {
            return Ok((rbx, position));
        }
    }
    let claimed = claim_hive(ocr, &mut rbx, preferred_slot, movespeed, log)
        .ok_or_else(|| "Failed to verify a hive claim.".to_string())?;
    Ok((rbx, StartPosition::Hive(claimed)))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn disconnect_text_matches_error_modals_and_ignores_gameplay() {
        for msg in [
            "Disconnected\nError Code: 277",
            "Lost connection to the game server, please reconnect",
            "Connection lost. Check your internet connection.",
            "You were kicked due to being idle for 20 minutes",
            "Same account launched experience from different device",
            "Request timed out",
            "This server has shut down for maintenance",
        ] {
            assert!(disconnect_text(msg), "expected disconnect for {msg:?}");
        }
        for safe in ["Honey 1,234", "Collect 500 Blue Pollen", "Claim Hive", ""] {
            assert!(!disconnect_text(safe), "unexpected disconnect for {safe:?}");
        }
    }

    #[test]
    fn shell_receives_one_complete_url_and_never_a_local_file() {
        for uri in [
            "roblox://navigation/share_links?code=abc&type=Server",
            "https://www.roblox.com/share?code=abc&type=Server",
        ] {
            let url = launch_url(uri).unwrap();
            assert_eq!(url.last(), Some(&0));
            assert_eq!(String::from_utf16(&url[..url.len() - 1]).unwrap(), uri);
        }
        for invalid in ["file:///app.exe", "app.exe", "https://example.org/\0tail"] {
            assert!(launch_url(invalid).is_err());
        }
    }

    #[test]
    fn preferred_two_skips_free_one_and_stops_before_three() {
        let mut moves = Vec::new();
        let mut checked = Vec::new();
        let chosen = scan_hives(
            2,
            |key, tiles| moves.push((key, tiles)),
            |slot| {
                checked.push(slot);
                true
            },
        );
        assert_eq!(chosen, Some(2));
        assert_eq!(checked, [1, 2]);
        assert_eq!(moves, [(Key::A, 9.2)]);
    }

    #[test]
    fn scan_respects_preference_and_walks_to_the_selected_pad() {
        use std::cell::Cell;
        for preferred in 1..=6u8 {
            for mask in 0..64u8 {
                let free = |slot: u8| mask & (1 << (slot - 1)) != 0;
                let expected = if free(preferred) {
                    Some(preferred)
                } else {
                    (1..=6).find(|&slot| free(slot))
                };
                let pad = Cell::new(1u8);
                let actual = scan_hives(
                    preferred,
                    |key, tiles| {
                        let steps = (tiles / 9.2).round() as u8;
                        assert!((tiles - f64::from(steps) * 9.2).abs() < 0.001);
                        match key {
                            Key::A => {
                                assert_eq!(steps, 1);
                                pad.set(pad.get() + 1);
                            }
                            Key::D => {
                                assert_eq!(pad.get(), preferred);
                                pad.set(pad.get() - steps);
                            }
                            _ => panic!("unexpected direction"),
                        }
                        assert!((1..=6).contains(&pad.get()));
                    },
                    |slot| {
                        assert_eq!(slot, pad.get());
                        free(slot)
                    },
                );
                assert_eq!(actual, expected);
                assert_eq!(pad.get(), expected.unwrap_or(6));
            }
        }
    }

    #[test]
    fn rechecks_an_earlier_slot_after_walking_back() {
        let mut prompts = [true, false, false, false].into_iter();
        let mut moves = Vec::new();
        assert_eq!(
            scan_hives(
                3,
                |key, tiles| moves.push((key, tiles)),
                |_| prompts.next().unwrap()
            ),
            None
        );
        assert_eq!(moves, [(Key::A, 9.2), (Key::A, 9.2), (Key::D, 18.4)]);
        assert_eq!(prompts.next(), None);
    }

    #[test]
    fn lower_claim_letters_need_both_words_and_a_blue_prompt() {
        let mut img = crate::roblox::CapturedImage {
            width: 480,
            height: 125,
            bgra: [195, 115, 60, 255].repeat(480 * 125),
        };
        assert!(!claim_strokes(&img));
        for (stems, expected) in [
            (&[165, 195, 207, 221, 233, 245, 260, 275][..], false),
            (&[300, 319, 331, 369][..], true),
        ] {
            for &x in stems {
                for y in 90..100 {
                    let i = (480 * y + x) * 4;
                    img.bgra[i..i + 3].fill(245);
                }
            }
            assert_eq!(claim_strokes(&img), expected);
        }
        img.bgra.fill(255);
        assert!(!claim_strokes(&img));
    }

    #[test]
    fn join_notice_needs_the_join_message_not_a_hive_or_resource_label() {
        assert!(join_notice("Honey You've joined Player Hive 004"));
        assert!(join_notice("You’ve joined Player"));
        assert!(join_notice("You joined Player"));
        for text in [
            "Claim Hive",
            "Make Honey",
            "You've earned Honey",
            "Player joined you",
            "",
        ] {
            assert!(!join_notice(text));
        }
    }

    #[test]
    fn friend_join_strip_uses_client_center_and_both_themes() {
        for (width, height) in [(1920, 1080), (1920, 1009), (1366, 768), (1364, 698)] {
            let w = width.min(480);
            let h = height.min(125);
            for color in [[61, 59, 57, 255], [48, 41, 39, 255], [48, 39, 39, 255]] {
                let mut img = crate::roblox::CapturedImage {
                    width: w,
                    height: h,
                    bgra: vec![0; (w * h * 4) as usize],
                };
                assert_eq!(join_banner_y(&img), None);
                for y in 21..25 {
                    for x in w / 2 - 50..w / 2 + 50 {
                        let i = ((y * w + x) * 4) as usize;
                        img.bgra[i..i + 4].copy_from_slice(&color);
                    }
                }
                assert_eq!(join_banner_y(&img), Some(24));
                img.bgra[((22 * w + w / 2) * 4) as usize] = 100;
                assert_eq!(join_banner_y(&img), None);
            }
        }
    }

    #[test]
    fn distinguishes_hive_prompts_from_resource_counters() {
        for text in [
            "Honey 1,000 Pollen 0/1,000",
            "Claim reward",
            "Honey Tokens",
            "",
        ] {
            assert_eq!(HivePrompt::from_text(text), HivePrompt::Other);
        }
        assert_eq!(
            HivePrompt::from_text("Honey 0 (E) Claim\nHive"),
            HivePrompt::Claim
        );
        for text in ["E Ciaim Hive", "Claim H1ve", "E C|aim a Hive", "Claim Hlve"] {
            assert_eq!(HivePrompt::from_text(text), HivePrompt::Claim);
        }
        for text in ["E Make Honey", "Stop Making Honey", "Convert Pollen"] {
            assert_eq!(HivePrompt::from_text(text), HivePrompt::Owned);
        }
    }

    #[test]
    fn parses_legacy_and_share_links() {
        let legacy = "https://www.roblox.com/games/1537690962/Bee-Swarm-Simulator?privateServerLinkCode=1234567890";
        assert_eq!(
            parse_server_target(legacy).launch_uri("deeplink"),
            "roblox://placeID=1537690962&linkcode=1234567890"
        );
        assert_eq!(parse_server_target(legacy).launch_uri("browser"), legacy);

        let share =
            "https://www.roblox.com/share?code=abcdef1234567890abcdef1234567890&type=Server";
        assert_eq!(
            parse_server_target(share).launch_uri("deeplink"),
            "roblox://navigation/share_links?code=abcdef1234567890abcdef1234567890&type=Server"
        );

        assert_eq!(
            parse_server_target("").launch_uri("deeplink"),
            "roblox://placeID=1537690962"
        );
    }
}
