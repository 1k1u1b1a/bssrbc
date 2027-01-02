use super::{
    detection_offset, Detection, DetectionKind, Duration, FieldId, Instant, Mower, MowerSightings,
    Point,
};
use crate::roblox::{scale_rect_from_1080, CapturedImage};

const DIAG: f32 = std::f32::consts::FRAC_1_SQRT_2;

pub(super) const EIGHT_DIRS: [Point; 8] = [
    Point(-1., 0.),
    Point(1., 0.),
    Point(0., -1.),
    Point(0., 1.),
    Point(-DIAG, -DIAG),
    Point(DIAG, -DIAG),
    Point(-DIAG, DIAG),
    Point(DIAG, DIAG),
];

pub(super) const BASE_SPEED_PX: f32 = 340.0;
pub(super) const PX_PER_STUD: f32 = BASE_SPEED_PX / 33.35;

pub(super) const LEASH_SOFT: f32 = 200.0;
pub(super) const LEASH_HARD: f32 = 290.0;

pub(super) fn to_steer_vec(dir: Point) -> Point {
    let len = dir.length().max(0.01);
    Point(dir.0 * (73.0 / len), dir.1 * (73.0 / len))
}

pub(super) fn leash_penalty(dir: Point, sprinkler: Option<Point>, sprinkler_edge: bool) -> f32 {
    let Some(home) = sprinkler else {
        return 0.0;
    };
    let d = home.length();
    if d < 1.0 {
        return 0.0;
    }
    let len = dir.length().max(0.01);
    let outward = -(dir.0 * home.0 + dir.1 * home.1) / (len * d);
    if sprinkler_edge || d >= LEASH_HARD {
        if outward > 0.15 {
            return 220.0 + 320.0 * outward;
        }
        return ((0.0 - outward).max(0.0) * -28.0).max(-28.0);
    }
    if d >= LEASH_SOFT {
        let t = ((d - LEASH_SOFT) / (LEASH_HARD - LEASH_SOFT)).clamp(0.0, 1.0);
        if outward > 0.0 {
            return outward * (45.0 + 135.0 * t);
        }
        return outward * (18.0 * t);
    }
    let towards = -outward;
    if towards < 0.0 {
        (-towards) * 10.0
    } else {
        0.0
    }
}

fn half_extents(field: Option<FieldId>) -> Point {
    use FieldId::*;
    match field {
        Some(PineTree) => Point(255., 210.),
        Some(Pumpkin) => Point(225., 195.),
        Some(Cactus) => Point(190., 180.),
        Some(Strawberry) => Point(205., 175.),
        Some(Dandelion) => Point(235., 185.),
        Some(Sunflower) => Point(245., 200.),
        Some(Bamboo) => Point(205., 190.),
        Some(Clover) => Point(185., 170.),
        Some(Pineapple) => Point(215., 180.),
        _ => Point(LEASH_HARD, LEASH_HARD),
    }
}

#[derive(Clone, Copy)]
struct Contact {
    home: Point,
    until: Instant,
    repeated: bool,
}

#[derive(Clone, Copy, Default)]
pub(super) struct WallGuard {
    pub(super) field: Option<FieldId>,
    progress: [Option<(Instant, Point)>; 4],
    motion: Option<(Instant, Point, Point)>,
    contacts: [Option<Contact>; 4],
    measured: Option<(Instant, f32)>,
}

impl WallGuard {
    pub(super) fn bounds(self) -> Point {
        half_extents(self.field)
    }

