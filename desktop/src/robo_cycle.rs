#[path = "gathering.rs"]
pub(crate) mod gathering;
#[path = "mob_runs.rs"]
mod mob_runs;
#[path = "objectives.rs"]
mod objectives;
#[path = "quit.rs"]
mod quit;
pub(crate) use quit::active_round_open;
#[path = "robo_pass.rs"]
mod robo_pass;
#[path = "smart_drives.rs"]
pub(crate) mod smart_drives;
use crate::paths::FieldId;
use gathering::{Gathering, Pattern, Vision};
#[path = "round10.rs"]
mod round10;
#[path = "round_vision.rs"]
mod round_vision;
use crate::detector::YoloDetector;
use std::sync::Mutex;
use std::{
    collections::HashSet,
    time::{Duration, Instant, SystemTime, UNIX_EPOCH},
};

use crate::{
    cogmower_watch::{CogmowerWatch, LogFn},
    config::UpgradeRuleConfig,
    input::{self, click_client_careful, hyper_sleep, left_button, move_1080, tap_key, Key},
    ocr::WinOcr,
    paths::{
        goto_cannon_verified, goto_field, goto_ramp, reset_character, resume_after_death,
        robo_to_driveshop, to_robo_bear,
    },
    quests::{
        check_quest_completion, quest_text_looks_complete, read_and_evaluate_quests, HivePreset,
        QuestChoice,
    },
    rbc::{click_quest_choice, quest_label_to_fields_with_favorites, DriveToBuy, FavoriteFields},
    roblox::RobloxWindow,
    upgrades::{
        click_upgrade_card, locate_upgrade_lock, read_upgrades_screen, upgrades_screen_visible,
        UpgradeScreen,
    },
};

const MAX_DIGITAL_REROLLS: u32 = 60;

pub enum RunEvent {
    Hive(u8),
    Fields(Vec<FieldId>),
    GooField(Option<FieldId>),
    Drive(DriveToBuy),
    Round {
        round: u32,
        aim: u32,
    },
    Complete(u32),
    Cogs(u32),
    Pathing(String),
    QuestDetected {
        round: u32,
        quest_a: String,
        quest_b: String,
        rating_a: f32,
        rating_b: f32,
        picked: u8,
        has_goo: bool,
        chosen: String,
    },
    DigitalBeeFound(u32),
    DrivesStarted {
        round: u32,
        drive: DriveToBuy,
    },
    RbcFailed {
        round: u32,
        reason: String,
    },
    UnexpectedDeath {
        reason: String,
        image: Option<crate::roblox::CapturedImage>,
    },
    RoboPass(String),
    Rewards(crate::roblox::CapturedImage),
    PlantersSync,
    Summary(&'static str),
    Disconnected,
}

pub struct ChallengeSettings {
    pub planters: std::sync::Arc<std::sync::Mutex<crate::planters::config::PlantersState>>,
    pub reward_screenshots: std::sync::Arc<std::sync::atomic::AtomicBool>,
    pub event: std::sync::Arc<dyn Fn(RunEvent) + Send + Sync>,
    pub collect_pass: bool,
    pub buy_passes: bool,
    pub preset: HivePreset,
    pub favorites: FavoriteFields,
    pub aim_round: u32,
    pub drive: DriveToBuy,
    pub hive_slot: u8,
    pub movespeed: f64,
    pub hasty_bee_included: bool,
    pub quest_priorities: crate::quests::QuestPriorities,
    pub bee_priorities: std::collections::HashMap<String, i32>,
    pub gumdrops_slot: u8,
    pub kill_mobs_before_run: bool,
    pub reroll_r10_red: bool,
    pub use_r10_stingers: bool,
    pub stingers_slot: u8,
    pub r10_combat_overlay: bool,
    pub resume_round: u32,
    pub wait_between_rounds: u32,
    pub upgrade_rules: std::collections::HashMap<String, UpgradeRuleConfig>,
}

fn say(log: &LogFn, level: &str, msg: impl Into<String>) {
    log(level, msg.into());
}

fn current_minute() -> u32 {
    let secs = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0);
    ((secs / 60) % 60) as u32
}

impl ChallengeSettings {
    fn read_cards(
        &self,
        ocr: &WinOcr,
        rbx: &RobloxWindow,
        round: u32,
    ) -> Result<QuestChoice, String> {
        read_and_evaluate_quests(
            ocr,
            rbx,
            self.preset,
            round,
            current_minute(),
            &self.quest_priorities,
        )
    }
}

fn reset_to_cannon(ocr: &WinOcr, rbx: &RobloxWindow, s: &ChallengeSettings, at_hive: bool) -> bool {
    if !at_hive {
        reset_character();
        hyper_sleep(4200);
        input::tap_key_times(Key::O, 8, 25, 30);
    }
    if input::stop_requested() {
        return false;
    }
    goto_ramp(s.hive_slot, s.movespeed);
    goto_cannon_verified(ocr, rbx, s.movespeed, s.hive_slot) && !input::stop_requested()
}

fn wait_at_hive_seconds(
    s: &ChallengeSettings,
    log: &LogFn,
    at_hive: bool,
    seconds: u32,
    reason: &str,
) -> bool {
    if !at_hive {
        reset_character();
        hyper_sleep(4200);
        input::tap_key_times(Key::O, 8, 25, 30);
    }
    if input::stop_requested() {
        return false;
    }
    if seconds == 0 {
        return true;
    }
    say(
        log,
        "INFO",
        format!("Waiting {seconds} seconds at the hive {reason}."),
    );
    (s.event)(RunEvent::Pathing(format!(
        "Waiting at hive ({seconds}s)..."
    )));
    hyper_sleep(u64::from(seconds) * 1000);
    !input::stop_requested()
}

fn wait_at_hive_before_r10(s: &ChallengeSettings, log: &LogFn, at_hive: bool) -> bool {
    wait_at_hive_seconds(s, log, at_hive, 25, "before starting round 10")
}

fn reach_robo_bear(
    ocr: &WinOcr,
    rbx: &RobloxWindow,
    s: &ChallengeSettings,
    log: &LogFn,
    mut at_hive: bool,
) -> bool {
    loop {
        if try_reach_robo_bear(ocr, rbx, s, log, at_hive) {
            return true;
        }
        if !resume_after_death(ocr, rbx) {
            return false;
        }
        at_hive = true;
    }
}

fn try_reach_robo_bear(
    ocr: &WinOcr,
    rbx: &RobloxWindow,
    s: &ChallengeSettings,
    log: &LogFn,
    at_hive: bool,
) -> bool {
    say(
        log,
        "INFO",
        format!("Walking Hive Slot {} -> Ramp -> Red Cannon...", s.hive_slot),
    );
    if !reset_to_cannon(ocr, rbx, s, at_hive) {
        say(log, "ERROR", "Failed to reach Red Cannon.");
        return false;
    }
    (s.event)(RunEvent::Pathing("Traveling: Robo Bear".into()));
    say(log, "INFO", "Firing Red Cannon -> Robo Bear...");
    if !to_robo_bear(ocr, rbx, s.movespeed, s.hive_slot) {
        say(log, "ERROR", "Did not detect Robo Bear prompt.");
        return false;
    }
    tap_key(Key::E, 100);
    hyper_sleep(350);
    !input::stop_requested()
}

fn read_quests(
    ocr: &WinOcr,
    rbx: &RobloxWindow,
    s: &ChallengeSettings,
    round: u32,
    log: &LogFn,
) -> Option<QuestChoice> {
    let mut deadline = Instant::now() + Duration::from_secs(20);
    let mut retried_open_cards = false;
    let mut best = None;
    let mut best_rating = f32::NEG_INFINITY;
    let mut matching_reads = 0;
    let mut conversions = 0;
    let mut last_raw: Option<String> = None;
    let mut warned_unfocused = false;
    loop {
        if input::stop_requested() {
            return None;
        }
        if Instant::now() >= deadline {
            if best.is_some() || retried_open_cards || !crate::quests::quest_cards_visible(ocr, rbx)
            {
                break;
            }
            say(
                log,
                "WARN",
                "Quest cards are still open. Retrying OCR here.",
            );
            retried_open_cards = true;
            deadline = Instant::now() + Duration::from_secs(10);
        }
        if !warned_unfocused && !gathering::focused(rbx) {
            warned_unfocused = true;
            say(
                log,
                "WARN",
                "Roblox is not focused while reading quest cards. Using direct window capture.",
            );
        }
        if let Ok(choice) = s.read_cards(ocr, rbx, round) {
            if !choice.raw_text.trim().is_empty() {
                last_raw = Some(choice.raw_text.clone());
            }
            if quest_text_looks_complete(&choice.raw_text) {
                if choice.both_convert() {
                    conversions += 1;
                    if conversions >= 3 {
                        return Some(choice);
                    }
                    hyper_sleep(300);
                    continue;
                }
                conversions = 0;
                if choice.quest_a.label != "bad" && choice.quest_b.label != "bad" {
                    return Some(choice);
                }
                let rating = choice.quest_a.rating.max(choice.quest_b.rating);
                if rating > best_rating {
                    best_rating = rating;
                    best = Some(choice);
                    matching_reads = 1;
                } else if rating == best_rating {
                    matching_reads += 1;
                    if matching_reads >= 3 && rating >= 0.0 {
                        return best;
                    }
                }
            }
        }
        hyper_sleep(300);
    }
    if best.is_none() {
        if let Some(raw) = last_raw {
            let preview: String = raw
                .split_whitespace()
                .collect::<Vec<_>>()
                .join(" ")
                .chars()
                .take(240)
                .collect();
            say(log, "WARN", format!("Last quest OCR text: {preview}"));
        } else {
            say(log, "WARN", "Last quest OCR text was empty.");
        }
    }
    best
}

const REPEATED_CONVERSION: &str =
    "Ending this run because both quests still require Convert at Hive after a reroll.";
const NO_CONVERSION_REROLL: &str =
    "Ending this run because both quests require Convert at Hive and no reroll was available.";

#[derive(Debug, PartialEq)]
enum QuestAction {
    Pick,
    RollForRed,
    RollConversion,
    Finish,
}

fn quest_action(
    choice: &mut QuestChoice,
    preset: HivePreset,
    round: u32,
    prefer_red: bool,
    previous: Option<QuestAction>,
) -> QuestAction {
    if choice.both_convert() {
        if previous == Some(QuestAction::RollConversion) {
            QuestAction::Finish
        } else {
            QuestAction::RollConversion
        }
    } else if prefer_red && choice.prefer_r10_red(preset, round, previous.is_some()) {
        QuestAction::RollForRed
    } else {
        QuestAction::Pick
    }
}

