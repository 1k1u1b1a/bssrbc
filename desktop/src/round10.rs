use super::*;
use crate::{
    cactus_scan::{self, group},
    paths,
};
use std::collections::HashMap;

const GROUND_CHECK: Duration = Duration::from_millis(1600);
const VISION_TIMEOUT: Duration = Duration::from_secs(4);

#[derive(Clone, Copy)]
struct FieldGoal(u8);

impl FieldGoal {
    fn new(field: FieldId, before: u8) -> Self {
        Self((before + [3, 3, 4][group(field)]).min(10))
    }

    fn verified(self, defeated: u8, sightings: gathering::MowerSightings, now: Instant) -> bool {
        defeated >= self.0 && sightings.gone(now)
    }
}

#[derive(Default)]
struct Tour {
    checked: HashSet<FieldId>,
    stung: HashSet<FieldId>,
    cleared: [bool; 3],
    targets: Option<[FieldId; 2]>,
}

impl Tour {
    fn needs_check(&self, field: FieldId) -> bool {
        !self.cleared[group(field)] && !self.checked.contains(&field)
    }
    fn record(&mut self, field: FieldId, cleared: bool) {
        self.checked.insert(field);
        self.cleared[group(field)] = cleared;
    }
    fn next(&self, at: Option<FieldId>) -> Option<FieldId> {
        use FieldId::*;
        let Some(targets) = self.targets else {
            return [PineTree, Pumpkin, Cactus]
                .into_iter()
                .find(|&f| self.needs_check(f));
        };
        for target in targets {
            if self.needs_check(target) {
                return Some(target);
            }
            let set = cactus_scan::COGMOWER_SETS_R10[2 - group(target)];
            if let Some(next) = set
                .iter()
                .copied()
                .filter(|&f| self.needs_check(f))
                .min_by_key(|&f| {
                    at.and_then(|a| paths::shortest_hops(a, f))
                        .map_or(usize::MAX, |r| r.len())
                })
            {
                return Some(next);
            }
        }
        None
    }

    fn stinger(
        &mut self,
        field: FieldId,
        sightings: gathering::MowerSightings,
        enabled: bool,
        slot: u8,
        mut tap: impl FnMut(u8),
    ) -> bool {
        if !enabled
            || !self.needs_check(field)
            || !sightings.confirmed(Instant::now())
            || !self.stung.insert(field)
        {
            return false;
        }
        tap(slot.clamp(1, 7));
        true
    }
}

#[derive(Default)]
struct CombatKeys {
    held: Vec<Key>,
    page_up_held: bool,
    taps: u8,
    next: Option<Instant>,
}

impl CombatKeys {
    fn steer(&mut self, vision: &Vision, direction: Option<gathering::Point>) {
        let keys = direction.map(gathering::steer_keys).unwrap_or_default();
        gathering::hold_keys(&mut self.held, &keys);
        vision.combat_command(direction);
    }

    fn camera_event(&mut self, now: Instant) -> Option<bool> {
        if self.taps == 8 || self.next.is_some_and(|t| t > now) {
            return None;
        }
        self.page_up_held = !self.page_up_held;
        if !self.page_up_held {
            self.taps += 1;
        }
        self.next = Some(now + Duration::from_millis(if self.page_up_held { 25 } else { 30 }));
        Some(self.page_up_held)
    }

    fn aim(&mut self, now: Instant) {
        match self.camera_event(now) {
            Some(true) => input::key_down(Key::PageUp),
            Some(false) => input::key_up(Key::PageUp),
            None => {}
        }
    }

    fn release(&mut self) {
        gathering::release_keys(&mut self.held);
        if self.page_up_held {
            input::key_up(Key::PageUp);
            self.page_up_held = false;
        }
    }
}

impl Drop for CombatKeys {
    fn drop(&mut self) {
        self.release();
    }
}

struct Round<'a> {
    ocr: &'a WinOcr,
    rbx: &'a RobloxWindow,
    watch: &'a CogmowerWatch,
    settings: &'a ChallengeSettings,
    progress: &'a objectives::Progress,
    log: &'a LogFn,
}

enum Visit {
    Empty,
    Cleared { aligned: bool },
    VisionLost,
    Unconfirmed,
    MowersCleared,
    Interrupted,
}

fn scan_shortcut(at: Option<FieldId>, tour: &Tour) -> Option<FieldId> {
    at.filter(|f| {
        matches!(f, FieldId::PineTree | FieldId::Pumpkin)
            && tour.cleared[group(*f)]
            && tour.targets.is_none()
    })
}