    pub(super) fn observe(
        &mut self,
        now: Instant,
        sprinkler: Option<Point>,
        commanded: Option<Point>,
    ) {
        let (Some(home), Some(cmd)) = (sprinkler, commanded.filter(|d| d.length() > 0.1)) else {
            self.progress = [None; 4];
            self.motion = None;
            return;
        };
        let dir = Point(cmd.0 / cmd.length(), cmd.1 / cmd.length());
        for (i, axis) in EIGHT_DIRS[..4].iter().enumerate() {
            if dir.dot(*axis) < 0.4 {
                self.progress[i] = None;
                continue;
            }
            let (started, origin) = *self.progress[i].get_or_insert((now, home));
            let dt = now.saturating_duration_since(started).as_secs_f32();
            if dt < 0.125 {
                continue;
            }
            self.progress[i] = Some((now, home));
            let delta = origin.minus(home);
            if dt > 0.35 || delta.length() > 800. * dt + 16. {
                continue;
            }
            let progress = delta.dot(*axis);
            if progress < 5. {
                let repeated = self.contacts[i].is_some_and(|c| home.minus(c.home).length() < 80.);
                self.contacts[i] = Some(Contact {
                    home,
                    until: now + Duration::from_millis(850),
                    repeated,
                });
            } else if progress > 14.
                && self.contacts[i].is_some_and(|c| (c.home.minus(home)).dot(*axis) > 18.)
            {
                self.contacts[i] = None;
            }
        }
        let (started, origin, previous) = *self.motion.get_or_insert((now, home, dir));
        let dt = now.saturating_duration_since(started).as_secs_f32();
        if dt > 0.35 || dir.dot(previous) < 0.99 {
            self.motion = Some((now, home, dir));
        } else if dt >= 0.125 {
            self.motion = Some((now, home, dir));
            let velocity = origin.minus(home).dot(dir) / dt;
            if !self.blocked(dir, Some(home), now) && (45.0..=750.0).contains(&velocity) {
                self.measured = Some((now, velocity));
            }
        }
    }

    pub(super) fn speed(self, now: Instant, hud: f32) -> f32 {
        self.measured
            .filter(|(t, _)| now.saturating_duration_since(*t) < Duration::from_millis(450))
            .map_or(hud, |(_, measured)| 0.7 * measured + 0.3 * hud)
    }

    fn blocked(self, dir: Point, home: Option<Point>, now: Instant) -> bool {
        self.contacts.iter().enumerate().any(|(i, hit)| {
            let Some(hit) = hit else { return false };
            let axis = EIGHT_DIRS[i];
            dir.dot(axis) > 0.35
                && (now < hit.until
                    || hit.repeated
                        && home.is_some_and(|p| {
                            let d = p.minus(hit.home);
                            d.dot(axis).abs() < 35. && d.dot(Point(-axis.1, axis.0)).abs() < 90.
                        }))
        })
    }

    pub(super) fn room(self, dir: Point, home: Option<Point>, now: Instant) -> f32 {
        if self.blocked(dir, home, now) {
            return 0.;
        }
        let Some(home) = home else {
            return f32::INFINITY;
        };
        let bounds = self.bounds();
        let mut room = f32::INFINITY;
        for (v, p, bound) in [(dir.0, home.0, bounds.0), (dir.1, home.1, bounds.1)] {
            if v.abs() > 0.01 {
                room = room.min((bound + p * v.signum()) / v.abs());
            }
        }
        room.max(0.)
    }

    pub(super) fn inside(self, relative: Point) -> bool {
        let limit = self.bounds();
        relative.0.abs() <= limit.0 && relative.1.abs() <= limit.1
    }
}

#[derive(Clone, Copy, Default)]
pub(super) struct MechLock {
    last: Option<(Instant, Point, bool)>,
}

impl MechLock {
    #[allow(clippy::too_many_arguments)]
    pub(super) fn select(
        &mut self,
        now: Instant,
        dets: &[Detection],
        w: f32,
        h: f32,
        home: Option<Point>,
        wall: WallGuard,
        defensive: bool,
    ) -> Option<CombatTarget> {
        let Some(home) = home else {
            self.last = None;
            return None;
        };
        let old = self
            .last
            .filter(|(t, _, _)| now.saturating_duration_since(*t) <= Duration::from_millis(200));
        let scale = 1009. / h;
        let mut best = None;
        let mut best_score = f32::INFINITY;
        for d in dets {
            if d.kind != DetectionKind::Mechsquito || d.confidence < 0.35 {
                continue;
            }
            let size = d.width.max(d.height) as f32 * scale;
            if !(12.0..=340.0).contains(&size) {
                continue;
            }
            let offset = detection_offset(d, w, h, scale);
            let relative = offset.minus(home);
            let bounds = wall.bounds();
            let outside = Point(
                (relative.0.abs() - bounds.0).max(0.),
                (relative.1.abs() - bounds.1).max(0.),
            )
            .length();
            if outside > 85. || defensive && offset.length() > 235. {
                continue;
            }
            let unit = offset.unit();
            if wall.blocked(unit, Some(home), now) && offset.length() > 100. {
                continue;
            }
            let radius = (size * 0.5).clamp(8., 65.);
            let mut score = offset.length() - radius + outside * 1.8;
            let mut matched = false;
            if let Some((t, point, confirmed)) = old {
                let distance = relative.minus(point).length();
                let gate = 44. + 680. * now.saturating_duration_since(t).as_secs_f32();
                if distance < gate {
                    matched = true;
                    score = distance - 1000.;
                } else if confirmed && now.saturating_duration_since(t) < Duration::from_millis(100)
                {
                    continue;
                }
            }
            if score < best_score {
                best_score = score;
                best = Some((relative, offset, radius, matched || d.confidence >= 0.70));
            }
        }
        let (relative, offset, radius, confirmed) = best?;
        self.last = Some((now, relative, confirmed));
        confirmed.then_some(CombatTarget::Priority { offset, radius })
    }
}

