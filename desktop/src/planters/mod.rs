pub mod config;
pub mod data;
pub mod paths;
pub mod planner;
pub mod vision;

use std::{
    sync::{Arc, Mutex},
    time::{SystemTime, UNIX_EPOCH},
};

use crate::{
    cogmower_watch::LogFn,
    input::{self, click_client, hyper_sleep, tap_key, tap_key_times, Key},
    ocr::WinOcr,
    paths::{interaction_frame, reset_and_wait_hive},
    roblox::RobloxWindow,
};

use config::{save_planters, HarvestMode, NectarPreset, PlantersState};
use data::{
    PlanterField, PlanterKind, EMPTY_TIME, FRAME_MS, HARVEST_ATTEMPTS, INVENTORY_MAX_SCROLLS,
    INVENTORY_SCROLL, PLACEMENT_ATTEMPTS, PLANTER_SLOTS,
};
use planner::{plan_auto, queue_harvests, record_placement_skip, save_placed_planter, BlockedSet};
use vision::{
    backpack_is_full, click_planter_prompt, detect_planter_bar_progress, find_inventory_item,
    open_item_menu, read_nectar_levels, read_placement_result, PlacementResult,
};

pub fn now_unix() -> i64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs() as i64)
        .unwrap_or(0)
}

fn say(log: &LogFn, level: &str, msg: impl Into<String>) {
    log(level, msg.into());
}

fn save_locked(shared: &Arc<Mutex<PlantersState>>) {
    if let Ok(guard) = shared.lock() {
        let _ = save_planters(&guard);
    }
}

fn find_planter_prompt(rbx: &RobloxWindow, speed: f64) -> bool {
    for _ in 0..5 {
        if input::stop_requested() {
            return false;
        }
        if interaction_frame(rbx) {
            return true;
        }
        hyper_sleep(FRAME_MS);
    }
    paths::search_for_e(rbx, speed)
}

struct MenuCloseGuard<'a>(&'a RobloxWindow);

impl Drop for MenuCloseGuard<'_> {
    fn drop(&mut self) {
        input::hud::close_menu(self.0);
    }
}

fn place_planter(
    ocr: &WinOcr,
    rbx: &RobloxWindow,
    planter: PlanterKind,
    field: PlanterField,
    speed: f64,
    hive_slot: u8,
    log: &LogFn,
) -> PlacementResult {
    if input::stop_requested() {
        return PlacementResult::Interrupted;
    }
    if !reset_and_wait_hive(ocr, rbx, 9000) {
        return PlacementResult::Interrupted;
    }
    let _menu_guard = MenuCloseGuard(rbx);
    let _ = open_item_menu(rbx);
    say(
        log,
        "INFO",
        format!(
            "Traveling {} ({})...",
            field.display_name(),
            planter.display_name()
        ),
    );
    if !paths::goto_planter(ocr, rbx, field, speed, hive_slot) {
        return PlacementResult::Interrupted;
    }
    let Some((ix, iy)) = find_inventory_item(
        ocr,
        rbx,
        planter.ocr_queries(),
        false,
        INVENTORY_SCROLL,
        true,
        INVENTORY_MAX_SCROLLS,
    ) else {
        say(
            log,
            "WARN",
            format!(
                "Planters: {} not found in inventory.",
                planter.display_name()
            ),
        );
        return PlacementResult::Missing;
    };
    if input::stop_requested() {
        return PlacementResult::Interrupted;
    }
    say(
        log,
        "INFO",
        format!(
            "Placing {} in {}...",
            planter.display_name(),
            field.display_name()
        ),
    );
    click_client(rbx, ix, iy);
    if !click_planter_prompt(ocr, rbx, "Yes") {
        say(
            log,
            "WARN",
            format!(
                "Planters: placement confirmation timed out for {}.",
                planter.display_name()
            ),
        );
        return PlacementResult::Unconfirmed;
    }
    let res = read_placement_result(ocr, rbx);
    if res == PlacementResult::Placed {
        say(
            log,
            "SUCCESS",
            format!(
                "Placed {} in {}.",
                planter.display_name(),
                field.display_name()
            ),
        );
    }
    res
}