fn scan_approach(from: FieldId) -> Option<[&'static [paths::field_routes::Step]; 2]> {
    use paths::field_routes::{find, Step::*};
    let (id, split, detour): (_, _, &'static [_]) = match from {
        FieldId::PineTree => (
            "pinetocac",
            7,
            &[Right(2), Walk(13., &[Key::S]), Walk(12.5, &[Key::D])],
        ),
        FieldId::Pumpkin => (
            "pumptocac",
            5,
            &[Walk(13., &[Key::S]), Walk(12.5, &[Key::D])],
        ),
        _ => return None,
    };
    Some([find(id)?.steps.get(..split)?, detour])
}

const DETECT15_SCAN_MS: u64 = 12_000;
const DETECT15_CONF: f32 = 0.55;
const DETECT15_MIN_DRIFT: f32 = 0.012;
const DETECT15_MIN_HITS: u32 = 3;
const DETECT15_MATCH_RADIUS: f32 = 0.04;

#[derive(Debug, Clone, serde::Deserialize)]
struct Zones15 {
    #[serde(rename = "PineTree")]
    pine_tree: Vec<[f32; 2]>,
    #[serde(rename = "Pumpkin")]
    pumpkin: Vec<[f32; 2]>,
    #[serde(rename = "Cactus")]
    cactus: Vec<[f32; 2]>,
}

impl Zones15 {
    fn load_default() -> Result<Self, String> {
        let bytes = &include_bytes!("../../model/zones_15bee.json")[..];
        let zones: Self = serde_json::from_slice(bytes)
            .map_err(|e| format!("Invalid embedded 15-bee zones: {e}"))?;
        if zones.pine_tree.len() < 3 || zones.pumpkin.len() < 3 || zones.cactus.len() < 3 {
            return Err("15-bee zones must have at least 3 vertices each.".into());
        }
        Ok(zones)
    }

    fn polygons(&self) -> [(FieldId, &[[f32; 2]]); 3] {
        [
            (FieldId::PineTree, &self.pine_tree),
            (FieldId::Pumpkin, &self.pumpkin),
            (FieldId::Cactus, &self.cactus),
        ]
    }
}

fn pick_upper_field(counts: &HashMap<FieldId, u32>) -> Option<FieldId> {
    [FieldId::PineTree, FieldId::Pumpkin, FieldId::Cactus]
        .into_iter()
        .enumerate()
        .filter_map(|(idx, f)| {
            let hits = counts.get(&f).copied().unwrap_or(0);
            (hits > 0).then_some((f, hits, std::cmp::Reverse(idx)))
        })
        .max_by_key(|&(_, hits, rev_idx)| (hits, rev_idx))
        .map(|(f, _, _)| f)
}

fn detect15_route_id(field: FieldId) -> Option<&'static str> {
    match field {
        FieldId::Cactus => Some("detect15tocac"),
        FieldId::PineTree => Some("detect15topine"),
        FieldId::Pumpkin => Some("detect15topump"),
        _ => None,
    }
}

fn follow_detect15_to(rbx: &RobloxWindow, speed: f64, field: FieldId) -> bool {
    let Some(id) = detect15_route_id(field) else {
        return false;
    };
    let Some(trip) = paths::field_routes::find(id) else {
        return false;
    };
    trip.follow(rbx, speed).is_ok() && paths::field_routes::active(rbx)
}

