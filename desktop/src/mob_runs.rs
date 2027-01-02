use super::{gathering, now_secs, say, ChallengeSettings, LogFn, RunEvent};
use crate::{
    input::{self, hyper_sleep, Key},
    ocr::{upscale_bgra, WinOcr},
    paths::{self, FieldId},
    roblox::{capture_game_frame, ocr_1080_region, CapturedImage, RobloxWindow},
};
use std::time::{Duration, Instant};

const WOLF_COOLDOWN: u64 = 3600;
const ROUTE: [Target; 4] = [Pine, Pineapple, Wolf, Scorpions];

#[derive(Clone, Copy, PartialEq, Debug)]
enum Target {
    Pine,
    Pineapple,
    Wolf,
    Scorpions,
}

use Target::*;

impl Target {
    fn field(self) -> FieldId {
        match self {
            Pine => FieldId::PineTree,
            Pineapple => FieldId::Pineapple,
            Wolf => FieldId::Pumpkin,
            Scorpions => FieldId::Rose,
        }
    }

    fn name(self) -> &'static str {
        match self {
            Pine | Pineapple => "Mantis",
            Wolf => "Werewolf",
            Scorpions => "Scorpion",
        }
    }
}

fn due(target: Target, before_r10: bool, wolf_due: u64, now: u64) -> bool {
    match target {
        Wolf => !(now < wolf_due && wolf_due - now <= WOLF_COOLDOWN),
        Scorpions => !before_r10,
        Pine | Pineapple => true,
    }
}

fn bar_pixel(p: &[u8]) -> bool {
    (p[1].abs_diff(231) <= 5 && p[2].abs_diff(31) <= 5 && p[0].abs_diff(68) <= 5)
        || (p[1].abs_diff(19) <= 5 && p[2].abs_diff(107) <= 5 && p[0].abs_diff(26) <= 5)
}

fn bars(frame: &CapturedImage) -> Vec<(usize, usize)> {
    let w = frame.width as usize;
    let h = frame.height as usize;
    let mut found: Vec<(usize, usize)> = Vec::new();
    for y in (h / 7..h * 6 / 7).step_by(2) {
        let left = w / 7;
        let row = &frame.bgra[(y * w + left) * 4..(y * w + w - left) * 4];
        let mut run = 0;
        for (x, pixel) in row.chunks_exact(4).enumerate() {
            run = if bar_pixel(pixel) { run + 1 } else { 0 };
            if run != 14 || y < 2 {
                continue;
            }
            let start = left + x - 13;
            if [1, 2].into_iter().all(|dy| {
                let i = ((y - dy) * w + start) * 4;
                frame.bgra[i..i + 56].chunks_exact(4).all(bar_pixel)
            }) && !found
                .iter()
                .any(|&(px, py)| py.abs_diff(y) <= 16 && px.abs_diff(start) < 90)
            {
                found.push((start, y - 2));
                if found.len() == 6 {
                    return found;
                }
            }
        }
    }
    found
}

fn enemy_label(ocr: &WinOcr, frame: &CapturedImage, x: usize, y: usize) -> String {
    let w = frame.width as usize;
    let (left, right, top) = (x.saturating_sub(80), (x + 120).min(w), y.saturating_sub(24));
    let mut pixels = Vec::new();
    for row in top..y {
        pixels.extend_from_slice(&frame.bgra[(row * w + left) * 4..(row * w + right) * 4]);
    }
    for p in pixels.chunks_exact_mut(4) {
        let low = p[0].min(p[1]).min(p[2]);
        let v = if p[0].max(p[1]).max(p[2]) - low < 42 {
            255 - low.saturating_sub(40).saturating_mul(2)
        } else {
            255
        };
        p[..3].fill(v);
    }
    pixels.resize(pixels.len() + 4 * (right - left) * 18, 255);
    let (buf, width, height) =
        upscale_bgra(&pixels, (right - left) as u32, (y - top + 18) as u32, 3);
    ocr.recognize_bgra(&buf, width, height)
        .map(|r| r.text.to_ascii_lowercase().replace(' ', ""))
        .unwrap_or_default()
}

#[derive(Clone, Copy, Debug, PartialEq)]
enum Sighting {
    Empty,
    Unknown,
    Target,
}

fn sighting(name: &str, label: &str) -> Sighting {
    if label.contains(&name.to_ascii_lowercase()) {
        Sighting::Target
    } else if [
        "mech", "squito", "beetle", "cogmower", "mantis", "werewolf", "scorpion",
    ]
    .iter()
    .any(|other| label.contains(other))
    {
        Sighting::Empty
    } else {
        Sighting::Unknown
    }
}