fn choose_quest(
    ocr: &WinOcr,
    rbx: &RobloxWindow,
    s: &ChallengeSettings,
    round: u32,
    log: &LogFn,
) -> Option<(QuestChoice, Option<&'static str>)> {
    let mut previous = None;
    loop {
        let mut choice = read_quests(ocr, rbx, s, round, log)?;
        let action = quest_action(&mut choice, s.preset, round, s.reroll_r10_red, previous);
        match action {
            QuestAction::Pick => return Some((choice, None)),
            QuestAction::Finish => return Some((choice, Some(REPEATED_CONVERSION))),
            _ => {}
        }
        let mandatory = action == QuestAction::RollConversion;
        let mut button = None;
        for _ in 0..if mandatory { 5 } else { 1 } {
            if input::stop_requested() || !gathering::focused(rbx) {
                return None;
            }
            button = crate::upgrades::locate_modal_buttons(ocr, rbx).reroll;
            if button.is_some() {
                break;
            }
            hyper_sleep(250);
        }
        let Some((x, y)) = button else {
            if mandatory {
                return Some((choice, Some(NO_CONVERSION_REROLL)));
            }
            say(
                log,
                "WARN",
                "R10: reroll button not found. Using quest priorities.",
            );
            return Some((choice, None));
        };
        if input::stop_requested() || !gathering::focused(rbx) {
            return None;
        }
        say(
            log,
            "INFO",
            if mandatory {
                "Both quests require Convert at Hive. Rerolling once."
            } else {
                "R10: rerolling blue and white offers once for red pollen."
            },
        );
        click_client_careful(rbx, x, y);
        move_1080(rbx, 1460, 340);
        hyper_sleep(1000);
        previous = Some(action);
    }
}

fn wait_for_bee_cards(
    ocr: &WinOcr,
    rbx: &RobloxWindow,
    s: &ChallengeSettings,
    timeout: Duration,
) -> bool {
    let deadline = Instant::now() + timeout;
    while Instant::now() < deadline {
        if input::stop_requested() {
            return false;
        }
        if crate::rbc::read_bee_deal(ocr, rbx, s.preset, &s.bee_priorities)
            .is_ok_and(|deal| deal.visible())
        {
            return true;
        }
        hyper_sleep(120);
    }
    false
}