impl Round<'_> {
    fn active(&self) -> bool {
        !input::stop_requested() && gathering::focused(self.rbx)
    }

    fn travel(&self, at: Option<FieldId>, field: FieldId) -> bool {
        if let Some((start, hops)) = at.and_then(|f| paths::shortest_hops(f, field).map(|p| (f, p)))
        {
            say(
                self.log,
                "INFO",
                format!("R10: {start:?} → {field:?} via {hops:?}"),
            );
            paths::follow_hops(self.rbx, self.settings.movespeed, start, &hops)
        } else {
            self.travel_from_hive(field, false)
        }
    }

    fn scan(&self, shortcut: Option<FieldId>) -> Option<[FieldId; 2]> {
        let mut assets = YoloDetector::load_aerial()
            .and_then(|model| cactus_scan::CactusZones::load_default().map(|zones| (model, zones)));
        if let Err(e) = &assets {
            say(
                self.log,
                "WARN",
                format!("Cactus scan unavailable ({e}). Scouting on foot."),
            );
        }
        let mut counts = HashMap::new();
        (self.settings.event)(RunEvent::Pathing("Round 10: scanning from Cactus".into()));
        let speed = self.settings.movespeed;
        let scan_view = |view: &'static str| {
            if let Ok((model, zones)) = &mut assets {
                cactus_scan::scan_view(
                    model,
                    self.rbx,
                    zones,
                    view,
                    self.watch.cactus_capture.as_ref(),
                    &mut counts,
                );
            }
        };
        let success = if let Some(from) = shortcut {
            say(
                self.log,
                "INFO",
                format!("R10: taking the {from:?} shortcut to the Cactus scan and Strawberry."),
            );
            let base = paths::field_routes::find("cacdetecttostraw")?;
            for steps in scan_approach(from)? {
                let approach = paths::field_routes::Trip { steps, ..*base };
                if !self.active() || approach.follow(self.rbx, speed).is_err() {
                    return None;
                }
            }
            paths::scan_and_descend(self.rbx, speed, scan_view)
        } else {
            paths::cactus_scan(self.rbx, speed, scan_view)
        };
        if !success {
            return None;
        }
        let targets = cactus_scan::targets(&counts);
        say(
            self.log,
            "INFO",
            format!("R10 Cactus: {targets:?}. Frame counts: {counts:?}."),
        );
        Some(targets)
    }

    fn scan_15bee_and_enter(&self) -> Option<FieldId> {
        let speed = self.settings.movespeed;
        let approach = paths::field_routes::find("roseto15detect")?;
        let mut assets = YoloDetector::load_aerial()
            .and_then(|model| Zones15::load_default().map(|zones| (model, zones)));
        if let Err(e) = &assets {
            say(
                self.log,
                "WARN",
                format!("15-bee detect unavailable ({e}). Walking straight to Pine Tree."),
            );
        }
        (self.settings.event)(RunEvent::Pathing("Round 10: 15-bee zone detect".into()));
        say(self.log, "INFO", "R10: running roseto15detect from Rose.");
        if approach.follow(self.rbx, speed).is_err() || !paths::field_routes::active(self.rbx) {
            return None;
        }
        input::tap_key_times(Key::PageDown, 3, 45, 45);
        hyper_sleep(180);
        let mut tracker = cactus_scan::MotionTracker::new(
            DETECT15_MATCH_RADIUS,
            DETECT15_MIN_DRIFT,
            DETECT15_MIN_HITS,
        );
        let mut raw_counts = HashMap::new();
        let mut scan_elapsed_ms = 0u128;
        let mut exited_early = false;
        if let Ok((model, zones)) = &mut assets {
            let started = Instant::now();
            let scan_limit = Duration::from_millis(DETECT15_SCAN_MS);
            let polys = zones.polygons();
            while started.elapsed() < scan_limit && paths::field_routes::active(self.rbx) {
                if let Ok(img) = crate::roblox::capture_game_frame(self.rbx) {
                    if !img.is_black() {
                        if let Ok(dets) =
                            model.detect(&img.bgra, img.width, img.height, DETECT15_CONF)
                        {
                            let (w, h) = (img.width as f32, img.height as f32);
                            let mut pts_by_field: HashMap<FieldId, Vec<[f32; 2]>> = HashMap::new();
                            for d in dets.iter().filter(|d| {
                                d.kind == crate::detector::DetectionKind::Cogmower
                                    && d.confidence > DETECT15_CONF
                            }) {
                                let px = (d.x as f32 + d.width as f32 * 0.5) / w;
                                let py = (d.y as f32 + d.height as f32 * 0.8) / h;
                                for &(field, poly) in &polys {
                                    if cactus_scan::point_in_polygon(px, py, poly) {
                                        pts_by_field.entry(field).or_default().push([px, py]);
                                    }
                                }
                            }
                            for &field in pts_by_field.keys() {
                                *raw_counts.entry(field).or_insert(0) += 1;
                            }
                            tracker.observe_points(&pts_by_field);
                            if pick_upper_field(&tracker.moving_counts()).is_some() {
                                exited_early = true;
                                break;
                            }
                        }
                    }
                }
                hyper_sleep(cactus_scan::DEFAULT_SCAN_GAP_MS);
            }
            scan_elapsed_ms = started.elapsed().as_millis();
        }
        if !paths::field_routes::active(self.rbx) {
            return None;
        }
        input::tap_key_times(Key::PageUp, 3, 45, 45);
        let counts = tracker.moving_counts();
        let target = pick_upper_field(&counts).unwrap_or(FieldId::PineTree);
        say(
            self.log,
            "INFO",
            format!(
                "R10 15-bee detect chose {target:?} in {:.1}s{} Moving hits: {counts:?} (raw: {raw_counts:?}).",
                scan_elapsed_ms as f64 / 1000.0,
                if exited_early { " (early exit)." } else { "." }
            ),
        );
        if !follow_detect15_to(self.rbx, speed, target) {
            return None;
        }
        Some(target)
    }

    fn travel_from_hive(&self, field: FieldId, already_at_hive: bool) -> bool {
        let s = self.settings;
        say(
            self.log,
            "INFO",
            format!("R10: traveling from hive to {field:?}."),
        );
        if !already_at_hive && !paths::reset_and_wait_hive(self.ocr, self.rbx, 7500) {
            return false;
        }
        if !self.active()
            || !paths::travel_to_field(self.ocr, self.rbx, field, s.movespeed, s.hive_slot)
        {
            return false;
        }
        self.active()
    }

    fn visit(&self, field: FieldId, goal: FieldGoal, tour: &mut Tour) -> Visit {
        let watch = self.watch;
        say(
            self.log,
            "INFO",
            format!("R10: checking {field:?} for nearby Cogmowers."),
        );
        let Some(detector) = watch.detector.as_deref() else {
            return Visit::VisionLost;
        };
        Vision::combat(
            detector,
            self.rbx,
            self.settings.movespeed,
            field,
            self.settings.r10_combat_overlay,
            |vision| {
                let mut start = Instant::now();
                let mut searched = false;
                let mut keys = CombatKeys::default();
                while self.active() && !vision.sightings().confirmed(Instant::now()) {
                    if self.progress.mowers_complete() {
                        return Visit::MowersCleared;
                    }
                    if input::is_paused() {
                        keys.release();
                        vision.combat_command(None);
                        hyper_sleep(1);
                        start = Instant::now();
                        continue;
                    }
                    let seen = vision.sightings();
                    keys.steer(vision, seen.entry_direction(Instant::now()));
                    if start.elapsed() >= VISION_TIMEOUT {
                        return Visit::VisionLost;
                    }
                    if start.elapsed() >= GROUND_CHECK && seen.empty_view(Instant::now()) {
                        if !searched {
                            searched = true;
                            say(
                                self.log,
                                "INFO",
                                format!("R10: looking around {field:?} for Cogmowers."),
                            );
                            vision.search_around(self.rbx, self.settings.movespeed, 3.0, &|| {
                                self.progress.mowers_complete()
                                    || vision.sightings().visible(Instant::now())
                            });
                            start = Instant::now();
                            continue;
                        }
                        say(
                            self.log,
                            "INFO",
                            format!("R10: no confirmed Cogmowers in {field:?}."),
                        );
                        return Visit::Empty;
                    }
                    std::thread::sleep(Duration::from_millis(8));
                }
                if !self.active() {
                    return Visit::Interrupted;
                }
                if self.progress.mowers_complete() {
                    return Visit::MowersCleared;
                }
                watch.enter_field(field);
                say(
                    self.log,
                    "SUCCESS",
                    format!(
                        "R10: fighting Cogmowers in {field:?}, prioritizing nearby Mechsquitos."
                    ),
                );
                self.attack(field, goal, tour, vision, &mut keys)
            },
        )
    }

    fn verify_field(&self, field: FieldId, goal: FieldGoal, vision: &Vision) -> Option<Visit> {
        let interrupt =
            || self.progress.mowers_complete() || vision.sightings().visible(Instant::now());
        let speed = self.settings.movespeed;
        for attempt in 0..2 {
            let aligned = vision.align(self.rbx, speed, self.log, &interrupt);
            let settle = Instant::now();
            while self.active() && !interrupt() && settle.elapsed() < Duration::from_millis(900) {
                let seen = vision.sightings();
                if aligned
                    && seen.observed_since(settle)
                    && goal.verified(self.progress.defeated(), seen, Instant::now())
                {
                    break;
                }
                hyper_sleep(20);
            }
            if !self.active() {
                return Some(Visit::Interrupted);
            }
            if self.progress.mowers_complete() {
                return Some(Visit::MowersCleared);
            }
            if !vision.sightings().gone(Instant::now()) {
                return None;
            }
            let defeated = self.progress.defeated();
            let sightings = vision.sightings();
            let now = Instant::now();
            if !sightings.gone(now) {
                return None;
            }
            let verified = goal.verified(defeated, sightings, now);
            if verified && aligned {
                say(self.log, "SUCCESS", format!("R10: {field:?} cleared. Tracker {defeated}/10, no Cogmowers at the sprinkler."));
                return Some(Visit::Cleared { aligned: true });
            }
            if attempt == 0 {
                say(self.log, "INFO", format!("R10: rechecking {field:?}. Tracker {defeated}/10, need {}/10. Searching around the field.", goal.0));
                vision.search_around(self.rbx, speed, 4.0, &interrupt);
            } else if verified {
                return Some(Visit::Cleared { aligned: false });
            }
        }
        Some(Visit::Unconfirmed)
    }

    fn attack(
        &self,
        field: FieldId,
        goal: FieldGoal,
        tour: &mut Tour,
        vision: &Vision,
        keys: &mut CombatKeys,
    ) -> Visit {
        let now = Instant::now();
        let initial = vision.sightings();
        if !input::is_paused() {
            keys.steer(
                vision,
                initial
                    .retreat_dir(now)
                    .or_else(|| initial.orbit_direction(now)),
            );
        }
        input::position_combat_cursor(self.rbx);
        input::tap_slot(1);
        if !self.active() {
            return Visit::Interrupted;
        }
        let mut require_new_frame = false;
        let mut last_frame = Instant::now();
        let mut last_mode = None;
        let mut last_summary = Instant::now();
        let mut engaged = Instant::now();
        left_button(true);
        let result = loop {
            if !self.active() {
                break Visit::Interrupted;
            }
            if self.progress.mowers_complete() {
                break Visit::MowersCleared;
            }
            if input::is_paused() {
                keys.release();
                vision.combat_command(None);
                left_button(false);
                hyper_sleep(1);
                if !self.active() {
                    break Visit::Interrupted;
                }
                left_button(true);
                last_frame = Instant::now();
                engaged = last_frame;
                require_new_frame = true;
                continue;
            }
            let now = Instant::now();
            let (sightings, lost_home) = vision.combat_guidance(engaged);
            if now.duration_since(last_summary) >= Duration::from_secs(5) {
                say(self.log, "INFO", sightings.combat_summary());
                last_summary = now;
            }
            if let Some((mode, hp)) = sightings.health_mode(now) {
                if last_mode != Some(mode) {
                    say(self.log, "INFO", format!("R10: {hp}% health, {mode}."));
                    last_mode = Some(mode);
                }
            }
            if sightings.fresh(now) {
                last_frame = now;
            } else if now.duration_since(last_frame) >= VISION_TIMEOUT {
                break Visit::VisionLost;
            }
            if sightings.gone(now) {
                keys.release();
                vision.combat_command(None);
                left_button(false);
                if let Some(result) = self.verify_field(field, goal, vision) {
                    return result;
                }
                engaged = Instant::now();
                require_new_frame = true;
                left_button(true);
                continue;
            }
            if lost_home {
                say(
                    self.log,
                    "WARN",
                    "R10: sprinkler lost during combat, retrying field.",
                );
                break Visit::VisionLost;
            }
            if sightings.observed_since(engaged) {
                require_new_frame = false;
            }
            let escape = sightings.retreat_dir(now);
            let direction = if require_new_frame {
                None
            } else {
                escape.or_else(|| sightings.orbit_direction(now))
            };
            keys.steer(vision, direction);
            keys.aim(now);
            if escape.is_some() || require_new_frame || keys.page_up_held {
                std::thread::sleep(Duration::from_millis(8));
                continue;
            }
            if !sightings.evading(now)
                && tour.stinger(
                    field,
                    sightings,
                    self.settings.use_r10_stingers,
                    self.settings.stingers_slot,
                    input::tap_slot,
                )
            {
                say(
                    self.log,
                    "INFO",
                    format!(
                        "R10: used Stinger in {field:?} (slot {}).",
                        self.settings.stingers_slot
                    ),
                );
                continue;
            }
            std::thread::sleep(Duration::from_millis(8));
        };
        keys.release();
        vision.combat_command(None);
        left_button(false);
        result
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Outcome {
    QuestComplete,
    MowersCleared,
    Stopped,
}

pub(super) fn run(
    mut at: Option<FieldId>,
    ocr: &WinOcr,
    rbx: &RobloxWindow,
    watch: &CogmowerWatch,
    settings: &ChallengeSettings,
    progress: &objectives::Progress,
    log: &LogFn,
) -> Outcome {
    if watch.detector.is_none() {
        return Outcome::Stopped;
    }
    let round = Round {
        ocr,
        rbx,
        watch,
        settings,
        progress,
        log,
    };
    let mut tour = Tour::default();
    let mut pending_initial: Option<FieldId> = None;
    if at == Some(FieldId::Rose) && round.active() && !progress.mowers_complete() {
        match round.scan_15bee_and_enter() {
            Some(target) => {
                pending_initial = Some(target);
                at = Some(target);
            }
            None => {
                if !resume_after_death(ocr, rbx) {
                    return Outcome::Stopped;
                }
                at = None;
            }
        }
    }
    'hunt: while !progress.mowers_complete() {
        if !round.active() {
            return Outcome::Stopped;
        }
        let field = if let Some(initial) = pending_initial.take() {
            initial
        } else if let Some(next) = tour.next(at) {
            next
        } else {
            if tour.targets.is_some() {
                break;
            }
            let shortcut = scan_shortcut(at, &tour);
            if shortcut.is_none() && !round.travel(at, FieldId::Cactus) {
                return Outcome::Stopped;
            }
            let targets = round.scan(shortcut);
            let Some(targets) = targets else {
                return Outcome::Stopped;
            };
            tour.targets = Some(targets);
            at = Some(FieldId::Strawberry);
            continue;
        };
        let goal = FieldGoal::new(field, progress.defeated());
        let arrived = if at == Some(field) {
            true
        } else {
            round.travel(at, field)
        };
        at = Some(field);
        if !arrived && (!resume_after_death(ocr, rbx) || !round.travel_from_hive(field, true)) {
            return Outcome::Stopped;
        }
        let mut retried_vision = false;
        loop {
            let visit = round.visit(field, goal, &mut tour);
            match visit {
                Visit::MowersCleared => break 'hunt,
                Visit::Interrupted => {
                    if !resume_after_death(ocr, rbx) || !round.travel_from_hive(field, true) {
                        return Outcome::Stopped;
                    }
                }
                Visit::VisionLost | Visit::Unconfirmed => {
                    let reason = match visit {
                        Visit::VisionLost => "detector lost the field".to_owned(),
                        _ => format!("tracker {}/10, need {}/10", progress.defeated(), goal.0),
                    };
                    say(
                        log,
                        "WARN",
                        format!("R10: {field:?} unconfirmed ({reason})."),
                    );
                    if retried_vision || !round.active() || !round.travel_from_hive(field, false) {
                        return Outcome::Stopped;
                    }
                    retried_vision = true;
                }
                Visit::Empty => {
                    tour.record(field, false);
                    break;
                }
                Visit::Cleared { aligned } => {
                    tour.record(field, true);
                    if !aligned {
                        say(
                            log,
                            "WARN",
                            "R10: kill goal met, but two sprinkler searches failed. Taking the hive route to the next field.",
                        );
                        at = None;
                    }
                    break;
                }
            }
        }
    }
    if round.active() && round_complete(ocr, rbx) {
        return Outcome::QuestComplete;
    }
    if round.active() && progress.mowers_complete() {
        return Outcome::MowersCleared;
    }
    say(
        log,
        "WARN",
        "Round 10 ended without confirmation of the Cogmower objective.",
    );
    Outcome::Stopped
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::detector::{Detection, DetectionKind};
    use gathering::MowerSightings;

    use FieldId::*;

    fn mower() -> Detection {
        Detection {
            kind: DetectionKind::Cogmower,
            x: 900,
            y: 460,
            width: 120,
            height: 110,
            confidence: 0.9,
        }
    }

    fn observe(sightings: &mut MowerSightings, frame: &[Detection], time: Instant) {
        sightings.observe(frame, 1920., 1080., time);
    }

    fn confirmed() -> MowerSightings {
        let mut sightings = MowerSightings::default();
        let now = Instant::now();
        observe(&mut sightings, &[mower()], now - Duration::from_millis(100));
        observe(&mut sightings, &[mower()], now);
        sightings
    }

    #[test]
    fn arrival_levels_camera_without_blocking_steering_ticks() {
        let t = Instant::now();
        let mut keys = CombatKeys::default();
        let mut events = Vec::new();
        for ms in (0..640).step_by(8) {
            if let Some(down) = keys.camera_event(t + Duration::from_millis(ms)) {
                events.push((ms, down));
            }
        }
        assert_eq!(events[0], (0, true));
        assert_eq!(events.len(), 16);
        assert!(events
            .chunks_exact(2)
            .all(|p| p[0].1 && !p[1].1 && p[1].0 - p[0].0 >= 25));
        assert!(!keys.page_up_held);
    }

    #[test]
    fn upper_fields_before_scan_and_ground_recovery_after() {
        for active in [PineTree, Pumpkin, Cactus] {
            let mut t = Tour::default();
            for f in [PineTree, Pumpkin, Cactus] {
                assert_eq!(t.next(None), Some(f));
                t.record(f, f == active);
                if f == active {
                    break;
                }
            }
            assert_eq!(t.next(None), None);
            t.targets = Some([Sunflower, Pineapple]);
            assert_eq!(t.next(Some(Strawberry)), Some(Sunflower));
            t.record(Sunflower, false);
            assert_eq!(t.next(Some(Sunflower)), Some(Dandelion));
            t.record(Dandelion, true);
            assert_eq!(t.next(Some(Dandelion)), Some(Pineapple));
        }
    }

    #[test]
    fn stingers_require_fresh_local_confirmation_and_do_not_repeat_on_respawn() {
        let mut tour = Tour::default();
        let mut sightings = MowerSightings::default();
        let mut taps = Vec::new();
        let now = Instant::now();
        let mut tap = |slot| taps.push(slot);
        observe(&mut sightings, &[mower(), mower()], now);
        assert!(!tour.stinger(Pumpkin, sightings, true, 3, &mut tap));
        let mut stale = MowerSightings::default();
        observe(&mut stale, &[mower()], now - Duration::from_millis(1100));
        observe(&mut stale, &[mower()], now - Duration::from_millis(1000));
        assert!(!tour.stinger(Pumpkin, stale, true, 3, &mut tap));
        assert!(!tour.stinger(Pumpkin, confirmed(), false, 3, &mut tap));
        assert!(tour.stinger(Pumpkin, confirmed(), true, 9, &mut tap));
        assert!(!tour.stinger(Pumpkin, confirmed(), true, 3, &mut tap));
        tour.record(Clover, false);
        assert!(!tour.stinger(Clover, confirmed(), true, 0, &mut tap));
        assert!(tour.stinger(Pineapple, confirmed(), true, 0, &mut tap));
        assert_eq!(taps, [7, 1]);
    }

    #[test]
    fn remote_small_and_unrelated_detections_never_confirm_a_field() {
        let mut sightings = MowerSightings::default();
        let now = Instant::now();
        let frame = [
            Detection { x: 0, ..mower() },
            Detection {
                width: 67,
                height: 55,
                ..mower()
            },
            Detection {
                kind: DetectionKind::Sprinkler,
                ..mower()
            },
            Detection {
                confidence: 0.45,
                ..mower()
            },
        ];
        observe(&mut sightings, &frame, now);
        let later = now + Duration::from_millis(100);
        observe(&mut sightings, &frame, later);
        assert!(!sightings.confirmed(later));
    }

    #[test]
    fn nearby_confirmation_scales_with_the_client() {
        for (w, h) in [(1920., 1080.), (1920., 1009.), (1366., 768.)] {
            for (size, expected) in [(0.06, false), (0.13, true)] {
                let mut sightings = MowerSightings::default();
                let now = Instant::now();
                let d = Detection {
                    x: (w * 0.45) as i32,
                    y: (h * 0.45) as i32,
                    width: (size * h) as i32,
                    height: (size * h) as i32,
                    ..mower()
                };
                for ms in [100, 0] {
                    sightings.observe(
                        std::slice::from_ref(&d),
                        w,
                        h,
                        now - Duration::from_millis(ms),
                    );
                }
                assert_eq!(sightings.confirmed(now), expected);
            }
        }
    }

    #[test]
    fn empty_frames_alone_cannot_clear_a_field_or_reuse_previous_kills() {
        let start = Instant::now();
        let mut seen = confirmed();
        for ms in [250, 550, 850, 1150, 1450] {
            observe(&mut seen, &[], start + Duration::from_millis(ms));
        }
        let now = start + Duration::from_millis(1450);
        assert!(seen.gone(now));
        for (field, before, goal) in [
            (Pumpkin, 0, 3),
            (Sunflower, 3, 6),
            (Clover, 6, 10),
            (Bamboo, 0, 4),
        ] {
            let target = FieldGoal::new(field, before);
            assert!(!target.verified(before, seen, now));
            assert!(!target.verified(goal - 1, seen, now));
            assert!(target.verified(goal, seen, now));
            assert!(!target.verified(goal, seen, now + Duration::from_secs(2)));
        }
        observe(&mut seen, &[Detection { x: 0, ..mower() }], now);
        assert!(seen.visible(now));
        assert!(!FieldGoal::new(Pumpkin, 0).verified(3, seen, now));
    }

    #[test]
    fn pursue_the_closest_mower_and_brake_on_contact_loss_or_stale_frames() {
        let mut sightings = MowerSightings::default();
        let now = Instant::now();
        let right = Detection {
            x: 1200,
            y: 479,
            ..mower()
        };
        let left = Detection {
            x: 480,
            y: 479,
            ..mower()
        };
        observe(&mut sightings, &[left, right], now);
        let offset = sightings.approach(now).unwrap();
        assert_eq!(gathering::steer_keys(offset), vec![Key::D]);
        assert!(sightings
            .approach(now + Duration::from_millis(300))
            .is_none());
        observe(&mut sightings, &[Detection { y: 479, ..mower() }], now);
        assert!(sightings.visible(now));
        assert!(sightings.approach(now).is_none());
        observe(&mut sightings, &[], now);
        assert!(sightings.approach(now).is_none());
        assert!(!sightings.gone(now));
    }

    #[test]
    fn a_stall_or_returning_mower_resets_the_empty_frame_window() {
        let mut sightings = confirmed();
        let now = Instant::now();
        for ms in [3000, 3150, 3300] {
            let t = now + Duration::from_millis(ms);
            observe(&mut sightings, &[], t);
            assert!(!sightings.gone(t));
        }
        for ms in [3600, 3900, 4200] {
            observe(&mut sightings, &[], now + Duration::from_millis(ms));
        }
        let next = now + Duration::from_millis(4300);
        observe(&mut sightings, &[mower()], next);
        assert!(!sightings.gone(next));
        assert!(sightings.visible(next));
    }

    #[test]
    fn polling_a_stalled_frame_does_not_extend_empty_evidence() {
        let mut sightings = confirmed();
        let now = Instant::now();
        for ms in [50, 350, 650, 950] {
            observe(&mut sightings, &[], now + Duration::from_millis(ms));
        }
        let later = now + Duration::from_millis(1300);
        assert!(sightings.fresh(later));
        assert!(!sightings.gone(later));
        observe(&mut sightings, &[], later);
        assert!(sightings.gone(later));
    }

    #[test]
    fn sustained_empty_frames_end_a_fight_but_a_frozen_detector_does_not() {
        let mut sightings = confirmed();
        let now = Instant::now();
        assert!(!sightings.gone(now + Duration::from_secs(2)));
        for ms in [300, 600, 900, 1200, 1550] {
            let t = now + Duration::from_millis(ms);
            observe(&mut sightings, &[], t);
            assert_eq!(sightings.gone(t), ms == 1550);
        }
    }

    #[test]
    fn upper_scan_uses_exact_recorded_split_only_after_clear_and_alignment() {
        use paths::field_routes::{find, Step::*};
        let [pine, detour] = scan_approach(PineTree).unwrap();
        let normal = find("pinetocac").unwrap().steps;
        assert_eq!(pine, &normal[..7]);
        assert_eq!(pine.last(), Some(&Walk(15., &[Key::S])));
        assert_eq!(&normal[7..], &[Walk(15., &[Key::A]), Right(4)]);
        assert_eq!(
            detour,
            &[Right(2), Walk(13., &[Key::S]), Walk(12.5, &[Key::D])]
        );
        let [pump, pump_detour] = scan_approach(Pumpkin).unwrap();
        assert_eq!(pump, &find("pumptocac").unwrap().steps[..5]);
        assert_eq!(pump.last(), Some(&Walk(20., &[Key::D])));
        assert_eq!(pump_detour, &detour[1..]);
        let full = find("cacdetecttostraw").unwrap().steps;
        assert_eq!(&full[2..4], pump_detour);
        assert_eq!(full[4], Left(2));
        for start in [PineTree, Pumpkin] {
            let mut tour = Tour::default();
            assert_eq!(scan_shortcut(Some(start), &tour), None);
            tour.record(start, true);
            assert_eq!(tour.next(Some(start)), None);
            assert_eq!(scan_shortcut(Some(start), &tour), Some(start));
            assert_eq!(scan_shortcut(None, &tour), None);
            assert_eq!(scan_shortcut(Some(Cactus), &tour), None);
            tour.targets = Some([Strawberry, Bamboo]);
            assert_eq!(scan_shortcut(Some(start), &tour), None);
        }
    }

    #[test]
    fn detect15_zones_routes_and_selection_work() {
        let zones = Zones15::load_default().expect("zones_15bee.json should decrypt and parse");
        for (field, poly) in zones.polygons() {
            assert!(poly.len() >= 3, "{field:?} polygon too small");
            for &[x, y] in poly {
                assert!((0.0..=1.0).contains(&x) && (0.0..=1.0).contains(&y));
            }
        }
        for field in [PineTree, Pumpkin, Cactus] {
            let id = detect15_route_id(field).expect("route id");
            assert!(paths::field_routes::find(id).is_some(), "missing {id}");
        }
        assert!(paths::field_routes::find("roseto15detect").is_some());
        assert_eq!(pick_upper_field(&HashMap::new()), None);
        assert_eq!(
            pick_upper_field(&HashMap::from([(Pumpkin, 3), (Cactus, 1)])),
            Some(Pumpkin)
        );
        assert_eq!(
            pick_upper_field(&HashMap::from([(PineTree, 2), (Pumpkin, 2)])),
            Some(PineTree)
        );
        assert_eq!(DETECT15_SCAN_MS, 12_000);
        assert!((DETECT15_CONF - 0.55).abs() < 1e-6);
    }

    #[test]
    fn motion_tracker_ignores_static_planter_and_keeps_moving_cogmower() {
        let mut tracker = cactus_scan::MotionTracker::new(
            DETECT15_MATCH_RADIUS,
            DETECT15_MIN_DRIFT,
            DETECT15_MIN_HITS,
        );
        for i in 0..10 {
            let jitter = if i % 2 == 0 { 0.001 } else { -0.001 };
            tracker.observe_points(&HashMap::from([(Cactus, vec![[0.77 + jitter, 0.22]])]));
        }
        assert_eq!(pick_upper_field(&tracker.moving_counts()), None);

        for i in 0..5 {
            tracker.observe_points(&HashMap::from([
                (Pumpkin, vec![[0.50 + i as f32 * 0.008, 0.16]]),
                (Cactus, vec![[0.77, 0.22]]),
            ]));
            let counts = tracker.moving_counts();
            if i < 2 {
                assert_eq!(pick_upper_field(&counts), None);
            } else if i == 2 {
                assert_eq!(pick_upper_field(&counts), Some(Pumpkin));
            }
        }
        let counts = tracker.moving_counts();
        assert_eq!(counts.get(&Cactus), None);
        assert_eq!(counts.get(&Pumpkin), Some(&5));
        assert_eq!(pick_upper_field(&counts), Some(Pumpkin));
    }
}