#[derive(Default)]
struct Encounter {
    seen: bool,
    identified: bool,
    empty: u8,
}

impl Encounter {
    fn observe(&mut self, sight: Option<Sighting>) -> bool {
        match sight {
            None => self.empty = 0,
            Some(Sighting::Empty) => self.empty += 1,
            Some(found) => {
                self.seen = true;
                self.identified |= found == Sighting::Target;
                self.empty = 0;
            }
        }
        self.empty >= if self.seen { 9 } else { 20 }
    }
}

fn wolf_notice(text: &str) -> bool {
    text.lines().any(|line| {
        let lower = line.to_ascii_lowercase();
        let words = lower.split_whitespace().collect::<Vec<_>>().join(" ");
        [
            "defeated werewolf",
            "defeated a werewolf",
            "killed werewolf",
            "killed a werewolf",
        ]
        .iter()
        .any(|phrase| words.contains(phrase))
    })
}

fn active(rbx: &RobloxWindow) -> bool {
    !input::stop_requested() && gathering::focused(rbx)
}

struct SpaceHold(bool);

impl SpaceHold {
    fn start() -> Self {
        input::key_down(Key::Space);
        Self(true)
    }
}

impl Drop for SpaceHold {
    fn drop(&mut self) {
        if self.0 {
            self.0 = false;
            input::key_up(Key::Space);
        }
    }
}

fn walk_pair(first: Key, second: Key, tiles: f64, speed: f64, proceed: impl Fn() -> bool) {
    input::key_down(first);
    input::key_down(second);
    input::walk_while(tiles, speed, proceed);
    input::key_up(second);
    input::key_up(first);
}

fn fight(ocr: &WinOcr, rbx: &RobloxWindow, target: Target, speed: f64) -> Option<Encounter> {
    let mut state = Encounter::default();
    let mut previous = None;
    let mut checked_notice = false;
    let start = Instant::now();
    if matches!(target, Pine | Pineapple) {
        walk_pair(Key::W, Key::A, 2.50, speed, || active(rbx));
        if !active(rbx) {
            return None;
        }
    }
    let _space = SpaceHold::start();
    while active(rbx) && start.elapsed() < Duration::from_secs(45) {
        let frame = capture_game_frame(rbx).ok().filter(|f| !f.is_black());
        let sight = frame
            .as_ref()
            .filter(|f| previous.as_ref() != Some(&f.bgra))
            .map(|f| {
                let mut result = Sighting::Empty;
                for (x, y) in bars(f) {
                    match sighting(target.name(), &enemy_label(ocr, f, x, y)) {
                        Sighting::Target => return Sighting::Target,
                        Sighting::Unknown => result = Sighting::Unknown,
                        Sighting::Empty => {}
                    }
                }
                result
            });
        if let Some(frame) = frame {
            previous = Some(frame.bgra);
        }
        if !active(rbx) {
            return None;
        }
        let was_seen = state.seen;
        let clear = state.observe(sight);
        if target == Wolf && !state.identified && state.empty >= 2 && (!checked_notice || clear) {
            checked_notice = true;
            state.identified = ocr_1080_region(ocr, rbx, 960, 540, 960, 540, 2)
                .is_ok_and(|r| r.lines.iter().any(|line| wolf_notice(&line.text)));
        }
        if clear {
            return Some(state);
        }
        if !active(rbx) {
            return None;
        }
        if !was_seen && state.seen {
            input::move_to_gather_position(rbx);
            if !active(rbx) {
                return None;
            }
            input::left_button(true);
        }
        hyper_sleep(160);
    }
    None
}