#[derive(Clone, Copy, Debug)]
pub(super) enum CombatTarget {
    Mower { offset: Point, radius: f32 },
    Priority { offset: Point, radius: f32 },
}

pub(super) fn health_percent(img: &CapturedImage) -> Option<u8> {
    let (w, h) = (img.width as i32, img.height as i32);
    let native = (w - 136, 12, 119, 16);
    let scaled = scale_rect_from_1080(w, h, 1784, 12, 119, 16);
    [native, scaled]
        .into_iter()
        .find_map(|(x, y, width, height)| {
            if x < 3
                || y < 3
                || width < 50
                || height < 7
                || x + width + 2 >= w
                || y + height + 2 >= h
            {
                return None;
            }
            let pixel = |dx: i32, dy: i32| {
                let i = (((y + dy) * w + x + dx) * 4) as usize;
                [img.bgra[i + 2], img.bgra[i + 1], img.bgra[i]]
            };
            let mid = height / 2;
            if [
                (-2, mid),
                (width + 1, mid),
                (width / 2, -2),
                (width / 2, height + 1),
            ]
            .iter()
            .any(|&(dx, dy)| pixel(dx, dy).iter().any(|&v| v > 68))
            {
                return None;
            }
            let color = pixel(2, mid);
            let [r, g, b] = color;
            if r.max(g) < 185 || b > 140 || (g < 150 && r < 210) {
                return None;
            }
            let matches = |dx, dy| {
                pixel(dx, dy)
                    .iter()
                    .zip(color)
                    .all(|(&a, b)| a.abs_diff(b) <= 14)
            };
            let mut lengths = [0; 3];
            for (i, dy) in [mid - 1, mid, mid + 1].into_iter().enumerate() {
                lengths[i] = (1..width).find(|&dx| !matches(dx, dy)).unwrap_or(width);
            }
            lengths.sort_unstable();
            if lengths[0] < 4 || lengths[2] - lengths[0] > 3 {
                return None;
            }
            Some(((lengths[1] * 100 + width / 2) / width) as u8)
        })
}

#[derive(Clone, Copy, PartialEq, Eq, Default)]
enum Mode {
    Aggressive,
    #[default]
    Normal,
    Wide,
    Evade,
    Escape,
}

#[derive(Clone, Copy, Default)]
pub(super) struct Orbit {
    mode: Mode,
    reading: Option<(Instant, u8)>,
    hit_until: Option<Instant>,
    reversed: bool,
    turned_at: Option<Instant>,
    pub(super) wall: WallGuard,
    pub(super) last_escape: Option<(Instant, Point)>,
    pub(super) direction: Option<Point>,
}

impl Orbit {
    pub(super) fn update_health(&mut self, now: Instant, hp: Option<u8>) {
        let Some(hp) = hp else {
            if self.health_mode(now).is_none() {
                self.mode = Mode::Normal;
                self.reading = None;
            }
            return;
        };
        if self.reading.is_some_and(|(t, last)| {
            last.saturating_sub(hp) >= 12
                && now.saturating_duration_since(t) < Duration::from_millis(600)
        }) {
            self.hit_until = Some(now + Duration::from_millis(850));
        }
        self.reading = Some((now, hp));
        self.mode = match hp {
            0..=14 => Mode::Escape,
            15..=17 if self.mode == Mode::Escape => Mode::Escape,
            15..=29 => Mode::Evade,
            30..=32 if self.evading() => Mode::Evade,
            30..=49 => Mode::Wide,
            50..=52 if matches!(self.mode, Mode::Wide | Mode::Evade | Mode::Escape) => Mode::Wide,
            50..=74 => Mode::Normal,
            75..=77 if self.mode != Mode::Aggressive => Mode::Normal,
            _ => Mode::Aggressive,
        };
    }