fn update_planter_time(
    rbx: &RobloxWindow,
    shared: &Arc<Mutex<PlantersState>>,
    slot_idx: usize,
    field: PlanterField,
    planter: PlanterKind,
    log: &LogFn,
) {
    let grow_time = field.grow_time(planter);
    if grow_time >= EMPTY_TIME {
        return;
    }
    let current_due = shared
        .lock()
        .map(|s| s.slots[slot_idx].harvest_time)
        .unwrap_or(EMPTY_TIME);
    let current_progress = 1.0 - ((current_due - now_unix()) as f64 / grow_time as f64);

    tap_key_times(Key::PageUp, 4, 25, 30);
    hyper_sleep(200);
    let mut rotated = false;
    for attempt in 0..20 {
        if input::stop_requested() {
            break;
        }
        if let Some(p) = detect_planter_bar_progress(rbx) {
            if (p - current_progress).abs() <= 0.10 {
                let due = now_unix() + ((1.0 - p) * grow_time as f64).round() as i64;
                if let Ok(mut s) = shared.lock() {
                    s.slots[slot_idx].harvest_time = due;
                }
                save_locked(shared);
                say(
                    log,
                    "INFO",
                    format!(
                        "Planters: {} in {} progress {:.0}%.",
                        planter.display_name(),
                        field.display_name(),
                        p * 100.0
                    ),
                );
                break;
            }
            hyper_sleep(2000);
            tap_key_times(Key::Period, 2, 40, 40);
            hyper_sleep(100);
            let p2 = detect_planter_bar_progress(rbx);
            tap_key_times(Key::Comma, 2, 40, 40);
            hyper_sleep(100);
            if let Some(v) = p2.filter(|v| (v - p).abs() <= 0.10) {
                let avg = (p + v) / 2.0;
                let due = now_unix() + ((1.0 - avg) * grow_time as f64).round() as i64;
                if let Ok(mut s) = shared.lock() {
                    s.slots[slot_idx].harvest_time = due;
                }
                save_locked(shared);
                say(
                    log,
                    "INFO",
                    format!(
                        "Planters: verified {} in {} progress {:.0}%.",
                        planter.display_name(),
                        field.display_name(),
                        avg * 100.0
                    ),
                );
                break;
            }
        }
        hyper_sleep(100);
        tap_key(Key::PageDown, 25);
        if attempt == 9 {
            tap_key_times(Key::Comma, 2, 40, 40);
            rotated = true;
        }
    }
    tap_key_times(Key::PageDown, 4, 25, 30);
    if rotated {
        tap_key_times(Key::Period, 2, 40, 40);
    }
    hyper_sleep(350);
}

fn finish_harvest(
    rbx: &RobloxWindow,
    shared: &Arc<Mutex<PlantersState>>,
    slot_idx: usize,
    field: PlanterField,
    planter: PlanterKind,
    speed: f64,
    hive_slot: u8,
    log: &LogFn,
) {
    let (gather_loot, convert_full) = {
        let Ok(mut s) = shared.lock() else { return };
        s.slots[slot_idx].clear();
        s.total_collected = s.total_collected.saturating_add(1);
        s.session_collected = s.session_collected.saturating_add(1);
        (s.gather_planter_loot, s.convert_full_bag_harvest)
    };
    save_locked(shared);
    say(
        log,
        "SUCCESS",
        format!(
            "Harvested {} in {}.",
            planter.display_name(),
            field.display_name()
        ),
    );
    if gather_loot {
        paths::loot_planter(speed);
    }
    if convert_full && backpack_is_full(rbx) {
        if gather_loot && field.needs_convert_sidestep() {
            paths::convert_sidestep(speed);
        }
        let _ = paths::walk_from_field(field, speed, hive_slot);
    }
}