type DealSignature = [Option<&'static str>; 3];

fn changed_deal(before: DealSignature, after: DealSignature) -> bool {
    !before.contains(&None) && !after.contains(&None) && before != after
}

fn bee_pick_rows(deal: DealSignature, id: &str, roll: u32) -> Vec<usize> {
    let mut rows: Vec<_> = (0..deal.len()).filter(|&i| deal[i] == Some(id)).collect();
    if rows.len() > 1 {
        let start = roll as usize % rows.len();
        rows.rotate_left(start);
    }
    rows
}

fn can_retry_bee(
    before: DealSignature,
    previous: Option<DealSignature>,
    current: DealSignature,
    last: bool,
    active: Option<u32>,
    now: Option<u32>,
) -> bool {
    let interchangeable = before.iter().all(|id| *id == before[0]);
    previous == Some(before)
        && current == before
        && !current.contains(&None)
        && active
            .zip(now)
            .map_or(last || interchangeable, |(a, b)| a == b)
}

fn active_bee_count(text: &str) -> Option<u32> {
    let compact: String = text
        .to_ascii_lowercase()
        .chars()
        .filter(|c| !c.is_whitespace())
        .collect();
    let (_, count) = compact.split_once("activebees(")?;
    count.split_once(')')?.0.parse().ok()
}

fn read_active_bees(ocr: &WinOcr, rbx: &RobloxWindow) -> Option<u32> {
    let result = crate::roblox::ocr_1080_region(ocr, rbx, 410, 225, 325, 225, 2).ok()?;
    active_bee_count(&result.text)
}

fn gained_one_bee(active: Option<u32>, now: Option<u32>) -> bool {
    active
        .zip(now)
        .is_some_and(|(a, b)| a.checked_add(1) == Some(b))
}

fn advanced_pick(
    before: DealSignature,
    after: DealSignature,
    active: Option<u32>,
    now: Option<u32>,
) -> bool {
    changed_deal(before, after)
        || (before == after && !after.contains(&None) && gained_one_bee(active, now))
}

fn pick_bees(
    ocr: &WinOcr,
    rbx: &RobloxWindow,
    s: &ChallengeSettings,
    round: u32,
    count: u32,
    digital: &mut bool,
    hasty: &mut bool,
    final_deal: bool,
    log: &LogFn,
) -> bool {
    let scan = || crate::rbc::read_bee_deal(ocr, rbx, s.preset, &s.bee_priorities).ok();
    let mut confirmed_next = None;
    for pick in 0..count {
        let mut seek = final_deal && !*digital;
        let mut last_reroll = None;
        let mut stale_rerolls = 0;
        let mut rerolls = 0;
        let mut last_scan = None;
        let mut reads = 0;
        let (card, before, mut remaining) = loop {
            if input::stop_requested() {
                return false;
            }
            reads += 1;
            if reads > 18 {
                say(
                    log,
                    "WARN",
                    format!("Could not confirm three stable bee choices. Last read: {last_scan:?}"),
                );
                return false;
            }
            if reads > 1 {
                hyper_sleep(100);
            }
            let cached = confirmed_next.take();
            let already_stable = cached.is_some();
            let Some(deal) = cached
                .or_else(scan)
                .filter(|d| d.visible() && !d.signature().contains(&None))
            else {
                if !seek && reads % 3 == 0 && upgrades_screen_visible(ocr, rbx) {
                    say(log, "INFO", "Bee picker already advanced to upgrades.");
                    return true;
                }
                last_scan = None;
                continue;
            };
            let sig = deal.signature();
            if last_scan.replace(sig) != Some(sig) && !already_stable {
                continue;
            }
            if let Some(best) = deal.best(seek) {
                let mut rows =
                    bee_pick_rows(sig, best.id, getrandom::u32().unwrap_or_default()).into_iter();
                let row = rows.next().expect("best bee is in the deal");
                let card = deal.cards[row].as_ref().unwrap();
                let options = deal
                    .cards
                    .iter()
                    .flatten()
                    .map(|c| format!("{} {}", c.id, c.weight))
                    .collect::<Vec<_>>()
                    .join(", ");
                say(
                    log,
                    "INFO",
                    format!(
                        "Bee priorities (top to bottom): {options}. Picking {} in row {}.",
                        card.id,
                        row + 1
                    ),
                );
                break (card.clone(), sig, rows);
            }
            if !seek {
                continue;
            }
            if last_reroll.is_some_and(|prior| !changed_deal(prior, sig)) {
                stale_rerolls += 1;
                if stale_rerolls >= 2 {
                    say(
                        log,
                        "WARN",
                        "Reroll did not change the bee deal (likely out of Cogs). Picking the best available bee.",
                    );
                    seek = false;
                    confirmed_next = Some(deal);
                    reads = 0;
                }
                continue;
            }
            stale_rerolls = 0;
            if rerolls >= MAX_DIGITAL_REROLLS {
                say(
                    log,
                    "WARN",
                    "Digital Bee reroll limit reached. Picking the best available bee.",
                );
                seek = false;
                confirmed_next = Some(deal);
                reads = 0;
                continue;
            }
            let buttons = crate::upgrades::locate_modal_buttons(ocr, rbx);
            let Some((x, y)) = buttons.reroll.filter(|_| buttons.start_round.is_none()) else {
                stale_rerolls += 1;
                if stale_rerolls >= 2 {
                    say(
                        log,
                        "WARN",
                        "Reroll button unavailable (likely out of Cogs). Picking the best available bee.",
                    );
                    seek = false;
                    confirmed_next = Some(deal);
                    reads = 0;
                }
                continue;
            };
            click_client_careful(rbx, x, y);
            last_reroll = Some(sig);
            last_scan = None;
            rerolls += 1;
            reads = 0;
            hyper_sleep(800);
        };
        let last = pick + 1 == count;
        let duplicates = remaining.len() > 0;
        let active = if last && !duplicates {
            None
        } else {
            read_active_bees(ocr, rbx)
        };
        if input::stop_requested() {
            return false;
        }
        let click_row = |(x, y)| {
            click_client_careful(rbx, x, y);
            move_1080(rbx, 1460, 340);
            hyper_sleep(250);
        };
        click_row(card.point);
        let mut verified = false;
        let mut prev = None;
        let mut count_confirmed = false;
        let mut saw_increase = false;
        let mut attempt = 0;
        while attempt < 14 {
            if input::stop_requested() {
                return false;
            }
            if (last || attempt % 2 == 1)
                && (upgrades_screen_visible(ocr, rbx)
                    || read_upgrades_screen(ocr, rbx)
                        .is_some_and(|screen| !screen.offers.is_empty()))
            {
                if !last {
                    say(
                        log,
                        "INFO",
                        "Upgrades appeared before the expected pick count.",
                    );
                    *digital |= card.id == "digital";
                    if card.id == "digital" {
                        (s.event)(RunEvent::DigitalBeeFound(round));
                    }
                    if card.id == "hasty" && !*hasty {
                        *hasty = true;
                        if s.hasty_bee_included {
                            say(
                                log,
                                "INFO",
                                format!(
                                    "Hasty Bee picked - using {:.2} base speed for remaining rounds.",
                                    s.movespeed
                                ),
                            );
                        }
                    }
                    return true;
                }
                verified = true;
                break;
            }
            if let Some(deal) = scan().filter(|d| d.visible()) {
                count_confirmed = false;
                let sig = deal.signature();
                let stable = prev == Some(sig);
                let now = if stable && sig == before && active.is_some() && attempt >= 3 {
                    read_active_bees(ocr, rbx)
                } else {
                    None
                };
                saw_increase |= gained_one_bee(active, now);
                if stable
                    && !last
                    && advanced_pick(before, sig, active, now)
                    && (card.id != "digital" || deal.best(true).is_none())
                {
                    confirmed_next = Some(deal);
                    verified = true;
                    break;
                }
                if attempt >= 11
                    && !saw_increase
                    && can_retry_bee(before, prev, sig, last, active, now)
                {
                    if let Some(row) = remaining.next() {
                        if input::stop_requested() {
                            return false;
                        }
                        say(
                            log,
                            "WARN",
                            format!(
                                "Bee picker unchanged. Retrying {} in row {}.",
                                card.id,
                                row + 1
                            ),
                        );
                        click_row(deal.cards[row].as_ref().unwrap().point);
                        attempt = 0;
                        prev = None;
                        continue;
                    }
                }
                prev = Some(sig);
            } else {
                prev = None;
                if last && duplicates && active.is_some() && attempt >= 3 {
                    let gained = gained_one_bee(active, read_active_bees(ocr, rbx));
                    saw_increase |= gained;
                    if gained && count_confirmed {
                        say(log, "INFO", "Final bee confirmed by Active Bees count.");
                        verified = true;
                        break;
                    }
                    count_confirmed = gained;
                }
            }
            attempt += 1;
            hyper_sleep(120);
        }
        if !verified {
            for _ in 0..3 {
                if input::stop_requested() {
                    return false;
                }
                if upgrades_screen_visible(ocr, rbx)
                    || read_upgrades_screen(ocr, rbx)
                        .is_some_and(|screen| !screen.offers.is_empty())
                {
                    say(
                        log,
                        "INFO",
                        format!(
                            "Confirmed {} selection via Upgrades tab transition.",
                            card.id
                        ),
                    );
                    verified = true;
                    break;
                }
                hyper_sleep(350);
            }
        }
        if !verified {
            say(
                log,
                "ERROR",
                format!(
                    "Could not verify {} selection. Stopped to avoid a duplicate click.",
                    card.id
                ),
            );
            return false;
        }
        *digital |= card.id == "digital";
        if card.id == "digital" {
            (s.event)(RunEvent::DigitalBeeFound(round));
        }
        if card.id == "hasty" && !*hasty {
            *hasty = true;
            if s.hasty_bee_included {
                say(
                    log,
                    "INFO",
                    format!(
                        "Hasty Bee picked - using {:.2} base speed for remaining rounds.",
                        s.movespeed
                    ),
                );
            }
        }
        say(
            log,
            "SUCCESS",
            format!("Selected {} ({}/{count}).", card.id, pick + 1),
        );
    }
    true
}

pub fn run_alt(
    ocr: &WinOcr,
    rbx: &RobloxWindow,
    detector: Option<&Mutex<YoloDetector>>,
    field: crate::paths::FieldId,
    shape: Pattern,
    slot: u8,
    speed: f64,
    log: &LogFn,
    gumdrops: &dyn Fn() -> Option<u8>,
    on_arrival: impl FnOnce(),
) -> bool {
    say(log, "INFO", format!("Alt traveling to {field:?}."));
    if input::stop_requested() {
        return false;
    }
    if !goto_field(ocr, rbx, field, speed, slot) {
        return false;
    }
    if input::stop_requested() {
        return false;
    }
    input::move_to_gather_position(rbx);
    if input::stop_requested() {
        return false;
    }
    on_arrival();
    say(log, "INFO", format!("Alt gathering in {field:?}."));
    Vision::pattern_only(shape, detector, rbx, |vision| {
        let mut gathering = Gathering {
            shape,
            vision,
            finished: &|| false,
            window: rbx,
            speed,
            gumdrops,
            next_drop: Instant::now(),
            log,
        };
        left_button(true);
        while !input::stop_requested() && gathering::focused(rbx) {
            gathering.pattern();
        }
        left_button(false);
    });
    false
}

fn round_complete(ocr: &WinOcr, rbx: &RobloxWindow) -> bool {
    if input::stop_requested() || !check_quest_completion(ocr, rbx).is_complete {
        return false;
    }
    hyper_sleep(300);
    !input::stop_requested() && check_quest_completion(ocr, rbx).is_complete
}

const INACTIVE_HONEY_LIMIT: u32 = 15;
const FIELD_RETRIES: u32 = 2;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum SweepOutcome {
    FieldComplete,
    InactiveHoney,
    SprinklerLost,
    Stopped,
}

fn field_signal(
    progress: &objectives::Progress,
    field: FieldId,
    inactive: bool,
) -> Option<SweepOutcome> {
    if progress.failed.load(std::sync::atomic::Ordering::Acquire) {
        Some(SweepOutcome::Stopped)
    } else if progress.can_leave(field) {
        Some(SweepOutcome::FieldComplete)
    } else if inactive {
        Some(SweepOutcome::InactiveHoney)
    } else {
        None
    }
}

fn wait_for_focus(rbx: &RobloxWindow, log: &LogFn, stop_gather: &dyn Fn() -> bool) -> bool {
    let alive = || unsafe {
        windows::Win32::UI::WindowsAndMessaging::IsWindow(windows::Win32::Foundation::HWND(
            rbx.hwnd as *mut _,
        ))
        .as_bool()
    };
    say(
        log,
        "WARN",
        "Roblox lost focus while gathering. Waiting to resume...",
    );
    while !input::stop_requested() && !stop_gather() && alive() {
        if gathering::focused(rbx) {
            say(log, "INFO", "Roblox regained focus. Resuming gathering.");
            return true;
        }
        hyper_sleep(150);
    }
    false
}

fn sweep_field(
    field: FieldId,
    shape: Pattern,
    progress: &objectives::Progress,
    rbx: &RobloxWindow,
    watch: &CogmowerWatch,
    settings: &ChallengeSettings,
    can_retry_field: bool,
    log: &LogFn,
) -> SweepOutcome {
    use std::sync::atomic::{AtomicBool, Ordering};
    let inactive = AtomicBool::new(false);
    let sweep_done = AtomicBool::new(false);
    let mut sprinkler_lost = false;
    input::move_to_gather_position(rbx);
    let current_signal = || field_signal(progress, field, inactive.load(Ordering::Acquire));
    let stop_gather = || current_signal().is_some();
    progress.gathering.store(true, Ordering::Release);
    std::thread::scope(|scope| {
        let honey_worker = can_retry_field.then(|| {
            scope.spawn(|| {
                let mut inactive_secs = 0u32;
                while !sweep_done.load(Ordering::Acquire) && !input::stop_requested() {
                    std::thread::park_timeout(Duration::from_secs(1));
                    if sweep_done.load(Ordering::Acquire) || input::stop_requested() {
                        break;
                    }
                    if input::is_paused() || !gathering::focused(rbx) {
                        inactive_secs = 0;
                        continue;
                    }
                    if crate::input::hud::active_honey(rbx) {
                        inactive_secs = 0;
                    } else {
                        inactive_secs += 1;
                        if inactive_secs >= INACTIVE_HONEY_LIMIT {
                            inactive.store(true, Ordering::Release);
                            break;
                        }
                    }
                }
            })
        });
        Vision::during(shape, watch.detector.as_deref(), rbx, |vision| {
            let syncing = std::cell::Cell::new(false);
            let gumdrops = || {
                let active = progress.needs_goo()
                    && !input::is_paused()
                    && !input::stop_requested()
                    && gathering::focused(rbx);
                if syncing.replace(active) != active {
                    (settings.event)(RunEvent::GooField(active.then_some(field)));
                }
                active.then_some(settings.gumdrops_slot)
            };
            let mut gathering = Gathering {
                shape,
                vision,
                finished: &stop_gather,
                window: rbx,
                speed: settings.movespeed,
                gumdrops: &gumdrops,
                next_drop: Instant::now(),
                log,
            };
            left_button(true);
            while !input::stop_requested() && !stop_gather() {
                if !gathering::focused(rbx) {
                    left_button(false);
                    input::release_all_keys();
                    if !wait_for_focus(rbx, log, &stop_gather) {
                        break;
                    }
                    input::move_to_gather_position(rbx);
                    left_button(true);
                    continue;
                }
                gathering.pattern();
                if can_retry_field && gathering::focused(rbx) && vision.needs_field_retry() {
                    sprinkler_lost = true;
                    break;
                }
            }
            left_button(false);
            if syncing.get() {
                (settings.event)(RunEvent::GooField(None));
            }
        });
        sweep_done.store(true, Ordering::Release);
        if let Some(worker) = honey_worker {
            worker.thread().unpark();
            let _ = worker.join();
        }
    });
    progress.gathering.store(false, Ordering::Release);
    if input::stop_requested() {
        return SweepOutcome::Stopped;
    }
    if let Some(outcome) = current_signal() {
        if outcome == SweepOutcome::InactiveHoney {
            say(
                log,
                "WARN",
                format!("Inactive Honey detected in {field:?} (no honey gained for {INACTIVE_HONEY_LIMIT}s)."),
            );
        }
        return outcome;
    }
    if sprinkler_lost {
        say(
            log,
            "WARN",
            format!("Still missing the sprinkler in {field:?} after search and stationary checks."),
        );
        return SweepOutcome::SprinklerLost;
    }
    let alive = unsafe {
        windows::Win32::UI::WindowsAndMessaging::IsWindow(windows::Win32::Foundation::HWND(
            rbx.hwnd as *mut _,
        ))
        .as_bool()
    };
    if !alive {
        say(log, "WARN", "Roblox window closed while gathering.");
    } else if !gathering::focused(rbx) {
        say(log, "WARN", "Roblox lost focus while gathering.");
    }
    SweepOutcome::Stopped
}

const MAX_FIELD_HOPS: usize = 2;

fn hops_within_limit(from: FieldId, to: FieldId) -> Option<Vec<FieldId>> {
    let hops = crate::paths::shortest_hops(from, to)?;
    (!hops.is_empty() && hops.len() <= MAX_FIELD_HOPS).then_some(hops)
}

fn order_fields_from_rose(mut fields: Vec<FieldId>) -> Vec<FieldId> {
    let mut ordered = Vec::with_capacity(fields.len());
    let mut anchor = FieldId::Rose;
    while !fields.is_empty() {
        let best = fields
            .iter()
            .enumerate()
            .min_by_key(|&(idx, &f)| {
                let dist = if f == anchor {
                    0
                } else {
                    crate::paths::shortest_hops(anchor, f).map_or(usize::MAX, |h| h.len())
                };
                (dist, idx)
            })
            .map(|(idx, _)| idx)
            .unwrap();
        let next = fields.remove(best);
        ordered.push(next);
        anchor = next;
    }
    ordered
}

fn quest_fields_with_favorites(
    label: &str,
    preset: HivePreset,
    favorites: FavoriteFields,
) -> Vec<FieldId> {
    order_fields_from_rose(quest_label_to_fields_with_favorites(
        label, preset, favorites,
    ))
}

#[allow(dead_code)]
fn quest_fields(label: &str, preset: HivePreset) -> Vec<FieldId> {
    quest_fields_with_favorites(label, preset, FavoriteFields::default())
}

#[derive(Clone, Copy)]
enum GatherStart<'a> {
    RoboBear(&'a str),
    BeforeMowers(&'a str),
}

impl GatherStart<'_> {
    fn route(self, preset: HivePreset, favorites: FavoriteFields) -> (Vec<FieldId>, bool) {
        match self {
            Self::RoboBear(label) => {
                let fields = quest_fields_with_favorites(label, preset, favorites);
                let rose_shortcut = fields.first() == Some(&FieldId::Rose);
                (fields, rose_shortcut)
            }
            Self::BeforeMowers(label) => {
                let fields = match label {
                    "blue" | "white" => quest_fields_with_favorites(label, preset, favorites),
                    _ => vec![FieldId::Rose],
                };
                let direct = fields.first() == Some(&FieldId::Rose);
                (fields, direct)
            }
        }
    }
}

pub(crate) fn rose_to_robo(movespeed: f64) {
    use crate::input::{key_down, key_up, rot_right, walk};
    let jump_walk = |tiles: f64| {
        key_down(Key::Space);
        walk(tiles, &[Key::W], movespeed);
        key_up(Key::Space);
    };
    walk(32.96, &[Key::A, Key::S], movespeed);
    rot_right(2);
    walk(9.34, &[Key::W, Key::A], movespeed);
    walk(26.26, &[Key::W], movespeed);
    jump_walk(1.43);
    walk(6.27, &[Key::W], movespeed);
    jump_walk(1.50);
    walk(6.31, &[Key::W], movespeed);
    jump_walk(1.08);
    walk(11.14, &[Key::W], movespeed);
    walk(5.21, &[Key::S], movespeed);
}

fn robo_prompt_after_walk(ocr: &WinOcr, rbx: &RobloxWindow) -> bool {
    crate::paths::interaction_frame(rbx) && !crate::paths::is_on_hive(ocr, rbx)
}

fn try_rose_to_robo(
    ocr: &WinOcr,
    rbx: &RobloxWindow,
    watch: &CogmowerWatch,
    s: &ChallengeSettings,
    round: u32,
    log: &LogFn,
) -> bool {
    say(
        log,
        "INFO",
        "Round ended in Rose. Aligning to sprinkler for direct return to Robo Bear.",
    );
    let aligned = Vision::during(
        Pattern::for_round(round),
        watch.detector.as_deref(),
        rbx,
        |vision| vision.align(rbx, s.movespeed, log, &|| false),
    );
    if !aligned || input::stop_requested() || !gathering::focused(rbx) {
        return false;
    }
    (s.event)(RunEvent::Pathing("Traveling: Rose -> Robo Bear".into()));
    say(log, "INFO", "Walking Rose -> Robo Bear...");
    rose_to_robo(s.movespeed);
    if input::stop_requested() || !gathering::focused(rbx) {
        return false;
    }
    for attempt in 0..3 {
        if attempt > 0 {
            hyper_sleep(80);
        }
        if input::stop_requested() {
            return false;
        }
        if robo_prompt_after_walk(ocr, rbx) {
            tap_key(Key::E, 100);
            hyper_sleep(350);
            return !input::stop_requested();
        }
    }
    false
}

fn rose_via_hops(field: FieldId) -> Option<Vec<FieldId>> {
    hops_within_limit(FieldId::Rose, field)
}

fn follow_hop_chain(
    rbx: &RobloxWindow,
    speed: f64,
    mut from: FieldId,
    mut turns: u32,
    hops: &[FieldId],
    log: &LogFn,
) -> Option<u32> {
    for &next in hops {
        let trip = crate::paths::field_hop(from, next)?;
        say(log, "INFO", format!("Hopping from {from:?} to {next:?}."));
        if trip.follow(rbx, speed).is_err() || input::stop_requested() {
            return None;
        }
        turns = (turns + trip.turns()) % 8;
        from = next;
    }
    Some(turns)
}

fn gather_quest(
    round: u32,
    progress: &objectives::Progress,
    ocr: &WinOcr,
    rbx: &RobloxWindow,
    watch: &CogmowerWatch,
    s: &ChallengeSettings,
    start: GatherStart<'_>,
    last_field: &mut Option<FieldId>,
    log: &LogFn,
) -> bool {
    let (fields, rose_shortcut) = start.route(s.preset, s.favorites);
    if fields.is_empty() {
        say(log, "WARN", "No gathering field mapped for this quest.");
        return false;
    }
    if matches!(start, GatherStart::BeforeMowers(_)) {
        say(
            log,
            "INFO",
            format!(
                "R10: Gathering before Cogmowers in {}.",
                fields[0].display_name()
            ),
        );
        (s.event)(RunEvent::Fields(fields.clone()));
    }
    let mut previous = None;
    for (index, &field) in fields.iter().enumerate() {
        if input::stop_requested() {
            return false;
        }
        if progress.can_leave(field) {
            say(
                log,
                "INFO",
                format!("Skipping {field:?}, already complete."),
            );
            continue;
        }
        if index > 0 {
            say(log, "INFO", format!("Switching to {field:?}."));
        }
        (s.event)(RunEvent::Pathing(format!(
            "Traveling: {}",
            field.display_name()
        )));
        let mut direct = index == 0 && rose_shortcut;
        let mut via_rose =
            if index == 0 && !rose_shortcut && matches!(start, GatherStart::RoboBear(_)) {
                rose_via_hops(field)
            } else {
                None
            };
        let mut field_retries = 0u32;
        let mut hop = previous.take().and_then(|(from, heading)| {
            let hops = hops_within_limit(from, field)?;
            let aligned = Vision::during(
                Pattern::for_round(round),
                watch.detector.as_deref(),
                rbx,
                |vision| vision.align(rbx, s.movespeed, log, &|| progress.can_leave(field)),
            );
            aligned.then_some((from, heading, hops))
        });
        if input::stop_requested() || !gathering::focused(rbx) {
            return false;
        }
        if progress.can_leave(field) {
            continue;
        }
        if !direct
            && via_rose.is_none()
            && hop.is_none()
            && !crate::paths::reset_and_wait_hive(ocr, rbx, 7500)
        {
            say(
                log,
                "WARN",
                format!("Hive prompt not confirmed before travel to {field:?}."),
            );
            return false;
        }
        loop {
            if progress.can_leave(field) {
                break;
            }
            let mut heading = crate::paths::field_heading(field);
            let arrived = if let Some((from, yaw, hops)) = hop.take() {
                say(
                    log,
                    "INFO",
                    format!("Taking the direct route from {from:?} to {field:?}."),
                );
                match follow_hop_chain(rbx, s.movespeed, from, yaw, &hops, log) {
                    Some(turns) => {
                        heading = turns;
                        crate::paths::deploy_sprinkler();
                        !input::stop_requested()
                    }
                    None => false,
                }
            } else if std::mem::take(&mut direct) {
                heading = crate::paths::field_routes::find("robotorose")
                    .unwrap()
                    .turns();
                say(
                    log,
                    "INFO",
                    "Taking the direct route from Robo Bear to Rose.",
                );
                crate::paths::robo_to_rose(rbx, s.movespeed)
            } else if let Some(hops) = via_rose.take() {
                say(
                    log,
                    "INFO",
                    format!("Taking the direct route from Robo Bear via Rose to {field:?}."),
                );
                let start_ok = crate::paths::field_routes::find("robotorose")
                    .unwrap()
                    .follow(rbx, s.movespeed)
                    .is_ok()
                    && !input::stop_requested();
                let start_turns = crate::paths::field_routes::find("robotorose")
                    .unwrap()
                    .turns();
                match start_ok
                    .then(|| {
                        follow_hop_chain(rbx, s.movespeed, FieldId::Rose, start_turns, &hops, log)
                    })
                    .flatten()
                {
                    Some(turns) => {
                        heading = turns;
                        crate::paths::deploy_sprinkler();
                        !input::stop_requested()
                    }
                    None => false,
                }
            } else {
                goto_field(ocr, rbx, field, s.movespeed, s.hive_slot)
            };
            if !arrived {
                *last_field = None;
                if resume_after_death(ocr, rbx) {
                    continue;
                }
                say(
                    log,
                    "WARN",
                    format!("Travel to {field:?} interrupted or cannon prompt missing."),
                );
                return false;
            }
            *last_field = Some(field);
            hyper_sleep(400);
            if progress.can_leave(field) {
                break;
            }
            say(
                log,
                "INFO",
                format!("Gathering {field:?} ({:?})", Pattern::for_round(round)),
            );
            let outcome = sweep_field(
                field,
                Pattern::for_round(round),
                progress,
                rbx,
                watch,
                s,
                field_retries < FIELD_RETRIES,
                log,
            );
            match outcome {
                SweepOutcome::FieldComplete => {
                    previous = Some((field, heading));
                    break;
                }
                SweepOutcome::InactiveHoney | SweepOutcome::SprinklerLost => {
                    if progress.can_leave(field) {
                        break;
                    }
                    if input::stop_requested() {
                        if !resume_after_death(ocr, rbx) {
                            return false;
                        }
                        *last_field = None;
                        say(log, "INFO", format!("Respawned. Returning to {field:?}."));
                        continue;
                    }
                    *last_field = None;
                    field_retries += 1;
                    say(
                        log,
                        "INFO",
                        format!("Resetting to retry {field:?} ({field_retries}/{FIELD_RETRIES})."),
                    );
                    if !crate::paths::reset_and_wait_hive(ocr, rbx, 7500) {
                        say(
                            log,
                            "WARN",
                            format!("Hive prompt not confirmed while retrying {field:?}."),
                        );
                        return false;
                    }
                }
                SweepOutcome::Stopped => {
                    if !resume_after_death(ocr, rbx) {
                        return false;
                    }
                    *last_field = None;
                    say(log, "INFO", format!("Respawned. Returning to {field:?}."));
                }
            }
        }
        if input::stop_requested() {
            return false;
        }
    }
    if matches!(start, GatherStart::BeforeMowers(_)) && progress.finished(fields[0]) {
        let at = previous.and_then(|(field, _heading)| {
            let aligned = Vision::during(
                Pattern::for_round(round),
                watch.detector.as_deref(),
                rbx,
                |v| v.align(rbx, s.movespeed, log, &|| progress.mowers_complete()),
            );
            if !aligned || input::stop_requested() {
                return None;
            }
            Some(field)
        });
        return !matches!(
            round10::run(at, ocr, rbx, watch, s, progress, log),
            round10::Outcome::Stopped
        );
    }
    if fields.iter().all(|&field| progress.finished(field)) {
        say(
            log,
            "INFO",
            "All field objectives complete. Waiting for Rewards.",
        );
        let deadline = Instant::now() + Duration::from_secs(8);
        while Instant::now() < deadline && !input::stop_requested() {
            if round_complete(ocr, rbx) {
                return true;
            }
            hyper_sleep(250);
        }
        if !input::stop_requested() {
            say(
                log,
                "WARN",
                "Round end still unconfirmed after all field objectives.",
            );
        }
    }
    false
}

fn screen_signature(
    scr: &UpgradeScreen,
) -> (
    Option<u32>,
    Vec<(String, Option<u32>, Option<u32>, Option<u32>)>,
) {
    (
        scr.cogs,
        scr.offers
            .iter()
            .map(|o| (o.id.clone(), o.cost, o.level, o.max_level))
            .collect(),
    )
}

fn purchase_changed(
    before: &(
        Option<u32>,
        Vec<(String, Option<u32>, Option<u32>, Option<u32>)>,
    ),
    after: &(
        Option<u32>,
        Vec<(String, Option<u32>, Option<u32>, Option<u32>)>,
    ),
) -> bool {
    if matches!((before.0, after.0), (Some(a), Some(b)) if b < a) {
        return true;
    }
    before.1.len() == 3
        && after.1.len() == 3
        && before
            .1
            .iter()
            .zip(&after.1)
            .any(|(a, b)| a.0 != b.0 || matches!((a.2, b.2), (Some(x), Some(y)) if y > x))
}

fn read_upgrades_screen_retry(
    ocr: &WinOcr,
    rbx: &RobloxWindow,
    attempts: usize,
) -> Option<UpgradeScreen> {
    for attempt in 0..attempts {
        if input::stop_requested() {
            return None;
        }
        if let Some(scr) = read_upgrades_screen(ocr, rbx) {
            if scr.cogs.is_some() || attempt + 1 == attempts {
                return Some(scr);
            }
        }
        hyper_sleep(280);
    }
    None
}

#[derive(Default)]
struct UpgradeState {
    botnet_bought: bool,
    stack_overflow: bool,
}

impl UpgradeState {
    fn record_purchase(&mut self, id: &str) {
        self.botnet_bought |= id == "botnet";
        self.stack_overflow |= id == "stack-overflow";
    }

    fn already_bought(&self, id: &str) -> bool {
        (self.botnet_bought && id == "botnet") || (self.stack_overflow && id == "stack-overflow")
    }
}

fn best_upgrade<'a>(
    screen: &'a UpgradeScreen,
    rules: &std::collections::HashMap<String, UpgradeRuleConfig>,
    state: &UpgradeState,
    missed: &HashSet<String>,
) -> Option<&'a crate::upgrades::UpgradeOffer> {
    let cogs = screen.cogs?;
    screen
        .offers
        .iter()
        .filter(|offer| {
            !offer.maxed()
                && !state.already_bought(&offer.id)
                && !missed.contains(&offer.id)
                && offer.cost.is_some_and(|cost| cost <= cogs)
                && rules.get(&offer.id).is_some_and(|rule| rule.enabled)
        })
        .max_by_key(|offer| (rules[&offer.id].priority, std::cmp::Reverse(offer.cost)))
}