pub(super) fn clear(
    ocr: &WinOcr,
    rbx: &RobloxWindow,
    s: &ChallengeSettings,
    log: &LogFn,
    mut at_hive: bool,
    before_r10: bool,
) -> bool {
    let path = crate::config::config_path().with_file_name("werewolf-due.txt");
    let wolf_due = std::fs::read_to_string(&path)
        .ok()
        .and_then(|v| v.trim().parse().ok())
        .unwrap_or(0);
    for target in ROUTE {
        if !due(target, before_r10, wolf_due, now_secs()) {
            if target == Wolf {
                say(
                    log,
                    "INFO",
                    "Werewolf still on cooldown. Skipping Pumpkin Patch.",
                );
            }
            continue;
        }
        let field = target.field();
        let label = format!("{} in {}", target.name(), field.display_name());
        (s.event)(RunEvent::Pathing(format!("Checking {label}")));
        say(log, "INFO", format!("Checking {label}."));
        for attempt in 1..=2 {
            if !active(rbx) {
                return false;
            }
            let ready = at_hive || paths::reset_and_wait_hive(ocr, rbx, 7500);
            at_hive = false;
            let result = if ready
                && active(rbx)
                && paths::travel_to_field(ocr, rbx, field, s.movespeed, s.hive_slot)
                && active(rbx)
            {
                input::tap_key_times(Key::PageUp, 4, 25, 30);
                let encounter = fight(ocr, rbx, target, s.movespeed);
                input::left_button(false);
                encounter
            } else {
                None
            };
            if let Some(state) = result.filter(|_| active(rbx)) {
                if target == Wolf && state.identified {
                    let due = now_secs() + WOLF_COOLDOWN;
                    if let Err(e) = std::fs::write(&path, due.to_string()) {
                        say(log, "WARN", format!("Could not save Werewolf timer: {e}"));
                    } else {
                        say(
                            log,
                            "SUCCESS",
                            "Werewolf cleared. Set a 60-minute cooldown.",
                        );
                    }
                } else if target == Wolf && state.seen {
                    say(log, "WARN", "Health bars cleared, but the Werewolf was not confirmed. Leaving its timer unset.");
                } else if state.seen {
                    say(
                        log,
                        "INFO",
                        format!("Health bars cleared at {}.", field.display_name()),
                    );
                } else {
                    say(log, "INFO", format!("No active {label} detected."));
                }
                break;
            }
            at_hive = paths::resume_after_death(ocr, rbx);
            if !active(rbx) {
                return false;
            }
            if attempt == 2 {
                say(
                    log,
                    "ERROR",
                    format!("Could not verify {label} after two visits."),
                );
                return false;
            }
            say(log, "WARN", format!("Retrying {label} from the hive."));
        }
    }
    active(rbx)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_wolf_has_a_timer_and_rose_is_pre_run_only() {
        let route = |r10, timer| {
            ROUTE
                .into_iter()
                .filter(|&t| due(t, r10, timer, 1000))
                .collect::<Vec<_>>()
        };
        assert_eq!(route(false, 0), [Pine, Pineapple, Wolf, Scorpions]);
        assert_eq!(route(false, 4600), [Pine, Pineapple, Scorpions]);
        assert_eq!(route(true, 1001), [Pine, Pineapple]);
        assert_eq!(route(true, 1000), [Pine, Pineapple, Wolf]);
        assert_eq!(route(true, u64::MAX), [Pine, Pineapple, Wolf]);
    }

    #[test]
    fn unrelated_mobs_and_death_notices_do_not_confirm_wolf() {
        assert_eq!(sighting("Mantis", "mechsquito(lvl5)"), Sighting::Empty);
        assert_eq!(sighting("Werewolf", "mantis"), Sighting::Empty);
        assert_eq!(sighting("Werewolf", "werewolf(lvl7)"), Sighting::Target);
        assert!(!wolf_notice("You were defeated by a Werewolf!"));
        assert!(wolf_notice("You defeated a Werewolf!"));
        assert!(wolf_notice("Defeated Werewolf! (+5 Battle Points)"));
    }

    #[test]
    fn repeated_empty_frames_are_needed_after_misses_and_capture_gaps() {
        let mut state = Encounter::default();
        assert!(!state.observe(Some(Sighting::Unknown)));
        assert!(!state.identified);
        for interruption in [Some(Sighting::Target), None, Some(Sighting::Unknown)] {
            for _ in 0..8 {
                assert!(!state.observe(Some(Sighting::Empty)));
            }
            assert!(!state.observe(interruption));
        }
        assert!(state.identified);
        for _ in 0..8 {
            assert!(!state.observe(Some(Sighting::Empty)));
        }
        assert!(state.observe(Some(Sighting::Empty)));
    }

    #[test]
    fn native_health_bars_need_width_and_thickness() {
        for (width, height) in [(1920, 1080), (1920, 1009), (1366, 768)] {
            let mut frame = CapturedImage {
                width,
                height,
                bgra: vec![0; (width * height * 4) as usize],
            };
            for (row, len, thickness, color) in [
                (180, 32, 1, [68, 231, 31, 255]),
                (280, 5, 6, [26, 19, 107, 255]),
                (380, 20, 6, [68, 231, 31, 255]),
                (480, 28, 5, [26, 19, 107, 255]),
            ] {
                for y in row..row + thickness {
                    for x in 500..500 + len {
                        let start = (y * width as usize + x) * 4;
                        frame.bgra[start..start + 4].copy_from_slice(&color);
                    }
                }
            }
            for y in 450..456 {
                for x in 110..170 {
                    let i = (y * width as usize + x) * 4;
                    frame.bgra[i..i + 4].copy_from_slice(&[68, 231, 31, 255]);
                }
            }
            assert_eq!(bars(&frame).len(), 2);
        }
    }
}
