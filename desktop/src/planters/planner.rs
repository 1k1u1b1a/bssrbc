use std::collections::{BTreeMap, BTreeSet};

use super::{
    config::{HarvestMode, PlanterSlotState, PlantersState},
    data::{
        Nectar, PlanterField, PlanterKind, AUTO_HOURS, COVERAGE_SECONDS, DAY_SECONDS, HOUR_SECS,
        NECTAR_CAP, PLANTER_SLOTS, SECONDS_PER_PERCENT, SYNC_WINDOW_AUTO,
    },
};

#[derive(Debug, Clone, PartialEq)]
pub struct PlannedTask {
    pub planter: PlanterKind,
    pub field: PlanterField,
    pub nectar: Nectar,
    pub bit: u32,
    pub seconds: i64,
    pub grow_time: i64,
    pub rate: f64,
    pub estimate: f64,
    pub repeat: bool,
}

#[derive(Debug, Clone, Default)]
pub struct BlockedSet {
    pub fields: BTreeSet<PlanterField>,
    pub planters: BTreeSet<PlanterKind>,
}

impl BlockedSet {
    pub fn from_slots(slots: &[PlanterSlotState; PLANTER_SLOTS]) -> Self {
        let mut blocked = Self::default();
        for slot in slots {
            if let (Some(planter), Some(field)) = (slot.name, slot.field) {
                blocked.planters.insert(planter);
                blocked.fields.insert(field);
            }
        }
        blocked
    }
}

pub fn queue_harvests(slots: &[PlanterSlotState; PLANTER_SLOTS], now: i64) -> Vec<usize> {
    let mut queue = Vec::new();
    for (idx, slot) in slots.iter().enumerate() {
        if slot.is_empty() {
            continue;
        }
        if slot.harvest_now || slot.harvest_time <= now {
            queue.push(idx);
        }
    }
    queue
}

pub fn save_placed_planter(
    state: &mut PlantersState,
    slot_index: usize,
    task: &PlannedTask,
    now: i64,
) {
    let mut due = now + task.seconds;
    let mut estimate = task.estimate;

    if state.harvest_mode == HarvestMode::Timed {
        due = now
            + task
                .grow_time
                .min((state.harvest_interval_hours * HOUR_SECS as f64).round() as i64);
        for slot in &state.slots {
            if !slot.is_empty() && !slot.harvest_now && slot.harvest_time > now {
                due = due.min(slot.harvest_time);
            }
        }
        estimate = ((due - now) as f64 * task.rate / SECONDS_PER_PERCENT).min(NECTAR_CAP);
    }

    state.slots[slot_index] = PlanterSlotState {
        name: Some(task.planter),
        field: Some(task.field),
        nectar: Some(task.nectar),
        harvest_time: due,
        est_percent: estimate,
        harvest_now: false,
    };

    state.last_nectar_field.insert(task.nectar, task.field);

    if state.harvest_mode == HarvestMode::Full {
        return;
    }

    for idx in 0..PLANTER_SLOTS {
        if idx == slot_index {
            continue;
        }
        let reduction = state.slots[idx].harvest_time - due;
        if state.slots[idx].is_empty()
            || state.slots[idx].harvest_now
            || reduction <= 0
            || reduction >= SYNC_WINDOW_AUTO
        {
            continue;
        }
        if let (Some(name), Some(field)) = (state.slots[idx].name, state.slots[idx].field) {
            if let Some(entry) = field.planter_entry(name) {
                let saved = (state.slots[idx].est_percent
                    - (reduction as f64) * entry.rate / SECONDS_PER_PERCENT)
                    .max(0.0);
                state.slots[idx].harvest_time = due;
                state.slots[idx].est_percent = saved;
            }
        }
    }
}

pub fn record_placement_skip(skipped: &mut BTreeMap<Nectar, u32>, placed_nectar: Nectar) {
    skipped.remove(&placed_nectar);
    for count in skipped.values_mut() {
        *count = count.saturating_add(1);
    }
}

pub fn plan_auto(
    state: &PlantersState,
    levels: &BTreeMap<Nectar, f64>,
    blocked: &BlockedSet,
    limit: usize,
    skipped: &mut BTreeMap<Nectar, u32>,
    now: i64,
) -> Vec<PlannedTask> {
    if state.harvest_mode != HarvestMode::Auto {
        return plan_cycle(state, levels, blocked, limit, skipped, now, 0, None);
    }

    let mut best = Vec::new();
    let mut best_loss = Vec::new();
    for hours in AUTO_HOURS {
        let cycle = (hours * HOUR_SECS as f64).round() as i64;
        let tasks = plan_cycle(
            state,
            levels,
            blocked,
            limit,
            skipped,
            now,
            cycle,
            Some(&mut best_loss),
        );
        if !tasks.is_empty() {
            best = tasks;
        }
    }
    best
}