fn should_lock(rule: &UpgradeRuleConfig, cogs: Option<u32>, cost: Option<u32>) -> bool {
    rule.lock_next_round && (!rule.enabled || matches!((cogs, cost), (Some(n), Some(p)) if p > n))
}

fn upgrade_input_ready(rbx: &RobloxWindow) -> bool {
    !input::stop_requested() && !input::is_paused() && gathering::focused(rbx)
}

fn park_upgrade_cursor(rbx: &RobloxWindow) {
    if upgrade_input_ready(rbx) {
        input::move_1080(rbx, 1460, 340);
        hyper_sleep(120);
    }
}

fn handle_upgrades(
    ocr: &WinOcr,
    rbx: &RobloxWindow,
    s: &ChallengeSettings,
    round: u32,
    state: &mut UpgradeState,
    log: &LogFn,
) -> bool {
    let deadline = Instant::now() + Duration::from_secs(3);
    let mut loaded: Option<UpgradeScreen> = None;
    while Instant::now() < deadline {
        if input::stop_requested() {
            return false;
        }
        if let Some(scr) = read_upgrades_screen(ocr, rbx) {
            let ready =
                scr.cogs.is_some() && scr.offers.iter().all(|o| o.cost.is_some() || o.maxed());
            loaded = Some(scr);
            if ready || Instant::now() + Duration::from_millis(300) >= deadline {
                break;
            }
        }
        hyper_sleep(150);
    }
    let Some(mut scr) = loaded else {
        say(
            log,
            "WARN",
            "Upgrades screen was not readable; skipping upgrades.",
        );
        return false;
    };

    if let Some(n) = scr.cogs {
        (s.event)(RunEvent::Cogs(n));
    }
    let offers_desc = scr
        .offers
        .iter()
        .map(|o| match o.cost {
            Some(cost) => format!("{} ({cost} cogs)", o.name),
            None => o.name.clone(),
        })
        .collect::<Vec<_>>()
        .join(", ");
    say(
        log,
        "INFO",
        format!(
            "Upgrades screen: {} cogs | {offers_desc}.",
            scr.cogs
                .map(|c| c.to_string())
                .unwrap_or_else(|| "?".to_string())
        ),
    );

    let mut missed: HashSet<String> = HashSet::new();
    let mut refreshed = false;
    for _ in 0..8 {
        if input::stop_requested() {
            return true;
        }
        if scr.cogs.is_none() {
            say(
                log,
                "WARN",
                "Could not read Cogs; skipping upgrade purchases.",
            );
            break;
        }
        let best = best_upgrade(&scr, &s.upgrade_rules, state, &missed).cloned();
        let Some(offer) = best else {
            if !refreshed {
                park_upgrade_cursor(rbx);
                let Some(next) = read_upgrades_screen_retry(ocr, rbx, 2) else {
                    break;
                };
                scr = next;
                refreshed = true;
                continue;
            }
            for o in &scr.offers {
                let reason = if state.already_bought(&o.id) {
                    "already purchased this run"
                } else if o.maxed() {
                    "max level"
                } else if !s.upgrade_rules.get(&o.id).is_some_and(|r| r.enabled) {
                    "disabled"
                } else if o.cost.is_none() {
                    "price unreadable"
                } else if missed.contains(&o.id) {
                    "click unconfirmed"
                } else {
                    "not enough Cogs"
                };
                say(log, "INFO", format!("Skipping {}: {reason}.", o.name));
            }
            for o in &scr.offers {
                let Some(rule) = s.upgrade_rules.get(&o.id) else {
                    continue;
                };
                if o.maxed()
                    || missed.contains(&o.id)
                    || state.already_bought(&o.id)
                    || !should_lock(rule, scr.cogs, o.cost)
                {
                    continue;
                }
                for attempt in 0..2 {
                    let Some(current) = read_upgrades_screen_retry(ocr, rbx, 2) else {
                        break;
                    };
                    let Some(card) = current.offers.iter().find(|c| {
                        c.id == o.id
                            && c.cost == o.cost
                            && !c.maxed()
                            && (c.click_y_1080 - o.click_y_1080).abs() < 15.
                    }) else {
                        break;
                    };
                    if current.cogs != scr.cogs || !upgrade_input_ready(rbx) {
                        break;
                    }
                    match locate_upgrade_lock(rbx, card) {
                        Some((_, _, true)) => break,
                        None => {
                            say(log, "WARN", format!("Cannot locate {} padlock.", o.name));
                            break;
                        }
                        Some((x, y, false)) => input::click_client_careful(rbx, x, y),
                    }
                    park_upgrade_cursor(rbx);
                    hyper_sleep(350);
                    let result = locate_upgrade_lock(rbx, card);
                    if matches!(result, Some((_, _, true))) {
                        say(
                            log,
                            "INFO",
                            format!("Locked upgrade {} for next round.", o.name),
                        );
                        break;
                    }
                    if result.is_none() || attempt == 1 {
                        say(
                            log,
                            "WARN",
                            format!("Could not confirm lock for {}.", o.name),
                        );
                        break;
                    }
                    hyper_sleep(250);
                }
            }
            break;
        };
        refreshed = false;
        if !upgrade_input_ready(rbx) {
            break;
        }

        let priority = s
            .upgrade_rules
            .get(&offer.id)
            .map(|r| r.priority)
            .unwrap_or(0);
        let cost = offer.cost.unwrap_or(0);
        let before_sig = screen_signature(&scr);

        click_upgrade_card(rbx, &offer);
        park_upgrade_cursor(rbx);
        say(
            log,
            "INFO",
            format!(
                "Buying upgrade {} for {cost} cogs (priority {priority}, round {round}).",
                offer.name
            ),
        );
        hyper_sleep(350);

        let mut bought: Option<UpgradeScreen> = None;
        let mut unchanged = false;
        for (attempt, wait_ms) in [(2usize, 0u64), (1usize, 250u64)] {
            if wait_ms > 0 {
                hyper_sleep(wait_ms);
            }
            if let Some(next) = read_upgrades_screen_retry(ocr, rbx, attempt) {
                let signature = screen_signature(&next);
                unchanged = before_sig == signature;
                if purchase_changed(&before_sig, &signature) {
                    bought = Some(next);
                    break;
                }
            } else {
                unchanged = false;
            }
        }
        if let Some(next) = bought {
            state.record_purchase(&offer.id);
            say(log, "SUCCESS", format!("Bought upgrade {}.", offer.name));
            scr = next;
            continue;
        }

        if !unchanged {
            hyper_sleep(180);
            if let Some(next) = read_upgrades_screen_retry(ocr, rbx, 2) {
                let signature = screen_signature(&next);
                if purchase_changed(&before_sig, &signature) {
                    state.record_purchase(&offer.id);
                    say(log, "SUCCESS", format!("Bought upgrade {}.", offer.name));
                    scr = next;
                    continue;
                }
            }
            say(
                log,
                "WARN",
                "Upgrade read changed or failed. Skipping further clicks on stale cards.",
            );
            break;
        }
        if missed.insert(offer.id.clone()) {
            say(
                log,
                "WARN",
                format!(
                    "Purchase of {} did not register; clicking it once more.",
                    offer.name
                ),
            );
            let Some(current) = read_upgrades_screen_retry(ocr, rbx, 2) else {
                break;
            };
            if purchase_changed(&before_sig, &screen_signature(&current)) {
                state.record_purchase(&offer.id);
                scr = current;
                continue;
            }
            if screen_signature(&current) != before_sig || !upgrade_input_ready(rbx) {
                break;
            }
            let Some(card) = current.offers.iter().find(|c| c.id == offer.id) else {
                break;
            };
            click_upgrade_card(rbx, card);
            park_upgrade_cursor(rbx);
            hyper_sleep(850);
            if let Some(retry_scr) = read_upgrades_screen_retry(ocr, rbx, 2) {
                if purchase_changed(&before_sig, &screen_signature(&retry_scr)) {
                    state.record_purchase(&offer.id);
                    say(log, "SUCCESS", format!("Bought upgrade {}.", offer.name));
                    scr = retry_scr;
                    continue;
                }
            }
        }
        say(
            log,
            "WARN",
            format!(
                "Could not buy {} (screen unchanged); skipping it.",
                offer.name
            ),
        );
    }

    true
}