    pub(super) fn health_mode(self, now: Instant) -> Option<(&'static str, u8)> {
        let (time, hp) = self.reading?;
        if now.saturating_duration_since(time) > Duration::from_secs(1) {
            return None;
        }
        let name = match self.mode {
            Mode::Aggressive => "close pursuit",
            Mode::Normal => "normal orbit",
            Mode::Wide => "wide orbit",
            Mode::Evade => "prioritizing dodges",
            Mode::Escape => "emergency escape",
        };
        Some((name, hp))
    }

    pub(super) fn evading(self) -> bool {
        matches!(self.mode, Mode::Evade | Mode::Escape)
    }

    pub(super) fn defensive(self) -> bool {
        self.mode == Mode::Wide || self.evading()
    }

    pub(super) fn dodge_gap(self, now: Instant) -> f32 {
        if self.hit_until.is_some_and(|until| now < until) {
            self.retreat_gap().max(195.)
        } else {
            self.retreat_gap()
        }
    }

    pub(super) fn retreat_gap(self) -> f32 {
        match self.mode {
            Mode::Aggressive => 110.,
            Mode::Normal => MowerSightings::RETREAT_GAP,
            Mode::Wide => 155.,
            Mode::Evade => 190.,
            Mode::Escape => 260.,
        }
    }

    fn melee_range(self) -> f32 {
        if self.defensive() {
            60.
        } else {
            40.
        }
    }

    pub(super) fn push_distance(self, target: Option<CombatTarget>, speed: f32) -> f32 {
        match target {
            Some(CombatTarget::Priority { offset, .. })
                if !self.evading() && offset.length() > self.melee_range() =>
            {
                (offset.length() - self.melee_range()).max(speed * 0.18)
            }
            _ => f32::INFINITY,
        }
    }

    #[allow(clippy::too_many_arguments)]
    pub(super) fn steer(
        &mut self,
        now: Instant,
        target: Option<CombatTarget>,
        approaching: bool,
        sprinkler: Option<Point>,
        sprinkler_edge: bool,
        mowers: &[Mower],
        speed_px: f32,
        escape_dir: Option<Point>,
    ) {
        if escape_dir.is_some() {
            self.direction = None;
            return;
        }
        let Some(target) = target else {
            self.direction = sprinkler
                .filter(|home| home.length() > crate::sprinkler_pixel::ALIGN_RADIUS)
                .and_then(|home| {
                    self.choose(
                        now,
                        home,
                        Some(home),
                        sprinkler_edge,
                        mowers,
                        speed_px,
                        f32::INFINITY,
                    )
                });
            return;
        };
        let (offset, radius, is_priority) = match target {
            CombatTarget::Mower { offset, radius } => (offset, radius, false),
            CombatTarget::Priority { offset, radius } => (offset, radius, true),
        };
        let distance = offset.length().max(1.);
        let toward = Point(offset.0 / distance, offset.1 / distance);
        let turn = if self.reversed { -1. } else { 1. };
        let mut tangent = Point(toward.1 * turn, -toward.0 * turn);
        let gap = distance - radius;
        if is_priority && !self.evading() {
            let close = self.melee_range();
            let heading = if distance > close {
                toward
            } else if distance > 1. {
                tangent.offset(toward, 0.15)
            } else {
                sprinkler.unwrap_or_default().unit()
            };
            let reach = self.push_distance(Some(target), speed_px);
            self.direction = self.choose(
                now,
                heading,
                sprinkler,
                sprinkler_edge,
                mowers,
                speed_px,
                reach,
            );
            return;
        }
        let desired = match self.mode {
            Mode::Aggressive => 145.,
            Mode::Normal => 175.,
            Mode::Wide => 215.,
            Mode::Evade => 260.,
            Mode::Escape => 330.,
        };
        let limit = if self.evading() {
            0.
        } else if approaching {
            1.8
        } else {
            0.85
        };
        let correction = ((gap - desired) / 75.).clamp(-1.6, limit);
        let mut heading = tangent.offset(toward, correction);
        if let Some(home) = sprinkler {
            let d = home.length();
            if (d > 170. || sprinkler_edge)
                && tangent.dot(home) < -0.3 * d
                && self
                    .turned_at
                    .is_none_or(|t| now.saturating_duration_since(t) >= Duration::from_millis(750))
            {
                self.turned_at = Some(now);
                self.reversed = !self.reversed;
                tangent = Point(-tangent.0, -tangent.1);
                heading = tangent.offset(toward, correction);
            }
            let bounds = self.wall.bounds();
            let proximity = (home.0.abs() / bounds.0).max(home.1.abs() / bounds.1);
            if proximity > 0.70 || sprinkler_edge || self.evading() {
                let pull = ((proximity - 0.70) * 5.0).clamp(0.35, 3.0);
                heading = heading.offset(home, pull / d.max(1.));
            }
        }
        if heading.length() < 0.25 {
            heading = tangent;
        }
        self.direction = self.choose(
            now,
            heading,
            sprinkler,
            sprinkler_edge,
            mowers,
            speed_px,
            f32::INFINITY,
        );
    }

