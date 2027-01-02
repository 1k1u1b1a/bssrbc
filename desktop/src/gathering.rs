use super::*;
#[path = "orbit.rs"]
mod orbit;
use crate::cogmower_watch::MOWER_THRESHOLD;
use crate::detector::{Detection, DetectionKind};
use crate::roblox::{capture_client_region, capture_window_client};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;

const TARGET_THRESHOLD: f32 = crate::target_match::DEFAULT_THRESHOLD;
pub(super) const SMILEY_THRESHOLD: f32 = 0.45;
const SMILEY_ARRIVE_RADIUS: f32 = 80.0;
const SMILEY_RECENTER_RADIUS: f32 = 120.0;
const SMILEY_HOLD_DURATION: Duration = Duration::from_millis(2150);
const SMILEY_IGNORE_RADIUS: f32 = 130.0;
const SMILEY_IGNORE_TIME: Duration = Duration::from_millis(2500);
const SMILEY_LOST_GRACE: Duration = Duration::from_millis(250);
const SMILEY_MATCH_RADIUS: f32 = 300.0;
const TARGET_ARRIVE_RADIUS: f32 = 70.0;
const TARGET_AXIS_DEADZONE: f32 = 28.0;
const TARGET_AXIS_RELEASE: f32 = 14.0;
const TARGET_LOCK_RADIUS: f32 = 220.0;
const TARGET_REACQUIRE_GRACE: Duration = Duration::from_millis(900);
const TARGET_EMA_ALPHA: f32 = 0.65;
const TARGET_VEL_ALPHA: f32 = 0.45;
const TARGET_MAX_VEL: f32 = 1200.0;
const TARGET_LEAD_SEC: f32 = 0.045;
const PRECISION_PULSE_RADIUS: f32 = 220.0;
const TARGET_LEAVE_RADIUS: f32 = 95.0;
const TARGET_LOST_GRACE: Duration = Duration::from_millis(280);
const ORANGE_SKIP_AFTER_ONE: Duration = Duration::from_millis(600);
const ORANGE_SKIP_AFTER_ZERO: Duration = Duration::from_millis(750);
const TARGET_START_WINDOW: Duration = Duration::from_millis(250);
const NEON_DONE_COOLDOWN: Duration = Duration::from_millis(450);
const TARGET_MIN_HOLD_MS: u64 = 180;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum TargetPhase {
    NeedOrange { collected: u8 },
    NeedNeon,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum TargetEvent {
    OrangeReached(u8),
    NeonReached,
    SequenceReset,
}

#[derive(Clone, Copy, Debug)]
pub(super) struct ActiveTarget {
    pub kind: DetectionKind,
    pub offset: Point,
    pub confidence: f32,
    pub phase: TargetPhase,
}

#[derive(Clone, Copy, Debug, Default)]
pub(super) struct TargetStep {
    pub target: Option<ActiveTarget>,
    pub event: Option<TargetEvent>,
}

pub(super) struct TargetTracker {
    pending: Option<(Instant, Vec<(DetectionKind, Point)>)>,
    phase: TargetPhase,
    require_other_orange: bool,
    first_relative_to_sprinkler: Option<Point>,
    orange_reached_at: Option<Instant>,
    orange_missing_since: Option<Instant>,
    neon_missing_since: Option<Instant>,
    cooldown_until: Option<Instant>,
    last_target: Option<(ActiveTarget, Instant)>,
    vel: Point,
}

impl Default for TargetTracker {
    fn default() -> Self {
        Self {
            pending: None,
            phase: TargetPhase::NeedOrange { collected: 0 },
            require_other_orange: false,
            first_relative_to_sprinkler: None,
            orange_reached_at: None,
            orange_missing_since: None,
            neon_missing_since: None,
            cooldown_until: None,
            last_target: None,
            vel: Point(0.0, 0.0),
        }
    }
}

fn detection_offset(d: &Detection, w: f32, h: f32, scale: f32) -> Point {
    let (ax, ay) = crate::roblox::player_anchor(w, h);
    Point(
        (d.x as f32 + d.width as f32 * 0.5 - ax) * scale,
        (d.y as f32 + d.height as f32 * 0.5 - ay) * scale,
    )
}

impl TargetTracker {
    pub(super) fn phase(&self) -> TargetPhase {
        self.phase
    }

    fn coast(&self, now: Instant) -> Option<ActiveTarget> {
        let (mut last, seen_at) = self.last_target?;
        let elapsed = now.duration_since(seen_at);
        if elapsed > TARGET_LOST_GRACE {
            return None;
        }
        let dt = elapsed.as_secs_f32().clamp(0.0, 0.12);
        let advance = |p: f32, v: f32| p.signum() * (p.abs() + p.signum() * v * dt).max(0.);
        last.offset = Point(
            advance(last.offset.0, self.vel.0),
            advance(last.offset.1, self.vel.1),
        );
        Some(last)
    }

    fn reset_lock(&mut self) {
        self.last_target = None;
        self.vel = Point(0.0, 0.0);
    }

    fn pick_locked(
        &self,
        candidates: &[(Point, f32)],
        kind: DetectionKind,
        now: Instant,
    ) -> Option<(Point, f32, bool)> {
        let (last, seen_at) = self.last_target?;
        let elapsed = now.duration_since(seen_at);
        if last.kind != kind || elapsed > TARGET_REACQUIRE_GRACE {
            return None;
        }
        let dt = elapsed.as_secs_f32().clamp(0.0, 0.25);
        let pred = Point(
            last.offset.0 + self.vel.0 * dt,
            last.offset.1 + self.vel.1 * dt,
        );
        let best = candidates.iter().copied().min_by(|a, b| {
            a.0.minus(pred)
                .length()
                .total_cmp(&b.0.minus(pred).length())
        })?;
        (best.0.minus(pred).length() <= TARGET_LOCK_RADIUS).then_some((best.0, best.1, true))
    }

    fn track_point(
        &mut self,
        kind: DetectionKind,
        raw: Point,
        confidence: f32,
        continuing_lock: bool,
        now: Instant,
    ) -> ActiveTarget {
        let offset = if continuing_lock {
            if let Some((last, seen_at)) = self.last_target {
                let dt = now.duration_since(seen_at).as_secs_f32();
                if (0.008..=0.35).contains(&dt) {
                    let pred = Point(
                        last.offset.0 + self.vel.0 * dt,
                        last.offset.1 + self.vel.1 * dt,
                    );
                    let smoothed = Point(
                        raw.0 * TARGET_EMA_ALPHA + pred.0 * (1.0 - TARGET_EMA_ALPHA),
                        raw.1 * TARGET_EMA_ALPHA + pred.1 * (1.0 - TARGET_EMA_ALPHA),
                    );
                    let inst_vx =
                        ((smoothed.0 - last.offset.0) / dt).clamp(-TARGET_MAX_VEL, TARGET_MAX_VEL);
                    let inst_vy =
                        ((smoothed.1 - last.offset.1) / dt).clamp(-TARGET_MAX_VEL, TARGET_MAX_VEL);
                    self.vel = Point(
                        self.vel.0 * (1.0 - TARGET_VEL_ALPHA) + inst_vx * TARGET_VEL_ALPHA,
                        self.vel.1 * (1.0 - TARGET_VEL_ALPHA) + inst_vy * TARGET_VEL_ALPHA,
                    );
                    smoothed
                } else {
                    raw
                }
            } else {
                raw
            }
        } else {
            self.vel = Point(0.0, 0.0);
            raw
        };
        let active = ActiveTarget {
            kind,
            offset,
            confidence,
            phase: self.phase,
        };
        self.last_target = Some((active, now));
        active
    }

    fn lead_offset(&self, offset: Point) -> Point {
        if offset.length() <= TARGET_ARRIVE_RADIUS {
            return offset;
        }
        Point(
            offset.0 + self.vel.0 * TARGET_LEAD_SEC,
            offset.1 + self.vel.1 * TARGET_LEAD_SEC,
        )
    }

    fn pick_best_orange(oranges: &[(Point, f32)], neons: &[(Point, f32)]) -> (Point, f32) {
        if oranges.len() >= 2 {
            if let Some(&(neon_pos, _)) = neons
                .iter()
                .min_by(|a, b| a.0.length().total_cmp(&b.0.length()))
            {
                let mut best = oranges[0];
                let mut best_cost = f32::INFINITY;
                for &first in oranges {
                    let cost_via_first = oranges
                        .iter()
                        .filter(|o| o.0.minus(first.0).length() > 1.0)
                        .map(|second| {
                            first.0.length()
                                + second.0.minus(first.0).length()
                                + neon_pos.minus(second.0).length()
                        })
                        .fold(f32::INFINITY, f32::min);
                    if cost_via_first < best_cost {
                        best_cost = cost_via_first;
                        best = first;
                    }
                }
                return best;
            }
        }
        oranges
            .iter()
            .copied()
            .min_by(|a, b| a.0.length().total_cmp(&b.0.length()))
            .unwrap()
    }

    fn confirm_start(
        &mut self,
        oranges: &mut Vec<(Point, f32)>,
        neons: &mut Vec<(Point, f32)>,
        now: Instant,
    ) -> bool {
        let current: Vec<_> = oranges
            .iter()
            .map(|o| (DetectionKind::TargetOrange, o.0))
            .chain(neons.iter().map(|n| (DetectionKind::TargetNeon, n.0)))
            .collect();
        if oranges.is_empty() || current.len() < 2 {
            self.pending = None;
            return false;
        }
        let Some((seen, previous)) = self.pending.take() else {
            self.pending = Some((now, current));
            return false;
        };
        let age = now.saturating_duration_since(seen);
        let max_shift = 30. + 800. * age.as_secs_f32();
        let mut matched = vec![false; current.len()];
        if !age.is_zero() && age <= TARGET_START_WINDOW {
            let shifts: Vec<_> = current
                .iter()
                .map(|&(kind, point)| {
                    previous
                        .iter()
                        .filter(|(k, _)| *k == kind)
                        .map(|&(_, old)| point.minus(old))
                        .min_by(|a, b| a.length().total_cmp(&b.length()))
                        .filter(|s| s.length() <= max_shift)
                })
                .collect();
            for i in 0..oranges.len() {
                let Some(shift) = shifts[i] else { continue };
                for j in i + 1..current.len() {
                    if current[i].1.minus(current[j].1).length() >= 70.
                        && shifts[j].is_some_and(|s| s.minus(shift).length() <= 38.)
                    {
                        matched[i] = true;
                        matched[j] = true;
                    }
                }
            }
        }
        if !matched.iter().any(|&ok| ok) {
            self.pending = Some((now, current));
            return false;
        }
        let mut matches = matched.into_iter();
        oranges.retain(|_| matches.next() == Some(true));
        neons.retain(|_| matches.next() == Some(true));
        true
    }

    pub(super) fn update(
        &mut self,
        dets: &[Detection],
        w: f32,
        h: f32,
        scale: f32,
        now: Instant,
        sprinkler: Option<Point>,
    ) -> TargetStep {
        if self.cooldown_until.is_some_and(|until| now < until) {
            self.reset_lock();
            return TargetStep::default();
        }
        self.cooldown_until = None;

        let mut oranges: Vec<(Point, f32)> = dets
            .iter()
            .filter(|d| d.kind == DetectionKind::TargetOrange && d.confidence >= TARGET_THRESHOLD)
            .map(|d| (detection_offset(d, w, h, scale), d.confidence))
            .collect();
        let mut neons: Vec<(Point, f32)> = dets
            .iter()
            .filter(|d| d.kind == DetectionKind::TargetNeon && d.confidence >= TARGET_THRESHOLD)
            .map(|d| (detection_offset(d, w, h, scale), d.confidence))
            .collect();

        match self.phase {
            TargetPhase::NeedOrange { collected } => {
                if collected == 0
                    && self.last_target.is_none()
                    && !self.confirm_start(&mut oranges, &mut neons, now)
                {
                    return TargetStep::default();
                }
                if collected == 1 {
                    if let Some((first, home)) = self.first_relative_to_sprinkler.zip(sprinkler) {
                        oranges.retain(|(p, _)| p.minus(home).minus(first).length() > 55.);
                    }
                }
                if self.require_other_orange {
                    oranges.retain(|(p, _)| p.length() > TARGET_LEAVE_RADIUS);
                }
                if oranges.is_empty() {
                    let missing_since = *self.orange_missing_since.get_or_insert(now);
                    let wait = if collected >= 1 {
                        ORANGE_SKIP_AFTER_ONE
                    } else {
                        ORANGE_SKIP_AFTER_ZERO
                    };
                    if !neons.is_empty() && now.duration_since(missing_since) >= wait {
                        self.phase = TargetPhase::NeedNeon;
                        self.orange_missing_since = None;
                        self.neon_missing_since = None;
                        self.require_other_orange = false;
                        return self.pick_neon(&neons, now);
                    }
                    if now.duration_since(missing_since) >= TARGET_REACQUIRE_GRACE {
                        *self = Self::default();
                        return TargetStep {
                            target: None,
                            event: Some(TargetEvent::SequenceReset),
                        };
                    }
                    return TargetStep {
                        target: self.coast(now),
                        event: None,
                    };
                }

                self.orange_missing_since = None;

                let (offset, confidence, continuing_lock) = if self.require_other_orange {
                    self.require_other_orange = false;
                    let best = Self::pick_best_orange(&oranges, &neons);
                    (best.0, best.1, false)
                } else if let Some(locked) =
                    self.pick_locked(&oranges, DetectionKind::TargetOrange, now)
                {
                    locked
                } else if self.last_target.is_some_and(|(last, seen)| {
                    last.kind == DetectionKind::TargetOrange
                        && now.saturating_duration_since(seen) < Duration::from_millis(105)
                }) {
                    return TargetStep {
                        target: self.coast(now),
                        event: None,
                    };
                } else {
                    let best = Self::pick_best_orange(&oranges, &neons);
                    (best.0, best.1, false)
                };

                let can_reach = self.orange_reached_at.is_none_or(|t| {
                    now.duration_since(t) >= Duration::from_millis(TARGET_MIN_HOLD_MS)
                });
                if can_reach && offset.length() <= TARGET_ARRIVE_RADIUS {
                    let next_collected = collected.saturating_add(1);
                    self.orange_reached_at = Some(now);
                    self.vel = Point(0.0, 0.0);
                    if next_collected >= 2 {
                        self.phase = TargetPhase::NeedNeon;
                        self.require_other_orange = false;
                        self.neon_missing_since = None;
                        let next_target = neons
                            .iter()
                            .copied()
                            .min_by(|a, b| a.0.length().total_cmp(&b.0.length()))
                            .map(|(p, conf)| ActiveTarget {
                                kind: DetectionKind::TargetNeon,
                                offset: p,
                                confidence: conf,
                                phase: TargetPhase::NeedNeon,
                            });
                        self.last_target = next_target.map(|t| (t, now));
                        return TargetStep {
                            target: next_target,
                            event: Some(TargetEvent::OrangeReached(next_collected)),
                        };
                    }
                    self.phase = TargetPhase::NeedOrange {
                        collected: next_collected,
                    };
                    self.first_relative_to_sprinkler = sprinkler.map(|home| offset.minus(home));
                    let next_target = oranges
                        .iter()
                        .copied()
                        .filter(|(p, _)| p.length() > TARGET_LEAVE_RADIUS)
                        .min_by(|a, b| a.0.length().total_cmp(&b.0.length()))
                        .map(|(p, conf)| ActiveTarget {
                            kind: DetectionKind::TargetOrange,
                            offset: p,
                            confidence: conf,
                            phase: self.phase,
                        });
                    self.require_other_orange = next_target.is_none();
                    self.last_target = next_target.map(|t| (t, now));
                    return TargetStep {
                        target: next_target,
                        event: Some(TargetEvent::OrangeReached(next_collected)),
                    };
                }

                let mut active = self.track_point(
                    DetectionKind::TargetOrange,
                    offset,
                    confidence,
                    continuing_lock,
                    now,
                );
                if continuing_lock {
                    active.offset = self.lead_offset(active.offset);
                }
                TargetStep {
                    target: Some(active),
                    event: None,
                }
            }
            TargetPhase::NeedNeon => self.pick_neon(&neons, now),
        }
    }

    fn pick_neon(&mut self, neons: &[(Point, f32)], now: Instant) -> TargetStep {
        if neons.is_empty() {
            let missing_since = *self.neon_missing_since.get_or_insert(now);
            if now.duration_since(missing_since) >= TARGET_REACQUIRE_GRACE {
                self.phase = TargetPhase::NeedOrange { collected: 0 };
                self.neon_missing_since = None;
                self.orange_reached_at = None;
                self.require_other_orange = false;
                self.reset_lock();
                return TargetStep {
                    target: None,
                    event: Some(TargetEvent::SequenceReset),
                };
            }
            return TargetStep {
                target: self.coast(now),
                event: None,
            };
        }
        self.neon_missing_since = None;
        let (offset, confidence, continuing_lock) = self
            .pick_locked(neons, DetectionKind::TargetNeon, now)
            .unwrap_or_else(|| {
                let best = neons
                    .iter()
                    .copied()
                    .min_by(|a, b| a.0.length().total_cmp(&b.0.length()))
                    .unwrap();
                (best.0, best.1, false)
            });
        if offset.length() <= TARGET_ARRIVE_RADIUS {
            self.phase = TargetPhase::NeedOrange { collected: 0 };
            self.orange_reached_at = None;
            self.require_other_orange = false;
            self.cooldown_until = Some(now + NEON_DONE_COOLDOWN);
            self.reset_lock();
            return TargetStep {
                target: None,
                event: Some(TargetEvent::NeonReached),
            };
        }
        let mut active = self.track_point(
            DetectionKind::TargetNeon,
            offset,
            confidence,
            continuing_lock,
            now,
        );
        if continuing_lock {
            active.offset = self.lead_offset(active.offset);
        }
        TargetStep {
            target: Some(active),
            event: None,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum SmileyPhase {
    Searching,
    Walking,
    Holding,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) enum SmileyAction {
    Walk(Point),
    Stand { remaining: Duration },
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum SmileyEvent {
    Locked,
    Arrived,
    HoldComplete(u32),
    Lost,
}

#[derive(Clone, Copy, Debug, Default)]
pub(super) struct SmileyStep {
    pub action: Option<SmileyAction>,
    pub event: Option<SmileyEvent>,
    pub confidence: f32,
}

enum SmileyLock {
    Searching,
    Walking {
        last_offset: Point,
        last_seen: Instant,
    },
    Holding {
        started_at: Instant,
        last_offset: Point,
        last_seen: Instant,
    },
}

pub(super) struct SmileyTracker {
    state: SmileyLock,
    completed: u32,
    require_other: bool,
    finished_at: Option<Instant>,
}

impl Default for SmileyTracker {
    fn default() -> Self {
        Self {
            state: SmileyLock::Searching,
            completed: 0,
            require_other: false,
            finished_at: None,
        }
    }
}

impl SmileyTracker {
    pub(super) fn phase(&self) -> SmileyPhase {
        match self.state {
            SmileyLock::Searching => SmileyPhase::Searching,
            SmileyLock::Walking { .. } => SmileyPhase::Walking,
            SmileyLock::Holding { .. } => SmileyPhase::Holding,
        }
    }

    pub(super) fn update(
        &mut self,
        dets: &[Detection],
        w: f32,
        h: f32,
        scale: f32,
        now: Instant,
    ) -> SmileyStep {
        let smileys: Vec<(Point, f32)> = dets
            .iter()
            .filter(|d| d.kind == DetectionKind::Smiley && d.confidence >= SMILEY_THRESHOLD)
            .map(|d| (detection_offset(d, w, h, scale), d.confidence))
            .collect();

        match self.state {
            SmileyLock::Searching => {
                let candidate = if self.require_other {
                    let far = smileys
                        .iter()
                        .copied()
                        .filter(|(p, _)| p.length() > SMILEY_IGNORE_RADIUS)
                        .min_by(|a, b| a.0.length().total_cmp(&b.0.length()));
                    if let Some(pick) = far {
                        self.require_other = false;
                        self.finished_at = None;
                        Some(pick)
                    } else if self
                        .finished_at
                        .is_some_and(|t| now.duration_since(t) >= SMILEY_IGNORE_TIME)
                    {
                        self.require_other = false;
                        self.finished_at = None;
                        smileys
                            .iter()
                            .copied()
                            .min_by(|a, b| a.0.length().total_cmp(&b.0.length()))
                    } else {
                        None
                    }
                } else {
                    smileys
                        .iter()
                        .copied()
                        .min_by(|a, b| a.0.length().total_cmp(&b.0.length()))
                };

                let Some((offset, confidence)) = candidate else {
                    return SmileyStep::default();
                };

                if offset.length() <= SMILEY_ARRIVE_RADIUS {
                    self.state = SmileyLock::Holding {
                        started_at: now,
                        last_offset: offset,
                        last_seen: now,
                    };
                    SmileyStep {
                        action: Some(SmileyAction::Stand {
                            remaining: SMILEY_HOLD_DURATION,
                        }),
                        event: Some(SmileyEvent::Arrived),
                        confidence,
                    }
                } else {
                    self.state = SmileyLock::Walking {
                        last_offset: offset,
                        last_seen: now,
                    };
                    SmileyStep {
                        action: Some(SmileyAction::Walk(offset)),
                        event: Some(SmileyEvent::Locked),
                        confidence,
                    }
                }
            }
            SmileyLock::Walking {
                last_offset,
                last_seen,
            } => {
                let tracked = smileys
                    .iter()
                    .copied()
                    .filter(|(p, _)| p.minus(last_offset).length() <= SMILEY_MATCH_RADIUS)
                    .min_by(|a, b| {
                        a.0.minus(last_offset)
                            .length()
                            .total_cmp(&b.0.minus(last_offset).length())
                    });

                if let Some((offset, confidence)) = tracked {
                    if offset.length() <= SMILEY_ARRIVE_RADIUS {
                        self.state = SmileyLock::Holding {
                            started_at: now,
                            last_offset: offset,
                            last_seen: now,
                        };
                        SmileyStep {
                            action: Some(SmileyAction::Stand {
                                remaining: SMILEY_HOLD_DURATION,
                            }),
                            event: Some(SmileyEvent::Arrived),
                            confidence,
                        }
                    } else {
                        self.state = SmileyLock::Walking {
                            last_offset: offset,
                            last_seen: now,
                        };
                        SmileyStep {
                            action: Some(SmileyAction::Walk(offset)),
                            event: None,
                            confidence,
                        }
                    }
                } else if now.duration_since(last_seen) >= SMILEY_LOST_GRACE {
                    self.state = SmileyLock::Searching;
                    SmileyStep {
                        action: None,
                        event: Some(SmileyEvent::Lost),
                        confidence: 0.0,
                    }
                } else if now.duration_since(last_seen) < Duration::from_millis(120)
                    && last_offset.length() > SMILEY_RECENTER_RADIUS
                {
                    SmileyStep {
                        action: Some(SmileyAction::Walk(last_offset)),
                        ..Default::default()
                    }
                } else {
                    SmileyStep {
                        action: Some(SmileyAction::Stand {
                            remaining: Duration::ZERO,
                        }),
                        event: None,
                        confidence: 0.0,
                    }
                }
            }
            SmileyLock::Holding {
                started_at,
                last_offset,
                last_seen,
            } => {
                let elapsed = now.duration_since(started_at);
                if elapsed >= SMILEY_HOLD_DURATION {
                    self.completed = self.completed.saturating_add(1);
                    self.state = SmileyLock::Searching;
                    self.require_other = true;
                    self.finished_at = Some(now);
                    return SmileyStep {
                        action: None,
                        event: Some(SmileyEvent::HoldComplete(self.completed)),
                        confidence: 0.0,
                    };
                }

                let remaining = SMILEY_HOLD_DURATION - elapsed;
                let tracked = smileys
                    .iter()
                    .copied()
                    .filter(|(p, _)| p.minus(last_offset).length() <= SMILEY_MATCH_RADIUS)
                    .min_by(|a, b| {
                        a.0.minus(last_offset)
                            .length()
                            .total_cmp(&b.0.minus(last_offset).length())
                    });

                if let Some((offset, confidence)) = tracked {
                    self.state = SmileyLock::Holding {
                        started_at,
                        last_offset: offset,
                        last_seen: now,
                    };
                    let action = if offset.length() > SMILEY_RECENTER_RADIUS {
                        SmileyAction::Walk(offset)
                    } else {
                        SmileyAction::Stand { remaining }
                    };
                    SmileyStep {
                        action: Some(action),
                        event: None,
                        confidence,
                    }
                } else {
                    let _ = last_seen;
                    SmileyStep {
                        action: Some(SmileyAction::Stand { remaining }),
                        event: None,
                        confidence: 0.0,
                    }
                }
            }
        }
    }
}

pub(super) fn steer_keys(offset: Point) -> Vec<Key> {
    let mut keys = Vec::with_capacity(2);
    if offset.0 < -TARGET_AXIS_DEADZONE {
        keys.push(Key::A);
    } else if offset.0 > TARGET_AXIS_DEADZONE {
        keys.push(Key::D);
    }
    if offset.1 < -TARGET_AXIS_DEADZONE {
        keys.push(Key::W);
    } else if offset.1 > TARGET_AXIS_DEADZONE {
        keys.push(Key::S);
    }
    keys
}

pub(super) fn hold_keys(held: &mut Vec<Key>, desired: &[Key]) {
    let mut i = 0;
    while i < held.len() {
        if !desired.contains(&held[i]) {
            let key = held.remove(i);
            input::key_up(key);
        } else {
            i += 1;
        }
    }
    for &key in desired {
        if !held.contains(&key) {
            input::key_down(key);
            held.push(key);
        }
    }
}

pub(super) fn steer_keys_smooth(offset: Point, held: &[Key]) -> Vec<Key> {
    let mut keys = Vec::with_capacity(2);
    let tx = if held.contains(&Key::A) || held.contains(&Key::D) {
        TARGET_AXIS_RELEASE
    } else {
        TARGET_AXIS_DEADZONE
    };
    let ty = if held.contains(&Key::W) || held.contains(&Key::S) {
        TARGET_AXIS_RELEASE
    } else {
        TARGET_AXIS_DEADZONE
    };
    if offset.0 < -tx {
        keys.push(Key::A);
    } else if offset.0 > tx {
        keys.push(Key::D);
    }
    if offset.1 < -ty {
        keys.push(Key::W);
    } else if offset.1 > ty {
        keys.push(Key::S);
    }
    keys
}

fn target_keys(offset: Point, held: &[Key]) -> Vec<Key> {
    let major = offset.0.abs().max(offset.1.abs());
    if major < 18. {
        return Vec::new();
    }
    let start = (major * 0.28).clamp(42., 72.);
    let mut keys = Vec::with_capacity(2);
    for (delta, negative, positive) in [(offset.0, Key::A, Key::D), (offset.1, Key::W, Key::S)] {
        let key = if delta < 0. { negative } else { positive };
        if delta.abs() == major
            || delta.abs() >= start
            || (held.contains(&key) && delta.abs() > 19.)
        {
            keys.push(key);
        }
    }
    keys
}

fn chase_ring(held: &mut Vec<Key>, offset: Point) {
    hold_keys(held, &target_keys(offset, held));
}

pub(super) fn chase_walk(held: &mut Vec<Key>, offset: Point) {
    let keys = steer_keys_smooth(offset, held);
    if keys.is_empty() {
        release_keys(held);
    } else {
        hold_keys(held, &keys);
    }
}

pub(super) fn pulse_walk(held: &mut Vec<Key>, offset: Point) {
    let keys = steer_keys(offset);
    if keys.is_empty() {
        release_keys(held);
        return;
    }
    let dist = offset.length();
    if dist <= PRECISION_PULSE_RADIUS {
        release_keys(held);
        for &key in &keys {
            input::key_down(key);
        }
        let pulse_ms = (dist * 0.42).clamp(22.0, 80.0) as u64;
        hyper_sleep(pulse_ms);
        for key in keys {
            input::key_up(key);
        }
        hyper_sleep(30);
    } else {
        hold_keys(held, &keys);
    }
}

pub(super) fn release_keys(held: &mut Vec<Key>) {
    for key in held.drain(..) {
        input::key_up(key);
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub(super) struct Point(f32, f32);

impl Point {
    fn unit(self) -> Self {
        Self::default().offset(self, 1. / self.length().max(0.01))
    }
    fn offset(self, velocity: Self, dt: f32) -> Self {
        Self(self.0 + velocity.0 * dt, self.1 + velocity.1 * dt)
    }
    fn minus(self, other: Self) -> Self {
        self.offset(other, -1.0)
    }
    fn length(self) -> f32 {
        self.0.hypot(self.1)
    }
    fn dot(self, other: Self) -> f32 {
        self.0 * other.0 + self.1 * other.1
    }
}

#[derive(Clone, Copy, Debug)]
struct Mower {
    pos: Point,
    velocity: Point,
    radius: f32,
    collision: Option<f32>,
}

fn impact(delta: Point, velocity: Point, radius: f32) -> Option<f32> {
    let gap = delta.dot(delta) - radius * radius;
    if gap <= 0.0 {
        return Some(0.0);
    }
    let approach = -delta.dot(velocity);
    let speed2 = velocity.dot(velocity);
    let discriminant = approach * approach - speed2 * gap;
    if approach <= 0.0 || discriminant < 0.0 || speed2 < 1.0 {
        return None;
    }
    Some(gap / (approach + discriminant.sqrt()))
}

const LOOKAHEAD: f32 = 0.55;

fn track(previous: &[Mower], current: &mut [Mower], dt: f32) {
    if (0.01..=0.4).contains(&dt) {
        let mut pairs = Vec::new();
        for (i, old) in previous.iter().enumerate() {
            if old.collision.is_some_and(|t| t <= dt + 0.04) {
                continue;
            }
            let prediction = old.pos.offset(old.velocity, dt);
            for (j, new) in current.iter().enumerate() {
                let error = new.pos.minus(prediction).length();
                if error < 35.0 + 900.0 * dt {
                    pairs.push((error, i, j));
                }
            }
        }
        pairs.sort_by(|a, b| a.0.total_cmp(&b.0));
        let mut used = vec![false; previous.len()];
        let mut matched = vec![false; current.len()];
        for (_, i, j) in pairs {
            if used[i] || matched[j] {
                continue;
            }
            used[i] = true;
            matched[j] = true;
            let delta = current[j].pos.minus(previous[i].pos);
            current[j].velocity = Point(delta.0 / dt, delta.1 / dt);
        }
    }
    for i in 0..current.len() {
        for j in i + 1..current.len() {
            let (a, b) = (current[i], current[j]);
            if let Some(t) = impact(
                a.pos.minus(b.pos),
                a.velocity.minus(b.velocity),
                a.radius + b.radius,
            ) {
                if t <= LOOKAHEAD {
                    for k in [i, j] {
                        current[k].collision = Some(current[k].collision.unwrap_or(t).min(t));
                    }
                }
            }
        }
    }
}

fn combat_hazards(
    previous: &[Mower],
    current: &[Mower],
    dt: f32,
    latency: f32,
    moving: Point,
) -> Vec<Mower> {
    let mut hazards = current.to_vec();
    if (0.01..=0.14).contains(&dt) {
        for old in previous {
            if old.collision.is_some_and(|t| t <= dt) {
                continue;
            }
            let pos = old.pos.offset(old.velocity, dt);
            if current
                .iter()
                .any(|m| m.pos.minus(pos).length() < 30. + 550. * dt)
            {
                continue;
            }
            hazards.push(Mower {
                pos,
                collision: old.collision.map(|t| t - dt),
                radius: old.radius + 10.,
                ..*old
            });
        }
    }
    let delay = latency.clamp(0., 0.14);
    for m in &mut hazards {
        let until = delay.min(m.collision.unwrap_or(delay));
        m.pos = m.pos.offset(m.velocity, until).offset(moving, -delay);
        m.collision = m.collision.map(|t| (t - delay).max(0.));
        m.radius += (delay - until) * m.velocity.length().min(420.);
    }
    hazards
}

impl Mower {
    fn path_gap(self, velocity: Point, room: f32, horizon: f32) -> f32 {
        let stop = (room / velocity.length().max(0.01)).min(horizon);
        let hit = self.collision.unwrap_or(horizon).min(horizon);
        let mut min_gap = f32::INFINITY;
        let mut start = 0.;
        for end in [stop.min(hit), stop.max(hit), horizon] {
            if end <= start {
                continue;
            }
            let pos = self
                .pos
                .offset(self.velocity, start.min(hit))
                .offset(velocity, -start.min(stop));
            let mut relative = if start < hit {
                self.velocity
            } else {
                Point::default()
            };
            if start < stop {
                relative = relative.minus(velocity);
            }
            let dt = (-pos.dot(relative) / relative.dot(relative).max(0.01)).clamp(0., end - start);
            let extra = (end - hit).max(0.) * self.velocity.length().clamp(120., 420.);
            min_gap = min_gap.min(pos.offset(relative, dt).length() - self.radius - extra);
            start = end;
        }
        min_gap
    }

    fn clearance(self, step: Point, t: f32) -> f32 {
        let until = t.min(self.collision.unwrap_or(t));
        let uncertainty = (t - until) * self.velocity.length().clamp(120.0, 420.0);
        self.pos.offset(self.velocity, until).minus(step).length() - self.radius - uncertainty
    }
}

fn dodge(mowers: &[Mower], sprinkler: Option<Point>) -> Option<Key> {
    dodge_with_gap(mowers, sprinkler, 52.0)
}

#[derive(Default)]
struct CombatAnchor {
    position: Point,
    last_fix: Option<Instant>,
    first_move: Option<Instant>,
}

impl CombatAnchor {
    fn sample(&mut self, now: Instant, observed: Option<Point>, velocity: Point, dt: f32) -> Point {
        if velocity.length() > 0. {
            self.first_move.get_or_insert(now);
        }
        if let Some(home) = observed {
            self.position = home;
            self.last_fix = Some(now);
        } else {
            self.position = self.position.offset(velocity, -dt.clamp(0., 0.18));
        }
        self.position
    }

    fn can_pursue(&self, now: Instant) -> bool {
        match self.last_fix {
            Some(t) => now.saturating_duration_since(t) < Duration::from_millis(220),
            None => {
                self.position.length() < 90.
                    && self.first_move.is_none_or(|t| {
                        now.saturating_duration_since(t) < Duration::from_millis(260)
                    })
            }
        }
    }
}

fn track_combat(
    previous: &mut [Mower],
    current: &mut [Mower],
    dt: f32,
    old_home: Option<Point>,
    home: Option<Point>,
) {
    let Some((old, new)) = old_home.zip(home) else {
        return;
    };
    let shift = new.minus(old);
    if shift.length() > 800. * dt + 16. {
        return;
    }
    for mower in previous.iter_mut() {
        mower.pos = mower.pos.offset(shift, 1.);
    }
    track(previous, current, dt);
}

#[allow(clippy::too_many_arguments)]
fn dodge_combat(
    mowers: &[Mower],
    sprinkler: Option<Point>,
    sprinkler_edge: bool,
    gap: f32,
    speed_px: f32,
    wall: &orbit::WallGuard,
    prev_escape: Option<(Instant, Point)>,
    now: Instant,
    proposed: Option<(Point, f32)>,
) -> Option<Point> {
    let (heading, reach) = proposed.unwrap_or((Point::default(), f32::INFINITY));
    let intended = heading.unit();
    let travel = wall.room(intended, sprinkler, now).min(reach);
    let planned = Point::default().offset(intended, speed_px);
    let danger = mowers.iter().any(|m| {
        let idle = m.path_gap(Point::default(), f32::INFINITY, LOOKAHEAD);
        let moving = m.path_gap(planned, travel, 0.36);
        idle < gap || moving < gap.min(100.)
    });
    if !danger {
        return None;
    }
    let prev_unit = prev_escape
        .filter(|(t, _)| now.saturating_duration_since(*t) <= Duration::from_millis(180))
        .map(|(_, p)| p.unit());
    let mut best = Point::default();
    let mut high = f32::NEG_INFINITY;
    let mut safest = f32::NEG_INFINITY;
    let mut options = Vec::with_capacity(9);
    for dir in orbit::EIGHT_DIRS.into_iter().chain([Point::default()]) {
        let room = wall.room(dir, sprinkler, now);
        if room < speed_px * 0.18 + 10. {
            continue;
        }
        let velocity = Point::default().offset(dir, speed_px);
        let mut closest = f32::INFINITY;
        let mut early = f32::INFINITY;
        let mut exit = f32::INFINITY;
        for &m in mowers {
            closest = closest.min(m.path_gap(velocity, room, LOOKAHEAD));
            early = early.min(m.clearance(Point::default().offset(velocity, 0.15), 0.15));
            exit = exit.min(m.clearance(
                Point::default().offset(dir, (speed_px * LOOKAHEAD).min(room)),
                LOOKAHEAD,
            ));
        }
        let safety = closest.min(gap) + 0.45 * early.min(gap);
        safest = safest.max(safety);
        let mut score = safety + 0.18 * exit.min(gap * 1.4);
        for m in mowers {
            if m.velocity.length() > 60. && m.pos.dot(m.velocity) < 0. {
                score -= 15. * dir.dot(m.velocity.unit()).abs();
            }
        }
        score -= orbit::leash_penalty(dir, sprinkler, sprinkler_edge);
        score -= (speed_px * 0.4 - room).max(0.) * 0.16;
        if dir == Point::default() {
            score -= 28.;
        }
        if let Some(prev) = prev_unit {
            score += dir.dot(prev) * 10.;
        }
        score += dir.dot(intended) * 17.;
        options.push((dir, safety, score));
    }
    for (dir, safety, score) in options {
        if safety >= safest - 13. && score > high {
            high = score;
            best = dir;
        }
    }
    Some(orbit::to_steer_vec(best))
}

fn dodge_with_gap(mowers: &[Mower], sprinkler: Option<Point>, gap: f32) -> Option<Key> {
    let danger = mowers.iter().any(|m| {
        let direct = impact(m.pos, m.velocity, m.radius + gap)
            .is_some_and(|t| t <= m.collision.unwrap_or(LOOKAHEAD));
        direct || m.collision.is_some() && m.clearance(Point::default(), LOOKAHEAD) < gap
    });
    if !danger {
        return None;
    }
    let choices = [
        (Key::A, Point(-1., 0.)),
        (Key::D, Point(1., 0.)),
        (Key::W, Point(0., -1.)),
        (Key::S, Point(0., 1.)),
    ];
    choices
        .into_iter()
        .map(|(key, dir)| {
            let mut score = f32::INFINITY;
            for t in [0.12, 0.24, 0.38, LOOKAHEAD] {
                let step = Point::default().offset(dir, 340.0 * t);
                for mower in mowers {
                    score = score.min(mower.clearance(step, t));
                }
            }
            if let Some(home) = sprinkler {
                score += dir.dot(home).clamp(-100., 100.) * 0.08;
            }
            (key, score)
        })
        .max_by(|a, b| a.1.total_cmp(&b.1))
        .map(|(key, _)| key)
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum AlignReason {
    TwoPatterns,
    Drift,
    Smiley,
    Target,
}

#[derive(Clone, Copy, Debug, PartialEq)]
enum Movement {
    Pattern,
    Dodge(Key),
    Drift(Point),
    Target(Point),
    AwaitTarget,
    AwaitSprinkler,
    Smiley(SmileyAction),
    Align(AlignReason),
}

#[derive(Clone, Copy)]
struct Advice {
    time: Instant,
    dodge: Option<Key>,
    sprinkler: Option<Point>,
    movement: Movement,
}

#[derive(Clone, Copy, Default)]
struct FightStats {
    frames: u32,
    mechs: u32,
    pushes: u32,
    dodges: u32,
    missing: u32,
    slow: u32,
}

impl FightStats {
    fn observe(
        &mut self,
        dets: &[Detection],
        target: Option<orbit::CombatTarget>,
        escape: Option<Point>,
        home: Option<Point>,
        latency: f32,
    ) {
        self.frames += 1;
        self.mechs += u32::from(dets.iter().any(|d| d.kind == DetectionKind::Mechsquito));
        self.dodges += u32::from(escape.is_some());
        self.pushes += u32::from(
            escape.is_none() && matches!(target, Some(orbit::CombatTarget::Priority { .. })),
        );
        self.missing += u32::from(home.is_none());
        self.slow += u32::from(latency > 0.18);
    }
}

#[derive(Default, Clone, Copy)]
pub(super) struct MowerSightings {
    stats: FightStats,
    frame: Option<Instant>,
    last_seen: Option<Instant>,
    empty_since: Option<Instant>,
    target: Option<(Point, f32)>,
    escape: Option<Key>,
    escape_dir: Option<Point>,
    orbit: orbit::Orbit,
    hits: u8,
    misses: u8,
}

impl MowerSightings {
    pub(super) fn entry_direction(self, now: Instant) -> Option<Point> {
        self.retreat_dir(now).or_else(|| {
            if self.hits > 0 {
                self.orbit_direction(now)
            } else {
                None
            }
        })
    }

    pub(super) fn combat_summary(self) -> String {
        let s = self.stats;
        format!("R10: {} frames, Mechsquito visible {}, targeted without dodge {}, dodging {}, sprinkler missing {}, stale {}.",
            s.frames, s.mechs, s.pushes, s.dodges, s.missing, s.slow)
    }

    const FRESH: Duration = Duration::from_millis(450);
    const MIN_SIZE: f32 = 0.09;
    const RETREAT_GAP: f32 = 130.0;
    const APPROACH_GAP: f32 = 220.0;

    pub(super) fn observe(&mut self, dets: &[Detection], w: f32, h: f32, now: Instant) {
        if !self.fresh(now) {
            self.hits = 0;
            self.misses = 0;
            self.empty_since = None;
            self.target = None;
        }
        let mut nearby = 0.0_f32;
        let mut closest = None;
        let mut best = f32::INFINITY;
        let scale = 1009.0 / h;
        for det in dets
            .iter()
            .filter(|d| d.kind == DetectionKind::Cogmower && d.confidence >= MOWER_THRESHOLD)
        {
            let size = det.width.max(det.height) as f32;
            let offset = detection_offset(det, w, h, scale);
            let central = offset.0.abs() <= w * scale * 0.4 && offset.1.abs() <= h * scale * 0.38;
            if size < h * Self::MIN_SIZE || (!central && self.last_seen.is_none()) {
                continue;
            }
            if central {
                nearby = nearby.max(det.confidence);
            }
            let radius = (size * scale * 0.5).clamp(12.0, 140.0);
            let continuity = self
                .target
                .map_or(0.0, |(old, _)| offset.minus(old).length().min(200.0) * 0.35);
            let score = offset.length() - radius + continuity;
            if score < best {
                best = score;
                closest = Some((offset, radius));
            }
        }
        self.target = closest;
        self.escape = None;
        self.escape_dir = None;
        self.frame = Some(now);
        self.hits = if nearby >= 0.60 {
            self.hits.saturating_add(1)
        } else {
            0
        };
        if closest.is_some() {
            self.last_seen = Some(now);
            self.misses = 0;
            self.empty_since = None;
        } else {
            self.empty_since.get_or_insert(now);
            self.misses = self.misses.saturating_add(1);
        }
    }

    fn fight(
        &mut self,
        now: Instant,
        mowers: &[Mower],
        priority: Option<orbit::CombatTarget>,
        home: Option<Point>,
        returning: bool,
        speed: f32,
    ) -> Option<orbit::CombatTarget> {
        let target = if returning || home.is_none() {
            None
        } else {
            priority.or_else(|| {
                self.target
                    .map(|(offset, radius)| orbit::CombatTarget::Mower { offset, radius })
            })
        };
        self.escape_dir = None;
        self.escape = None;
        self.orbit.steer(
            now,
            target,
            self.approach(now).is_some(),
            home,
            returning,
            mowers,
            speed,
            None,
        );
        let escape = dodge_combat(
            mowers,
            home,
            returning,
            self.orbit.dodge_gap(now),
            speed,
            &self.orbit.wall,
            self.orbit.last_escape,
            now,
            self.orbit
                .direction
                .map(|dir| (dir, self.orbit.push_distance(target, speed))),
        );
        if let Some(d) = escape {
            self.orbit.last_escape = Some((now, d));
            self.orbit.direction = None;
        }
        self.escape_dir = escape;
        self.escape = escape.and_then(|d| steer_keys(d).into_iter().next());
        target
    }

    pub(super) fn fresh(self, now: Instant) -> bool {
        self.frame
            .is_some_and(|t| now.saturating_duration_since(t) <= Self::FRESH)
    }

    pub(super) fn confirmed(self, now: Instant) -> bool {
        self.hits >= 2 && self.fresh(now)
    }

    pub(super) fn empty_view(self, now: Instant) -> bool {
        self.misses >= 3
            && self.fresh(now)
            && self
                .frame
                .zip(self.empty_since)
                .is_some_and(|(last, first)| {
                    last.saturating_duration_since(first) >= Duration::from_millis(1200)
                })
    }

    pub(super) fn gone(self, now: Instant) -> bool {
        self.last_seen.is_some() && self.empty_view(now)
    }

    pub(super) fn observed_since(self, since: Instant) -> bool {
        self.frame.is_some_and(|t| t >= since)
    }

    fn steering_fresh(self, now: Instant) -> bool {
        self.frame
            .is_some_and(|t| now.saturating_duration_since(t) <= Duration::from_millis(180))
    }

    pub(super) fn retreat(self, now: Instant) -> Option<Key> {
        self.escape.filter(|_| self.steering_fresh(now))
    }

    pub(super) fn retreat_dir(self, now: Instant) -> Option<Point> {
        self.escape_dir.filter(|_| self.steering_fresh(now))
    }

    pub(super) fn approach(self, now: Instant) -> Option<Point> {
        let (offset, radius) = self.target?;
        (self.steering_fresh(now)
            && self.escape.is_none()
            && self.escape_dir.is_none()
            && offset.length() - radius > Self::APPROACH_GAP)
            .then_some(offset)
    }

    pub(super) fn orbit_direction(self, now: Instant) -> Option<Point> {
        if !self.steering_fresh(now) || self.escape.is_some() || self.escape_dir.is_some() {
            return None;
        }
        self.orbit.direction
    }

    pub(super) fn health_mode(self, now: Instant) -> Option<(&'static str, u8)> {
        self.orbit.health_mode(now)
    }

    pub(super) fn evading(self, now: Instant) -> bool {
        self.steering_fresh(now) && self.orbit.evading()
    }

    pub(super) fn visible(self, now: Instant) -> bool {
        self.target.is_some() && self.fresh(now)
    }
}

#[derive(Clone, Copy, Default)]
struct SprinklerTrack {
    last: Option<(Instant, Point)>,
    returning: bool,
    misses: u8,
}

impl SprinklerTrack {
    fn observe(&mut self, now: Instant, point: Option<Point>, w: f32, h: f32) {
        let Some(p) = point else {
            self.misses = self.misses.saturating_add(1);
            if self.bearing(now).is_none() {
                self.returning = false;
            }
            return;
        };
        self.misses = 0;
        use crate::sprinkler_pixel::{ALIGN_RADIUS, ANCHOR_X, ANCHOR_Y, NORM_HEIGHT};
        let x = ANCHOR_X + p.0 * h / (w * NORM_HEIGHT);
        let y = ANCHOR_Y + p.1 / NORM_HEIGHT;
        let edge = x.min(1.0 - x).min(y.min(1.0 - y)) <= 0.08;
        self.returning =
            edge || (self.returning && self.bearing(now).is_some() && p.length() > ALIGN_RADIUS);
        self.last = Some((now, p));
    }

    fn bearing(&self, now: Instant) -> Option<Point> {
        let (seen, p) = self.last?;
        let limit = Duration::from_millis(p.length().clamp(150., 750.) as u64);
        (p.length() > crate::sprinkler_pixel::ALIGN_RADIUS
            && now.saturating_duration_since(seen) < limit)
            .then_some(p)
    }
}

#[derive(Default)]
struct GatherPlan {
    frame: Option<Advice>,
    sprinkler_sample: Option<(Instant, Option<Point>)>,
    sightings: MowerSightings,
    combat_command: Option<Point>,
    sprinkler: SprinklerTrack,
    patterns: u8,
    alignment: Option<AlignReason>,
    search_failed_at: Option<Instant>,
    attempt: Option<(AlignReason, Instant)>,
    targets: TargetTracker,
    target_result: Option<&'static str>,
    smileys: SmileyTracker,
}

impl GatherPlan {
    fn sweep_movement(&mut self) -> Movement {
        let action = self.movement();
        if self.attempt.is_some() || !matches!(action, Movement::Drift(_)) {
            return action;
        }
        if !self.sprinkler.returning && self.sprinkler.misses < 2 {
            return Movement::Pattern;
        }
        self.alignment = Some(AlignReason::Drift);
        Movement::Align(AlignReason::Drift)
    }

    fn finish_pattern(&mut self, complete: bool) {
        if !complete || self.alignment.is_some() || self.attempt.is_some() {
            return;
        }
        self.patterns += 1;
        if self.patterns == 2 {
            self.alignment = Some(AlignReason::TwoPatterns);
        }
    }

    fn alignment_failed(&mut self, reason: AlignReason, now: Instant) {
        self.alignment = Some(reason);
        self.search_failed_at = Some(now);
        self.sprinkler = SprinklerTrack::default();
        self.sprinkler_sample = None;
    }

    fn sample_sprinkler(&mut self, time: Instant, point: Option<Point>, w: f32, h: f32) {
        if let Some(since) = &mut self.search_failed_at {
            if time <= *since {
                return;
            }
            if point.is_none()
                && self.sprinkler_sample.is_none_or(|(prev, old)| {
                    old.is_some()
                        || time.saturating_duration_since(prev) > Duration::from_millis(500)
                })
            {
                *since = time;
            }
        }
        self.sprinkler.observe(time, point, w, h);
        self.sprinkler_sample = Some((time, point));
    }

    fn waiting_for_sprinkler(&self, now: Instant) -> bool {
        self.search_failed_at.is_some_and(|failed| {
            !matches!(self.sprinkler_sample, Some((seen, Some(_)))
                if seen > failed && now.saturating_duration_since(seen) < SPRINKLER_STALE)
        })
    }

    fn needs_field_retry(&self, now: Instant) -> bool {
        self.search_failed_at.is_some_and(|failed| {
            now.saturating_duration_since(failed) >= Duration::from_secs(2)
                && self.fresh_dodge(now).is_none()
                && self.sprinkler.misses >= 2
                && matches!(self.sprinkler_sample, Some((seen, None))
                    if seen > failed && now.saturating_duration_since(seen) < SPRINKLER_STALE)
        })
    }

    fn alignment_finished(&mut self) {
        self.smileys.state = SmileyLock::Searching;
        if self.targets.cooldown_until.is_none() {
            self.targets = TargetTracker::default();
        }
        self.alignment = None;
        self.search_failed_at = None;
        self.attempt = None;
        self.target_result = None;
        self.patterns = 0;
        self.frame = self
            .frame
            .filter(|frame| frame.dodge.is_some())
            .map(|frame| Advice {
                sprinkler: None,
                movement: Movement::Pattern,
                ..frame
            });
        self.sprinkler = SprinklerTrack::default();
        self.sprinkler_sample = None;
    }

    fn fresh_frame(&self) -> Option<Advice> {
        self.frame
            .filter(|a| a.time.elapsed() < Duration::from_millis(420))
    }

    fn fresh_dodge(&self, now: Instant) -> Option<Key> {
        self.frame
            .filter(|a| now.saturating_duration_since(a.time) < Duration::from_millis(420))
            .and_then(|a| a.dodge)
    }

    fn drift(&self, now: Instant) -> Option<Point> {
        if self.fresh_dodge(now).is_some() {
            return None;
        }
        let (time, sprinkler) = self
            .sprinkler_sample
            .or_else(|| self.frame.map(|f| (f.time, f.sprinkler)))?;
        if now.saturating_duration_since(time) >= SPRINKLER_STALE {
            return None;
        }
        match sprinkler {
            Some(p) => self.sprinkler.returning.then_some(p),
            None => self.sprinkler.bearing(now),
        }
    }

    fn movement(&mut self) -> Movement {
        let now = Instant::now();
        if let Some(key) = self.fresh_dodge(now) {
            return Movement::Dodge(key);
        }
        if self.waiting_for_sprinkler(now) {
            return Movement::AwaitSprinkler;
        }
        if self.alignment.is_none() && self.attempt.is_some() && self.fresh_frame().is_none() {
            if matches!(self.attempt, Some((AlignReason::Target, _)))
                && !self.sprinkler.returning
                && self
                    .frame
                    .is_some_and(|f| now.saturating_duration_since(f.time) < TARGET_REACQUIRE_GRACE)
            {
                return Movement::AwaitTarget;
            }
            return self.end_attempt();
        }
        if let Some(reason) = self.alignment {
            return Movement::Align(reason);
        }
        let Some(frame) = self.fresh_frame() else {
            return self
                .drift(now)
                .map(Movement::Drift)
                .unwrap_or(Movement::Pattern);
        };
        if self.attempt.is_some() && !self.sprinkler.returning {
            return frame.movement;
        }
        self.drift(now)
            .map(Movement::Drift)
            .unwrap_or(frame.movement)
    }

    fn end_attempt(&mut self) -> Movement {
        let Some((reason, _)) = self.attempt.take() else {
            return Movement::Pattern;
        };
        if reason == AlignReason::Target && self.target_result.is_none() {
            self.target_result = Some(if self.sprinkler.returning {
                "field edge"
            } else {
                "vision interrupted"
            });
        }
        self.alignment = Some(reason);
        Movement::Align(reason)
    }

    fn track_tokens(
        &mut self,
        dets: &[Detection],
        w: f32,
        h: f32,
        scale: f32,
        now: Instant,
    ) -> Movement {
        if let Some(reason) = self.alignment {
            return Movement::Align(reason);
        }
        if self.attempt.is_some_and(|(_, start)| {
            now.saturating_duration_since(start) >= Duration::from_secs(6)
        }) && self.smileys.phase() != SmileyPhase::Holding
        {
            if matches!(self.attempt, Some((AlignReason::Target, _))) {
                self.target_result = Some("six-second chase limit");
            }
            return self.end_attempt();
        }
        if self.smileys.phase() == SmileyPhase::Searching {
            let phase = self.targets.phase();
            let home = self
                .sprinkler_sample
                .filter(|(seen, _)| *seen == now)
                .and_then(|(_, p)| p);
            let step = self.targets.update(dets, w, h, scale, now, home);
            if step.target.is_some() || step.event.is_some() {
                self.attempt.get_or_insert((AlignReason::Target, now));
            }
            if matches!(
                step.event,
                Some(TargetEvent::NeonReached | TargetEvent::SequenceReset)
            ) {
                self.target_result = Some(match (step.event, phase) {
                    (Some(TargetEvent::NeonReached), _) => "reached neon",
                    (_, TargetPhase::NeedNeon) => "lost neon",
                    (_, TargetPhase::NeedOrange { collected: 0 }) => "lost first orange",
                    _ => "lost second orange",
                });
                return self.end_attempt();
            }
            if let Some(target) = step.target {
                return Movement::Target(target.offset);
            }
            if matches!(self.attempt, Some((AlignReason::Target, _))) {
                return Movement::AwaitTarget;
            }
        }
        let step = self.smileys.update(dets, w, h, scale, now);
        if step.action.is_some() {
            self.attempt.get_or_insert((AlignReason::Smiley, now));
        }
        if matches!(
            step.event,
            Some(SmileyEvent::HoldComplete(_) | SmileyEvent::Lost)
        ) {
            return self.end_attempt();
        }
        step.action
            .map(Movement::Smiley)
            .unwrap_or(Movement::Pattern)
    }
}

#[derive(Default)]
pub(super) struct Vision {
    plan: Mutex<GatherPlan>,
    enabled: bool,
    combat: Option<(FieldId, bool)>,
    pattern_only: bool,
    base_speed: f64,
}

impl Vision {
    fn observe(
        &self,
        detector: Option<&Mutex<YoloDetector>>,
        rbx: &RobloxWindow,
        running: &Arc<AtomicBool>,
    ) {
        let mut previous = Vec::new();
        let mut previous_home = None;
        let mut anchor = CombatAnchor::default();
        let mut mech = orbit::MechLock::default();
        let overlay = self
            .combat
            .filter(|(_, enabled)| *enabled)
            .map(|_| crate::overlay::CombatOverlay::new());
        let mut last = Instant::now();
        let mut steering = false;
        while running.load(Ordering::Acquire) && !input::stop_requested() {
            let delay = if self.combat.is_some() || steering {
                8
            } else {
                40
            };
            std::thread::park_timeout(Duration::from_millis(delay));
            if !running.load(Ordering::Acquire) || input::stop_requested() {
                break;
            }
            if !focused(rbx) || input::is_paused() {
                previous.clear();
                previous_home = None;
                anchor.last_fix = None;
                mech = orbit::MechLock::default();
                continue;
            }
            let commanded = self
                .combat
                .and_then(|_| self.plan.lock().unwrap().combat_command);
            let now = Instant::now();
            let Some(img) = capture_client_frame(rbx) else {
                continue;
            };
            let (w, h) = (img.width as f32, img.height as f32);
            let scale = 1009.0 / h;
            let sprinkler =
                crate::sprinkler_pixel::detect_sprinklers(&img.bgra, img.width, img.height)
                    .into_iter()
                    .next()
                    .map(|m| Point(m.offset_x, m.offset_y));
            let recovering = {
                let mut plan = self.plan.lock().unwrap();
                if now.elapsed() < SPRINKLER_STALE && focused(rbx) && !input::is_paused() {
                    plan.sample_sprinkler(now, sprinkler, w, h);
                }
                plan.sprinkler.returning
                    || (sprinkler.is_none() && plan.sprinkler.bearing(now).is_some())
            };
            let target_dets = if self.pattern_only || self.combat.is_some() {
                Vec::new()
            } else {
                crate::target_match::detect_targets(&img.bgra, img.width, img.height)
            };
            let dets = if let Some(detector) = detector {
                let Ok(mut model) = detector.try_lock() else {
                    continue;
                };
                let min_conf = MOWER_THRESHOLD.min(SMILEY_THRESHOLD);
                let result = model.detect(&img.bgra, img.width, img.height, min_conf);
                drop(model);
                let Ok(mut dets) = result else { continue };
                dets.retain(|d| {
                    !matches!(
                        d.kind,
                        DetectionKind::TargetOrange | DetectionKind::TargetNeon
                    )
                });
                dets.extend(target_dets);
                dets
            } else {
                target_dets
            };
            let mut current: Vec<_> = dets
                .iter()
                .filter(|d| d.kind == DetectionKind::Cogmower && d.confidence >= MOWER_THRESHOLD)
                .filter(|d| self.combat.is_none() || d.width.max(d.height) as f32 >= h * 0.055)
                .map(|d| mower(d, w, h, scale))
                .collect();
            let dt = now.duration_since(last).as_secs_f32();
            if self.combat.is_none() {
                track(&previous, &mut current, dt);
            }
            last = now;
            let hp = self
                .combat
                .is_some()
                .then(|| orbit::health_percent(&img))
                .flatten();
            let speed_px = if self.combat.is_some() {
                let live_studs = crate::input::hud::live_speed_from_frame(
                    &img.bgra,
                    img.width,
                    img.height,
                    self.base_speed,
                );
                (live_studs as f32 * orbit::PX_PER_STUD).clamp(75.0, 700.0)
            } else {
                orbit::BASE_SPEED_PX
            };
            let mut plan = self.plan.lock().unwrap();
            let escape = if let Some((field, _)) = self.combat {
                let at_edge = plan.sprinkler.returning;
                let seen = &mut plan.sightings;
                seen.orbit.wall.field = Some(field);
                seen.orbit.wall.observe(now, sprinkler, commanded);
                let speed_px = seen.orbit.wall.speed(now, speed_px);
                let velocity =
                    Point::default().offset(commanded.unwrap_or_default().unit(), speed_px);
                let fix = anchor.sample(now, sprinkler, velocity, dt);
                track_combat(&mut previous, &mut current, dt, previous_home, Some(fix));
                previous_home = Some(fix);
                let latency = now.elapsed().as_secs_f32();
                let hazards = combat_hazards(&previous, &current, dt, latency, velocity);
                let home = Some(fix.offset(velocity, -latency.min(0.14)));
                seen.observe(&dets, w, h, now);
                seen.orbit.update_health(now, hp);
                let priority = mech.select(
                    now,
                    &dets,
                    w,
                    h,
                    Some(fix),
                    seen.orbit.wall,
                    seen.orbit.defensive(),
                );
                let returning = at_edge || !anchor.can_pursue(now);
                let target = seen.fight(now, &hazards, priority, home, returning, speed_px);
                let escape = seen.escape_dir;
                seen.stats
                    .observe(&dets, target, escape, sprinkler, latency);
                if let Some(view) = &overlay {
                    let guide = seen.orbit.guide(
                        now,
                        home,
                        target,
                        &hazards,
                        escape.or(seen.orbit.direction),
                        w,
                        h,
                        speed_px,
                    );
                    view.present(rbx, &dets, guide, now);
                }
                seen.escape
            } else {
                dodge(&current, sprinkler)
            };
            let movement = if self.combat.is_some() {
                Movement::Pattern
            } else if plan.sprinkler.returning {
                plan.end_attempt()
            } else if recovering && plan.attempt.is_none() {
                Movement::Pattern
            } else if self.pattern_only {
                if let Some(reason) = plan.alignment {
                    Movement::Align(reason)
                } else {
                    Movement::Pattern
                }
            } else {
                plan.track_tokens(&dets, w, h, scale, now)
            };
            steering = recovering || movement != Movement::Pattern || plan.alignment.is_some();
            plan.frame = Some(Advice {
                time: now,
                dodge: escape,
                sprinkler,
                movement,
            });
            previous = current;
        }
    }

    pub(super) fn during<T>(
        _shape: Pattern,
        detector: Option<&Mutex<YoloDetector>>,
        rbx: &RobloxWindow,
        task: impl FnOnce(&Self) -> T,
    ) -> T {
        Self::run(detector, rbx, None, false, 33.35, task)
    }

    pub(super) fn pattern_only<T>(
        _shape: Pattern,
        detector: Option<&Mutex<YoloDetector>>,
        rbx: &RobloxWindow,
        task: impl FnOnce(&Self) -> T,
    ) -> T {
        Self::run(detector, rbx, None, true, 33.35, task)
    }

    pub(super) fn combat<T>(
        detector: &Mutex<YoloDetector>,
        rbx: &RobloxWindow,
        base_speed: f64,
        field: FieldId,
        overlay: bool,
        task: impl FnOnce(&Self) -> T,
    ) -> T {
        Self::run(
            Some(detector),
            rbx,
            Some((field, overlay)),
            false,
            base_speed,
            task,
        )
    }

    fn run<T>(
        detector: Option<&Mutex<YoloDetector>>,
        rbx: &RobloxWindow,
        combat: Option<(FieldId, bool)>,
        pattern_only: bool,
        base_speed: f64,
        task: impl FnOnce(&Self) -> T,
    ) -> T {
        let vision = Self {
            enabled: true,
            combat,
            pattern_only,
            base_speed,
            ..Self::default()
        };
        let running = Arc::new(AtomicBool::new(true));
        std::thread::scope(|scope| {
            let worker = scope.spawn(|| vision.observe(detector, rbx, &running));
            let result = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| task(&vision)));
            running.store(false, Ordering::Release);
            worker.thread().unpark();
            result.unwrap_or_else(|e| std::panic::resume_unwind(e))
        })
    }

    fn movement(&self) -> Movement {
        self.plan.lock().unwrap().sweep_movement()
    }

    pub(super) fn needs_field_retry(&self) -> bool {
        !input::is_paused() && self.plan.lock().unwrap().needs_field_retry(Instant::now())
    }

    fn fresh_dodge_event(
        &self,
        used: Option<Instant>,
        after: Option<Instant>,
    ) -> Option<(Instant, Key)> {
        let now = Instant::now();
        let frame = self.plan.lock().unwrap().frame?;
        if now.saturating_duration_since(frame.time) >= Duration::from_millis(420) {
            return None;
        }
        if Some(frame.time) == used || after.is_some_and(|t| frame.time < t) {
            return None;
        }
        frame.dodge.map(|key| (frame.time, key))
    }

    pub(super) fn sightings(&self) -> MowerSightings {
        self.plan.lock().unwrap().sightings
    }

    pub(super) fn combat_command(&self, direction: Option<Point>) {
        self.plan.lock().unwrap().combat_command = direction;
    }

    pub(super) fn combat_guidance(&self, since: Instant) -> (MowerSightings, bool) {
        let plan = self.plan.lock().unwrap();
        let last_home = plan.sprinkler.last.map_or(since, |(t, _)| t.max(since));
        let lost = plan.sprinkler.misses >= 3 && last_home.elapsed() >= Duration::from_secs(3);
        (plan.sightings, lost)
    }

    pub(super) fn search_around(
        &self,
        rbx: &RobloxWindow,
        speed: f64,
        radius: f64,
        stop: &dyn Fn() -> bool,
    ) {
        let start = Instant::now();
        let proceed = || {
            !input::stop_requested()
                && focused(rbx)
                && !stop()
                && start.elapsed() < Duration::from_secs(5)
                && self
                    .plan
                    .lock()
                    .unwrap()
                    .fresh_dodge(Instant::now())
                    .is_none()
        };
        for (dir, tiles) in search_steps(radius) {
            if !proceed() {
                break;
            }
            input::key_down(dir);
            input::walk_while(tiles, speed, proceed);
            input::key_up(dir);
        }
    }

    pub(super) fn align(
        &self,
        rbx: &RobloxWindow,
        speed: f64,
        log: &LogFn,
        finished: &dyn Fn() -> bool,
    ) -> bool {
        let start = Instant::now();
        let mut last_seen = start;
        let mut used_dodge = None;
        let mut after_move = None;
        let mut centred_at = None;
        let mut track = {
            let plan = self.plan.lock().unwrap();
            match plan.sprinkler_sample {
                Some((time, _)) if time.elapsed() < SPRINKLER_STALE => plan.sprinkler,
                _ => SprinklerTrack::default(),
            }
        };
        let mut held = Vec::new();
        let mut searched = 0;
        let mut checks = 0;
        let mut matches = 0;
        let mut probe_hits = 0;
        let active = || !input::stop_requested() && focused(rbx) && !finished();
        while active() && start.elapsed() < Duration::from_secs(9) {
            if last_seen.elapsed() >= SPRINKLER_STALE || input::is_paused() {
                release_keys(&mut held);
            }
            if input::is_paused() {
                hyper_sleep(1);
                centred_at = None;
                continue;
            }
            if let Some((dodge_time, key)) = self.fresh_dodge_event(used_dodge, after_move) {
                used_dodge = Some(dodge_time);
                release_keys(&mut held);
                tap_key(key, 75);
                after_move = Some(Instant::now());
                centred_at = None;
                continue;
            }
            let now = Instant::now();
            let Some(img) = capture_client_frame(rbx) else {
                release_keys(&mut held);
                centred_at = None;
                hyper_sleep(12);
                continue;
            };
            let detected =
                crate::sprinkler_pixel::detect_sprinklers(&img.bgra, img.width, img.height)
                    .into_iter()
                    .next()
                    .map(|m| Point(m.offset_x, m.offset_y));
            if now.elapsed() >= SPRINKLER_STALE || !active() || input::is_paused() {
                release_keys(&mut held);
                centred_at = None;
                continue;
            }
            checks += 1;
            let Some(offset) = detected else {
                centred_at = None;
                track.observe(now, None, img.width as f32, img.height as f32);
                if let Some(point) = track.bearing(now) {
                    drift_walk(&mut held, point);
                    last_seen = now;
                    hyper_sleep(8);
                    continue;
                }
                release_keys(&mut held);
                if last_seen.elapsed() < Duration::from_millis(300) {
                    hyper_sleep(20);
                    continue;
                }
                if searched == 0 {
                    say(log, "INFO", "Looking for the sprinkler.");
                }
                if searched == 2 {
                    break;
                }
                let radius = [1.5, 3.0][searched];
                searched += 1;
                let last_probe = std::cell::Cell::new(Instant::now() - Duration::from_millis(60));
                let found_sprinkler = std::cell::Cell::new(false);
                self.search_around(rbx, speed, radius, &|| {
                    if finished() || start.elapsed() >= Duration::from_secs(9) {
                        return true;
                    }
                    if found_sprinkler.get() {
                        return true;
                    }
                    let probe_now = Instant::now();
                    if probe_now.saturating_duration_since(last_probe.get())
                        >= Duration::from_millis(45)
                    {
                        last_probe.set(probe_now);
                        if capture_best_sprinkler(rbx).is_some()
                            && probe_now.elapsed() < SPRINKLER_STALE
                        {
                            found_sprinkler.set(true);
                            return true;
                        }
                    }
                    false
                });
                probe_hits += usize::from(found_sprinkler.get());
                after_move = None;
                last_seen = Instant::now();
                continue;
            };
            matches += 1;
            last_seen = now;
            track.observe(now, Some(offset), img.width as f32, img.height as f32);
            if let Some(keys) = sprinkler_run_keys(offset) {
                hold_keys(&mut held, &keys);
                centred_at = None;
                hyper_sleep(8);
                continue;
            }
            if !held.is_empty() {
                release_keys(&mut held);
                centred_at = None;
                hyper_sleep(20);
                continue;
            }
            if offset.length() <= crate::sprinkler_pixel::ALIGN_RADIUS {
                if centred_confirmation(&mut centred_at, now) {
                    return true;
                }
                hyper_sleep(40);
                continue;
            }
            centred_at = None;
            sprinkler_step(offset);
            after_move = Some(Instant::now());
            hyper_sleep(15);
        }
        release_keys(&mut held);
        if active() {
            say(
                log,
                "WARN",
                format!(
                "{} Matched {matches}/{checks} fresh alignment frames, {probe_hits} search hits.",
                align_failure_message(searched)
            ),
            );
        }
        false
    }
}

fn capture_client_frame(rbx: &RobloxWindow) -> Option<crate::roblox::CapturedImage> {
    capture_window_client(rbx.hwnd, rbx.width, rbx.height)
        .ok()
        .filter(|i| !i.is_black())
        .or_else(|| {
            capture_client_region(rbx.hwnd, 0, 0, rbx.width, rbx.height)
                .ok()
                .filter(|i| !i.is_black())
        })
}

fn capture_best_sprinkler(rbx: &RobloxWindow) -> Option<crate::sprinkler_pixel::SprinklerMatch> {
    let img = capture_client_frame(rbx)?;
    crate::sprinkler_pixel::detect_sprinklers(&img.bgra, img.width, img.height)
        .into_iter()
        .next()
}

fn centred_confirmation(centred_at: &mut Option<Instant>, now: Instant) -> bool {
    if let Some(first) = *centred_at {
        let gap = now.saturating_duration_since(first);
        if gap >= Duration::from_millis(35) && gap < Duration::from_millis(600) {
            return true;
        }
        if gap < Duration::from_millis(35) {
            return false;
        }
    }
    *centred_at = Some(now);
    false
}

fn align_failure_message(searched: usize) -> &'static str {
    if searched > 0 {
        "Sprinkler alignment unconfirmed after search."
    } else {
        "Sprinkler alignment timed out before confirming."
    }
}

fn search_steps(radius: f64) -> [(Key, f64); 7] {
    [
        (Key::A, radius),
        (Key::W, radius),
        (Key::D, 2.0 * radius),
        (Key::S, 2.0 * radius),
        (Key::A, 2.0 * radius),
        (Key::W, radius),
        (Key::D, radius),
    ]
}

const SPRINKLER_STALE: Duration = Duration::from_millis(180);

pub(super) fn drift_walk(held: &mut Vec<Key>, point: Point) {
    let keys = sprinkler_run_keys(point).unwrap_or_else(|| steer_keys(point));
    hold_keys(held, &keys);
}

fn sprinkler_run_keys(offset: Point) -> Option<Vec<Key>> {
    let distance = offset.length();
    if distance <= 115.0 {
        return None;
    }
    let scale = 72.0 / distance;
    Some(steer_keys(Point(offset.0 * scale, offset.1 * scale)))
}

fn sprinkler_step(Point(x, y): Point) {
    let mut keys = Vec::new();
    if x.abs() > 31.5 {
        keys.push(if x < 0.0 { Key::A } else { Key::D });
    }
    if y.abs() > 31.5 {
        keys.push(if y < 0.0 { Key::W } else { Key::S });
    }
    for &key in &keys {
        input::key_down(key);
    }
    hyper_sleep((x.hypot(y) * 0.55).clamp(45.0, 110.0) as u64);
    release_keys(&mut keys);
}

fn mower(d: &Detection, w: f32, h: f32, scale: f32) -> Mower {
    let (ax, ay) = crate::roblox::player_anchor(w, h);
    Mower {
        pos: Point(
            (d.x as f32 + d.width as f32 * 0.5 - ax) * scale,
            (d.y as f32 + d.height as f32 * 0.5 - ay) * scale,
        ),
        radius: (d.width.max(d.height) as f32 * 0.5 * scale).clamp(12.0, 140.0),
        velocity: Point::default(),
        collision: None,
    }
}

pub(super) fn focused(rbx: &RobloxWindow) -> bool {
    unsafe { windows::Win32::UI::WindowsAndMessaging::GetForegroundWindow().0 as isize == rbx.hwnd }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Pattern {
    Sweep,
    Square,
}

impl Pattern {
    pub(crate) fn for_round(round: u32) -> Self {
        if round == 5 {
            Self::Square
        } else {
            Self::Sweep
        }
    }

    fn run(self, first: bool, walk: impl FnMut(Key, f64) -> Option<f64>) -> bool {
        use Key::*;
        const SQUARE: [(Key, f64); 7] = [
            (W, 3.0),
            (A, 3.0),
            (S, 6.0),
            (D, 6.0),
            (W, 6.0),
            (A, 3.0),
            (S, 3.0),
        ];
        match self {
            Self::Sweep => run_path(&sweep_path(), walk),
            Self::Square if first => run_path(&SQUARE[..6], walk),
            Self::Square => run_path(&SQUARE[1..], walk),
        }
    }
}

pub(super) struct Gathering<'a> {
    pub shape: Pattern,
    pub vision: &'a Vision,
    pub finished: &'a dyn Fn() -> bool,
    pub window: &'a RobloxWindow,
    pub speed: f64,
    pub gumdrops: &'a dyn Fn() -> Option<u8>,
    pub next_drop: Instant,
    pub log: &'a LogFn,
}

impl Gathering<'_> {
    fn running(&self) -> bool {
        !input::stop_requested() && focused(self.window) && !(self.finished)()
    }

    fn leg(&mut self, tiles: f64, direction: Key) -> Option<f64> {
        let mut held = Vec::new();
        let mut complete = true;
        let travelled = input::walk_while(tiles, self.speed, || {
            while self.running() {
                match self.vision.movement() {
                    Movement::Pattern => {}
                    Movement::Dodge(key) => {
                        hold_keys(&mut held, &[key]);
                        Self::wait_for_steering(&mut held);
                        continue;
                    }
                    _ => break,
                }
                if Instant::now() >= self.next_drop {
                    if let Some(slot) = (self.gumdrops)() {
                        release_keys(&mut held);
                        input::tap_slot(slot);
                        self.next_drop = Instant::now() + Duration::from_millis(500);
                        continue;
                    }
                }
                hold_keys(&mut held, &[direction]);
                return true;
            }
            complete = false;
            false
        });
        release_keys(&mut held);
        (complete && self.running()).then_some(travelled)
    }

    fn wait_for_steering(held: &mut Vec<Key>) {
        if input::is_paused() {
            release_keys(held);
            hyper_sleep(1);
        }
        std::thread::sleep(Duration::from_millis(8));
    }

    fn return_to_sprinkler(&self, reason: AlignReason) {
        let retrying = self.vision.plan.lock().unwrap().search_failed_at.is_some();
        if reason == AlignReason::Target && !retrying {
            let result = self
                .vision
                .plan
                .lock()
                .unwrap()
                .target_result
                .unwrap_or("returning");
            say(
                self.log,
                "INFO",
                format!("Target Practice: {result}. Aligning to sprinkler."),
            );
        }
        if reason == AlignReason::TwoPatterns && !retrying {
            say(
                self.log,
                "INFO",
                "Two patterns complete. Aligning to sprinkler.",
            );
        }
        if !self
            .vision
            .align(self.window, self.speed, self.log, self.finished)
        {
            if self.running() {
                self.vision
                    .plan
                    .lock()
                    .unwrap()
                    .alignment_failed(reason, Instant::now());
                say(
                    self.log,
                    "INFO",
                    "Holding position and dodging until the sprinkler is visible.",
                );
            }
            return;
        }
        if !self.running() {
            return;
        }
        if retrying {
            say(
                self.log,
                "SUCCESS",
                "Sprinkler alignment recovered. Resuming gathering.",
            );
        }
        if self.shape == Pattern::Sweep
            && matches!(reason, AlignReason::TwoPatterns | AlignReason::Drift)
        {
            let clear = || {
                self.running()
                    && self
                        .vision
                        .plan
                        .lock()
                        .unwrap()
                        .fresh_dodge(Instant::now())
                        .is_none()
            };
            if !clear() {
                return;
            }
            input::key_down(Key::W);
            input::key_down(Key::D);
            input::walk_while(2.0, self.speed, clear);
            input::key_up(Key::D);
            input::key_up(Key::W);
            if !clear() {
                return;
            }
        }
        self.vision.plan.lock().unwrap().alignment_finished();
    }

    pub fn pattern(&mut self) {
        let (first, pending) = {
            let plan = self.vision.plan.lock().unwrap();
            (plan.patterns == 0, plan.alignment.is_some())
        };
        let complete = !pending && self.shape.run(first, |key, tiles| self.leg(tiles, key));
        if !self.vision.enabled || !self.running() {
            return;
        }
        self.vision.plan.lock().unwrap().finish_pattern(complete);
        let mut held = Vec::new();
        while self.running() {
            match self.vision.movement() {
                Movement::Pattern => break,
                Movement::Dodge(key) => hold_keys(&mut held, &[key]),
                Movement::Drift(point) => drift_walk(&mut held, point),
                Movement::Target(offset) => chase_ring(&mut held, offset),
                Movement::AwaitTarget => release_keys(&mut held),
                Movement::AwaitSprinkler => {
                    release_keys(&mut held);
                    hyper_sleep(25);
                    return;
                }
                Movement::Smiley(SmileyAction::Walk(offset)) => chase_walk(&mut held, offset),
                Movement::Smiley(SmileyAction::Stand { .. }) => release_keys(&mut held),
                Movement::Align(reason) => {
                    release_keys(&mut held);
                    self.return_to_sprinkler(reason);
                    return;
                }
            }
            Self::wait_for_steering(&mut held);
        }
        release_keys(&mut held);
    }
}

pub fn test_sprinkler_align(speed: f64, log: &LogFn) -> Result<(String, String), String> {
    let rbx = crate::roblox::find_roblox_window()
        .ok_or_else(|| "Roblox window not found. Open Roblox in a field first.".to_string())?;
    crate::roblox::focus_roblox_window(rbx.hwnd);
    hyper_sleep(180);

    input::set_stop_requested(false);
    input::set_paused(false);

    let capture_best = || capture_best_sprinkler(&rbx);

    let start = Instant::now();
    let max_duration = Duration::from_secs(12);
    let mut last_seen = start;
    let mut last_match = None;
    let mut track = SprinklerTrack::default();
    let mut centred_at: Option<Instant> = None;
    let mut searched = 0usize;
    let mut events: Vec<String> = Vec::new();
    let mut steps = 0u32;

    say(
        log,
        "INFO",
        "Color sprinkler alignment test started (no AI, 12s limit, F3 to stop).",
    );

    let mut aligned_match: Option<crate::sprinkler_pixel::SprinklerMatch> = None;
    let mut held = Vec::new();
    while start.elapsed() < max_duration && !input::stop_requested() {
        if input::is_paused() {
            release_keys(&mut held);
            hyper_sleep(15);
            centred_at = None;
            continue;
        }
        if !focused(&rbx) {
            events.push("Stopped: Roblox lost focus.".into());
            break;
        }
        let now = Instant::now();
        let detected = capture_best();
        if now.elapsed() >= SPRINKLER_STALE || !focused(&rbx) || input::is_paused() {
            release_keys(&mut held);
            centred_at = None;
            continue;
        }
        let Some(m) = detected else {
            centred_at = None;
            if let Some(point) = track.bearing(Instant::now()) {
                drift_walk(&mut held, point);
                hyper_sleep(8);
                continue;
            }
            release_keys(&mut held);
            if last_seen.elapsed() < Duration::from_millis(300) {
                hyper_sleep(20);
                continue;
            }
            if searched >= 3 {
                events.push(format!(
                    "[{:.1}s] Sprinkler not found after expanding search.",
                    start.elapsed().as_secs_f32()
                ));
                break;
            }
            let radius = [1.5, 3.0, 4.5][searched];
            searched += 1;
            let msg = format!(
                "[{:.1}s] Searching for cyan sprinkler (radius {radius:.1} tiles)...",
                start.elapsed().as_secs_f32()
            );
            say(log, "INFO", msg.clone());
            events.push(msg);
            let found_during_search = AtomicBool::new(false);
            let search_start = Instant::now();
            let proceed = || {
                !input::stop_requested()
                    && !input::is_paused()
                    && focused(&rbx)
                    && start.elapsed() < max_duration
                    && search_start.elapsed() < Duration::from_secs(5)
                    && !found_during_search.load(Ordering::Relaxed)
            };
            for (dir, tiles) in search_steps(radius) {
                if !proceed() {
                    break;
                }
                input::key_down(dir);
                input::walk_while(tiles, speed, || {
                    if !proceed() {
                        return false;
                    }
                    if capture_best().is_some() {
                        found_during_search.store(true, Ordering::Relaxed);
                        return false;
                    }
                    true
                });
                input::key_up(dir);
                if found_during_search.load(Ordering::Relaxed) {
                    break;
                }
            }
            last_seen = Instant::now();
            continue;
        };

        last_seen = now;
        let offset = Point(m.offset_x, m.offset_y);
        track.observe(now, Some(offset), rbx.width as f32, rbx.height as f32);
        last_match = Some(m.clone());
        if let Some(keys) = sprinkler_run_keys(offset) {
            hold_keys(&mut held, &keys);
            centred_at = None;
            steps += 1;
            hyper_sleep(8);
            continue;
        }
        if !held.is_empty() {
            release_keys(&mut held);
            continue;
        }
        if m.aligned {
            if centred_at
                .is_some_and(|t| now.saturating_duration_since(t) < Duration::from_millis(420))
            {
                let msg = format!(
                    "[{:.1}s] Aligned! {}px, offset=({:+.0}, {:+.0}), dist={:.0}",
                    start.elapsed().as_secs_f32(),
                    m.pixels,
                    m.offset_x,
                    m.offset_y,
                    m.distance,
                );
                say(log, "SUCCESS", msg.clone());
                events.push(msg);
                aligned_match = Some(m);
                break;
            }
            centred_at = Some(now);
            hyper_sleep(40);
            continue;
        }
        centred_at = None;
        steps += 1;
        if steps <= 6 || steps % 4 == 0 {
            events.push(format!(
                "[{:.1}s] Step #{steps}: {}px offset=({:+.0}, {:+.0}) dist={:.0} [{}]",
                start.elapsed().as_secs_f32(),
                m.pixels,
                m.offset_x,
                m.offset_y,
                m.distance,
                m.keys,
            ));
        }
        sprinkler_step(offset);
        hyper_sleep(20);
    }

    release_keys(&mut held);
    input::release_all_keys();
    let elapsed = start.elapsed().as_secs_f32();
    if let Some(m) = aligned_match {
        Ok((
            format!(
                "Aligned to sprinkler by color in {elapsed:.1}s ({steps} step(s), {}px, offset {:+.0}, {:+.0}).",
                m.pixels, m.offset_x, m.offset_y
            ),
            events.join("\n"),
        ))
    } else if input::stop_requested() {
        events.push("Stopped by user hotkey.".into());
        Ok((
            format!("Sprinkler alignment stopped after {elapsed:.1}s ({steps} step(s))."),
            events.join("\n"),
        ))
    } else if let Some(last) = last_match {
        Ok((
            format!(
                "Did not finish aligning in {elapsed:.1}s ({steps} step(s); last offset {:+.0}, {:+.0}, dist {:.0}).",
                last.offset_x, last.offset_y, last.distance
            ),
            events.join("\n"),
        ))
    } else {
        Ok((
            format!("No cyan sprinkler pixels found after {elapsed:.1}s."),
            events.join("\n"),
        ))
    }
}

pub fn test_smiley_stand(
    detector: &Arc<Mutex<YoloDetector>>,
    log: &LogFn,
) -> Result<(String, String), String> {
    let rbx = crate::roblox::find_roblox_window()
        .ok_or_else(|| "Roblox window not found. Open Roblox in a field first.".to_string())?;
    crate::roblox::focus_roblox_window(rbx.hwnd);
    hyper_sleep(180);

    input::set_stop_requested(false);
    input::set_paused(false);

    let start = Instant::now();
    let max_duration = Duration::from_secs(25);
    let mut tracker = SmileyTracker::default();
    let mut held: Vec<Key> = Vec::new();
    let mut completed: u32 = 0;
    let mut events: Vec<String> = Vec::new();
    let mut last_status: Option<String> = None;

    say(
        log,
        "INFO",
        "Smiley test started (lock → stand 2.15s → find another, 25s limit, F3 to stop).",
    );

    while start.elapsed() < max_duration && !input::stop_requested() {
        if !focused(&rbx) {
            release_keys(&mut held);
            events.push("Stopped: Roblox lost focus.".into());
            break;
        }
        let Ok(img) = capture_window_client(rbx.hwnd, rbx.width, rbx.height)
            .or_else(|_| capture_client_region(rbx.hwnd, 0, 0, rbx.width, rbx.height))
        else {
            hyper_sleep(40);
            continue;
        };
        let dets = {
            let Ok(mut model) = detector.try_lock() else {
                hyper_sleep(20);
                continue;
            };
            model.detect(&img.bgra, img.width, img.height, SMILEY_THRESHOLD)?
        };
        let (w, h) = (img.width as f32, img.height as f32);
        let scale = 1009.0 / h;
        let step = tracker.update(&dets, w, h, scale, Instant::now());

        if let Some(ev) = step.event {
            let t = start.elapsed().as_secs_f32();
            match ev {
                SmileyEvent::Locked => {
                    let msg = format!("[{t:.1}s] Locked Smiley ({:.0}%)", step.confidence * 100.0);
                    say(log, "INFO", msg.clone());
                    events.push(msg);
                }
                SmileyEvent::Arrived => {
                    let msg = format!("[{t:.1}s] Under Smiley — standing for 2.15s...");
                    say(log, "INFO", msg.clone());
                    events.push(msg);
                }
                SmileyEvent::HoldComplete(n) => {
                    completed = completed.max(n);
                    let msg = format!(
                        "[{t:.1}s] Finished 2.15s stand #{n} — looking for another Smiley."
                    );
                    say(log, "SUCCESS", msg.clone());
                    events.push(msg);
                }
                SmileyEvent::Lost => {
                    let msg = format!("[{t:.1}s] Locked Smiley lost — searching again.");
                    say(log, "WARN", msg.clone());
                    events.push(msg);
                }
            }
        }

        match step.action {
            Some(SmileyAction::Walk(offset)) => {
                pulse_walk(&mut held, offset);
                let label = "walking";
                if last_status.as_deref() != Some(label) {
                    last_status = Some(label.to_string());
                }
            }
            Some(SmileyAction::Stand { remaining }) => {
                release_keys(&mut held);
                if !remaining.is_zero() {
                    let bucket = format!("stand-{:.0}", remaining.as_secs_f32().ceil());
                    if last_status.as_deref() != Some(&bucket) {
                        let t = start.elapsed().as_secs_f32();
                        say(
                            log,
                            "INFO",
                            format!(
                                "[{t:.1}s] Standing under Smiley ({:.2}s left)",
                                remaining.as_secs_f32()
                            ),
                        );
                        last_status = Some(bucket);
                    }
                }
            }
            None => {
                release_keys(&mut held);
                last_status = None;
            }
        }

        hyper_sleep(50);
    }

    release_keys(&mut held);
    if input::stop_requested() {
        events.push("Stopped by user hotkey.".into());
    }
    let elapsed = start.elapsed().as_secs_f32();
    let summary = if completed > 0 {
        format!("Smiley test finished: completed {completed} full 2.15s stand(s) in {elapsed:.1}s.")
    } else {
        format!(
            "No 2.15s Smiley stand completed after {elapsed:.1}s. Make sure a Smiley is visible."
        )
    };
    Ok((summary, events.join("\n")))
}

pub fn test_target_chase(log: &LogFn) -> Result<(String, String), String> {
    let rbx = crate::roblox::find_roblox_window()
        .ok_or_else(|| "Roblox window not found. Open Roblox in a field first.".to_string())?;
    crate::roblox::focus_roblox_window(rbx.hwnd);
    hyper_sleep(180);

    input::set_stop_requested(false);
    input::set_paused(false);

    let start = Instant::now();
    let max_duration = Duration::from_secs(20);
    let mut tracker = TargetTracker::default();
    let mut held: Vec<Key> = Vec::new();
    let mut oranges_hit: u8 = 0;
    let mut neon_hit = false;
    let mut events: Vec<String> = Vec::new();
    let mut last_log_phase: Option<String> = None;

    say(
        log,
        "INFO",
        "Target chase test started (2× Target_Orange → Target_Neon, 20s limit, F3 to stop).",
    );

    while start.elapsed() < max_duration && !input::stop_requested() {
        if !focused(&rbx) {
            release_keys(&mut held);
            events.push("Stopped: Roblox lost focus.".into());
            break;
        }
        let Ok(img) = capture_window_client(rbx.hwnd, rbx.width, rbx.height)
            .or_else(|_| capture_client_region(rbx.hwnd, 0, 0, rbx.width, rbx.height))
        else {
            hyper_sleep(40);
            continue;
        };
        let dets = crate::target_match::detect_targets(&img.bgra, img.width, img.height);
        let (w, h) = (img.width as f32, img.height as f32);
        let scale = 1009.0 / h;
        let home = crate::sprinkler_pixel::detect_sprinklers(&img.bgra, img.width, img.height)
            .first()
            .map(|m| Point(m.offset_x, m.offset_y));
        let step = tracker.update(&dets, w, h, scale, Instant::now(), home);

        if let Some(ev) = step.event {
            let t = start.elapsed().as_secs_f32();
            match ev {
                TargetEvent::OrangeReached(n) => {
                    oranges_hit = oranges_hit.max(n);
                    let msg = format!("[{t:.1}s] Reached Target_Orange #{n}");
                    say(log, "SUCCESS", msg.clone());
                    events.push(msg);
                }
                TargetEvent::NeonReached => {
                    neon_hit = true;
                    let msg = format!("[{t:.1}s] Reached Target_Neon — sequence complete!");
                    say(log, "SUCCESS", msg.clone());
                    events.push(msg);
                    release_keys(&mut held);
                    break;
                }
                TargetEvent::SequenceReset => {
                    let msg = format!("[{t:.1}s] Target lost — reset sequence.");
                    say(log, "INFO", msg.clone());
                    events.push(msg);
                }
            }
        }

        if let Some(target) = step.target {
            chase_ring(&mut held, target.offset);
            let label = match target.phase {
                TargetPhase::NeedOrange { collected } => format!(
                    "Chasing Target_Orange #{} ({:.0}%)",
                    collected + 1,
                    target.confidence * 100.0
                ),
                TargetPhase::NeedNeon => {
                    format!("Chasing Target_Neon ({:.0}%)", target.confidence * 100.0)
                }
            };
            if last_log_phase.as_deref() != Some(&label) {
                let t = start.elapsed().as_secs_f32();
                say(
                    log,
                    "INFO",
                    format!(
                        "[{t:.1}s] {label} dx={:.0} dy={:.0}",
                        target.offset.0, target.offset.1
                    ),
                );
                last_log_phase = Some(label);
            }
            hyper_sleep(8);
        } else {
            release_keys(&mut held);
            hyper_sleep(8);
        }
    }

    release_keys(&mut held);
    if input::stop_requested() {
        events.push("Stopped by user hotkey.".into());
    }
    let elapsed = start.elapsed().as_secs_f32();
    let summary = if neon_hit {
        format!("Target chase complete: {oranges_hit}/2 Orange → 1/1 Neon in {elapsed:.1}s.")
    } else if oranges_hit > 0 {
        format!("Reached {oranges_hit}/2 Orange (Neon not completed) after {elapsed:.1}s.")
    } else {
        format!("No target sequence completed after {elapsed:.1}s. Make sure Orange/Neon targets are visible.")
    };
    Ok((summary, events.join("\n")))
}

fn sweep_path() -> [(Key, f64); 17] {
    use Key::*;
    const SPACING: f64 = 1.233;
    const HALF_WIDTH: f64 = 7.0 * SPACING / 2.0;
    const DEPTH: f64 = 5.0;
    const INNER: f64 = DEPTH - 1.0;
    [
        (A, HALF_WIDTH),
        (S, DEPTH),
        (D, SPACING),
        (W, INNER),
        (D, SPACING),
        (S, INNER),
        (D, SPACING),
        (W, INNER),
        (D, SPACING),
        (S, INNER),
        (D, SPACING),
        (W, INNER),
        (D, SPACING),
        (S, INNER),
        (D, SPACING),
        (W, DEPTH),
        (A, HALF_WIDTH),
    ]
}

fn run_path(path: &[(Key, f64)], mut walk: impl FnMut(Key, f64) -> Option<f64>) -> bool {
    let mut error = [0.0_f64; 2];
    for &(key, tiles) in path {
        let (axis, sign) = match key {
            Key::A => (0, -1.0),
            Key::D => (0, 1.0),
            Key::W => (1, -1.0),
            Key::S => (1, 1.0),
            _ => unreachable!(),
        };
        let request = (tiles - sign * error[axis]).max(0.0);
        let Some(moved) = walk(key, request) else {
            return false;
        };
        error[axis] += sign * (moved - tiles);
    }
    true
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sprinkler_frame(
        plan: &mut GatherPlan,
        time: Instant,
        point: Option<Point>,
        dodge: Option<Key>,
    ) {
        plan.sprinkler.observe(time, point, 1920., 1009.);
        plan.frame = Some(Advice {
            time,
            sprinkler: point,
            dodge,
            movement: Movement::Pattern,
        });
    }

    #[test]
    fn all_four_edges_trigger_an_immediate_return_at_each_client_size() {
        let now = Instant::now();
        for (w, h) in [(1920., 1080.), (1920., 1009.), (1366., 768.)] {
            let (ax, ay) = crate::roblox::player_anchor(w, h);
            let scale = crate::sprinkler_pixel::NORM_HEIGHT / h;
            for (x, y, key) in [
                (0.05, 0.5, Key::A),
                (0.95, 0.5, Key::D),
                (0.5, 0.05, Key::W),
                (0.5, 0.95, Key::S),
            ] {
                let mut track = SprinklerTrack::default();
                let p = Point((w * x - ax) * scale, (h * y - ay) * scale);
                track.observe(now, Some(p), w, h);
                assert!(track.returning);
                assert_eq!(sprinkler_run_keys(p).unwrap(), [key]);
            }
        }
    }

    #[test]
    fn edge_return_survives_a_dodge_and_releases_at_home() {
        let now = Instant::now();
        let mut plan = GatherPlan::default();
        let edge = Point(-900., 0.);
        let midway = Point(-350., 30.);
        sprinkler_frame(&mut plan, now, Some(edge), None);
        assert_eq!(plan.movement(), Movement::Drift(edge));
        sprinkler_frame(&mut plan, now, Some(midway), Some(Key::S));
        assert_eq!(plan.movement(), Movement::Dodge(Key::S));
        assert!(plan.drift(now).is_none());
        sprinkler_frame(&mut plan, now, Some(midway), None);
        assert_eq!(plan.movement(), Movement::Drift(midway));
        sprinkler_frame(&mut plan, now, Some(Point(20., -10.)), None);
        assert_eq!(plan.movement(), Movement::Pattern);
        sprinkler_frame(&mut plan, now, None, None);
        assert!(plan.drift(now).is_none());
    }

    #[test]
    fn lost_sprinkler_uses_latest_bearing_only_while_frames_are_fresh() {
        let mut plan = GatherPlan::default();
        let t = Instant::now();
        let at = |ms| t + Duration::from_millis(ms);
        assert!(plan.drift(t).is_none());
        sprinkler_frame(&mut plan, t, Some(Point(-300., 0.)), None);
        assert!(plan.drift(t).is_none());
        let latest = Point(350., -200.);
        sprinkler_frame(&mut plan, at(50), Some(latest), None);
        sprinkler_frame(&mut plan, at(100), None, None);
        assert_eq!(plan.drift(at(100)), Some(latest));
        assert!(plan.drift(at(290)).is_none());
        sprinkler_frame(&mut plan, at(300), None, None);
        assert_eq!(plan.drift(at(300)), Some(latest));
        assert!(plan.drift(at(460)).is_none());
        sprinkler_frame(&mut plan, at(470), None, None);
        assert!(plan.drift(at(470)).is_none());
        sprinkler_frame(&mut plan, at(500), Some(Point(-870., 50.)), None);
        sprinkler_frame(&mut plan, at(1260), None, None);
        assert!(plan.drift(at(1260)).is_none());
        assert!(!plan.sprinkler.returning);
    }

    #[test]
    fn sprinkler_runs_straight_or_diagonally_until_fine_alignment() {
        assert_eq!(sprinkler_run_keys(Point(360., 65.)).unwrap(), [Key::D]);
        assert_eq!(
            sprinkler_run_keys(Point(-310., -230.)).unwrap(),
            [Key::A, Key::W]
        );
        assert_eq!(sprinkler_run_keys(Point(0., 130.)).unwrap(), [Key::S]);
        assert_eq!(sprinkler_run_keys(Point(80., 50.)), None);
        assert_eq!(sprinkler_run_keys(Point(0., 0.)), None);
    }

    #[test]
    fn only_round_five_uses_the_square() {
        for round in 0..=25 {
            let shape = Pattern::for_round(round);
            if round == 5 {
                assert_eq!(shape, Pattern::Square);
            } else {
                assert_eq!(shape, Pattern::Sweep);
            }
        }
    }

    #[test]
    fn square_stays_centered_and_aligns_after_each_pair() {
        use Key::*;
        let mut plan = GatherPlan::default();
        for _ in 0..3 {
            let (mut x, mut y) = (0.0_f64, 0.0_f64);
            for lap in 0..2 {
                let mut corners = Vec::new();
                let complete = Pattern::Square.run(plan.patterns == 0, |key, tiles| {
                    match key {
                        A => x -= tiles,
                        D => x += tiles,
                        S => y += tiles,
                        W => y -= tiles,
                        _ => unreachable!(),
                    }
                    assert!(x.abs() <= 3.0 && y.abs() <= 3.0);
                    if x.abs() == 3.0 && y.abs() == 3.0 {
                        corners.push((x, y));
                    }
                    Some(tiles)
                });
                assert_eq!(corners, [(-3., -3.), (-3., 3.), (3., 3.), (3., -3.)]);
                plan.finish_pattern(complete);
                if lap == 0 {
                    assert_eq!(plan.movement(), Movement::Pattern);
                    assert_eq!((x, y), (0., -3.));
                } else {
                    assert_eq!(plan.movement(), Movement::Align(AlignReason::TwoPatterns));
                    assert_eq!((x, y), (0., 0.));
                }
            }
            plan.alignment_finished();
        }
    }

    #[test]
    fn four_passes_end_at_the_start_on_the_top_edge() {
        use Key::*;
        let (mut x, mut y) = (0.0_f64, 0.0_f64);
        let mut bottoms = 0;
        for (i, (key, distance)) in sweep_path().into_iter().enumerate() {
            match key {
                A => {
                    assert_eq!(y, 0.0);
                    x -= distance;
                }
                D => {
                    assert!(matches!(y, 1.0 | 5.0));
                    x += distance;
                }
                S => {
                    y += distance;
                    assert_eq!(y, 5.0);
                    bottoms += 1;
                }
                W => {
                    y -= distance;
                    assert_eq!(y, if i == 15 { 0.0 } else { 1.0 });
                }
                _ => panic!("unexpected sweep key"),
            }
            assert!(x.abs() <= 4.316);
        }
        assert_eq!(bottoms, 4);
        assert!(x.abs() < 1e-9 && y.abs() < 1e-9);
    }

    #[test]
    fn late_wakeups_on_short_legs_do_not_accumulate_between_passes() {
        let (mut x, mut y) = (0.0_f64, 0.0_f64);
        for _ in 0..50 {
            assert!(Pattern::Sweep.run(true, |key, request| {
                let moved = match key {
                    Key::D => request + 0.05,
                    Key::S => request + 0.02,
                    _ => request,
                };
                match key {
                    Key::A => x -= moved,
                    Key::D => x += moved,
                    Key::W => y -= moved,
                    Key::S => y += moved,
                    _ => unreachable!(),
                }
                Some(moved)
            }));
            assert!(x.abs() < 1e-9 && y.abs() < 1e-9);
        }
    }

    #[test]
    fn missed_frame_at_last_bottom_keeps_the_upward_return() {
        let mut plan = GatherPlan::default();
        let mut steps = 0;
        let mut tail = Vec::new();
        assert!(Pattern::Sweep.run(true, |key, tiles| {
            steps += 1;
            let point = (steps != 16).then_some(Point(-300., -200.));
            sprinkler_frame(&mut plan, Instant::now(), point, None);
            for _ in 0..3 {
                if plan.sweep_movement() != Movement::Pattern {
                    return None;
                }
            }
            if steps >= 16 {
                tail.push((key, tiles));
            }
            Some(tiles)
        }));
        assert_eq!(tail, [(Key::W, 5.0), (Key::A, 7.0 * 1.233 / 2.0)]);
    }

    #[test]
    fn interrupted_sweep_requires_alignment_before_restarting() {
        for edge in [false, true] {
            let mut plan = GatherPlan::default();
            let x = if edge { -900. } else { -300. };
            sprinkler_frame(&mut plan, Instant::now(), Some(Point(x, 0.)), None);
            if !edge {
                sprinkler_frame(&mut plan, Instant::now(), None, None);
                assert_eq!(plan.sweep_movement(), Movement::Pattern);
                sprinkler_frame(&mut plan, Instant::now(), None, None);
            }
            assert_eq!(plan.sweep_movement(), Movement::Align(AlignReason::Drift));
            plan.frame = None;
            assert_eq!(plan.sweep_movement(), Movement::Align(AlignReason::Drift));
            plan.alignment_finished();
            assert_eq!(plan.sweep_movement(), Movement::Pattern);
        }
    }

    #[test]
    fn failed_search_blocks_new_patterns_until_fresh_alignment_and_allows_dodges() {
        for reason in [
            AlignReason::Drift,
            AlignReason::TwoPatterns,
            AlignReason::Smiley,
            AlignReason::Target,
        ] {
            let mut plan = GatherPlan::default();
            let now = Instant::now();
            let failed = now - Duration::from_secs(1);
            let home = Some(Point(0., 0.));
            plan.alignment_failed(reason, failed);
            plan.sample_sprinkler(failed, home, 1920., 1009.);
            assert_eq!(plan.sweep_movement(), Movement::AwaitSprinkler);
            plan.sample_sprinkler(now - Duration::from_millis(250), home, 1920., 1009.);
            assert_eq!(plan.sweep_movement(), Movement::AwaitSprinkler);
            sprinkler_frame(&mut plan, now, None, Some(Key::S));
            assert_eq!(plan.sweep_movement(), Movement::Dodge(Key::S));
            plan.sample_sprinkler(now, home, 1920., 1009.);
            assert_eq!(plan.sweep_movement(), Movement::Dodge(Key::S));
            plan.frame = None;
            assert_eq!(plan.sweep_movement(), Movement::Align(reason));
            assert_eq!(plan.sweep_movement(), Movement::Align(reason));
            plan.alignment_finished();
            assert_eq!(plan.sweep_movement(), Movement::Pattern);
            assert!(plan.sprinkler.last.is_none());
        }
    }

    #[test]
    fn field_retry_needs_sustained_fresh_misses_without_a_mower() {
        let mut plan = GatherPlan::default();
        let start = Instant::now();
        let at = |ms| start + Duration::from_millis(ms);
        plan.alignment_failed(AlignReason::Drift, start);
        assert!(!plan.needs_field_retry(at(3000)));
        for ms in (100..=2000).step_by(100) {
            plan.sample_sprinkler(at(ms), None, 1920., 1009.);
            assert!(!plan.needs_field_retry(at(ms)));
        }
        plan.sample_sprinkler(at(2100), None, 1920., 1009.);
        assert!(plan.needs_field_retry(at(2100)));
        sprinkler_frame(&mut plan, at(2100), None, Some(Key::W));
        assert!(!plan.needs_field_retry(at(2100)));
        plan.frame = None;
        assert!(!plan.needs_field_retry(at(2400)));
        plan.sample_sprinkler(at(8000), None, 1920., 1009.);
        assert!(!plan.needs_field_retry(at(8000)));
        plan.sample_sprinkler(at(8100), Some(Point(20., 10.)), 1920., 1009.);
        assert!(!plan.needs_field_retry(at(8100)));
        assert!(!plan.waiting_for_sprinkler(at(8100)));
    }

    #[test]
    fn interrupted_sweep_does_not_run_the_return_leg() {
        let mut steps = 0;
        assert!(!Pattern::Sweep.run(true, |_, distance| {
            steps += 1;
            (steps < 6).then_some(distance)
        }));
        assert_eq!(steps, 6);
    }

    fn at(x: f32, y: f32) -> Mower {
        Mower {
            pos: Point(x, y),
            velocity: Point::default(),
            radius: 25.,
            collision: None,
        }
    }
    #[test]
    fn sprinkler_search_covers_every_side_and_returns_to_the_start() {
        for radius in [1.5, 3.0, 4.0] {
            let (mut x, mut y): (f64, f64) = (0., 0.);
            let mut corners = 0;
            for (key, distance) in search_steps(radius) {
                match key {
                    Key::A => x -= distance,
                    Key::D => x += distance,
                    Key::W => y -= distance,
                    Key::S => y += distance,
                    _ => panic!("search changed camera heading"),
                }
                assert!(x.abs() <= radius && y.abs() <= radius);
                if x.abs() == radius && y.abs() == radius {
                    corners += 1;
                }
            }
            assert_eq!(corners, 4);
            assert_eq!((x, y), (0., 0.));
        }
    }

    #[test]
    fn combat_retreats_holds_and_approaches_by_edge_distance() {
        let now = Instant::now();
        for (distance, expected_escape, approach) in [
            (130., Some(Key::A), false),
            (190., Some(Key::A), false),
            (205., None, false),
            (280., None, false),
            (300., None, true),
        ] {
            let mower = Mower {
                radius: 70.,
                ..at(distance, 0.)
            };
            let mut seen = MowerSightings {
                frame: Some(now),
                target: Some((mower.pos, mower.radius)),
                escape: dodge_with_gap(&[mower], None, MowerSightings::RETREAT_GAP),
                ..MowerSightings::default()
            };
            assert_eq!(seen.retreat(now), expected_escape);
            assert_eq!(seen.approach(now).is_some(), approach);
            assert_eq!(seen.retreat(now + Duration::from_millis(200)), None);
            seen.observe(&[], 1920., 1009., now);
            assert_eq!(seen.retreat(now), None);
            assert_eq!(seen.approach(now), None);
        }
        let danger = Mower {
            velocity: Point(-380., 0.),
            radius: 70.,
            ..at(300., 0.)
        };
        assert!(matches!(
            dodge_with_gap(&[danger], None, MowerSightings::RETREAT_GAP),
            Some(Key::W | Key::S | Key::A)
        ));
    }

    #[test]
    fn predicts_incoming_but_ignores_receding_and_passing_mowers() {
        let mut now = [at(160., 0.)];
        track(&[at(200., 0.)], &mut now, 0.1);
        assert!(matches!(dodge(&now, None), Some(Key::A | Key::W | Key::S)));
        track(&[at(120., 0.)], &mut now, 0.1);
        assert_eq!(dodge(&now, None), None);
        let mut passing = [at(160., 180.)];
        track(&[at(200., 180.)], &mut passing, 0.1);
        assert_eq!(dodge(&passing, None), None);
    }

    #[test]
    fn collision_ends_projection_and_relearns_new_direction() {
        let mut approaching = [at(-45., 150.), at(45., 150.)];
        track(&[at(-65., 150.), at(65., 150.)], &mut approaching, 0.1);
        for m in approaching {
            assert!((m.collision.unwrap() - 0.1).abs() < 0.001);
        }
        let mut bumped = [at(-25., 150.), at(25., 150.)];
        track(&approaching, &mut bumped, 0.1);
        assert_eq!(bumped[0].velocity.length(), 0.);
        let mut split = [at(-40., 130.), at(40., 170.)];
        track(&bumped, &mut split, 0.1);
        assert_eq!(split[0].velocity.length(), 0.);
        let mut next = [at(-55., 110.), at(55., 190.)];
        track(&split, &mut next, 0.1);
        assert!(next[0].velocity.1 < 0. && next[1].velocity.1 > 0.);
        assert!(next.iter().all(|m| m.collision.is_none()));
    }

    #[test]
    fn stale_or_unrelated_frames_are_not_used_for_velocity() {
        let mut now = [at(120., 10.)];
        track(&[at(300., 10.)], &mut now, 0.6);
        assert_eq!(now[0].velocity.length(), 0.);
        track(&[at(500., 10.)], &mut now, 0.1);
        assert_eq!(now[0].velocity.length(), 0.);
    }

    fn det_at(kind: DetectionKind, cx: i32, cy: i32, confidence: f32) -> Detection {
        Detection {
            kind,
            x: cx - 30,
            y: cy - 30,
            width: 60,
            height: 60,
            confidence,
        }
    }

    #[test]
    fn only_two_whole_patterns_trigger_a_periodic_return() {
        let mut plan = GatherPlan::default();
        for _ in 0..3 {
            assert_eq!(plan.movement(), Movement::Pattern);
            plan.finish_pattern(true);
            plan.finish_pattern(false);
            assert_eq!(plan.movement(), Movement::Pattern);
            plan.finish_pattern(true);
            assert_eq!(plan.movement(), Movement::Align(AlignReason::TwoPatterns));
            plan.alignment_finished();
        }
    }

    #[test]
    fn smiley_returns_on_the_hold_deadline_and_restarts_the_pattern_count() {
        let mut plan = GatherPlan::default();
        let start = Instant::now();
        let smiley = det_at(DetectionKind::Smiley, 957, 499, 0.9);
        plan.finish_pattern(true);
        let action = plan.track_tokens(&[smiley], 1920., 1009., 1., start);
        assert!(matches!(
            action,
            Movement::Smiley(SmileyAction::Stand { .. })
        ));
        let deadline = start + SMILEY_HOLD_DURATION;
        plan.track_tokens(&[], 1920., 1009., 1., deadline - Duration::from_millis(1));
        assert_eq!(plan.alignment, None);
        let action = plan.track_tokens(&[], 1920., 1009., 1., deadline);
        assert_eq!(action, Movement::Align(AlignReason::Smiley));

        let orange = det_at(DetectionKind::TargetOrange, 1257, 499, 0.9);
        plan.track_tokens(
            &[orange],
            1920.,
            1009.,
            1.,
            deadline + Duration::from_secs(1),
        );
        plan.finish_pattern(true);
        assert_eq!(plan.movement(), action);
        plan.alignment_finished();
        plan.finish_pattern(true);
        assert_eq!(plan.movement(), Movement::Pattern);
        plan.finish_pattern(true);
        assert_eq!(plan.movement(), Movement::Align(AlignReason::TwoPatterns));
    }

    fn ring_frame(tracker: &mut TargetTracker, dets: &[Detection], t: Instant) -> TargetStep {
        tracker.update(dets, 1920., 1009., 1., t, None)
    }

    fn prime_rings(tracker: &mut TargetTracker, dets: &[Detection], t: Instant) {
        let step = ring_frame(tracker, dets, t - Duration::from_millis(50));
        assert!(step.target.is_none() && step.event.is_none());
    }

    #[test]
    fn isolated_or_inconsistent_matches_never_interrupt_gathering() {
        let start = Instant::now();
        let mut plan = GatherPlan::default();
        let mut frame = |ms, dets: &[Detection]| {
            plan.track_tokens(dets, 1920., 1009., 1., start + Duration::from_millis(ms))
        };
        let o = det_at(DetectionKind::TargetOrange, 1120, 499, 0.99);
        let n = det_at(DetectionKind::TargetNeon, 1450, 499, 0.98);
        for ms in [0, 50, 100, 150] {
            assert_eq!(frame(ms, std::slice::from_ref(&o)), Movement::Pattern);
        }
        let pair = [o.clone(), n];
        assert_eq!(frame(200, &pair), Movement::Pattern);
        assert_eq!(
            frame(
                250,
                &[o, det_at(DetectionKind::TargetNeon, 1390, 499, 0.98)]
            ),
            Movement::Pattern
        );
        assert_eq!(frame(600, &pair), Movement::Pattern);
        assert_eq!(frame(600, &pair), Movement::Pattern);
        assert_eq!(frame(650, &[]), Movement::Pattern);
        assert!(plan.attempt.is_none() && plan.alignment.is_none());
    }

    #[test]
    fn first_ring_flicker_brakes_then_reacquires_and_lingering_ring_does_not_count_twice() {
        let start = Instant::now();
        let mut plan = GatherPlan::default();
        let mut frame = |ms, dets: &[Detection]| {
            plan.track_tokens(dets, 1920., 1009., 1., start + Duration::from_millis(ms))
        };
        let pair = [
            det_at(DetectionKind::TargetOrange, 1200, 499, 0.86),
            det_at(DetectionKind::TargetNeon, 1450, 499, 0.91),
        ];
        let here = [det_at(DetectionKind::TargetOrange, 957, 499, 0.87)];
        assert_eq!(frame(0, &pair), Movement::Pattern);
        assert!(matches!(frame(50, &pair), Movement::Target(_)));
        assert!(matches!(frame(120, &[]), Movement::Target(_)));
        assert_eq!(frame(400, &[]), Movement::AwaitTarget);
        assert_eq!(frame(610, &here), Movement::AwaitTarget);
        assert_eq!(frame(680, &here), Movement::AwaitTarget);
        assert_eq!(frame(1360, &here), Movement::AwaitTarget);
        assert!(matches!(frame(1410, &pair[..1]), Movement::Target(_)));
        assert_eq!(frame(1610, &here), Movement::AwaitTarget);
        assert_eq!(frame(1660, &[]), Movement::AwaitTarget);
        assert_eq!(frame(2180, &[]), Movement::AwaitTarget);
        assert!(matches!(frame(2280, &pair[1..]), Movement::Target(_)));
        assert_eq!(
            frame(2600, &[det_at(DetectionKind::TargetNeon, 957, 499, 0.95)]),
            Movement::Align(AlignReason::Target)
        );
        assert_eq!(plan.target_result, Some("reached neon"));
    }

    #[test]
    fn target_return_waits_for_neon_and_survives_later_frames() {
        let mut plan = GatherPlan::default();
        let start = Instant::now();
        let orange = det_at(DetectionKind::TargetOrange, 957, 499, 0.9);
        let far = det_at(DetectionKind::TargetOrange, 1257, 499, 0.9);
        let smiley = det_at(DetectionKind::Smiley, 957, 499, 0.9);
        let neon = det_at(DetectionKind::TargetNeon, 957, 499, 0.9);
        let mut frame = |ms, dets: &[Detection]| {
            plan.track_tokens(dets, 1920., 1009., 1., start + Duration::from_millis(ms))
        };
        assert_eq!(frame(0, &[orange.clone(), far.clone()]), Movement::Pattern);
        assert!(matches!(
            frame(50, &[orange.clone(), far.clone(), smiley]),
            Movement::Target(_)
        ));
        assert!(matches!(frame(200, &[far]), Movement::Target(_)));
        assert_eq!(frame(400, &[orange]), Movement::AwaitTarget);
        assert_eq!(frame(500, &[]), Movement::AwaitTarget);
        assert_eq!(frame(600, &[neon]), Movement::Align(AlignReason::Target));
        assert_eq!(frame(1200, &[]), Movement::Align(AlignReason::Target));
        assert_eq!(plan.smileys.phase(), SmileyPhase::Searching);
        plan.alignment_finished();
        assert_eq!(plan.movement(), Movement::Pattern);
    }

    #[test]
    fn missing_rings_trigger_return_without_waiting_for_a_pattern() {
        let mut plan = GatherPlan::default();
        let start = Instant::now();
        let orange = det_at(DetectionKind::TargetOrange, 957, 499, 0.9);
        let pair = [orange, det_at(DetectionKind::TargetNeon, 1257, 499, 0.9)];
        prime_rings(&mut plan.targets, &pair, start);
        assert_eq!(
            plan.track_tokens(&pair, 1920., 1009., 1., start),
            Movement::AwaitTarget
        );
        plan.track_tokens(&[], 1920., 1009., 1., start + Duration::from_millis(50));
        let later = start + Duration::from_secs(1);
        assert_eq!(
            plan.track_tokens(&[], 1920., 1009., 1., later),
            Movement::Align(AlignReason::Target)
        );
        assert_eq!(plan.alignment, Some(AlignReason::Target));
    }

    #[test]
    fn first_ring_loss_timeout_and_smiley_loss_latch_one_return() {
        let t = Instant::now();
        for (kind, reason) in [
            (DetectionKind::TargetOrange, AlignReason::Target),
            (DetectionKind::Smiley, AlignReason::Smiley),
        ] {
            for timeout in [false, true] {
                let mut plan = GatherPlan::default();
                let mut far = vec![det_at(kind, 1257, 499, 0.9)];
                if kind == DetectionKind::TargetOrange {
                    far.push(det_at(DetectionKind::TargetNeon, 1597, 499, 0.9));
                    prime_rings(&mut plan.targets, &far, t);
                }
                plan.track_tokens(&far, 1920., 1009., 1., t);
                if !timeout {
                    plan.track_tokens(&[], 1920., 1009., 1., t + Duration::from_millis(60));
                }
                let when = t + if timeout {
                    Duration::from_secs(6)
                } else {
                    Duration::from_secs(1)
                };
                let dets = if timeout { far.as_slice() } else { &[] };
                let action = plan.track_tokens(dets, 1920., 1009., 1., when);
                assert_eq!(action, Movement::Align(reason));
                assert_eq!(plan.track_tokens(&far, 1920., 1009., 1., when), action);
                plan.alignment_finished();
                assert_eq!(
                    plan.track_tokens(&[], 1920., 1009., 1., when),
                    Movement::Pattern
                );
            }
        }
    }

    #[test]
    fn between_rings_we_do_not_reverse_toward_home_before_the_next_ring() {
        let t = Instant::now();
        let mut plan = GatherPlan::default();
        let orange = det_at(DetectionKind::TargetOrange, 957, 499, 0.9);
        let next = det_at(DetectionKind::TargetOrange, 1257, 499, 0.9);
        let home = Point(-300., 0.);
        sprinkler_frame(&mut plan, t, Some(home), None);
        let pair = [orange, det_at(DetectionKind::TargetNeon, 827, 499, 0.9)];
        prime_rings(&mut plan.targets, &pair, t);
        let waiting = plan.track_tokens(&pair, 1920., 1009., 1., t);
        plan.frame.as_mut().unwrap().movement = waiting;
        assert_eq!(plan.movement(), Movement::AwaitTarget);
        let action = plan.track_tokens(&[next], 1920., 1009., 1., t + Duration::from_millis(80));
        assert!(matches!(action, Movement::Target(_)));
        assert_eq!(plan.alignment, None);
    }

    #[test]
    fn first_ring_is_excluded_after_camera_translation_when_second_is_hidden() {
        let t = Instant::now();
        let mut plan = GatherPlan::default();
        let pair = [
            det_at(DetectionKind::TargetOrange, 957, 499, 0.9),
            det_at(DetectionKind::TargetOrange, 1257, 499, 0.9),
        ];
        prime_rings(&mut plan.targets, &pair, t);
        plan.sample_sprinkler(t, Some(Point(110., 20.)), 1920., 1009.);
        assert!(matches!(
            plan.track_tokens(&pair, 1920., 1009., 1., t),
            Movement::Target(_)
        ));
        let gap = t + Duration::from_millis(350);
        plan.sample_sprinkler(gap, Some(Point(60., 20.)), 1920., 1009.);
        let first = det_at(DetectionKind::TargetOrange, 907, 499, 0.95);
        assert_eq!(
            plan.track_tokens(&[first], 1920., 1009., 1., gap),
            Movement::AwaitTarget
        );
        assert_eq!(
            plan.targets.phase(),
            TargetPhase::NeedOrange { collected: 1 }
        );
        let arrive = t + Duration::from_millis(800);
        plan.sample_sprinkler(arrive, Some(Point(-190., 20.)), 1920., 1009.);
        plan.track_tokens(&pair[..1], 1920., 1009., 1., arrive);
        assert_eq!(plan.targets.phase(), TargetPhase::NeedNeon);
    }

    #[test]
    fn target_return_also_survives_missing_vision() {
        let mut plan = GatherPlan::default();
        let far = det_at(DetectionKind::TargetOrange, 1257, 499, 0.9);
        let t = Instant::now();
        let pair = [far, det_at(DetectionKind::TargetNeon, 827, 499, 0.9)];
        prime_rings(&mut plan.targets, &pair, t);
        let movement = plan.track_tokens(&pair, 1920., 1009., 1., t);
        plan.frame = Some(Advice {
            movement,
            sprinkler: None,
            dodge: None,
            time: t - Duration::from_millis(510),
        });
        assert_eq!(plan.movement(), Movement::AwaitTarget);
        plan.frame.as_mut().unwrap().time = t - Duration::from_secs(1);
        assert_eq!(plan.movement(), Movement::Align(AlignReason::Target));
    }

    #[test]
    fn target_sequence_chases_two_oranges_then_neon_without_double_counting() {
        let mut tracker = TargetTracker::default();
        let (w, h, scale) = (1920.0, 1009.0, 1.0);
        let t0 = Instant::now();
        let orange1 = det_at(DetectionKind::TargetOrange, 957, 499, 0.91);
        let orange2 = det_at(DetectionKind::TargetOrange, 957, 199, 0.86);
        let neon = det_at(DetectionKind::TargetNeon, 1257, 199, 0.90);

        prime_rings(
            &mut tracker,
            &[orange1.clone(), orange2.clone(), neon.clone()],
            t0,
        );
        let s1 = tracker.update(
            &[orange1.clone(), orange2.clone(), neon.clone()],
            w,
            h,
            scale,
            t0,
            None,
        );
        assert_eq!(s1.event, Some(TargetEvent::OrangeReached(1)));
        assert_eq!(s1.target.unwrap().kind, DetectionKind::TargetOrange);
        assert!(s1.target.unwrap().offset.1 < -200.0);

        let s2 = tracker.update(
            &[orange1.clone(), orange2.clone(), neon.clone()],
            w,
            h,
            scale,
            t0 + Duration::from_millis(300),
            None,
        );
        assert_eq!(s2.event, None);
        assert_eq!(s2.target.unwrap().kind, DetectionKind::TargetOrange);
        assert!(s2.target.unwrap().offset.1 < -200.0);

        let orange2_here = det_at(DetectionKind::TargetOrange, 957, 499, 0.90);
        let s3 = tracker.update(
            &[orange2_here, neon.clone()],
            w,
            h,
            scale,
            t0 + Duration::from_millis(500),
            None,
        );
        assert_eq!(s3.event, Some(TargetEvent::OrangeReached(2)));
        assert_eq!(tracker.phase(), TargetPhase::NeedNeon);
        assert_eq!(s3.target.unwrap().kind, DetectionKind::TargetNeon);

        let neon_here = det_at(DetectionKind::TargetNeon, 957, 499, 0.92);
        let s4 = tracker.update(
            &[neon_here],
            w,
            h,
            scale,
            t0 + Duration::from_millis(900),
            None,
        );
        assert_eq!(s4.event, Some(TargetEvent::NeonReached));
        assert_eq!(tracker.phase(), TargetPhase::NeedOrange { collected: 0 });
    }

    #[test]
    fn steer_keys_supports_diagonal_and_deadzone() {
        assert_eq!(steer_keys(Point(0.0, 0.0)), vec![]);
        assert_eq!(steer_keys(Point(-100.0, -100.0)), vec![Key::A, Key::W]);
        assert_eq!(steer_keys(Point(120.0, 10.0)), vec![Key::D]);
        assert_eq!(steer_keys(Point(0.0, 80.0)), vec![Key::S]);
    }

    #[test]
    fn combat_removes_camera_motion_and_discards_lost_or_jumping_anchors() {
        let home = Some(Point::default());
        let shift = Some(Point(-40., 10.));
        let mut current = [at(160., 10.)];
        track_combat(&mut [at(200., 0.)], &mut current, 0.1, home, shift);
        assert_eq!(current[0].velocity, Point::default());
        let mut moving = [at(140., 10.)];
        track_combat(&mut [at(200., 0.)], &mut moving, 0.1, home, shift);
        assert_eq!(moving[0].velocity, Point(-200., 0.));
        for fix in [None, Some(Point(500., 200.))] {
            let mut lost = [at(160., 10.)];
            track_combat(&mut [at(200., 0.)], &mut lost, 0.1, home, fix);
            assert_eq!(lost[0].velocity, Point::default());
        }
    }

    #[test]
    fn priority_steers_until_danger_then_reengages_mowers_and_brakes_on_anchor_loss() {
        let now = Instant::now();
        let mut seen = MowerSightings {
            frame: Some(now),
            target: Some((Point(-320., 0.), 60.)),
            ..Default::default()
        };
        let home = Some(Point::default());
        let mech = Some(orbit::CombatTarget::Priority {
            offset: Point(180., 0.),
            radius: 25.,
        });
        let far = [at(-320., 0.)];
        seen.fight(now, &far, mech, home, false, 340.);
        assert_eq!(steer_keys(seen.orbit_direction(now).unwrap()), [Key::D]);
        seen.fight(now, &[at(100., 0.)], mech, home, false, 340.);
        assert!(seen.orbit_direction(now).is_none());
        assert!(!steer_keys(seen.retreat_dir(now).unwrap()).contains(&Key::D));
        assert!(seen.retreat_dir(now + Duration::from_millis(181)).is_none());
        seen.fight(now, &far, None, home, false, 340.);
        assert!(steer_keys(seen.orbit_direction(now).unwrap()).contains(&Key::A));
        seen.fight(now, &far, mech, None, true, 340.);
        assert!(seen.orbit_direction(now).is_none());
        seen.orbit.update_health(now, Some(12));
        seen.fight(now, &far, mech, home, false, 340.);
        let kite = steer_keys(seen.orbit_direction(now).unwrap());
        assert!(!kite.is_empty() && !kite.contains(&Key::D));
    }

    #[test]
    fn mechsquitos_never_confirm_mowers_or_interrupt_empty_field_evidence() {
        let mut seen = MowerSightings::default();
        let now = Instant::now();
        let det = Detection {
            kind: DetectionKind::Mechsquito,
            x: 880,
            y: 430,
            width: 140,
            height: 140,
            confidence: 0.99,
        };
        for ms in (0..=1400).step_by(200) {
            let t = now + Duration::from_millis(ms);
            seen.observe(std::slice::from_ref(&det), 1920., 1009., t);
            assert!(!seen.confirmed(t));
            assert!(!seen.visible(t));
        }
        assert!(seen.empty_view(now + Duration::from_millis(1400)));
        assert!(!seen.gone(now + Duration::from_millis(1400)));
    }

    #[test]
    fn first_frame_can_escape_or_push_before_placement_without_confirming_the_field() {
        let now = Instant::now();
        let cog = Detection {
            kind: DetectionKind::Cogmower,
            x: 1197,
            y: 439,
            width: 120,
            height: 120,
            confidence: 0.95,
        };
        let mut seen = MowerSightings::default();
        seen.observe(&[cog], 1920., 1009., now);
        let near = [at(90., 0.)];
        seen.fight(now, &near, None, None, true, 340.);
        assert!(!seen.confirmed(now));
        assert!(seen.entry_direction(now).unwrap().0 < 0.);
        let priority = Some(orbit::CombatTarget::Priority {
            offset: Point(82., 0.),
            radius: 45.,
        });
        seen.fight(now, &[], priority, Some(Point::default()), false, 340.);
        assert_eq!(steer_keys(seen.entry_direction(now).unwrap()), [Key::D]);
        assert!(seen
            .entry_direction(now + Duration::from_millis(181))
            .is_none());
    }

    #[test]
    fn loss_of_anchor_stops_long_pursuit_but_not_urgent_dodging() {
        let now = Instant::now();
        let mut anchor = CombatAnchor::default();
        assert!(anchor.can_pursue(now));
        let velocity = Point(330., 0.);
        anchor.sample(now, None, velocity, 0.15);
        let next = now + Duration::from_millis(150);
        anchor.sample(next, None, velocity, 0.15);
        assert!(!anchor.can_pursue(next));
        anchor.sample(next, Some(Point(-65., 0.)), velocity, 0.1);
        assert!(anchor.can_pursue(next));
        let later = next + Duration::from_millis(240);
        assert!(!anchor.can_pursue(later));
        let mut seen = MowerSightings {
            frame: Some(later),
            ..Default::default()
        };
        seen.fight(
            later,
            &[at(110., 0.)],
            None,
            Some(anchor.position),
            true,
            330.,
        );
        assert!(seen.retreat_dir(later).unwrap().0 < 0.);
    }

    #[test]
    fn dodges_a_crossing_mower_that_would_miss_a_stationary_player() {
        let now = Instant::now();
        let wall = orbit::WallGuard::default();
        let crossing = Mower {
            pos: Point(150., -225.),
            velocity: Point(0., 750.),
            radius: 30.,
            collision: None,
        };
        assert!(crossing.path_gap(Point::default(), f32::INFINITY, LOOKAHEAD) > 110.);
        assert!(crossing.path_gap(Point(500., 0.), f32::INFINITY, LOOKAHEAD) < 0.);
        let escape = dodge_combat(
            &[crossing],
            Some(Point::default()),
            false,
            110.,
            500.,
            &wall,
            None,
            now,
            Some((Point(73., 0.), f32::INFINITY)),
        )
        .unwrap()
        .unit();
        assert!(
            crossing.path_gap(
                Point::default().offset(escape, 500.),
                wall.room(escape, Some(Point::default()), now),
                LOOKAHEAD
            ) > 50.
        );
    }

    #[test]
    fn latency_and_a_single_miss_do_not_turn_into_permanent_or_counted_mowers() {
        let incoming = Mower {
            velocity: Point(-300., 0.),
            ..at(230., 0.)
        };
        let hazards = combat_hazards(&[incoming], &[], 0.08, 0.05, Point(100., 0.));
        assert_eq!(hazards.len(), 1);
        assert!((hazards[0].pos.0 - 186.).abs() < 0.1);
        assert!(combat_hazards(&[incoming], &[], 0.3, 0., Point::default()).is_empty());
        assert!(combat_hazards(&[], &[], 0.08, 0., Point::default()).is_empty());
        assert_eq!(
            combat_hazards(&[incoming], &[at(206., 0.)], 0.08, 0., Point::default()).len(),
            1
        );
    }

    #[test]
    fn short_push_ends_at_the_mech_instead_of_predicting_a_run_through_it() {
        let now = Instant::now();
        let mut seen = MowerSightings {
            frame: Some(now),
            ..Default::default()
        };
        let target = Some(orbit::CombatTarget::Priority {
            offset: Point(82., 0.),
            radius: 32.,
        });
        let home = Some(Point::default());
        let behind = Mower {
            radius: 70.,
            ..at(250., 0.)
        };
        seen.fight(now, &[behind], target, home, false, 340.);
        assert_eq!(
            seen.orbit_direction(now).map(steer_keys),
            Some(vec![Key::D])
        );
        let incoming = Mower {
            velocity: Point(-475., 0.),
            ..behind
        };
        seen.fight(now, &[incoming], target, home, false, 340.);
        assert!(seen.orbit_direction(now).is_none());
        let dir = seen.retreat_dir(now).unwrap().unit();
        assert!(incoming.path_gap(Point::default().offset(dir, 340.), 250., LOOKAHEAD) > 50.);
    }

    #[test]
    fn a_big_hit_immediately_widens_the_guard_then_releases_it() {
        let t = Instant::now();
        let mut seen = MowerSightings {
            frame: Some(t),
            ..Default::default()
        };
        seen.orbit.update_health(t, Some(99));
        let next = t + Duration::from_millis(70);
        seen.orbit.update_health(next, Some(81));
        assert!(seen.orbit.dodge_gap(next) >= 195.);
        assert_eq!(seen.orbit.dodge_gap(next + Duration::from_secs(1)), 110.);
        seen.orbit.update_health(next, Some(74));
        seen.orbit.update_health(next, Some(75));
        assert_eq!(seen.orbit.retreat_gap(), MowerSightings::RETREAT_GAP);
    }

    #[test]
    fn head_on_approaches_clear_the_player_at_reduced_and_full_speed() {
        for speed in [165., 340., 520.] {
            for axis in orbit::EIGHT_DIRS {
                let mut player = Point::default();
                let mut seen = MowerSightings::default();
                seen.orbit.wall.field = Some(FieldId::Pumpkin);
                let mut min_gap = f32::INFINITY;
                let start = Instant::now();
                for i in 0..28 {
                    let t = i as f32 * 0.05;
                    let now = start + Duration::from_millis(i * 50);
                    let mower = Mower {
                        pos: Point::default().offset(axis, 300. - 460. * t).minus(player),
                        velocity: Point::default().offset(axis, -460.),
                        radius: 64.,
                        collision: None,
                    };
                    let home = Point::default().minus(player);
                    seen.frame = Some(now);
                    seen.target = Some((mower.pos, mower.radius));
                    seen.fight(now, &[mower], None, Some(home), false, speed);
                    let dir = seen
                        .retreat_dir(now)
                        .or_else(|| seen.orbit_direction(now))
                        .unwrap_or_default()
                        .unit();
                    let velocity = Point::default().offset(dir, speed);
                    min_gap = min_gap.min(mower.path_gap(velocity, f32::INFINITY, 0.05));
                    player = player.offset(velocity, 0.05);
                    assert!(seen.orbit.wall.inside(player));
                }
                assert!(min_gap > 22., "speed {speed} axis {axis:?} gap {min_gap}");
            }
        }
    }

    #[test]
    fn combat_dodge_refuses_cliff_and_slides_around_mower_and_wall() {
        let now = Instant::now();
        let wall = orbit::WallGuard::default();
        let mower = at(-110., 0.);
        let esc = dodge_combat(
            &[mower],
            Some(Point(-310., 0.)),
            false,
            130.0,
            orbit::BASE_SPEED_PX,
            &wall,
            None,
            now,
            None,
        )
        .expect("should dodge");
        let keys = steer_keys(esc);
        assert!(
            !keys.contains(&Key::D),
            "must not dodge straight off right cliff, got {keys:?}"
        );
        assert!(
            keys.contains(&Key::W) || keys.contains(&Key::S),
            "expected tangential slide around cliff, got {keys:?}"
        );

        let pincer = [at(-120., 0.), at(120., 0.)];
        let esc2 = dodge_combat(
            &pincer,
            None,
            false,
            130.0,
            orbit::BASE_SPEED_PX,
            &wall,
            None,
            now,
            None,
        )
        .expect("should dodge pincer");
        let keys2 = steer_keys(esc2);
        assert!(
            keys2.contains(&Key::W) || keys2.contains(&Key::S),
            "expected vertical escape from pincer, got {keys2:?}"
        );

        let esc3 = dodge_combat(
            &pincer,
            None,
            false,
            130.0,
            orbit::BASE_SPEED_PX,
            &wall,
            Some((now, Point(0., -73.))),
            now + Duration::from_millis(50),
            None,
        )
        .expect("should dodge with hysteresis");
        assert!(steer_keys(esc3).contains(&Key::W));
    }

    #[test]
    fn smooth_steering_holds_through_small_deadzone_and_optimizes_order() {
        assert_eq!(steer_keys_smooth(Point(20.0, 0.0), &[]), vec![]);
        assert_eq!(steer_keys_smooth(Point(20.0, 0.0), &[Key::D]), vec![Key::D]);
        assert_eq!(steer_keys_smooth(Point(10.0, 0.0), &[Key::D]), vec![]);

        let o1 = (Point(-180.0, 0.0), 0.9);
        let o2 = (Point(220.0, 0.0), 0.9);
        let neon = (Point(300.0, 0.0), 0.95);
        assert_eq!(TargetTracker::pick_best_orange(&[o2, o1], &[neon]).0, o1.0);
    }

    #[test]
    fn ring_steering_holds_the_same_keys_for_repeated_samples_and_noisy_diagonals() {
        let mut held = Vec::new();
        for _ in 0..100 {
            held = target_keys(Point(200., 50.), &held);
            assert_eq!(held, [Key::D]);
        }
        for y in [90., 60., 55., 44., 35., 28., 24.] {
            held = target_keys(Point(200., y), &held);
            assert_eq!(held, [Key::D, Key::S]);
        }
        for y in [18., 23., -22., 14., -15., 30., 8.] {
            held = target_keys(Point(125., y), &held);
            assert_eq!(held, [Key::D]);
        }
        assert_eq!(target_keys(Point(-180., -120.), &held), [Key::A, Key::W]);
        assert!(target_keys(Point(9., 7.), &held).is_empty());
    }

    #[test]
    fn ring_flicker_does_not_redirect_to_an_unrelated_orange() {
        let mut tracker = TargetTracker::default();
        let start = Instant::now();
        let pair = [
            det_at(DetectionKind::TargetOrange, 1157, 499, 0.95),
            det_at(DetectionKind::TargetNeon, 1457, 499, 0.95),
        ];
        prime_rings(&mut tracker, &pair, start);
        assert!(
            ring_frame(&mut tracker, &pair, start)
                .target
                .unwrap()
                .offset
                .0
                > 0.
        );
        for (ms, x) in [(40, 740), (85, 1140)] {
            let hit = det_at(DetectionKind::TargetOrange, x, 499, 0.95);
            let step = tracker.update(
                &[hit],
                1920.,
                1009.,
                1.,
                start + Duration::from_millis(ms),
                None,
            );
            assert!(step.target.unwrap().offset.0 > 0.);
        }
    }

    #[test]
    fn target_tracker_stays_locked_and_ignores_jitter_swap() {
        let mut tracker = TargetTracker::default();
        let t0 = Instant::now();
        let a = det_at(DetectionKind::TargetOrange, 957 - 200, 499, 0.9);
        let b = det_at(DetectionKind::TargetOrange, 957 + 210, 499, 0.9);
        prime_rings(&mut tracker, &[a.clone(), b.clone()], t0);
        let s1 = tracker.update(&[a, b], 1920.0, 1009.0, 1.0, t0, None);
        assert!(s1.target.unwrap().offset.0 < -150.0);

        let a2 = det_at(DetectionKind::TargetOrange, 957 - 205, 499, 0.9);
        let b2 = det_at(DetectionKind::TargetOrange, 957 + 190, 499, 0.9);
        let s2 = tracker.update(
            &[a2, b2],
            1920.0,
            1009.0,
            1.0,
            t0 + Duration::from_millis(50),
            None,
        );
        assert!(
            s2.target.unwrap().offset.0 < -150.0,
            "expected lock to stay on left orange, got {:?}",
            s2.target.unwrap().offset
        );
    }

    #[test]
    fn smiley_locks_holds_then_moves_to_another() {
        let mut tracker = SmileyTracker::default();
        let (w, h, scale) = (1920.0, 1009.0, 1.0);
        let t0 = Instant::now();
        let first_here = det_at(DetectionKind::Smiley, 957, 499, 0.85);
        let second_far = det_at(DetectionKind::Smiley, 1297, 499, 0.95);

        let s1 = tracker.update(&[first_here.clone(), second_far.clone()], w, h, scale, t0);
        assert_eq!(s1.event, Some(SmileyEvent::Arrived));
        assert_eq!(tracker.phase(), SmileyPhase::Holding);
        assert!(matches!(s1.action, Some(SmileyAction::Stand { .. })));

        let s2 = tracker.update(
            &[second_far.clone()],
            w,
            h,
            scale,
            t0 + Duration::from_millis(1600),
        );
        assert_eq!(s2.event, None);
        assert_eq!(tracker.phase(), SmileyPhase::Holding);
        assert!(matches!(s2.action, Some(SmileyAction::Stand { .. })));

        let s3 = tracker.update(
            &[first_here.clone(), second_far.clone()],
            w,
            h,
            scale,
            t0 + Duration::from_millis(2150),
        );
        assert_eq!(s3.event, Some(SmileyEvent::HoldComplete(1)));
        assert_eq!(tracker.phase(), SmileyPhase::Searching);

        let s4 = tracker.update(
            &[first_here, second_far],
            w,
            h,
            scale,
            t0 + Duration::from_millis(2250),
        );
        assert_eq!(s4.event, Some(SmileyEvent::Locked));
        assert_eq!(tracker.phase(), SmileyPhase::Walking);
        assert!(matches!(s4.action, Some(SmileyAction::Walk(p)) if p.0 > 200.0));

        let s5 = tracker.update(&[], w, h, scale, t0 + Duration::from_millis(2450));
        assert_eq!(s5.event, None);
        assert_eq!(tracker.phase(), SmileyPhase::Walking);
        assert!(matches!(s5.action, Some(SmileyAction::Stand { .. })));
    }

    #[test]
    fn drift_uses_fresh_sprinkler_sample_behind_stale_yolo_and_yields_to_fresh_dodge() {
        let mut plan = GatherPlan::default();
        let now = Instant::now();
        let stale_yolo = now - Duration::from_millis(600);
        plan.frame = Some(Advice {
            time: stale_yolo,
            dodge: Some(Key::A),
            sprinkler: None,
            movement: Movement::Pattern,
        });
        let edge = Point(-900., 0.);
        plan.sprinkler.observe(now, Some(edge), 1920., 1009.);
        plan.sprinkler_sample = Some((now, Some(edge)));
        assert_eq!(plan.fresh_dodge(now), None);
        assert_eq!(plan.drift(now), Some(edge));
        plan.frame = Some(Advice {
            time: now - Duration::from_millis(120),
            dodge: Some(Key::D),
            sprinkler: None,
            movement: Movement::Pattern,
        });
        assert_eq!(plan.fresh_dodge(now), Some(Key::D));
        assert_eq!(plan.drift(now), None);
        plan.frame = None;
        plan.sprinkler_sample = Some((now - Duration::from_millis(200), Some(edge)));
        assert_eq!(plan.drift(now), None);
    }

    #[test]
    fn centred_confirmation_requires_two_spaced_samples_and_resets_after_gap() {
        let t = Instant::now();
        let mut centred_at = None;
        assert!(!centred_confirmation(&mut centred_at, t));
        assert!(!centred_confirmation(
            &mut centred_at,
            t + Duration::from_millis(20)
        ));
        assert!(centred_confirmation(
            &mut centred_at,
            t + Duration::from_millis(45)
        ));
        let mut stale = Some(t);
        assert!(!centred_confirmation(
            &mut stale,
            t + Duration::from_millis(700)
        ));
        assert_eq!(stale, Some(t + Duration::from_millis(700)));
        assert_eq!(
            align_failure_message(0),
            "Sprinkler alignment timed out before confirming."
        );
        assert_eq!(
            align_failure_message(1),
            "Sprinkler alignment unconfirmed after search."
        );
    }
}