fn harvest_slot(
    ocr: &WinOcr,
    rbx: &RobloxWindow,
    shared: &Arc<Mutex<PlantersState>>,
    slot_idx: usize,
    speed: f64,
    hive_slot: u8,
    log: &LogFn,
) -> bool {
    let (planter, field, wait_full) = {
        let Ok(s) = shared.lock() else { return false };
        let slot = &s.slots[slot_idx];
        let (Some(planter), Some(field)) = (slot.name, slot.field) else {
            return true;
        };
        (
            planter,
            field,
            s.harvest_mode == HarvestMode::Full && !slot.harvest_now,
        )
    };
    if !reset_and_wait_hive(ocr, rbx, 9000) {
        return false;
    }
    say(
        log,
        "INFO",
        format!(
            "Traveling {} ({}) to harvest...",
            field.display_name(),
            planter.display_name()
        ),
    );
    if !paths::goto_planter(ocr, rbx, field, speed, hive_slot) {
        return false;
    }
    if !find_planter_prompt(rbx, speed) {
        say(
            log,
            "WARN",
            format!(
                "Planters: phantom check for {} in {}.",
                planter.display_name(),
                field.display_name()
            ),
        );
        let found = find_inventory_item(
            ocr,
            rbx,
            planter.ocr_queries(),
            false,
            INVENTORY_SCROLL,
            true,
            INVENTORY_MAX_SCROLLS,
        )
        .is_some();
        input::hud::close_menu(rbx);
        if found {
            if let Ok(mut s) = shared.lock() {
                s.slots[slot_idx].clear();
            }
            save_locked(shared);
            say(
                log,
                "INFO",
                format!("Cleared phantom {}.", planter.display_name()),
            );
            return true;
        }
        return false;
    }
    if input::stop_requested() {
        return false;
    }
    say(
        log,
        "INFO",
        format!(
            "Harvesting {} in {}...",
            planter.display_name(),
            field.display_name()
        ),
    );
    tap_key(Key::E, 100);
    if !click_planter_prompt(ocr, rbx, if wait_full { "No" } else { "Yes" }) {
        let found = find_inventory_item(
            ocr,
            rbx,
            planter.ocr_queries(),
            false,
            INVENTORY_SCROLL,
            true,
            INVENTORY_MAX_SCROLLS,
        )
        .is_some();
        input::hud::close_menu(rbx);
        return found;
    }
    if wait_full {
        update_planter_time(rbx, shared, slot_idx, field, planter, log);
        return true;
    }
    finish_harvest(rbx, shared, slot_idx, field, planter, speed, hive_slot, log);
    true
}

pub fn run_if_needed(
    ocr: &WinOcr,
    rbx: &RobloxWindow,
    shared: &Arc<Mutex<PlantersState>>,
    speed: f64,
    hive_slot: u8,
    log: &LogFn,
) -> bool {
    let needed = shared.lock().is_ok_and(|s| s.needs_work(now_unix()));
    if !needed || input::stop_requested() {
        return false;
    }

    let queue = {
        let Ok(s) = shared.lock() else { return false };
        queue_harvests(&s.slots, now_unix())
    };
    for slot_idx in queue {
        for attempt in 0..HARVEST_ATTEMPTS {
            if input::stop_requested() {
                return true;
            }
            if harvest_slot(ocr, rbx, shared, slot_idx, speed, hive_slot, log) {
                break;
            }
            if input::stop_requested() {
                return true;
            }
            if attempt + 1 == HARVEST_ATTEMPTS {
                if let Ok(mut s) = shared.lock() {
                    let label = s.slots[slot_idx]
                        .name
                        .map(|p| p.display_name())
                        .unwrap_or("planter");
                    say(
                        log,
                        "ERROR",
                        format!("Planters: cleared {label} after {HARVEST_ATTEMPTS} failed harvest attempts."),
                    );
                    s.slots[slot_idx].clear();
                }
                save_locked(shared);
            }
        }
    }

    if input::stop_requested() {
        return true;
    }

    let levels = match read_nectar_levels(rbx) {
        Ok(lv) => {
            if let Ok(mut s) = shared.lock() {
                s.nectar_levels = lv.clone();
            }
            save_locked(shared);
            lv
        }
        Err(e) => {
            say(
                log,
                "WARN",
                format!("Planters: could not read nectar bars: {e}"),
            );
            return true;
        }
    };

    let (mut blocked, mut free_slots, mut available) = {
        let Ok(s) = shared.lock() else { return true };
        let blocked = BlockedSet::from_slots(&s.slots);
        let free: Vec<usize> = s
            .slots
            .iter()
            .enumerate()
            .filter_map(|(i, sl)| sl.is_empty().then_some(i))
            .collect();
        let used = PLANTER_SLOTS - free.len();
        let avail = (s.max_allowed_planters as usize)
            .min(PLANTER_SLOTS)
            .saturating_sub(used);
        (blocked, free, avail)
    };

    if available == 0 {
        return true;
    }

    let mut pending = Vec::new();
    for _ in 0..PLACEMENT_ATTEMPTS {
        if available == 0 || free_slots.is_empty() || input::stop_requested() {
            return true;
        }
        if pending.is_empty() {
            let now = now_unix();
            pending = {
                let Ok(mut s) = shared.lock() else {
                    return true;
                };
                let mut skipped = std::mem::take(&mut s.skipped_nectars);
                let plan = plan_auto(&s, &levels, &blocked, available, &mut skipped, now);
                s.skipped_nectars = skipped;
                plan
            };
            save_locked(shared);
            if pending.is_empty() {
                return true;
            }
        }
        let task = pending.remove(0);
        match place_planter(ocr, rbx, task.planter, task.field, speed, hive_slot, log) {
            PlacementResult::Placed => {
                let target_slot = free_slots.remove(0);
                if let Ok(mut s) = shared.lock() {
                    save_placed_planter(&mut s, target_slot, &task, now_unix());
                    record_placement_skip(&mut s.skipped_nectars, task.nectar);
                }
                save_locked(shared);
                blocked.fields.insert(task.field);
                blocked.planters.insert(task.planter);
                available -= 1;
            }
            PlacementResult::Busy => {
                blocked.fields.insert(task.field);
                pending.clear();
            }
            PlacementResult::Missing => {
                blocked.planters.insert(task.planter);
                pending.clear();
            }
            PlacementResult::Limit
            | PlacementResult::Unconfirmed
            | PlacementResult::Interrupted => {
                return true;
            }
        }
    }
    true
}