    #[allow(clippy::too_many_arguments)]
    pub(super) fn guide(
        self,
        now: Instant,
        home: Option<Point>,
        target: Option<CombatTarget>,
        mowers: &[Mower],
        command: Option<Point>,
        w: f32,
        h: f32,
        speed: f32,
    ) -> crate::overlay::CombatGuide {
        let (ax, ay) = crate::roblox::player_anchor(w, h);
        let px = |p: Point| {
            (
                (ax + p.0 * h / 1009.).round() as i32,
                (ay + p.1 * h / 1009.).round() as i32,
            )
        };
        let origin = Point::default();
        let mut lines = Vec::new();
        let mut line = |a, b, color| lines.push((px(a), px(b), color));
        if let Some(center) = home {
            let Point(x, y) = self.wall.bounds();
            let corners = [Point(-x, -y), Point(x, -y), Point(x, y), Point(-x, y)];
            for i in 0..4 {
                line(
                    center.offset(corners[i], 1.),
                    center.offset(corners[(i + 1) % 4], 1.),
                    0x00edbe67,
                );
            }
        }
        let mut blocked = String::new();
        for (dir, key) in EIGHT_DIRS[..4].iter().zip(['A', 'D', 'W', 'S']) {
            if self.wall.room(*dir, home, now) < speed * 0.18 + 10. {
                blocked.push(key);
                let spot = origin.offset(*dir, 49.);
                let cross = Point(dir.1, -dir.0);
                line(
                    spot.offset(cross, -10.),
                    spot.offset(cross, 10.),
                    0x004444ff,
                );
            }
        }
        for m in mowers {
            let future = m
                .pos
                .offset(m.velocity, m.collision.unwrap_or(super::LOOKAHEAD));
            line(m.pos, future, DetectionKind::Cogmower.colorref());
        }
        let label = match target {
            Some(CombatTarget::Mower { offset, .. }) => {
                line(origin, offset, 0x0000daff);
                "Cogmower"
            }
            Some(CombatTarget::Priority { offset, .. }) => {
                line(origin, offset, DetectionKind::Mechsquito.colorref());
                "Mechsquito"
            }
            None => "Recover",
        };
        if let Some(move_to) = command {
            line(origin, move_to, 0x007aff5e);
            for sign in [-1., 1.] {
                let wing = Point(move_to.1 * sign, -move_to.0 * sign);
                line(
                    move_to,
                    origin.offset(move_to, 0.8).offset(wing, 0.12),
                    0x007aff5e,
                );
            }
        }
        let keys = command.map(super::steer_keys).unwrap_or_default();
        let movement = if keys.is_empty() {
            "Stop".to_string()
        } else {
            keys.iter()
                .map(|key| format!("{key:?}"))
                .collect::<Vec<_>>()
                .join("+")
        };
        if blocked.is_empty() {
            blocked.push_str("None");
        }
        let action = if self.direction.is_none() && command.is_some() {
            "Dodge"
        } else if self.evading() {
            "Evade"
        } else {
            label
        };
        let status = format!(
            "R10  ·  {action}  ·  Move {movement}  ·  Blocked {blocked}  ·  {speed:.0} px/s"
        );
        crate::overlay::CombatGuide { lines, status }
    }

    #[allow(clippy::too_many_arguments)]
    fn choose(
        self,
        now: Instant,
        heading: Point,
        home: Option<Point>,
        edge: bool,
        mowers: &[Mower],
        speed: f32,
        reach: f32,
    ) -> Option<Point> {
        let desired = Point::default().offset(heading, 1. / heading.length().max(0.01));
        let mut best = None;
        let mut high = f32::NEG_INFINITY;
        for dir in EIGHT_DIRS {
            let room = self.wall.room(dir, home, now);
            if room < speed * 0.18 + 10. {
                continue;
            }
            let mut score = dir.dot(desired) * 60. - leash_penalty(dir, home, edge);
            for t in [0.12, 0.26] {
                let step = Point::default().offset(dir, (speed * t).min(room).min(reach));
                let gap = mowers
                    .iter()
                    .map(|m| m.clearance(step, t))
                    .fold(f32::INFINITY, f32::min);
                score -= (self.retreat_gap() - gap).max(0.) * 1.5;
            }
            if score > high {
                high = score;
                best = Some(to_steer_vec(dir));
            }
        }
        best
    }
}