#[derive(Clone)]
struct PendingEvent {
    seconds: i64,
    estimate: f64,
}

struct Need {
    minimum: f64,
    current: f64,
    events: Vec<PendingEvent>,
    choices: Vec<PlannedTask>,
    credit: u32,
}

#[derive(Clone)]
struct GroupOption {
    tasks: Vec<PlannedTask>,
    repeats: u32,
    deficit: f64,
    reserve: f64,
}

#[derive(Clone)]
struct PlanState {
    tasks: Vec<PlannedTask>,
    credit: u32,
    reserve: f64,
    repeats: u32,
}

#[allow(clippy::too_many_arguments)]
fn plan_cycle(
    state: &PlantersState,
    levels: &BTreeMap<Nectar, f64>,
    blocked: &BlockedSet,
    limit: usize,
    skipped: &mut BTreeMap<Nectar, u32>,
    now: i64,
    cycle: i64,
    mut best_loss: Option<&mut Vec<f64>>,
) -> Vec<PlannedTask> {
    if limit == 0 {
        return Vec::new();
    }

    let fixed = state.harvest_mode == HarvestMode::Timed;
    if fixed && (!state.harvest_interval_hours.is_finite() || state.harvest_interval_hours <= 0.0) {
        return Vec::new();
    }

    let mut horizon = if fixed {
        (state.harvest_interval_hours * HOUR_SECS as f64).round() as i64
    } else {
        0
    };
    if cycle > 0 {
        horizon = cycle + COVERAGE_SECONDS;
    }
    if fixed {
        for slot in &state.slots {
            if !slot.is_empty() && !slot.harvest_now && slot.harvest_time > now {
                horizon = horizon.min(slot.harvest_time - now);
            }
        }
    }

    let mut available_planters = 0u32;
    for planter in PlanterKind::ALL {
        if state.allowed_planters.contains(&planter) && !blocked.planters.contains(&planter) {
            available_planters |= planter.bit();
        }
    }

    let mut needs = Vec::new();
    for (i, prio) in state.nectar_priorities.iter().enumerate() {
        let rank = (i + 1) as u32;
        let Some(nectar) = prio.nectar else {
            break;
        };
        let Some(&current) = levels.get(&nectar) else {
            continue;
        };

        let last_field = state.last_nectar_field.get(&nectar).copied();
        let mut events = Vec::new();
        for slot in &state.slots {
            if slot.is_empty() || slot.nectar != Some(nectar) {
                continue;
            }
            events.push(PendingEvent {
                seconds: (slot.harvest_time - now).max(0),
                estimate: slot.est_percent,
            });
        }

        let sipping = state.gather_field_sipping
            && !state.only_gather_in_planter_field
            && state.live_field.is_some_and(|f| f.nectar() == nectar);

        let mut choices = Vec::new();
        for field in PlanterField::ALL {
            if field.nectar() != nectar || blocked.fields.contains(&field) {
                continue;
            }
            if sipping && state.live_field != Some(field) {
                continue;
            }
            if !sipping && !state.allowed_fields.contains(&field) {
                continue;
            }
            for entry in field.entries() {
                if (available_planters & entry.planter.bit()) == 0 {
                    continue;
                }
                let mut seconds = if fixed {
                    horizon.min(entry.grow_time)
                } else {
                    entry.grow_time
                };
                if cycle > 0 {
                    seconds = cycle.min(entry.grow_time);
                }
                let estimate =
                    ((seconds as f64) * entry.rate / SECONDS_PER_PERCENT).min(NECTAR_CAP);
                horizon = horizon.max(seconds);
                choices.push(PlannedTask {
                    planter: entry.planter,
                    field,
                    nectar,
                    bit: entry.planter.bit(),
                    seconds,
                    grow_time: entry.grow_time,
                    rate: entry.rate,
                    estimate,
                    repeat: last_field == Some(field),
                });
            }
        }

        if choices.is_empty() || !events.is_empty() {
            skipped.remove(&nectar);
            if choices.is_empty() {
                continue;
            }
        }

        let credit = if events.is_empty() {
            let count = *skipped.entry(nectar).or_insert(0);
            let threshold = rank * state.max_allowed_planters as u32;
            count.saturating_add(1).saturating_sub(threshold)
        } else {
            0
        };

        needs.push(Need {
            minimum: prio.min_percent as f64,
            current,
            events,
            choices,
            credit,
        });
    }

    let boundary = PendingEvent {
        seconds: horizon,
        estimate: 0.0,
    };

    let mut states: BTreeMap<u32, PlanState> = BTreeMap::new();
    states.insert(
        0,
        PlanState {
            tasks: Vec::new(),
            credit: 0,
            reserve: 0.0,
            repeats: 0,
        },
    );

    let mut tied = true;
    let mut loss = Vec::with_capacity(needs.len());

    for (rank_idx, need) in needs.iter().enumerate() {
        let mut groups: Vec<(Vec<PlannedTask>, u32, u32)> = vec![(Vec::new(), 0u32, 0u32)];
        let mut previous: Option<PlanterField> = None;
        let mut snapshot_len = 1usize;

        for task in &need.choices {
            if previous != Some(task.field) {
                snapshot_len = groups.len();
                previous = Some(task.field);
            }
            for i in 0..snapshot_len {
                let (_, mask, repeats) = groups[i];
                if (mask & task.bit) != 0 || groups[i].0.len() >= limit {
                    continue;
                }
                let mut tasks = groups[i].0.clone();
                tasks.push(task.clone());
                groups.push((tasks, mask | task.bit, repeats + u32::from(task.repeat)));
            }
        }

        let mut options: BTreeMap<u32, GroupOption> = BTreeMap::new();
        for (tasks, mask, repeats) in groups {
            let mut events = need.events.clone();
            for t in &tasks {
                events.push(PendingEvent {
                    seconds: t.seconds,
                    estimate: t.estimate,
                });
            }
            events.push(boundary.clone());
            events.sort_by_key(|e| e.seconds);

            let mut level = need.current;
            let mut elapsed = 0i64;
            let mut missed = 0.0f64;

            for event in events {
                if event.seconds > horizon {
                    break;
                }
                let span = (event.seconds - elapsed) as f64;
                if cycle > 0 && need.minimum > 0.0 {
                    let buffer = (level - need.minimum).max(0.0) * SECONDS_PER_PERCENT;
                    missed += (span - buffer).max(0.0);
                }
                level = ((level - span / SECONDS_PER_PERCENT).max(0.0) + event.estimate)
                    .min(NECTAR_CAP);
                elapsed = event.seconds;
            }

            let mut deficit = (need.minimum - level).max(0.0);
            if cycle > 0 && horizon > 0 {
                let downtime = (missed / horizon as f64 * DAY_SECONDS as f64).round();
                deficit += downtime * (NECTAR_CAP + 1.0);
            }
            let reserve = (NECTAR_CAP - level) * (NECTAR_CAP - level);

            let replace = match options.get(&mask) {
                None => true,
                Some(best) => {
                    deficit < best.deficit
                        || (deficit == best.deficit
                            && (repeats < best.repeats
                                || (repeats == best.repeats && reserve < best.reserve)))
                }
            };
            if replace {
                options.insert(
                    mask,
                    GroupOption {
                        tasks,
                        repeats,
                        deficit,
                        reserve,
                    },
                );
            }
        }

        let mut best_deficit = if cycle > 0 {
            (DAY_SECONDS as f64 + 1.0) * (NECTAR_CAP + 1.0)
        } else {
            NECTAR_CAP
        };
        let mut next_states: BTreeMap<u32, PlanState> = BTreeMap::new();

        for (&used, st) in &states {
            for (&mask, option) in &options {
                if (used & mask) != 0 || st.tasks.len() + option.tasks.len() > limit {
                    continue;
                }
                if option.deficit > best_deficit {
                    continue;
                }
                if option.deficit < best_deficit {
                    best_deficit = option.deficit;
                    next_states.clear();
                }

                let key = used | mask;
                let credit = st.credit + if mask != 0 { need.credit } else { 0 };
                let reserve = st.reserve + option.reserve;
                let repeats = st.repeats + option.repeats;

                let skip = match next_states.get(&key) {
                    Some(best) => {
                        credit < best.credit
                            || (credit == best.credit
                                && (repeats > best.repeats
                                    || (repeats == best.repeats && reserve >= best.reserve)))
                    }
                    None => false,
                };
                if skip {
                    continue;
                }

                let mut tasks = st.tasks.clone();
                tasks.extend(option.tasks.iter().cloned());
                next_states.insert(
                    key,
                    PlanState {
                        tasks,
                        credit,
                        reserve,
                        repeats,
                    },
                );
            }
        }

        if cycle > 0 {
            if let Some(prev_loss) = best_loss.as_deref() {
                if tied && !prev_loss.is_empty() {
                    if best_deficit > prev_loss[rank_idx] {
                        return Vec::new();
                    }
                    tied = best_deficit == prev_loss[rank_idx];
                }
            }
            loss.push(best_deficit);
        }
        states = next_states;
    }

    if cycle > 0 {
        if let Some(prev_loss) = best_loss.as_deref_mut() {
            if tied && !prev_loss.is_empty() {
                return Vec::new();
            }
            *prev_loss = loss;
        }
    }

    let mut best: Option<PlanState> = None;
    for st in states.into_values() {
        let better = match &best {
            None => true,
            Some(cur) => {
                st.tasks.len() > cur.tasks.len()
                    || (st.tasks.len() == cur.tasks.len()
                        && (st.credit > cur.credit
                            || (st.credit == cur.credit
                                && (st.repeats < cur.repeats
                                    || (st.repeats == cur.repeats && st.reserve < cur.reserve)))))
            }
        };
        if better {
            best = Some(st);
        }
    }

    best.map(|b| b.tasks).unwrap_or_default()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn levels(vals: [(Nectar, f64); 5]) -> BTreeMap<Nectar, f64> {
        vals.into_iter().collect()
    }

    #[test]
    fn prioritizes_highest_ranked_deficient_nectar() {
        let mut state = PlantersState::default();
        state.enabled = true;
        state.harvest_mode = HarvestMode::Timed;
        let lv = levels([
            (Nectar::Comforting, 20.0),
            (Nectar::Motivating, 20.0),
            (Nectar::Satisfying, 90.0),
            (Nectar::Refreshing, 90.0),
            (Nectar::Invigorating, 90.0),
        ]);
        let mut skipped = BTreeMap::new();
        let tasks = plan_auto(&state, &lv, &BlockedSet::default(), 3, &mut skipped, 1_000);
        assert_eq!(tasks.len(), 3);
        assert!(tasks.iter().any(|t| t.nectar == Nectar::Comforting));
        assert!(tasks.iter().any(|t| t.nectar == Nectar::Motivating));
        let mut mask = 0u32;
        let mut fields = BTreeSet::new();
        for t in &tasks {
            assert_eq!(mask & t.bit, 0);
            mask |= t.bit;
            assert!(fields.insert(t.field));
        }
    }

    #[test]
    fn auto_cycle_optimizer_picks_valid_plan() {
        let mut state = PlantersState::default();
        state.enabled = true;
        state.harvest_mode = HarvestMode::Auto;
        let lv = levels([
            (Nectar::Comforting, 50.0),
            (Nectar::Motivating, 40.0),
            (Nectar::Satisfying, 80.0),
            (Nectar::Refreshing, 80.0),
            (Nectar::Invigorating, 80.0),
        ]);
        let mut skipped = BTreeMap::new();
        let tasks = plan_auto(&state, &lv, &BlockedSet::default(), 3, &mut skipped, 1_000);
        assert!(!tasks.is_empty());
        assert!(tasks.len() <= 3);
        assert!(tasks.iter().any(|t| t.nectar == Nectar::Comforting));
    }

    #[test]
    fn sipping_uses_live_rbc_field_even_when_unchecked() {
        let mut state = PlantersState::default();
        state.enabled = true;
        state.harvest_mode = HarvestMode::Timed;
        state.gather_field_sipping = true;
        state.only_gather_in_planter_field = false;
        state.live_field = Some(PlanterField::Bamboo);
        state.allowed_fields.remove(&PlanterField::Bamboo);
        let lv = levels([
            (Nectar::Comforting, 10.0),
            (Nectar::Motivating, 100.0),
            (Nectar::Satisfying, 100.0),
            (Nectar::Refreshing, 100.0),
            (Nectar::Invigorating, 100.0),
        ]);
        let mut skipped = BTreeMap::new();
        let tasks = plan_auto(&state, &lv, &BlockedSet::default(), 1, &mut skipped, 1_000);
        assert_eq!(tasks.len(), 1);
        assert_eq!(tasks[0].field, PlanterField::Bamboo);
    }

    #[test]
    fn sync_window_pulls_nearby_slot_forward_and_reduces_estimate() {
        let mut state = PlantersState::default();
        state.enabled = true;
        state.harvest_mode = HarvestMode::Timed;
        state.harvest_interval_hours = 2.0;
        let now = 10_000;
        state.slots[0] = PlanterSlotState {
            name: Some(PlanterKind::BlueClay),
            field: Some(PlanterField::PineTree),
            nectar: Some(Nectar::Comforting),
            harvest_time: now + 7500,
            est_percent: 25.0,
            harvest_now: false,
        };
        let task = PlannedTask {
            planter: PlanterKind::Candy,
            field: PlanterField::Strawberry,
            nectar: Nectar::Refreshing,
            bit: PlanterKind::Candy.bit(),
            seconds: 7200,
            grow_time: 9612,
            rate: 1.5,
            estimate: 12.5,
            repeat: false,
        };
        save_placed_planter(&mut state, 1, &task, now);
        assert_eq!(state.slots[0].harvest_time, now + 7200);
        assert!(state.slots[0].est_percent < 25.0);
        assert_eq!(state.slots[1].harvest_time, now + 7200);
    }
}