fn start_round_verified(
    ocr: &WinOcr,
    rbx: &RobloxWindow,
    already_visible: bool,
    log: &LogFn,
) -> bool {
    for attempt in 1..=4 {
        if input::stop_requested() {
            return false;
        }
        if attempt == 1 && !already_visible {
            let deadline = Instant::now() + Duration::from_millis(1800);
            while Instant::now() < deadline && !upgrades_screen_visible(ocr, rbx) {
                if input::stop_requested() {
                    return false;
                }
                hyper_sleep(120);
            }
        }
        let buttons = crate::upgrades::locate_modal_buttons(ocr, rbx);
        let click_desc = if let Some((cx, cy)) = buttons.start_round {
            input::click_client_careful(rbx, cx, cy);
            format!("OCR ({cx},{cy})")
        } else {
            let (fx, fy) =
                crate::upgrades::fallback_start_round_point(rbx, buttons.reroll, attempt);
            input::click_client_careful(rbx, fx, fy);
            if buttons.reroll.is_some() && attempt <= 2 {
                format!("reroll-anchored ({fx},{fy})")
            } else {
                format!("fallback ({fx},{fy})")
            }
        };
        hyper_sleep(100);
        let check_deadline = Instant::now() + Duration::from_millis(850);
        let mut closed = false;
        while Instant::now() < check_deadline {
            if input::stop_requested() {
                return false;
            }
            if !upgrades_screen_visible(ocr, rbx) {
                closed = true;
                break;
            }
            hyper_sleep(80);
        }
        if closed {
            return true;
        }
        say(
            log,
            "WARN",
            format!(
                "START ROUND click did not register (attempt {attempt}, {click_desc} on {}x{}); retrying.",
                rbx.width, rbx.height
            ),
        );
    }
    say(
        log,
        "ERROR",
        "Could not start the round: Upgrades screen is still visible.",
    );
    false
}