#[cfg(test)]
mod tests {
    use super::super::steer_keys;
    use super::*;

    #[test]
    fn reads_health_fill_at_native_and_scaled_sizes_and_rejects_missing_hud() {
        for (w, h, scaled) in [(1920, 1009, false), (1366, 768, false), (1366, 768, true)] {
            let mut img = CapturedImage {
                width: w as u32,
                height: h as u32,
                bgra: vec![0; (w * h * 4) as usize],
            };
            let (x, y, width, height) = if scaled {
                scale_rect_from_1080(w, h, 1784, 12, 119, 16)
            } else {
                (w - 136, 12, 119, 16)
            };
            assert_eq!(health_percent(&img), None);
            for (hp, color) in [
                (100, [107, 252, 27]),
                (65, [52, 236, 142]),
                (30, [25, 118, 246]),
                (12, [28, 42, 251]),
            ] {
                let fill = (width * hp + 50) / 100;
                for row in y..y + height {
                    for col in x..x + width {
                        let j = ((row * w + col) * 4) as usize;
                        img.bgra[j..j + 3].copy_from_slice(if col - x < fill {
                            &color
                        } else {
                            &[87, 82, 69]
                        });
                    }
                }
                assert!(health_percent(&img).unwrap().abs_diff(hp as u8) <= 1);
            }
            img.bgra.fill(255);
            assert_eq!(health_percent(&img), None);
        }
    }

    #[test]
    fn smooth_orbit_visits_eight_directions_without_growing_or_stopping() {
        use super::super::Key;
        let mut orbit = Orbit::default();
        let now = Instant::now();
        let mut offset = Point(235., 0.);
        let mut sectors = Vec::new();
        for step in [12., 22., 14., 18.].into_iter().cycle().take(400) {
            orbit.steer(
                now,
                Some(CombatTarget::Mower {
                    offset,
                    radius: 60.,
                }),
                false,
                None,
                false,
                &[],
                BASE_SPEED_PX,
                None,
            );
            let keys = steer_keys(orbit.direction.unwrap());
            assert!(!keys.is_empty());
            if !sectors.contains(&keys) {
                sectors.push(keys.clone());
            }
            let stride = step / (keys.len() as f32).sqrt();
            for key in keys {
                match key {
                    Key::W => offset.1 += stride,
                    Key::D => offset.0 -= stride,
                    Key::S => offset.1 -= stride,
                    Key::A => offset.0 += stride,
                    _ => panic!("unexpected steering key"),
                }
            }
            assert!((200.0..270.0).contains(&offset.length()), "{offset:?}");
        }
        assert_eq!(sectors.len(), 8);
    }

    #[test]
    fn orbit_turns_home_and_yields_to_collision_then_expires_on_loss() {
        use super::super::Key;
        let mut seen = MowerSightings::default();
        let t = Instant::now();
        seen.frame = Some(t);
        let target = Some(CombatTarget::Mower {
            offset: Point(235., 0.),
            radius: 60.,
        });
        seen.orbit
            .steer(t, target, false, None, false, &[], BASE_SPEED_PX, None);
        assert_eq!(steer_keys(seen.orbit_direction(t).unwrap()), [Key::W]);
        seen.orbit.steer(
            t,
            target,
            false,
            Some(Point(0., 350.)),
            false,
            &[],
            BASE_SPEED_PX,
            None,
        );
        assert_eq!(steer_keys(seen.orbit_direction(t).unwrap()), [Key::S]);
        assert!(seen
            .orbit_direction(t + Duration::from_millis(181))
            .is_none());
        seen.orbit.steer(
            t + Duration::from_millis(100),
            None,
            false,
            None,
            false,
            &[],
            BASE_SPEED_PX,
            None,
        );
        assert!(seen.orbit.direction.is_none());
        seen.orbit.steer(
            t + Duration::from_millis(170),
            None,
            false,
            None,
            false,
            &[],
            BASE_SPEED_PX,
            None,
        );
        assert!(seen.orbit.direction.is_none());
        seen.orbit.steer(
            t,
            target,
            false,
            None,
            false,
            &[],
            BASE_SPEED_PX,
            Some(Point(-73., 0.)),
        );
        assert!(seen.orbit.direction.is_none());
    }