pub fn apply_action(
    shared: &Arc<Mutex<PlantersState>>,
    msg: &serde_json::Value,
    log: &LogFn,
) -> Result<(), String> {
    let action = msg.get("action").and_then(|v| v.as_str()).unwrap_or("");
    let slot_idx = msg
        .get("slot")
        .and_then(|v| v.as_u64())
        .map(|n| (n as usize).min(PLANTER_SLOTS - 1));
    let mut s = shared
        .lock()
        .map_err(|_| "Planters state lock poisoned".to_string())?;
    let now = now_unix();

    match action {
        "ready" => {
            if let Some(i) = slot_idx {
                if !s.slots[i].is_empty() {
                    s.slots[i].harvest_time = now - 1;
                    s.slots[i].harvest_now = true;
                }
            }
        }
        "clear" => {
            if let Some(i) = slot_idx {
                s.slots[i].clear();
            }
        }
        "adjustHour" => {
            if let Some(i) = slot_idx {
                let delta = msg.get("delta").and_then(|v| v.as_i64()).unwrap_or(0);
                if !s.slots[i].is_empty() && delta != 0 {
                    let base = s.slots[i].harvest_time.max(now);
                    let updated = (base + delta * 3600).max(now);
                    s.slots[i].harvest_time = updated;
                    s.slots[i].est_percent = ((updated - now) / 864).clamp(0, 100) as f64;
                }
            }
        }
        "addSlot" => {
            let i = slot_idx.ok_or("Missing slot index")?;
            let planter: PlanterKind = serde_json::from_value(
                msg.get("planter")
                    .cloned()
                    .unwrap_or(serde_json::Value::Null),
            )
            .map_err(|_| "Invalid planter")?;
            let field: PlanterField = serde_json::from_value(
                msg.get("field").cloned().unwrap_or(serde_json::Value::Null),
            )
            .map_err(|_| "Invalid field")?;
            for (other_idx, sl) in s.slots.iter().enumerate() {
                if other_idx == i {
                    continue;
                }
                if sl.field == Some(field) {
                    return Err(format!(
                        "{} is already used in Slot {}.",
                        field.display_name(),
                        other_idx + 1
                    ));
                }
                if sl.name == Some(planter) {
                    return Err(format!(
                        "{} is already used in Slot {}.",
                        planter.display_name(),
                        other_idx + 1
                    ));
                }
            }
            let hours = msg
                .get("hours")
                .and_then(|v| v.as_i64())
                .unwrap_or(0)
                .clamp(0, 23);
            let mins = msg
                .get("mins")
                .and_then(|v| v.as_i64())
                .unwrap_or(0)
                .clamp(0, 59);
            let secs = msg
                .get("secs")
                .and_then(|v| v.as_i64())
                .unwrap_or(0)
                .clamp(0, 59);
            let remaining = hours * 3600 + mins * 60 + secs;
            s.slots[i] = config::PlanterSlotState {
                name: Some(planter),
                field: Some(field),
                nectar: Some(field.nectar()),
                harvest_time: now + remaining,
                est_percent: (remaining / 864).clamp(0, 100) as f64,
                harvest_now: false,
            };
        }
        "applyPreset" => {
            let preset: NectarPreset = serde_json::from_value(
                msg.get("preset")
                    .cloned()
                    .unwrap_or(serde_json::Value::Null),
            )
            .map_err(|_| "Invalid nectar preset")?;
            s.apply_nectar_preset(preset);
            s.normalize();
            say(log, "INFO", format!("Applied {preset:?} nectar preset."));
        }
        "resetStats" => {
            s.session_collected = 0;
        }
        _ => return Err(format!("Unknown planter action: {action}")),
    }

    s.normalize();
    save_planters(&s)
}