const PASS_COOLDOWN: u64 = 22 * 3600;

fn now_secs() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_secs()
}

fn pass_path() -> std::path::PathBuf {
    crate::config::config_path().with_file_name("robo-pass-due.txt")
}

fn load_pass_due(now: u64) -> u64 {
    std::fs::read_to_string(pass_path())
        .ok()
        .and_then(|v| v.trim().parse::<u64>().ok())
        .filter(|t| *t <= now.saturating_add(PASS_COOLDOWN))
        .unwrap_or_default()
}

fn remaining_pass_time(text: &str) -> Option<u64> {
    let lower = text.to_ascii_lowercase().replace("robo pass", "robopass");
    if !lower.contains("robopass") {
        return None;
    }
    let time = lower
        .split(|c: char| !c.is_ascii_digit() && c != ':')
        .find(|s| s.matches(':').count() == 2)?;
    let mut parts = time.split(':').map(|s| s.parse::<u64>().ok());
    let (h, m, s) = (parts.next()??, parts.next()??, parts.next()??);
    if h > 22 || m >= 60 || s >= 60 {
        return None;
    }
    let secs = 3600 * h + 60 * m + s;
    (secs > 0 && secs <= PASS_COOLDOWN).then_some(secs)
}

fn pass_prompt(text: &str) -> bool {
    let clean = text.to_ascii_lowercase().replace("robo pass", "robopass");
    clean.contains("free")
        && clean.contains("robopass")
        && !clean.contains("ticket")
        && !clean.contains("spend")
        && !clean.contains("cooldown")
        && !clean.contains("come back")
        && !clean.contains("wait")
        && !clean.contains(':')
        && !clean.contains("full")
}

fn visit_dispenser(
    ocr: &WinOcr,
    rbx: &RobloxWindow,
    s: &ChallengeSettings,
    log: &LogFn,
    at_hive: bool,
) -> u64 {
    let retry = now_secs() + 15 * 60;
    say(log, "INFO", "Checking the free Robo Pass dispenser.");
    (s.event)(RunEvent::RoboPass(
        "Checking the free Robo Pass dispenser.".into(),
    ));
    if !at_hive {
        reset_character();
        hyper_sleep(4200);
        input::tap_key_times(Key::O, 8, 25, 30);
    }
    if input::stop_requested() {
        return retry;
    }
    if !crate::paths::gtc_robopass(ocr, rbx, s.movespeed, s.hive_slot) {
        return retry;
    }
    let read = || {
        crate::roblox::ocr_1080_region(ocr, rbx, 760, 0, 400, 125, 2)
            .ok()
            .map(|r| r.text)
    };
    let mut requested = false;
    for _ in 0..6 {
        if input::stop_requested() {
            return retry;
        }
        let prompt = read().unwrap_or_default();
        if let Some(remaining) = remaining_pass_time(&prompt) {
            let due = now_secs() + remaining;
            if let Err(e) = std::fs::write(pass_path(), due.to_string()) {
                say(log, "WARN", format!("Could not save dispenser timer: {e}"));
            }
            let msg = format!(
                "Robo Pass cooldown confirmed. Next visit in {} minutes.",
                remaining.div_ceil(60)
            );
            say(log, "INFO", msg.clone());
            (s.event)(RunEvent::RoboPass(msg));
            return due;
        }
        if !requested && pass_prompt(&prompt) {
            tap_key(Key::E, 100);
            requested = true;
            (s.event)(RunEvent::RoboPass("Collected free Robo Pass.".into()));
            hyper_sleep(1200);
        } else {
            hyper_sleep(250);
        }
    }
    say(
        log,
        "WARN",
        "No confirmed Robo Pass cooldown. Will check again on a later run.",
    );
    retry
}