    #[test]
    fn lower_health_widens_orbit_then_stops_pursuit_and_increases_clearance() {
        use super::super::Key;
        let mut orbit = Orbit::default();
        let t = Instant::now();
        for (hp, gap) in [
            (95, 110.),
            (69, 130.),
            (39, 155.),
            (19, 190.),
            (12, 260.),
            (16, 260.),
            (24, 190.),
            (52, 155.),
            (89, 110.),
        ] {
            orbit.update_health(t, Some(hp));
            assert_eq!(orbit.retreat_gap(), gap);
            orbit.steer(
                t,
                Some(CombatTarget::Mower {
                    offset: Point(500., 0.),
                    radius: 60.,
                }),
                true,
                None,
                false,
                &[],
                BASE_SPEED_PX,
                None,
            );
            assert_eq!(
                steer_keys(orbit.direction.unwrap()).contains(&Key::D),
                gap < 190.
            );
        }
        orbit.update_health(t, Some(12));
        orbit.update_health(t + Duration::from_millis(200), None);
        assert!(orbit.evading());
        orbit.update_health(t + Duration::from_secs(2), None);
        assert!(!orbit.evading());
        assert_eq!(orbit.health_mode(t + Duration::from_secs(2)), None);
    }

    #[test]
    fn leash_penalizes_walking_off_drop_and_wall_guard_blocks_stuck_axis() {
        let home = Some(Point(-310., 0.));
        assert!(leash_penalty(Point(1., 0.), home, false) > 400.0);
        assert!(leash_penalty(Point(0., -1.), home, false) < 10.0);
        assert!(leash_penalty(Point(-1., 0.), home, false) <= 0.0);
        assert!(leash_penalty(Point(1., 0.), Some(Point(-180., 0.)), true) > 400.0);

        let mut guard = WallGuard::default();
        let t0 = Instant::now();
        let diag = Point(DIAG, -DIAG);
        guard.observe(t0, Some(Point(0., 0.)), Some(diag));
        guard.observe(
            t0 + Duration::from_millis(300),
            Some(Point(0., 120.)),
            Some(diag),
        );
        let check = t0 + Duration::from_millis(350);
        assert!(guard.blocked(Point(1., 0.), None, check));
        assert!(!guard.blocked(Point(0., -1.), None, check));
        assert!(!guard.blocked(Point(-1., 0.), None, check));
        assert!(!guard.blocked(Point(1., 0.), None, t0 + Duration::from_millis(1400)));
    }

    #[test]
    fn mech_lock_matches_across_camera_motion_and_rejects_outside_or_stale_targets() {
        let start = Instant::now();
        for (w, h) in [(1920., 1080.), (1920., 1009.), (1366., 768.)] {
            let (ax, ay) = crate::roblox::player_anchor(w, h);
            let mech = |x: f32| Detection {
                kind: DetectionKind::Mechsquito,
                confidence: 0.9,
                x: (ax + x * h / 1009.).round() as i32 - 20,
                y: ay.round() as i32 - 20,
                width: 40,
                height: 40,
            };
            let wall = WallGuard {
                field: Some(FieldId::Cactus),
                ..Default::default()
            };
            let mut lock = MechLock::default();
            let mut select = |ms, hits: &[Detection], home| {
                lock.select(
                    start + Duration::from_millis(ms),
                    hits,
                    w,
                    h,
                    home,
                    wall,
                    false,
                )
            };
            let center = Some(Point::default());
            assert!(select(0, &[mech(340.)], center).is_none());
            assert!(select(40, &[mech(340.)], center).is_none());
            assert!(select(80, &[mech(135.), mech(-170.)], center).is_some());
            let fixed = Some(Point(-40., 0.));
            let lock_on = select(140, &[mech(-25.), mech(95.)], fixed);
            assert!(
                matches!(lock_on, Some(CombatTarget::Priority { offset, .. }) if offset.0 > 90.)
            );
            assert!(select(190, &[], fixed).is_none());
            assert!(select(225, &[mech(-25.)], fixed).is_none());
            assert!(select(420, &[mech(-25.)], fixed).is_some());
            assert!(select(470, &[mech(-25.)], fixed).is_some());
            assert!(select(500, &[mech(-25.)], None).is_none());
            assert!(select(
                540,
                &[Detection {
                    confidence: 0.42,
                    ..mech(-25.)
                }],
                fixed
            )
            .is_none());
            assert!(select(
                590,
                &[Detection {
                    confidence: 0.42,
                    ..mech(-25.)
                }],
                fixed
            )
            .is_some());
        }
    }

    #[test]
    fn blocked_axis_survives_strafe_changes_and_repeated_contact_stays_local() {
        let mut wall = WallGuard::default();
        let t = Instant::now();
        let at = |ms| t + Duration::from_millis(ms);
        let right = Point(1., 0.);
        wall.observe(t, Some(Point::default()), Some(Point(1., -1.)));
        wall.observe(at(70), Some(Point(0., 14.)), Some(right));
        wall.observe(at(140), Some(Point(0., 12.)), Some(Point(1., 1.)));
        assert_eq!(wall.room(right, None, at(140)), 0.);
        assert_eq!(wall.room(Point(DIAG, DIAG), None, at(140)), 0.);
        assert!(wall.room(Point(0., 1.), None, at(140)) > 0.);
        wall.observe(at(1100), Some(Point::default()), Some(right));
        wall.observe(at(1250), Some(Point::default()), Some(right));
        assert_eq!(wall.room(right, Some(Point::default()), at(5000)), 0.);
        assert!(wall.room(right, Some(Point(0., 145.)), at(5000)) > 0.);
    }

    #[test]
    fn slowdown_is_measured_without_marking_a_wall_or_trusting_stale_speed() {
        let mut wall = WallGuard::default();
        let t = Instant::now();
        let end = t + Duration::from_millis(150);
        let right = Point(1., 0.);
        wall.observe(t, Some(Point::default()), Some(right));
        wall.observe(end, Some(Point(-18., 0.)), Some(right));
        assert!(wall.room(right, None, end) > 0.);
        assert!((120.0..200.0).contains(&wall.speed(end, 340.)));
        assert_eq!(wall.speed(end + Duration::from_secs(1), 340.), 340.);
        wall.observe(
            end + Duration::from_secs(1),
            Some(Point(-18., 0.)),
            Some(right),
        );
        assert!(wall.room(right, None, end + Duration::from_secs(1)) > 0.);
    }

    #[test]
    fn pursuit_and_dodge_stay_inside_all_nine_fields_at_corners_and_edges() {
        let now = Instant::now();
        for &field in crate::cactus_scan::COGMOWER_SETS_R10
            .iter()
            .copied()
            .flatten()
        {
            let mut orbit = Orbit::default();
            orbit.wall.field = Some(field);
            let b = orbit.wall.bounds();
            for side in EIGHT_DIRS {
                let home = Point(-b.0 * side.0.round(), -b.1 * side.1.round());
                for speed in [95., 340., 655.] {
                    let hazard = Mower {
                        pos: Point::default().offset(side, -90.),
                        radius: 45.,
                        velocity: Point::default(),
                        collision: None,
                    };
                    let dodge = super::super::dodge_combat(
                        &[hazard],
                        Some(home),
                        false,
                        130.,
                        speed,
                        &orbit.wall,
                        None,
                        now,
                        None,
                    )
                    .unwrap();
                    let target = CombatTarget::Priority {
                        offset: hazard.pos,
                        radius: 20.,
                    };
                    orbit.steer(now, Some(target), true, Some(home), false, &[], speed, None);
                    for command in [dodge, orbit.direction.unwrap()] {
                        let step = Point::default()
                            .offset(command, speed * 0.18 / command.length().max(1.));
                        assert!(
                            orbit.wall.inside(step.minus(home)),
                            "{field:?} {home:?} {command:?}"
                        );
                    }
                }
            }
        }
    }

    #[test]
    fn priority_target_still_avoids_nearby_cogmower() {
        let mut orbit = Orbit::default();
        let t = Instant::now();
        let mower = Mower {
            pos: Point(140., 0.),
            velocity: Point(0., 0.),
            radius: 65.,
            collision: None,
        };
        orbit.steer(
            t,
            Some(CombatTarget::Priority {
                offset: Point(260., 0.),
                radius: 40.,
            }),
            true,
            None,
            false,
            &[mower],
            BASE_SPEED_PX,
            None,
        );
        let dir = orbit.direction.unwrap();
        assert!(
            dir.1.abs() > 20.0,
            "expected sidestep around mower, got {dir:?}"
        );
    }
}