fn round_base_speed_scale(hasty_bee_included: bool, hasty_picked: bool) -> f64 {
    if hasty_bee_included && !hasty_picked {
        1.0 / 1.15
    } else {
        1.0
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ChallengeStart {
    Hive,
    Away,
    Quests(u32),
}

fn playable_aim(aim: u32, resume: u32, run: u32, open: Option<u32>, has_detector: bool) -> u32 {
    let desired = run_aim(aim, resume, run, open);
    if has_detector {
        desired
    } else {
        desired.min(9)
    }
}

#[test]
fn no_model_caps_even_manual_and_recovered_runs() {
    for open in [None, Some(10)] {
        assert_eq!(playable_aim(14, 10, 1, open, false), 9);
        assert_eq!(playable_aim(9, 10, 1, open, false), 9);
        assert_eq!(playable_aim(9, 10, 1, open, true), 10);
    }
    assert_eq!(playable_aim(5, 0, 1, None, false), 5);
}

fn run_aim(aim: u32, resume: u32, run: u32, open: Option<u32>) -> u32 {
    if run == 1 && open.is_none_or(|round| round == resume) {
        aim.max(1).max(resume.min(25))
    } else {
        aim.max(1)
    }
}

#[test]
fn manual_resume_plays_requested_round_without_changing_later_runs() {
    assert_eq!(run_aim(9, 10, 1, None), 10);
    assert_eq!(run_aim(9, 10, 1, Some(10)), 10);
    assert_eq!(run_aim(9, 10, 1, Some(3)), 9);
    assert_eq!(run_aim(9, 10, 2, None), 9);
    assert_eq!(run_aim(9, 0, 1, Some(10)), 9);
    assert_eq!(run_aim(14, 10, 1, None), 14);
}

pub fn run_rbc_challenge(
    ocr: &WinOcr,
    rbx: &RobloxWindow,
    watch: &mut CogmowerWatch,
    s: &ChallengeSettings,
    log: &LogFn,
    start: ChallengeStart,
) -> Result<bool, &'static str> {
    let mut run = 0u32;
    let mut pass_due = load_pass_due(now_secs());

    loop {
        if input::stop_requested() {
            return Ok(false);
        }
        run += 1;
        let open_round = match start {
            ChallengeStart::Quests(round) if run == 1 => Some(round),
            _ => None,
        };
        let aim = playable_aim(
            s.aim_round,
            s.resume_round,
            run,
            open_round,
            watch.detector.is_some(),
        );
        let resuming = run == 1 && (open_round.is_some() || s.resume_round > 0);
        let mut at_hive = run == 1 && start == ChallengeStart::Hive;
        if !resuming && s.collect_pass && now_secs() >= pass_due {
            pass_due = visit_dispenser(ocr, rbx, s, log, at_hive);
            at_hive = false;
        }
        if !resuming
            && crate::planters::run_if_needed(ocr, rbx, &s.planters, s.movespeed, s.hive_slot, log)
        {
            (s.event)(RunEvent::PlantersSync);
            if input::stop_requested() {
                return Ok(false);
            }
            at_hive = false;
        }
        if open_round.is_none() && s.kill_mobs_before_run && (!resuming || s.resume_round == 10) {
            if !mob_runs::clear(ocr, rbx, s, log, at_hive, resuming) {
                return Ok(false);
            }
            at_hive = false;
        }
        let mut digital = false;
        let mut hasty = false;
        let mut completed = if let Some(round) = open_round {
            say(
                log,
                "INFO",
                format!("Resuming open quest cards for round {round}."),
            );
            round - 1
        } else if resuming {
            say(
                log,
                "INFO",
                format!(
                    "Resuming active RBC run at round {} (aim: round {aim}).",
                    s.resume_round
                ),
            );
            if s.resume_round == 10 && s.resume_round.saturating_sub(1) < aim {
                if !wait_at_hive_before_r10(s, log, at_hive) {
                    return Ok(false);
                }
                at_hive = true;
            }
            if !reach_robo_bear(ocr, rbx, s, log, at_hive) {
                return Ok(false);
            }
            if !s
                .read_cards(ocr, rbx, s.resume_round)
                .is_ok_and(|c| quest_text_looks_complete(&c.raw_text))
            {
                robo_pass::advance_dialogue_for_round(ocr, rbx, s.resume_round, log);
            }
            if input::stop_requested() {
                return Ok(false);
            }
            s.resume_round.saturating_sub(1)
        } else {
            say(
                log,
                "INFO",
                format!("Challenge run {run} started (aim: round {aim})."),
            );
            if !robo_pass::start_challenge(ocr, rbx, s, log, at_hive, &mut pass_due)? {
                return Ok(false);
            }
            0
        };
        let mut upgrade_state = UpgradeState::default();
        loop {
            if input::stop_requested() {
                return Ok(false);
            }
            let drive_round = completed >= aim;
            if drive_round {
                say(
                    log,
                    "INFO",
                    "Target reached. Preparing the next round for Smart Drives.",
                );
            }

            let round = completed + 1;
            (s.event)(RunEvent::Round { round, aim });
            say(
                log,
                "INFO",
                format!("Selecting the quest for round {round}."),
            );

            let (mut choice, early_finish) = if drive_round {
                (
                    crate::quests::evaluate_quests_from_text(
                        "",
                        s.preset,
                        round,
                        aim,
                        &Default::default(),
                    ),
                    None,
                )
            } else {
                let Some(pair) = choose_quest(ocr, rbx, s, round, log) else {
                    if !input::stop_requested() {
                        say(log, "ERROR", "Could not read the quest cards.");
                    }
                    return Ok(false);
                };
                pair
            };
            let drive_round = drive_round || early_finish.is_some();
            if !drive_round && !choice.enforce_playable_choice(false) {
                say(log, "WARN", "Could not confirm an alternative to Convert at Hive. Leaving both cards unselected.");
                return Ok(false);
            }
            if drive_round {
                choice.picked = 1;
            }
            if let Some(reason) = early_finish {
                say(
                    log,
                    "WARN",
                    format!("Round {round}: {reason} Preparing Smart Drives."),
                );
                (s.event)(RunEvent::RbcFailed {
                    round,
                    reason: reason.into(),
                });
            }
            let (picked, label) = if choice.picked == 2 {
                (&choice.quest_b, choice.quest_b.label.clone())
            } else {
                (&choice.quest_a, choice.quest_a.label.clone())
            };
            let label = if label == "bad" {
                say(
                    log,
                    "WARN",
                    "Neither offer has a recognized route. Using the preset pollen field.",
                );
                "pollen".to_owned()
            } else {
                label
            };
            if !drive_round && early_finish.is_none() {
                let chosen = crate::quests::display_name(&label);
                say(
                    log,
                    "INFO",
                    format!(
                        "Round {round}: A {:.2}, B {:.2}. Chose {} ({chosen}).",
                        choice.quest_a.rating,
                        choice.quest_b.rating,
                        if choice.picked == 2 { "B" } else { "A" },
                    ),
                );
                (s.event)(RunEvent::QuestDetected {
                    round,
                    quest_a: crate::quests::display_name(&choice.quest_a.label),
                    quest_b: crate::quests::display_name(&choice.quest_b.label),
                    rating_a: choice.quest_a.rating,
                    rating_b: choice.quest_b.rating,
                    picked: choice.picked,
                    has_goo: picked.has_goo,
                    chosen,
                });
            }
            if !crate::rbc::read_bee_deal(ocr, rbx, s.preset, &s.bee_priorities)
                .is_ok_and(|d| d.visible())
            {
                click_quest_choice(rbx, &choice);
                move_1080(rbx, 1460, 340);
            }
            if !wait_for_bee_cards(ocr, rbx, s, Duration::from_millis(3000)) {
                if input::stop_requested() {
                    return Ok(false);
                }
                if let Ok(current) = s.read_cards(ocr, rbx, round) {
                    if quest_text_looks_complete(&current.raw_text)
                        && current.quest_a.label == choice.quest_a.label
                        && current.quest_b.label == choice.quest_b.label
                    {
                        say(
                            log,
                            "WARN",
                            "Both quest cards still visible. Retrying selection.",
                        );
                        click_quest_choice(rbx, &choice);
                        move_1080(rbx, 1460, 340);
                    }
                }
                if !wait_for_bee_cards(ocr, rbx, s, Duration::from_millis(3500)) {
                    say(
                        log,
                        "WARN",
                        "Bee cards still not detected; picking carefully with retries.",
                    );
                }
            }

            let mut progress =
                objectives::Progress::new_with_favorites(&label, s.preset, s.favorites);
            if picked.has_goo {
                progress.track_goo();
            }
            let tour = !drive_round && round == 10 && !picked.has_goo && progress.len() == 0;
            let route = if tour {
                GatherStart::BeforeMowers(&label)
                    .route(s.preset, s.favorites)
                    .0
            } else {
                quest_fields_with_favorites(&label, s.preset, s.favorites)
            };
            let mut assigned = progress.remaining(&route);
            if tour {
                let Some(&field) = assigned.first() else {
                    return Ok(false);
                };
                progress.track_r10(&label, field);
            }
            if !drive_round {
                (s.event)(RunEvent::Fields(assigned.clone()));
            }
            let update_followers = || {
                if progress.len() > 0 {
                    let next = progress.remaining(&route);
                    if next != assigned && !progress.only_goo_left() {
                        assigned = next;
                        (s.event)(RunEvent::Fields(assigned.clone()));
                    }
                }
            };
            let picked_bees = pick_bees(
                ocr,
                rbx,
                s,
                round,
                if round == 1 { 3 } else { 2 },
                &mut digital,
                &mut hasty,
                drive_round,
                log,
            );
            let base_speed_scale = round_base_speed_scale(s.hasty_bee_included, hasty);
            if drive_round {
                if early_finish.is_some() && picked_bees {
                    if let Some(cogs) = read_upgrades_screen_retry(ocr, rbx, 2).and_then(|u| u.cogs)
                    {
                        say(
                            log,
                            "INFO",
                            format!("Finishing with {cogs} cogs before Smart Drives."),
                        );
                        (s.event)(RunEvent::Cogs(cogs));
                    }
                }
                if !smart_drives::finish(
                    ocr,
                    rbx,
                    s,
                    picked_bees,
                    digital,
                    upgrade_state.stack_overflow,
                    base_speed_scale,
                    log,
                ) {
                    return quit::blocked();
                }
                let reason = if !digital {
                    "Quit without Digital Bee."
                } else if !picked_bees {
                    "Quit after an unconfirmed bee selection."
                } else {
                    "Challenge finished."
                };
                (s.event)(RunEvent::Summary(early_finish.unwrap_or(reason)));
                break;
            }
            if !picked_bees {
                return Ok(false);
            }
            let upgrades_visible = handle_upgrades(ocr, rbx, s, round, &mut upgrade_state, log);
            if !start_round_verified(ocr, rbx, upgrades_visible, log) {
                return Ok(false);
            }
            say(log, "INFO", format!("Round {round} started."));
            if progress.len() > 0 {
                say(
                    log,
                    "INFO",
                    format!("Tracking {} field objectives every 250 ms.", progress.len()),
                );
            }
            if s.hasty_bee_included {
                if !hasty {
                    say(
                        log,
                        "INFO",
                        format!(
                            "Round {round}: Hasty Bee not picked yet - using {:.2} base speed.",
                            s.movespeed * base_speed_scale
                        ),
                    );
                } else {
                    say(
                        log,
                        "INFO",
                        format!(
                            "Round {round}: Hasty Bee active - using {:.2} base speed.",
                            s.movespeed
                        ),
                    );
                }
            }
            round_vision::set_active_round(round);
            let last_field = Mutex::new(None);
            let completed_round =
                round_vision::watch_rewards(rbx, &progress, log, update_followers, || {
                    let _round = input::hud::round_speed_scaled(
                        upgrade_state.stack_overflow,
                        base_speed_scale,
                    );
                    if input::stop_requested() {
                        return false;
                    }
                    let mut ended_at = None;
                    let complete = if tour {
                        let complete = gather_quest(
                            round,
                            &progress,
                            ocr,
                            rbx,
                            watch,
                            s,
                            GatherStart::BeforeMowers(&label),
                            &mut ended_at,
                            log,
                        );
                        (s.event)(RunEvent::Fields(Vec::new()));
                        complete
                    } else {
                        gather_quest(
                            round,
                            &progress,
                            ocr,
                            rbx,
                            watch,
                            s,
                            GatherStart::RoboBear(&label),
                            &mut ended_at,
                            log,
                        )
                    };
                    *last_field.lock().unwrap() = ended_at;
                    complete
                });
            if !completed_round && !input::stop_requested() {
                if let Some(reason) = round_vision::detect_rbc_failure(ocr, rbx) {
                    say(
                        log,
                        "WARN",
                        format!("RBC failure detected on round {round}: {reason}"),
                    );
                    (s.event)(RunEvent::RbcFailed { round, reason });
                }
                let send = |img| (s.event)(RunEvent::Rewards(img));
                let receiver = s
                    .reward_screenshots
                    .load(std::sync::atomic::Ordering::Acquire)
                    .then_some(&send as &dyn Fn(crate::roblox::CapturedImage));
                if !crate::rbc::reward_dialog::claim_with_capture(ocr, rbx, log, receiver)
                    || !quit::verified_closed(ocr, rbx)
                {
                    (s.event)(RunEvent::Fields(Vec::new()));
                    return quit::blocked();
                }
                (s.event)(RunEvent::Fields(Vec::new()));
                say(
                    log,
                    "WARN",
                    format!("Round {round} failed or ended early. Starting next run."),
                );
                break;
            }
            let respawned = completed_round && resume_after_death(ocr, rbx);
            if input::stop_requested() {
                return Ok(false);
            }
            (s.event)(RunEvent::Fields(Vec::new()));
            (s.event)(RunEvent::Complete(round));
            completed += 1;
            say(log, "SUCCESS", format!("Round {round} complete."));
            let check_mobs = completed == 9 && s.kill_mobs_before_run;
            if check_mobs && !mob_runs::clear(ocr, rbx, s, log, respawned, true) {
                return Ok(false);
            }
            let mut at_hive = respawned && !check_mobs;
            let waited_for_r10 = completed == 9 && completed < aim;
            if waited_for_r10 {
                if !wait_at_hive_before_r10(s, log, at_hive) {
                    return Ok(false);
                }
                at_hive = true;
            }
            let ended_in_rose = *last_field.lock().unwrap() == Some(FieldId::Rose);
            let direct_return = ended_in_rose && !respawned && !check_mobs && !waited_for_r10;
            let reached = if direct_return && try_rose_to_robo(ocr, rbx, watch, s, round, log) {
                true
            } else {
                if direct_return && !input::stop_requested() {
                    say(
                        log,
                        "WARN",
                        "Direct Rose -> Robo Bear unconfirmed. Falling back to hive reset.",
                    );
                }
                if !waited_for_r10 && s.wait_between_rounds > 0 {
                    if !wait_at_hive_seconds(
                        s,
                        log,
                        at_hive,
                        s.wait_between_rounds,
                        "before starting next round",
                    ) {
                        return Ok(false);
                    }
                    at_hive = true;
                }
                reach_robo_bear(ocr, rbx, s, log, at_hive)
            };
            if !reached {
                return Ok(false);
            }
            robo_pass::advance_dialogue_for_round(ocr, rbx, completed + 1, log);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn conversion_overrides_optional_roll_and_never_loops() {
        for preset in [HivePreset::Red, HivePreset::Blue, HivePreset::White] {
            let read = |text| {
                crate::quests::evaluate_quests_from_text(text, preset, 10, 30, &Default::default())
            };
            let mut pair = read("Quest A Convert at Hive Quest B Convert at Hive");
            let mut colors = read("Quest A Blue Pollen Quest B White Pollen");
            use QuestAction::*;
            assert_eq!(
                quest_action(&mut pair, preset, 2, false, None),
                RollConversion
            );
            assert_eq!(
                quest_action(&mut pair, preset, 10, true, Some(RollForRed)),
                RollConversion
            );
            assert_eq!(
                quest_action(&mut pair, preset, 10, true, Some(RollConversion)),
                Finish
            );
            assert_eq!(
                quest_action(&mut colors, preset, 10, true, Some(RollConversion)),
                Pick
            );
        }
    }

    #[test]
    fn stack_overflow_is_per_challenge_and_never_stacks() {
        let mut state = UpgradeState::default();
        state.record_purchase("botnet");
        assert!(!state.stack_overflow);
        state.record_purchase("stack-overflow");
        assert!(state.already_bought("stack-overflow"));
        assert!(state.already_bought("botnet"));
        assert!(!UpgradeState::default().stack_overflow);
    }

    #[test]
    fn affordable_or_unreadable_enabled_cards_never_lock() {
        let mut rule = UpgradeRuleConfig {
            enabled: true,
            priority: 1,
            lock_next_round: true,
        };
        assert!(!should_lock(&rule, Some(10), Some(10)));
        assert!(!should_lock(&rule, None, Some(10)));
        assert!(!should_lock(&rule, Some(10), None));
        assert!(should_lock(&rule, Some(9), Some(10)));
        rule.enabled = false;
        assert!(should_lock(&rule, Some(10), Some(10)));
    }

    #[test]
    fn botnet_respects_settings_balance_priority_and_prior_purchases() {
        let card = |id: &str, cost| crate::upgrades::UpgradeOffer {
            id: id.into(),
            name: id.into(),
            cost: Some(cost),
            level: Some(1),
            max_level: Some(if id == "botnet" { 1 } else { 3 }),
            click_y_1080: 420.,
        };
        let mut screen = UpgradeScreen {
            cogs: Some(10),
            offers: vec![card("credit", 6), card("botnet", 7)],
        };
        let rule = |priority| UpgradeRuleConfig {
            enabled: true,
            priority,
            lock_next_round: false,
        };
        let mut rules = std::collections::HashMap::from([
            ("botnet".to_string(), rule(85)),
            ("credit".to_string(), rule(80)),
        ]);
        let mut state = UpgradeState::default();
        let pick = |screen: &UpgradeScreen,
                    rules: &std::collections::HashMap<String, UpgradeRuleConfig>,
                    state: &UpgradeState| {
            best_upgrade(screen, rules, state, &HashSet::new())
                .unwrap()
                .id
                .clone()
        };
        assert_eq!(pick(&screen, &rules, &state), "botnet");
        screen.cogs = Some(6);
        assert_eq!(pick(&screen, &rules, &state), "credit");
        screen.cogs = Some(10);
        rules.get_mut("botnet").unwrap().enabled = false;
        assert_eq!(pick(&screen, &rules, &state), "credit");
        rules.get_mut("botnet").unwrap().enabled = true;
        state.botnet_bought = true;
        assert_eq!(pick(&screen, &rules, &state), "credit");
        assert_eq!(pick(&screen, &rules, &UpgradeState::default()), "botnet");
    }

    #[test]
    fn before_mowers_takes_rose_shortcut_and_respects_other_colors() {
        use FieldId::*;
        let defaults = FavoriteFields::default();
        let custom = FavoriteFields {
            red: Strawberry,
            blue: Bamboo,
            white: Dandelion,
        };
        for (label, preset, favorites, expected) in [
            ("red", HivePreset::Blue, defaults, Rose),
            ("blue", HivePreset::Red, custom, Bamboo),
            ("white", HivePreset::Red, custom, Dandelion),
            ("pollen", HivePreset::Red, custom, Rose),
            ("honey", HivePreset::Blue, defaults, Rose),
            ("pollen", HivePreset::White, defaults, Rose),
        ] {
            assert_eq!(
                GatherStart::BeforeMowers(label).route(preset, favorites),
                (vec![expected], expected == Rose)
            );
        }
        assert_eq!(
            GatherStart::RoboBear("red").route(HivePreset::Red, defaults),
            (vec![Rose], true)
        );
    }

    #[test]
    fn standard_routes_use_rose_first_and_respect_named_fields() {
        use FieldId::*;
        let route = |label| quest_fields(label, HivePreset::Red);
        assert_eq!(route("spid rose"), vec![Rose, Spider]);
        assert_eq!(route("blue red"), vec![Rose, PineTree]);
        assert_eq!(route("white"), vec![Spider]);
        assert_eq!(route("blue"), vec![PineTree]);
        assert_eq!(route("red"), vec![Rose]);
        assert_eq!(route("bamb"), vec![Bamboo]);
        assert_eq!(route("spid"), vec![Spider]);
    }

    #[test]
    fn rose_via_hops_uses_up_to_two_hops_from_rose() {
        use FieldId::*;
        assert_eq!(rose_via_hops(Rose), None);
        assert_eq!(rose_via_hops(PineTree), Some(vec![PineTree]));
        assert_eq!(rose_via_hops(Strawberry), Some(vec![Strawberry]));
        assert_eq!(rose_via_hops(Sunflower), Some(vec![Sunflower]));
        assert_eq!(rose_via_hops(Cactus), Some(vec![PineTree, Cactus]));
        assert_eq!(rose_via_hops(Pumpkin), Some(vec![PineTree, Pumpkin]));
        for field in [
            Bamboo,
            BlueFlower,
            Cactus,
            Clover,
            Dandelion,
            MountainTop,
            Mushroom,
            Pineapple,
            PineTree,
            Pumpkin,
            Spider,
            Strawberry,
            Sunflower,
        ] {
            let expected =
                crate::paths::shortest_hops(Rose, field).filter(|h| !h.is_empty() && h.len() <= 2);
            assert_eq!(rose_via_hops(field), expected, "{field:?}");
            if let Some(hops) = rose_via_hops(field) {
                assert!(hops.len() <= 2, "{field:?}: {hops:?}");
            }
        }
    }

    #[test]
    fn orders_multi_field_quests_from_rose_and_limits_hops_to_two() {
        use FieldId::*;
        assert_eq!(
            order_fields_from_rose(vec![Clover, Spider]),
            vec![Spider, Clover]
        );
        assert_eq!(
            hops_within_limit(Rose, Spider),
            Some(vec![Strawberry, Spider])
        );
        assert_eq!(
            hops_within_limit(Spider, Clover),
            Some(vec![BlueFlower, Clover])
        );
        assert_eq!(hops_within_limit(Rose, Clover), None);
        assert_eq!(hops_within_limit(BlueFlower, PineTree), None);
        assert_eq!(
            order_fields_from_rose(vec![BlueFlower, PineTree]),
            vec![PineTree, BlueFlower]
        );
    }

    #[test]
    fn a_missing_price_or_higher_balance_does_not_confirm_a_purchase() {
        let card = ("credit".to_string(), Some(6), Some(1), Some(3));
        let before = (Some(10), vec![card; 3]);
        let mut after = before.clone();
        after.1[0].1 = None;
        after.0 = Some(12);
        assert!(!purchase_changed(&before, &after));
        after.0 = Some(4);
        assert!(purchase_changed(&before, &after));
    }
    #[test]
    fn duplicate_bees_randomize_only_the_winning_species_and_never_repeat_a_row() {
        let pair = [Some("vector"), Some("precise"), Some("precise")];
        assert_eq!(bee_pick_rows(pair, "precise", 0), [1, 2]);
        assert_eq!(bee_pick_rows(pair, "precise", 1), [2, 1]);
        assert_eq!(bee_pick_rows(pair, "vector", 1), [0]);
        let triple = [Some("precise"); 3];
        for roll in 0..3 {
            let mut rows = bee_pick_rows(triple, "precise", roll);
            assert_eq!(rows[0], roll as usize);
            rows.sort_unstable();
            assert_eq!(rows, [0, 1, 2]);
        }
    }

    #[test]
    fn missed_duplicate_click_needs_the_same_stable_picker_to_retry() {
        let a = [Some("vector"), Some("precise"), Some("precise")];
        let other = [Some("precise"); 3];
        assert!(can_retry_bee(a, Some(a), a, true, None, None));
        assert!(!can_retry_bee(a, None, a, true, None, None));
        assert!(!can_retry_bee(a, Some(a), other, true, None, None));
        assert!(!can_retry_bee(a, Some(a), a, true, Some(2), Some(3)));
        assert!(!can_retry_bee(a, Some(a), a, false, Some(2), None));
        assert!(can_retry_bee(a, Some(a), a, false, Some(2), Some(2)));
        assert!(can_retry_bee(other, Some(other), other, false, None, None));
    }

    #[test]
    fn identical_deal_needs_a_confirmed_increase_in_active_bees() {
        let a = [Some("brave"), Some("commander"), Some("precise")];
        assert_eq!(active_bee_count("Active Bees (2)"), Some(2));
        assert_eq!(active_bee_count("Active Bees\n( 12 )"), Some(12));
        assert_eq!(active_bee_count("Active Upgrades (2)"), None);
        assert!(!advanced_pick(a, a, Some(1), None));
        assert!(!advanced_pick(a, a, Some(1), Some(1)));
        assert!(!advanced_pick(a, a, Some(1), Some(3)));
        assert!(advanced_pick(a, a, Some(1), Some(2)));
        assert!(!advanced_pick(
            a,
            [Some("commander"), Some("precise"), None],
            Some(1),
            Some(2)
        ));
        assert!(advanced_pick(
            a,
            [Some("brave"), Some("tabby"), Some("precise")],
            None,
            None
        ));
    }

    #[test]
    fn missing_words_do_not_prove_a_reroll() {
        let a = [Some("digital"), Some("bear"), Some("precise")];
        assert!(!changed_deal(a, a));
        assert!(!changed_deal(a, [None, Some("bear"), Some("precise")]));
        assert!(changed_deal(
            a,
            [Some("basic"), Some("bear"), Some("precise")]
        ));
    }

    #[test]
    fn respect_dispenser_cooldown() {
        assert_eq!(remaining_pass_time("Robo Pass (21:12:04)"), Some(76324));
        assert_eq!(remaining_pass_time("Robo Pass (12:70:10)"), None);
        assert_eq!(remaining_pass_time("Other cooldown 21:00:00"), None);
        assert!(pass_prompt("Use Free Robo Pass Dispenser"));
        assert!(!pass_prompt(
            "Spend 50 Tickets to Use the Robo Pass Dispenser"
        ));
        assert!(!pass_prompt("Robo Pass Dispenser (12:42:11)"));
        assert!(!pass_prompt("Robo Pass inventory full"));
        assert!(!pass_prompt("Shop for Passes"));
    }

    #[test]
    fn hasty_scale_applies_only_when_checked_and_not_picked() {
        assert_eq!(round_base_speed_scale(false, false), 1.0);
        assert_eq!(round_base_speed_scale(false, true), 1.0);
        assert_eq!(round_base_speed_scale(true, true), 1.0);
        assert!((33.35 * round_base_speed_scale(true, false) - 29.0).abs() < 1e-8);
    }
}
