use super::*;
use crate::{ocr::upscale_bgra, quests::objective_tokens, roblox::CapturedImage};
use std::sync::atomic::{AtomicBool, AtomicU8, Ordering};

const MOWERS: u8 = 1 << 3;
const GOO: u8 = 1 << 4;

const USE_ROW_POSITION_CACHE: bool = true;

#[derive(Default)]
pub(super) struct Progress {
    pub(super) gathering: AtomicBool,
    pub(super) failed: AtomicBool,
    track_mowers: bool,
    track_goo: AtomicBool,
    defeated: AtomicU8,
    goals: Vec<(String, FieldId)>,
    confirmed: AtomicU8,
}

#[derive(Clone, Debug, PartialEq, Eq)]
struct RowSlot {
    top: usize,
    h: usize,
    goal: Option<Option<usize>>,
    candidate: Option<Option<usize>>,
}

#[derive(Clone, Debug)]
struct RowLayout {
    x: usize,
    w: usize,
    slots: Vec<RowSlot>,
}

impl RowLayout {
    fn matches(&self, bars: &[Bar]) -> bool {
        bars.len() == self.slots.len()
            && bars.first().is_some_and(|b| b.x == self.x && b.w == self.w)
            && bars
                .iter()
                .zip(&self.slots)
                .all(|(b, s)| b.top.abs_diff(s.top) <= 3 && b.h.abs_diff(s.h) <= 3)
    }

    fn all_confirmed(&self) -> bool {
        self.slots.iter().all(|s| s.goal.is_some())
    }
}

#[derive(Default)]
pub(super) struct Tracker {
    previous: u8,
    goo_candidate: Option<(Bar, Instant)>,
    goo_row: Option<Bar>,
    next_goo_probe: Option<Instant>,
    mower_reading: Option<u8>,
    previous_mowers: Option<u8>,
    verified_rows: Vec<Vec<u8>>,
    row_layout: Option<RowLayout>,
}

impl Progress {
    #[allow(dead_code)]
    pub(super) fn new(label: &str, preset: HivePreset) -> Self {
        Self::new_with_favorites(label, preset, crate::rbc::FavoriteFields::default())
    }

    pub(super) fn new_with_favorites(
        label: &str,
        preset: HivePreset,
        favorites: crate::rbc::FavoriteFields,
    ) -> Self {
        let goals: Vec<_> = label
            .split_whitespace()
            .filter_map(|token| {
                let field =
                    *crate::rbc::quest_label_to_fields_with_favorites(token, preset, favorites)
                        .first()?;
                Some((token.to_owned(), field))
            })
            .collect();
        if !(2..=3).contains(&goals.len()) {
            return Self::default();
        }
        Self {
            goals,
            ..Self::default()
        }
    }

    pub(super) fn track_r10(&mut self, label: &str, field: FieldId) {
        self.track_mowers();
        let token = match label {
            "red" | "blue" | "white" | "honey" => label,
            _ => "pollen",
        };
        self.goals.push((token.to_owned(), field));
    }

    pub(super) fn track_mowers(&mut self) {
        self.track_mowers = true;
    }

    pub(super) fn track_goo(&self) {
        self.track_goo.store(true, Ordering::Release);
    }

    pub(super) fn needs_goo(&self) -> bool {
        self.track_goo.load(Ordering::Acquire) && !self.goo_complete()
    }

    pub(super) fn only_goo_left(&self) -> bool {
        let fields = (1 << self.len()) - 1;
        fields != 0 && self.needs_goo() && self.confirmed.load(Ordering::Acquire) & fields == fields
    }

    pub(super) fn can_leave(&self, field: FieldId) -> bool {
        self.finished(field) && !self.only_goo_left()
    }

    pub(super) fn goo_complete(&self) -> bool {
        self.confirmed.load(Ordering::Acquire) & GOO != 0
    }

    pub(super) fn hunting_mowers(&self) -> bool {
        self.track_mowers && !self.mowers_complete()
    }

    pub(super) fn defeated(&self) -> u8 {
        self.defeated.load(Ordering::Acquire)
    }

    pub(super) fn mowers_complete(&self) -> bool {
        self.confirmed.load(Ordering::Acquire) & MOWERS != 0
    }

    pub(super) fn len(&self) -> usize {
        self.goals.len()
    }

    pub(super) fn remaining(&self, route: &[FieldId]) -> Vec<FieldId> {
        route
            .iter()
            .copied()
            .filter(|&field| !self.finished(field))
            .collect()
    }

    pub(super) fn finished(&self, field: FieldId) -> bool {
        let done = self.confirmed.load(Ordering::Acquire);
        let mut matched = false;
        for (i, (_, target)) in self.goals.iter().enumerate() {
            if field == *target {
                matched = true;
                if done & (1 << i) == 0 {
                    return false;
                }
            }
        }
        matched
    }

    pub(super) fn observe(
        &self,
        frame: Option<&CapturedImage>,
        ocr: Option<&WinOcr>,
        tracker: &mut Tracker,
        log: &LogFn,
    ) {
        if !self.track_mowers && !self.goo_complete() && tracker.goo_row.is_none() {
            if let (Some(img), Some(engine)) = (frame, ocr) {
                self.probe_goo(img, tracker, log, Instant::now(), |pixels, w, h| {
                    engine.recognize_bgra(pixels, w, h).ok().map(|r| r.text)
                });
            } else {
                tracker.goo_candidate = None;
            }
        }
        let done = self.confirmed.load(Ordering::Relaxed);
        if done.count_ones() as usize
            == self.len()
                + usize::from(self.track_mowers)
                + usize::from(self.track_goo.load(Ordering::Acquire))
        {
            return;
        }
        let current = match (frame, ocr) {
            (Some(img), Some(engine)) => self.read(img, tracker, |pixels, w, h| {
                engine.recognize_bgra(pixels, w, h).ok().map(|r| r.text)
            }),
            _ => 0,
        };
        self.record(current, tracker, log);
    }

    fn probe_goo(
        &self,
        img: &CapturedImage,
        tracker: &mut Tracker,
        log: &LogFn,
        now: Instant,
        mut ocr: impl FnMut(&[u8], u32, u32) -> Option<String>,
    ) {
        if tracker.next_goo_probe.is_some_and(|due| now < due) {
            return;
        }
        let previous = tracker.goo_candidate.take();
        tracker.next_goo_probe = Some(now + Duration::from_secs(2));
        let Some((_, _, _, top)) = find_header_bar(img) else {
            return;
        };
        let Some((_, bottom, _, _)) = find_quit_button(img, top) else {
            return;
        };
        for bar in tracker_bars(img) {
            if bar.top < top || bar.top + bar.h > bottom || bar.green == bar.w {
                continue;
            }
            let Some(text) = bar_text(img, bar, &mut ocr) else {
                continue;
            };
            if !pending_goo(&text) {
                continue;
            }
            if previous.is_some_and(|(old, seen)| {
                old.same_row(bar) && now > seen && now.duration_since(seen) < Duration::from_secs(1)
            }) {
                tracker.goo_row = Some(bar);
                if !self.track_goo.load(Ordering::Acquire) {
                    self.track_goo();
                    say(log, "INFO", "Quest tracker confirmed an extra Goo objective. Enabling gumdrops while gathering.");
                }
            } else {
                tracker.goo_candidate = Some((bar, now));
                tracker.next_goo_probe = None;
            }
            return;
        }
    }

    fn record(&self, current: u8, tracker: &mut Tracker, log: &LogFn) {
        let done = self.confirmed.load(Ordering::Relaxed);
        let reading = tracker.mower_reading.take();
        if let Some(n) = reading.filter(|n| Some(*n) == tracker.previous_mowers) {
            if n > self.defeated.fetch_max(n, Ordering::AcqRel) {
                say(
                    log,
                    "INFO",
                    format!("R10: quest tracker shows {n}/10 Cogmowers defeated."),
                );
            }
        }
        tracker.previous_mowers = reading;
        let new = current & tracker.previous & !done;
        tracker.previous = current;
        if new == 0 {
            return;
        }
        if new & MOWERS != 0 {
            say(
                log,
                "SUCCESS",
                "R10: Cogmower objective confirmed complete on the quest tracker.",
            );
        }
        if new & GOO != 0 {
            say(
                log,
                "SUCCESS",
                "Goo objective confirmed complete. Stopping gumdrops.",
            );
        }
        let mut count = (done & !(MOWERS | GOO)).count_ones();
        for (i, (token, field)) in self.goals.iter().enumerate() {
            if new & (1 << i) != 0 {
                count += 1;
                say(
                    log,
                    "SUCCESS",
                    format!(
                        "Objective {token} ({field:?}) complete ({count}/{}).",
                        self.len()
                    ),
                );
            }
        }
        self.confirmed.store(done | new, Ordering::Release);
    }

    fn read(
        &self,
        img: &CapturedImage,
        tracker: &mut Tracker,
        mut ocr: impl FnMut(&[u8], u32, u32) -> Option<String>,
    ) -> u8 {
        let width = img.width as usize;
        let mut mask = 0;
        if self.track_mowers {
            tracker.mower_reading = mower_bar(img, &mut ocr);
            if tracker.mower_reading == Some(10) {
                mask |= MOWERS;
            }
            if self.goals.is_empty() {
                return mask;
            }
        }
        let bars = tracker_bars(img);
        if let Some(row) = tracker.goo_row {
            if let Some(bar) = bars.iter().find(|b| row.same_row(**b)) {
                if bar.green == bar.w {
                    mask |= GOO;
                }
            } else {
                tracker.goo_row = None;
            }
        }
        let contiguous = !self.track_mowers
            && !self.goals.is_empty()
            && bars.len() >= self.len()
            && contiguous_bars(&bars);
        let mut cached_full = vec![false; bars.len()];
        if USE_ROW_POSITION_CACHE && contiguous {
            if tracker
                .row_layout
                .as_ref()
                .is_some_and(|l| !l.matches(&bars))
            {
                tracker.row_layout = None;
            }
            if bars.iter().all(|b| b.green < b.w)
                && !tracker
                    .row_layout
                    .as_ref()
                    .is_some_and(RowLayout::all_confirmed)
            {
                self.learn_row_layout(img, &bars, tracker, &mut ocr);
                return mask;
            }
            if let Some(layout) = tracker.row_layout.as_ref() {
                for (idx, (bar, slot)) in bars.iter().zip(&layout.slots).enumerate() {
                    if bar.green == bar.w {
                        if let Some(Some(goal_idx)) = slot.goal {
                            if self.confirmed.load(Ordering::Relaxed) & (1 << goal_idx) == 0 {
                                mask |= 1 << goal_idx;
                            }
                            cached_full[idx] = true;
                        }
                    }
                }
            }
        }
        let mut unreadable = Vec::new();
        for (
            idx,
            &Bar {
                x,
                top: y,
                w,
                h,
                green,
            },
        ) in bars.iter().enumerate()
        {
            if green != w || cached_full[idx] {
                continue;
            }
            let stride = w + 8;
            let mut buf = vec![255; stride * (h + 8) * 4];
            for dy in 0..h {
                let src = ((y + dy) * width + x) * 4;
                let dst = ((dy + 4) * stride + 4) * 4;
                for (p, out) in img.bgra[src..src + w * 4]
                    .chunks_exact(4)
                    .zip(buf[dst..dst + w * 4].chunks_exact_mut(4))
                {
                    out[..3].fill(p[1]);
                }
            }
            if tracker.verified_rows.contains(&buf) {
                continue;
            }
            let sw = stride as u32;
            let sh = (h + 8) as u32;
            let mut lost_name = false;
            let matched_idx = [2, 3].into_iter().find_map(|scale| {
                let (mut pixels, width, height) = upscale_bgra(&buf, sw, sh, scale);
                if scale == 3 {
                    for px in pixels.chunks_exact_mut(4) {
                        let v = u16::from(px[1].saturating_sub(30)) * 255 / 190;
                        px[..3].fill(v.min(255) as u8);
                    }
                }
                let text = ocr(&pixels, width, height)?;
                let complete = text.split(|c: char| !c.is_ascii_alphabetic()).any(|s| {
                    matches!(
                        s.to_ascii_lowercase().as_str(),
                        "complete" | "completed" | "cornplete"
                    )
                });
                if !complete {
                    return None;
                }
                if self.track_goo.load(Ordering::Acquire) {
                    let lower = text.to_ascii_lowercase();
                    if lower.contains("goo") || lower.contains("g00") {
                        mask |= GOO;
                        if !lower.contains("field") {
                            return None;
                        }
                    }
                }
                let tokens = objective_tokens(&text);
                if self.track_mowers
                    && self.goals.first().is_some_and(|(name, _)| {
                        matches!(name.as_str(), "pollen" | "honey")
                            && text.to_ascii_lowercase().contains(name.as_str())
                    })
                {
                    return Some(0);
                }
                lost_name |= tokens.is_empty();
                let [token] = tokens.as_slice() else {
                    return None;
                };
                if *token == "blue" && self.goals.iter().any(|(name, _)| name == "bff") {
                    let lower = text.to_ascii_lowercase();
                    if lower
                        .split_once("blue")
                        .is_some_and(|(_, rest)| rest.contains("field"))
                    {
                        lost_name = true;
                        return None;
                    }
                }
                self.goals.iter().position(|(name, _)| name == token)
            });
            if let Some(i) = matched_idx {
                mask |= 1 << i;
                if tracker.previous & (1 << i) != 0 && tracker.verified_rows.len() < self.len() {
                    tracker.verified_rows.push(buf);
                }
            } else if lost_name {
                unreadable.push(buf);
            }
        }
        if !unreadable.is_empty() && contiguous {
            let mut pending = 0u8;
            let known = self.confirmed.load(Ordering::Relaxed) | mask;
            for &bar in bars.iter().filter(|b| b.green < b.w) {
                let Some(text) = bar_text(img, bar, &mut ocr) else {
                    return mask;
                };
                let lower = text.to_ascii_lowercase();
                if lower.contains("complete") {
                    return mask;
                }
                let tokens = objective_tokens(&text);
                if tokens.is_empty() && bars.len() > self.len() && is_non_field_objective(&lower) {
                    continue;
                }
                let [name] = tokens.as_slice() else {
                    return mask;
                };
                let Some(i) = self.goals.iter().position(|(t, _)| t == name) else {
                    return mask;
                };
                if (pending | known) & (1 << i) != 0 {
                    return mask;
                }
                pending |= 1 << i;
            }
            let inferred = ((1 << self.len()) - 1) & !(pending | known);
            let inferred_count = inferred.count_ones() as usize;
            let matches_unreadable = if bars.len() == self.len() {
                inferred_count == unreadable.len()
            } else {
                inferred_count > 0 && inferred_count <= unreadable.len()
            };
            if pending != 0 && matches_unreadable {
                mask |= inferred;
                if tracker.previous & inferred == inferred {
                    tracker.verified_rows.extend(unreadable);
                }
            }
        }
        mask
    }

    fn learn_row_layout(
        &self,
        img: &CapturedImage,
        bars: &[Bar],
        tracker: &mut Tracker,
        ocr: &mut impl FnMut(&[u8], u32, u32) -> Option<String>,
    ) {
        let layout = tracker.row_layout.get_or_insert_with(|| RowLayout {
            x: bars[0].x,
            w: bars[0].w,
            slots: bars
                .iter()
                .map(|b| RowSlot {
                    top: b.top,
                    h: b.h,
                    goal: None,
                    candidate: None,
                })
                .collect(),
        });
        let mut used_goals = 0u8;
        for slot in &layout.slots {
            if let Some(Some(i)) = slot.goal {
                used_goals |= 1 << i;
            }
        }
        for (bar, slot) in bars.iter().zip(&mut layout.slots) {
            if slot.goal.is_some() {
                continue;
            }
            let Some(text) = bar_text(img, *bar, ocr) else {
                slot.candidate = None;
                continue;
            };
            let lower = text.to_ascii_lowercase();
            if lower.contains("complete") {
                slot.candidate = None;
                continue;
            }
            let tokens = objective_tokens(&text);
            let reading = match tokens.as_slice() {
                [name] => {
                    let Some(i) = self.goals.iter().position(|(t, _)| t == name) else {
                        slot.candidate = None;
                        continue;
                    };
                    if used_goals & (1 << i) != 0 {
                        slot.candidate = None;
                        continue;
                    }
                    Some(i)
                }
                [] if bars.len() > self.len() && is_non_field_objective(&lower) => None,
                _ => {
                    slot.candidate = None;
                    continue;
                }
            };
            if slot.candidate == Some(reading) {
                slot.goal = Some(reading);
                if let Some(i) = reading {
                    used_goals |= 1 << i;
                }
            } else {
                slot.candidate = Some(reading);
            }
        }
    }
}

fn contiguous_bars(bars: &[Bar]) -> bool {
    bars.windows(2).all(|pair| {
        let [a, b] = [pair[0], pair[1]];
        a.x == b.x && a.w == b.w && a.h.abs_diff(b.h) <= 2 && b.top - (a.top + a.h) <= a.h / 2
    })
}

fn is_non_field_objective(lower: &str) -> bool {
    !lower.contains("field")
        && [
            "goo", "g00", "cogmower", "coqmower", "token", "ability", "honey",
        ]
        .iter()
        .any(|kw| lower.contains(kw))
}

#[derive(Clone, Copy, Debug)]
struct Bar {
    x: usize,
    top: usize,
    w: usize,
    h: usize,
    green: usize,
}

impl Bar {
    fn same_row(self, other: Self) -> bool {
        self.x.abs_diff(other.x) <= 3
            && self.w.abs_diff(other.w) <= 3
            && self.top.abs_diff(other.top) <= 3
            && self.h.abs_diff(other.h) <= 3
    }
}

fn pending_goo(text: &str) -> bool {
    let lower = text.to_ascii_lowercase();
    let mut collect = false;
    let mut goo = false;
    for word in lower.split(|c: char| !c.is_ascii_alphanumeric()) {
        match word {
            "collect" | "cotlect" | "cottect" => collect = true,
            "goo" | "g00" | "go0" | "g0o" => goo = true,
            "complete" | "completed" | "cornplete" => return false,
            _ => {}
        }
    }
    collect && goo
}

fn is_header_green(p: &[u8]) -> bool {
    p[2].abs_diff(74) <= 20 && p[1].abs_diff(214) <= 18 && p[0].abs_diff(83) <= 18
}

pub(super) fn find_header_bar(img: &CapturedImage) -> Option<(usize, usize, usize, usize)> {
    let width = img.width as usize;
    let height = img.height as usize;
    let min_w = (width / 4).max(90).min(width);
    let mut y = 0;
    while y < height {
        let row = &img.bgra[y * width * 4..(y + 1) * width * 4];
        let mut rx = width;
        while rx > 0 && !is_header_green(&row[(rx - 1) * 4..rx * 4]) {
            rx -= 1;
        }
        if width - rx > width / 12 || rx < min_w {
            y += 1;
            continue;
        }
        let mut lx = rx;
        while lx > 0 {
            let p = &row[(lx - 1) * 4..lx * 4];
            if is_header_green(p) {
                lx -= 1;
            } else {
                break;
            }
        }
        let span = rx - lx;
        if span < min_w {
            y += 1;
            continue;
        }
        let top = y;
        if y + 1 < height {
            let inner = &img.bgra[(y + 1) * width * 4..(y + 2) * width * 4];
            let mut irx = width;
            while irx > 0 && !is_header_green(&inner[(irx - 1) * 4..irx * 4]) {
                irx -= 1;
            }
            if width - irx <= width / 12 {
                let mut ilx = irx;
                while ilx > 0 && is_header_green(&inner[(ilx - 1) * 4..ilx * 4]) {
                    ilx -= 1;
                }
                if irx.saturating_sub(ilx) > span {
                    lx = ilx;
                    rx = irx;
                }
            }
        }
        let span = rx - lx;
        let mut bottom = top + 1;
        let edge_w = (span / 10).max(8).min(24);
        while bottom < height {
            let next = &img.bgra[bottom * width * 4..(bottom + 1) * width * 4];
            let left_hits = next[lx * 4..(lx + edge_w) * 4]
                .chunks_exact(4)
                .filter(|p| is_header_green(p))
                .count();
            let right_hits = next[(rx - edge_w) * 4..rx * 4]
                .chunks_exact(4)
                .filter(|p| is_header_green(p))
                .count();
            if left_hits * 2 >= edge_w && right_hits * 2 >= edge_w {
                bottom += 1;
            } else {
                break;
            }
        }
        let bh = bottom - top;
        if (14..=80).contains(&bh) {
            return Some((lx, top, rx, bottom));
        }
        y = bottom;
    }
    None
}

pub(super) fn find_quit_button(
    img: &CapturedImage,
    min_y: usize,
) -> Option<(usize, usize, usize, usize)> {
    let width = img.width as usize;
    let height = img.height as usize;
    let is_quit =
        |p: &[u8]| p[2].abs_diff(230) <= 16 && p[1].abs_diff(66) <= 16 && p[0].abs_diff(44) <= 16;
    let mut y = min_y;
    while y < height {
        let row = &img.bgra[y * width * 4..(y + 1) * width * 4];
        let start_col = width / 2;
        let mut run = 0usize;
        let mut run_start = 0usize;
        let mut found: Option<(usize, usize)> = None;
        for (idx, p) in row[start_col * 4..].chunks_exact(4).enumerate() {
            let x = start_col + idx;
            if is_quit(p) {
                if run == 0 {
                    run_start = x;
                }
                run += 1;
                if run >= 20 {
                    found = Some((run_start, x + 1));
                }
            } else {
                if found.is_some() {
                    break;
                }
                run = 0;
            }
        }
        let Some((mut lx, mut rx)) = found else {
            y += 1;
            continue;
        };
        let top = y;
        if top + 2 < height {
            let inner = &img.bgra[(top + 2) * width * 4..(top + 3) * width * 4];
            while lx > start_col && is_quit(&inner[(lx - 1) * 4..lx * 4]) {
                lx -= 1;
            }
            while rx < width && is_quit(&inner[rx * 4..(rx + 1) * 4]) {
                rx += 1;
            }
        }
        let edge_w = ((rx - lx) / 6).max(6).min(14);
        let mut bottom = top + 1;
        while bottom < height {
            let next = &img.bgra[bottom * width * 4..(bottom + 1) * width * 4];
            let left_hits = next[lx * 4..(lx + edge_w) * 4]
                .chunks_exact(4)
                .filter(|p| is_quit(p))
                .count();
            let right_hits = next[(rx - edge_w) * 4..rx * 4]
                .chunks_exact(4)
                .filter(|p| is_quit(p))
                .count();
            let total_hits = next[lx * 4..rx * 4]
                .chunks_exact(4)
                .filter(|p| is_quit(p))
                .count();
            if total_hits * 3 >= (rx - lx) || (left_hits * 2 >= edge_w && right_hits * 2 >= edge_w)
            {
                bottom += 1;
            } else {
                break;
            }
        }
        let bh = bottom - top;
        if (8..=70).contains(&bh) {
            return Some((lx, top, rx, bottom));
        }
        y = bottom;
    }
    None
}

fn find_panel_bottom(
    img: &CapturedImage,
    left: usize,
    qx0: usize,
    qtop: usize,
    qbot: usize,
) -> Option<usize> {
    let width = img.width as usize;
    let height = img.height as usize;
    let x0 = (left + 4).min(width);
    let x1 = qx0.saturating_sub(8).min(width);
    if x1 <= x0 + 24 {
        return None;
    }
    let qh = qbot.saturating_sub(qtop);
    let y_start = (qtop + (qh * 2) / 3).max(1);
    let y_end = (qbot + (qh / 4).max(4)).min(height);
    let cols = x1 - x0;
    let mut best: Option<(usize, f32)> = None;
    for y in y_start..y_end {
        let prev = &img.bgra[(y - 1) * width * 4..y * width * 4];
        let curr = &img.bgra[y * width * 4..(y + 1) * width * 4];
        let mut diff_sum = 0u64;
        let mut luma_delta = 0i64;
        for x in x0..x1 {
            let p = &prev[x * 4..x * 4 + 3];
            let c = &curr[x * 4..x * 4 + 3];
            diff_sum += (p[0].abs_diff(c[0]) as u64)
                + (p[1].abs_diff(c[1]) as u64)
                + (p[2].abs_diff(c[2]) as u64);
            let pl = p[0] as i64 + p[1] as i64 + p[2] as i64;
            let cl = c[0] as i64 + c[1] as i64 + c[2] as i64;
            luma_delta += cl - pl;
        }
        let mean_diff = diff_sum as f32 / (cols * 3) as f32;
        if luma_delta > 0 && mean_diff >= 22.0 {
            if best.is_none_or(|(_, b)| mean_diff > b) {
                best = Some((y, mean_diff));
            }
        }
    }
    best.map(|(y, _)| y)
}

pub(super) fn tracker_bounds(img: &CapturedImage) -> Option<(u32, u32, u32, u32)> {
    let width = img.width as usize;
    let height = img.height as usize;
    if width < 64 || height < 64 {
        return None;
    }
    let header = find_header_bar(img);
    let quit = find_quit_button(img, header.map(|(_, _, _, hb)| hb).unwrap_or(0));

    if let (Some((hx0, htop, hx1, _)), Some((qx0, qtop, _, qbot))) = (header, quit) {
        let top = htop.saturating_sub(1);
        let left = hx0.saturating_sub(1);
        let right = if width - hx1 <= 8 {
            width
        } else {
            hx1.saturating_add(1)
        };
        let bottom = find_panel_bottom(img, left, qx0, qtop, qbot)
            .unwrap_or_else(|| qbot.saturating_sub(2))
            .min(height);
        if bottom > top + 40 && right > left + 60 && bottom - top <= height * 3 / 4 {
            return Some((
                left as u32,
                top as u32,
                (right - left) as u32,
                (bottom - top) as u32,
            ));
        }
    }

    let bars = tracker_bars(img);

    if let Some((hx0, htop, hx1, hbot)) = header {
        let hh = hbot - htop;
        let max_bottom = (hbot + hh * 5).min(height);
        let panel_bars: Vec<Bar> = bars
            .into_iter()
            .filter(|b| b.top >= hbot && b.top + b.h <= max_bottom && b.x + b.w >= hx0)
            .collect();
        let bottom = panel_bars
            .iter()
            .map(|b| b.top + b.h)
            .max()
            .map(|y| (y + hh).min(height))
            .unwrap_or((hbot + hh * 4).min(height));
        let left = hx0.saturating_sub(1);
        let right = if width - hx1 <= 8 {
            width
        } else {
            hx1.saturating_add(1)
        };
        let top = htop.saturating_sub(1);
        return Some((
            left as u32,
            top as u32,
            (right - left) as u32,
            (bottom - top) as u32,
        ));
    }

    if let Some((qx0, qtop, qx1, qbot)) = quit {
        let qh = (qbot - qtop).max(16);
        let min_top = qtop.saturating_sub(qh * 9);
        let mut above: Vec<Bar> = bars
            .iter()
            .copied()
            .filter(|b| b.top >= min_top && b.top + b.h <= qtop + 4)
            .collect();
        above.sort_by_key(|b| b.top);
        let top = above
            .first()
            .map(|b| b.top.saturating_sub(qh * 3))
            .unwrap_or_else(|| qtop.saturating_sub(qh * 8));
        let bar_min_x = above.iter().map(|b| b.x).min().unwrap_or(qx0);
        let left = bar_min_x.min(qx0).saturating_sub(qh / 2);
        let right = qx1.saturating_add(qh).min(width);
        let bottom = find_panel_bottom(img, left, qx0, qtop, qbot)
            .unwrap_or_else(|| qbot.saturating_sub(2))
            .min(height);
        if right > left + 60 && bottom > top + 40 {
            return Some((
                left as u32,
                top as u32,
                (right - left) as u32,
                (bottom - top) as u32,
            ));
        }
    }

    if bars.is_empty() {
        return None;
    }
    let mut sorted = bars;
    sorted.sort_by_key(|b| b.top);
    let mut clusters: Vec<Vec<Bar>> = Vec::new();
    for bar in sorted {
        let join = clusters.last().is_some_and(|c| {
            let last = c[c.len() - 1];
            let max_gap = last.h.max(12) * 2 + last.h.max(12) / 2;
            bar.top.saturating_sub(last.top + last.h) <= max_gap
        });
        if join {
            clusters.last_mut().unwrap().push(bar);
        } else {
            clusters.push(vec![bar]);
        }
    }
    let target_y = height / 2;
    let selected = clusters.into_iter().max_by_key(|c| {
        let mid = (c[0].top + c[c.len() - 1].top + c[c.len() - 1].h) / 2;
        (c.len(), usize::MAX - mid.abs_diff(target_y))
    })?;
    let avg_h = (selected.iter().map(|b| b.h).sum::<usize>() / selected.len()).max(12);
    let left = selected
        .iter()
        .map(|b| b.x)
        .min()?
        .saturating_sub(avg_h / 2);
    let right = selected
        .iter()
        .map(|b| b.x + b.w)
        .max()?
        .saturating_add(avg_h / 2)
        .min(width);
    let top = selected[0].top.saturating_sub(avg_h * 3);
    let bottom =
        (selected[selected.len() - 1].top + selected[selected.len() - 1].h + avg_h * 2).min(height);
    if right <= left + 10 || bottom <= top + 10 {
        return None;
    }
    Some((
        left as u32,
        top as u32,
        (right - left) as u32,
        (bottom - top) as u32,
    ))
}

fn tracker_bars(img: &CapturedImage) -> Vec<Bar> {
    let mut bars = Vec::new();
    let width = img.width as usize;
    let height = img.height as usize;
    let color = |p: &[u8]| {
        let near =
            |b, g, r| p[0].abs_diff(b) <= 8 && p[1].abs_diff(g) <= 8 && p[2].abs_diff(r) <= 8;
        if near(96, 255, 110) || near(104, 255, 127) {
            1
        } else if near(85, 108, 244) || near(89, 110, 235) {
            2
        } else {
            0
        }
    };
    let row = |y: usize| &img.bgra[y * width * 4..(y + 1) * width * 4];
    let mut y = 0;
    while y < height {
        let top = y;
        y += 1;
        let pixels = row(top);
        let Some(right) = pixels
            .chunks_exact(4)
            .rposition(|p| color(p) != 0)
            .map(|x| x + 1)
        else {
            continue;
        };
        if width - right > width / 6 {
            continue;
        }
        let mut x = right;
        while x > 0 && color(&pixels[(x - 1) * 4..]) == 2 {
            x -= 1;
        }
        let boundary = x;
        while x > 0 && color(&pixels[(x - 1) * 4..]) == 1 {
            x -= 1;
        }
        let w = right - x;
        if w < 80 || x < width / 3 {
            continue;
        }
        while y < height
            && row(y)[x * 4..right * 4]
                .chunks_exact(4)
                .filter(|p| color(p) != 0)
                .take(12)
                .count()
                >= 12
        {
            y += 1;
        }
        let h = y - top;
        if (10..=100).contains(&h) {
            bars.push(Bar {
                x,
                top,
                w,
                h,
                green: boundary - x,
            });
        }
    }
    bars
}

fn bar_text(
    img: &CapturedImage,
    Bar { x, top, w, h, .. }: Bar,
    ocr: &mut impl FnMut(&[u8], u32, u32) -> Option<String>,
) -> Option<String> {
    let width = img.width as usize;
    let row = |y: usize| &img.bgra[y * width * 4..(y + 1) * width * 4];
    let stride = w + 8;
    let mut buf = vec![255; stride * (h + 8) * 4];
    for dy in 0..h {
        let start = ((dy + 4) * stride + 4) * 4;
        for (p, out) in row(top + dy)[x * 4..(x + w) * 4]
            .chunks_exact(4)
            .zip(buf[start..start + w * 4].chunks_exact_mut(4))
        {
            let v = p[1].max(p[2]).saturating_sub(30) as u16;
            out[..3].fill((v * 255 / 190).min(255) as u8);
        }
    }
    let (pixels, sw, sh) = upscale_bgra(&buf, stride as u32, (h + 8) as u32, 3);
    ocr(&pixels, sw, sh)
}

fn mower_bar(
    img: &CapturedImage,
    ocr: &mut impl FnMut(&[u8], u32, u32) -> Option<String>,
) -> Option<u8> {
    for bar @ Bar { green, w, .. } in tracker_bars(img) {
        let fraction = green as f32 * 10.0 / w as f32;
        let kills = fraction.round() as u8;
        if (fraction - kills as f32).abs() > 0.13 || (kills == 10 && green != w) {
            continue;
        }
        let Some(text) = bar_text(img, bar, ocr) else {
            continue;
        };
        let text = text.to_ascii_lowercase();
        let letters: String = text.chars().filter(char::is_ascii_alphabetic).collect();
        if !(letters.contains("cogmower") || letters.contains("coqmower"))
            || letters.contains("golden")
        {
            continue;
        }
        let complete = text
            .split(|c: char| !c.is_ascii_alphabetic())
            .any(|s| matches!(s, "complete" | "completed" | "cornplete"));
        if (kills == 10) == complete {
            return Some(kills);
        }
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn tiny_completed_field_is_identified_from_both_unfinished_rows() {
        let p = Progress::new("pump dand pinap", HivePreset::Red);
        let mut tracker = Tracker::default();
        for (last, expected) in [
            ("Pineapple Patch", 0),
            ("Unknown Field", 0),
            ("Pumpkin Patch", 2),
            ("Pumpkin Patch", 2),
        ] {
            let mut labels = [
                "Collect 4,000,000 Pollen Oudelicn Field. Complete!",
                "Collect from Ündelion Field. Compete!",
                "Collect 4,800,000 Pollen from the Pineapple Patch.",
                last,
            ]
            .into_iter();
            let mask = p.read(&panel(&[192, 0, 191]), &mut tracker, |_, _, _| {
                labels.next().map(String::from)
            });
            assert_eq!(mask, expected);
            p.record(mask, &mut tracker, &logger());
        }
        assert!(p.finished(FieldId::Dandelion));
        assert!(!p.finished(FieldId::Pineapple));
        assert!(!p.finished(FieldId::Pumpkin));
        assert_eq!(
            p.read(&panel(&[192, 0, 191]), &mut tracker, |_, _, _| {
                panic!("confirmed row should be cached")
            }),
            0
        );
    }

    fn logger() -> LogFn {
        std::sync::Arc::new(|_, _| {})
    }

    fn panel(rows: &[usize]) -> CapturedImage {
        let width = 384;
        let mut bgra = vec![0; width * 180 * 4];
        for (i, &green) in rows.iter().enumerate() {
            for y in 20 + i * 32..47 + i * 32 {
                for x in 0..192 {
                    let offset = (y * width + 180 + x) * 4;
                    let color = if x < green {
                        [96, 255, 110, 255]
                    } else {
                        [85, 108, 244, 255]
                    };
                    bgra[offset..offset + 4].copy_from_slice(&color);
                }
            }
        }
        CapturedImage {
            bgra,
            width: width as u32,
            height: 180,
        }
    }

    fn live_panel(rows: &[usize]) -> CapturedImage {
        let mut img = panel(rows);
        for y in 0..16 {
            for x in 164..384 {
                let i = (384 * y + x) * 4;
                img.bgra[i..i + 4].copy_from_slice(&[83, 214, 74, 255]);
            }
        }
        for y in 131..149 {
            for x in 295..361 {
                let i = (384 * y + x) * 4;
                img.bgra[i..i + 4].copy_from_slice(&[44, 66, 230, 255]);
            }
        }
        img
    }

    #[test]
    fn missed_goo_is_recovered_mid_sweep_and_stops_on_two_green_bars() {
        let p = Progress::new("sunf pinap", HivePreset::Red);
        let mut tracker = Tracker::default();
        let start = Instant::now();
        let frame = live_panel(&[2, 8, 0]);
        for (ms, expected) in [(0, false), (250, true)] {
            p.probe_goo(
                &frame,
                &mut tracker,
                &logger(),
                start + Duration::from_millis(ms),
                |_, _, _| Some("Collect 6,400,000 Goo.".into()),
            );
            assert_eq!(p.needs_goo(), expected);
        }
        assert!(!p.only_goo_left());
        for _ in 0..2 {
            p.record(1, &mut tracker, &logger());
        }
        assert!(p.can_leave(FieldId::Sunflower));
        for _ in 0..2 {
            p.record(3, &mut tracker, &logger());
        }
        assert!(p.only_goo_left());
        assert!(!p.can_leave(FieldId::Pineapple));
        for pending in [true, false] {
            let mask = p.read(&live_panel(&[192, 192, 192]), &mut tracker, |_, _, _| None);
            p.record(mask, &mut tracker, &logger());
            assert_eq!(p.needs_goo(), pending);
        }
        assert!(p.can_leave(FieldId::Pineapple));
        assert!(p.goo_complete());
    }

    #[test]
    fn gumdrops_require_an_active_goo_row_on_two_fresh_panels() {
        for label in [
            "Collect 600,000 Pollen.",
            "Collect 600.",
            "Good",
            "Goo",
            "Collect Goo Complete!",
        ] {
            assert!(!pending_goo(label));
        }
        assert!(pending_goo("Collect 6,400,000 G00."));
        let p = Progress::default();
        let mut tracker = Tracker::default();
        let t = Instant::now();
        for (sec, frame) in [(0, panel(&[1])), (2, live_panel(&[192]))] {
            p.probe_goo(
                &frame,
                &mut tracker,
                &logger(),
                t + Duration::from_secs(sec),
                |_, _, _| panic!("unanchored or complete rows must not start gumdrops"),
            );
        }
        for ms in [4000, 4000, 5500] {
            p.probe_goo(
                &live_panel(&[1]),
                &mut tracker,
                &logger(),
                t + Duration::from_millis(ms),
                |_, _, _| Some("Collect Goo".into()),
            );
            assert!(!p.needs_goo());
        }
        p.observe(None, None, &mut tracker, &logger());
        p.probe_goo(
            &live_panel(&[1]),
            &mut tracker,
            &logger(),
            t + Duration::from_millis(5750),
            |_, _, _| Some("Collect Goo".into()),
        );
        assert!(!p.needs_goo());
    }

    #[test]
    fn goo_objective_confirms_after_two_completed_reads() {
        let p = Progress::new("rose pine", HivePreset::Red);
        p.track_goo();
        let mut tracker = Tracker::default();
        let logger = logger();
        let frame = panel(&[192, 0]);
        let s0 = p.read(&frame, &mut tracker, |_, _, _| {
            Some("Collect 5,000 Goo".into())
        });
        p.record(s0, &mut tracker, &logger);
        assert!(!p.goo_complete());
        let s1 = p.read(&frame, &mut tracker, |_, _, _| {
            Some("Collect 5,000 Goo Complete!".into())
        });
        p.record(s1, &mut tracker, &logger);
        assert!(!p.goo_complete());
        let s2 = p.read(&frame, &mut tracker, |_, _, _| {
            Some("Collect 5,000 G00 Complete!".into())
        });
        p.record(s2, &mut tracker, &logger);
        assert!(p.goo_complete());
        assert!(!p.finished(FieldId::Rose));
    }

    #[test]
    fn r10_gathering_and_kills_are_independent() {
        for label in ["red", "pollen", "honey"] {
            let mut p = Progress::default();
            p.track_r10(label, FieldId::Rose);
            let mut tracker = Tracker::default();
            for expected in [false, true] {
                let seen = p.read(&panel(&[192, 0]), &mut tracker, |_, _, _| {
                    Some(format!(
                        "Collect {label} {} Complete!",
                        if label == "red" { "Pollen" } else { "" }
                    ))
                });
                p.record(seen, &mut tracker, &logger());
                assert_eq!(p.finished(FieldId::Rose), expected);
                assert!(p.hunting_mowers());
            }
        }
    }

    #[test]
    fn only_a_full_bar_and_a_matching_completion_label_count() {
        let p = Progress::new("blue red", HivePreset::Red);
        let mut tracker = Tracker::default();
        for row in [0, 20, 110, 191] {
            assert_eq!(
                p.read(&panel(&[row]), &mut tracker, |_, _, _| panic!(
                    "OCR on partial bar"
                )),
                0
            );
        }
        for text in [
            "Collect 40,000 Red Pollen",
            "Blue Flower Field Complete!",
            "Complete!",
            "White Pollen Complete!",
            "Red Pollen Incomplete",
        ] {
            assert_eq!(
                p.read(&panel(&[192, 0]), &mut tracker, |_, _, _| Some(text.into())),
                0
            );
        }
        let image = panel(&[192, 0]);
        for confirmed in [false, true] {
            let seen = p.read(&image, &mut tracker, |_, _, _| {
                Some("Collect 40,000 Red Pollen. Complete!".into())
            });
            p.record(seen, &mut tracker, &logger());
            assert_eq!(p.finished(FieldId::Rose), confirmed);
            assert!(!p.finished(FieldId::PineTree));
        }
        assert_eq!(
            p.read(&image, &mut tracker, |_, _, _| panic!("unnecessary OCR")),
            0
        );
    }

    #[test]
    fn blue_flower_ocr_misread_needs_a_known_pending_row_and_two_frames() {
        let p = Progress::new("pinap bff", HivePreset::Red);
        let mut tracker = Tracker::default();
        for (pending, expected, finished) in [
            ("Unknown Field", 0, false),
            ("Pineapple Patch", 2, false),
            ("Pineapple Patch", 2, true),
        ] {
            let mut labels = [
                "COIIect 4,800'000 Pollen ircrn it'* Blue Flowy Field. Complete!",
                "Collect 4.80ü.0üü Pollen from the Blue Field. Compete!",
                pending,
            ]
            .into_iter();
            let mask = p.read(&panel(&[192, 0]), &mut tracker, |_, _, _| {
                labels.next().map(String::from)
            });
            assert_eq!(mask, expected);
            p.record(mask, &mut tracker, &logger());
            assert_eq!(p.finished(FieldId::BlueFlower), finished);
            assert!(!p.finished(FieldId::Pineapple));
        }
    }

    #[test]
    fn generic_blue_pollen_is_distinct_from_blue_flower() {
        let p = Progress::new("blue bff", HivePreset::Red);
        for (text, expected) in [
            ("Collect Blue Pollen. Complete!", 1),
            ("Collect Pollen from Blue Flowy Field. Complete!", 0),
            ("Collect Pollen from Blue Flower Field. Complete!", 2),
        ] {
            assert_eq!(
                p.read(&panel(&[192]), &mut Tracker::default(), |_, _, _| {
                    Some(text.into())
                }),
                expected
            );
        }
    }

    #[test]
    fn pineapple_patch_completion_leaves_pine_tree_active() {
        let p = Progress::new("pinap pine", HivePreset::Red);
        let mut tracker = Tracker::default();
        let image = panel(&[192, 0]);
        for confirmed in [false, true] {
            let mask = p.read(&image, &mut tracker, |_, w, h| {
                Some(
                    match (w, h) {
                        (400, 70) => "COIIect 1600000 Pollen from the Pineapple Patch Complete!",
                        (600, 105) => "Collect 1800000 Pollen from Fireapple Paich Compete!",
                        _ => panic!("unexpected OCR size"),
                    }
                    .into(),
                )
            });
            assert_eq!(mask, 1);
            p.record(mask, &mut tracker, &logger());
            assert_eq!(p.finished(FieldId::Pineapple), confirmed);
            assert!(!p.finished(FieldId::PineTree));
        }
        let route = [FieldId::Pineapple, FieldId::PineTree];
        assert_eq!(p.remaining(&route), [FieldId::PineTree]);
    }

    #[test]
    fn retries_the_same_row_without_combining_fragments_or_counting_one_frame_twice() {
        let p = Progress::new("pinap pine", HivePreset::Blue);
        let mut tracker = Tracker::default();
        let image = panel(&[192, 0]);
        let mask = p.read(&image, &mut tracker, |_, w, _| {
            Some(
                if w == 400 {
                    "Pineapple Patch"
                } else {
                    "Complete!"
                }
                .into(),
            )
        });
        assert_eq!(mask, 0);
        let mask = p.read(&image, &mut tracker, |_, w, _| {
            Some(
                if w == 400 {
                    "Compete!"
                } else {
                    "Pine Tree Forest Complete!"
                }
                .into(),
            )
        });
        assert_eq!(mask, 2);
        p.record(mask, &mut tracker, &logger());
        assert!(!p.finished(FieldId::PineTree));
    }

    #[test]
    fn mower_progress_needs_two_matching_named_bars_and_never_reuses_a_missing_frame() {
        let mut p = Progress::default();
        p.track_mowers();
        let mut tracker = Tracker::default();
        let text = "Defeat IO Coqmowers around the map.";
        for (green, expected) in [
            (58, 0),
            (0, 0),
            (58, 0),
            (58, 3),
            (77, 3),
            (115, 3),
            (115, 6),
            (58, 6),
            (58, 6),
        ] {
            let frame = panel(&[96, green]);
            let mut rows = ["Collect Red Pollen.", text].into_iter();
            let mask = p.read(&frame, &mut tracker, |_, _, _| {
                rows.next().map(String::from)
            });
            p.record(mask, &mut tracker, &logger());
            assert_eq!(p.defeated(), expected);
            assert!(!p.mowers_complete());
        }
        assert_eq!(
            mower_bar(&panel(&[105]), &mut |_, _, _| Some(text.into())),
            None
        );
        assert_eq!(
            mower_bar(&panel(&[191]), &mut |_, _, _| Some(
                "Cogmowers Complete!".into()
            )),
            None
        );
    }

    #[test]
    fn only_a_full_cogmower_objective_on_two_consecutive_frames_ends_the_hunt() {
        let mut progress = Progress::default();
        progress.track_mowers();
        let mut tracker = Tracker::default();
        let goal = "Defeat 10 Cogmowers. Complete!";
        for (width, text, expect) in [
            (191, goal, false),
            (192, "Collect Red Pollen. Complete!", false),
            (192, "Defeat the Golden Cogmower. Complete!", false),
            (192, "Defeat 10 Cogmowers. 8/10", false),
            (192, goal, false),
            (192, "Complete!", false),
            (192, goal, false),
            (192, "Defeat 10 Cog Mowers. Complete!", true),
        ] {
            let mask = progress.read(&panel(&[width]), &mut tracker, |_, _, _| Some(text.into()));
            progress.record(mask, &mut tracker, &logger());
            assert_eq!(progress.mowers_complete(), expect);
            assert!(!progress.finished(FieldId::Rose));
        }
    }

    #[test]
    fn unfinished_fields_and_followers_wait_for_confirmed_progress() {
        use FieldId::{PineTree, Pineapple};
        let multi = Progress::new("pinap pine", HivePreset::Blue);
        let single = Progress::new("pinap", HivePreset::Blue);
        let mut tracker = Tracker::default();
        let log = logger();
        let route = [Pineapple, PineTree];
        for tick in 0..1200 {
            multi.record(u8::from(tick % 19 == 0), &mut tracker, &log);
            assert_eq!(field_signal(&multi, Pineapple, false), None);
            assert_eq!(field_signal(&single, Pineapple, false), None);
            assert_eq!(multi.remaining(&route), route);
        }
        assert_eq!(
            field_signal(&multi, Pineapple, true),
            Some(SweepOutcome::InactiveHoney)
        );
        assert_eq!(multi.remaining(&route), route);
        multi.record(1, &mut tracker, &log);
        assert_eq!(field_signal(&multi, Pineapple, false), None);
        multi.record(1, &mut tracker, &log);
        assert_eq!(
            field_signal(&multi, Pineapple, true),
            Some(SweepOutcome::FieldComplete)
        );
        assert_eq!(multi.remaining(&route), [PineTree]);
        assert_eq!(field_signal(&multi, PineTree, false), None);
    }

    #[test]
    fn followers_wait_for_confirmed_red_before_switching_to_blue() {
        let route = quest_fields("blue red", HivePreset::Blue);
        let progress = Progress::new("blue red", HivePreset::Blue);
        let mut tracker = Tracker::default();
        let log = logger();
        assert_eq!(
            progress.remaining(&route),
            vec![FieldId::Rose, FieldId::PineTree]
        );
        for (mask, expected) in [
            (2, Some(FieldId::Rose)),
            (0, Some(FieldId::Rose)),
            (2, Some(FieldId::Rose)),
            (2, Some(FieldId::PineTree)),
            (1, Some(FieldId::PineTree)),
            (1, None),
        ] {
            progress.record(mask, &mut tracker, &log);
            assert_eq!(progress.remaining(&route).first().copied(), expected);
        }
    }

    #[test]
    fn triple_quest_skips_passive_completion_and_requires_consecutive_frames() {
        let p = Progress::new("spid rose pine", HivePreset::Red);
        let mut tracker = Tracker::default();
        let log = logger();
        let mut step = |mask| p.record(mask, &mut tracker, &log);
        step(0b010);
        step(0);
        step(0b010);
        assert!(!p.finished(FieldId::Rose));
        step(0b011);
        assert!(p.finished(FieldId::Rose));
        assert!(!p.finished(FieldId::Spider));
        step(0b001);
        let remaining: Vec<_> = quest_fields("spid rose pine", HivePreset::Red)
            .into_iter()
            .filter(|&f| !p.finished(f))
            .collect();
        assert_eq!(remaining, vec![FieldId::PineTree]);
        step(0b100);
        step(0b100);
        assert!(p.finished(FieldId::PineTree));
        assert!(!Progress::new("spid rose pine", HivePreset::Red).finished(FieldId::Rose));
    }

    #[test]
    fn three_rows_are_matched_by_name_instead_of_travel_order() {
        let p = Progress::new("red blue white", HivePreset::Blue);
        let mut texts = ["White Pollen Complete!", "Red Pollen Complete!"].into_iter();
        let seen = p.read(
            &panel(&[192, 100, 192]),
            &mut Tracker::default(),
            |_, _, _| texts.next().map(String::from),
        );
        assert_eq!(seen, 0b101);
        let named = Progress::new("pine bff spid", HivePreset::Red);
        let mut texts = [
            "Pollen from the Spider Field Complete!",
            "Pollen from the Blue Flower Field Complete!",
        ]
        .into_iter();
        assert_eq!(
            named.read(
                &panel(&[192, 192, 60]),
                &mut Tracker::default(),
                |_, _, _| texts.next().map(String::from)
            ),
            0b110
        );
    }

    #[test]
    fn shared_field_waits_for_both_objectives_and_single_quests_are_unchanged() {
        let p = Progress::new("red rose blue", HivePreset::Red);
        let mut tracker = Tracker::default();
        for mask in [1, 1, 3] {
            p.record(mask, &mut tracker, &logger());
        }
        assert!(!p.finished(FieldId::Rose));
        p.record(3, &mut tracker, &logger());
        assert!(p.finished(FieldId::Rose));
        assert_eq!(Progress::new("red", HivePreset::Red).len(), 0);
    }

    #[test]
    fn dense_text_line_does_not_split_a_completed_green_bar() {
        let mut image = panel(&[192]);
        for y in 28..=30 {
            for x in 192..360 {
                let offset = (y * 384 + x) * 4;
                image.bgra[offset..offset + 4].copy_from_slice(&[20, 40, 20, 255]);
            }
        }
        let rows = tracker_bars(&image);
        assert_eq!(rows.len(), 1);
        assert_eq!(rows[0].h, 27);
    }

    #[test]
    fn mixed_quest_with_extra_goo_row_still_infers_completed_blue_flower() {
        let p = Progress::new("bff cac", HivePreset::Red);
        let mut tracker = Tracker::default();
        for confirmed in [false, true] {
            let mut labels = [
                "Collect 6,400,000 Goo. Complete!",
                "Collect 6,400,000 Goo. Complete!",
                "Collect 6,000,000 Pollen from the Blue Flowy Field. Complete!",
                "Collect 6,000,000 Pollen from the Blue Field. Complete!",
                "Collect 12,000,000 Pollen from the Cactus Field.",
            ]
            .into_iter();
            let mask = p.read(&panel(&[192, 192, 0]), &mut tracker, |_, _, _| {
                labels.next().map(String::from)
            });
            assert_eq!(mask, 1);
            p.record(mask, &mut tracker, &logger());
            assert_eq!(p.finished(FieldId::BlueFlower), confirmed);
            assert!(!p.finished(FieldId::Cactus));
        }
    }

    #[test]
    fn mixed_quest_with_unfinished_goo_row_infers_completed_blue_flower() {
        let p = Progress::new("bff cac", HivePreset::Red);
        let mut tracker = Tracker::default();
        let mut labels = [
            "Collect 6,000,000 Pollen from the Blue Flowy Field. Complete!",
            "Collect 6,000,000 Pollen from the Blue Field. Complete!",
            "Collect 6,400,000 Goo.",
            "Collect 12,000,000 Pollen from the Cactus Field.",
        ]
        .into_iter();
        let mask = p.read(&panel(&[192, 100, 0]), &mut tracker, |_, _, _| {
            labels.next().map(String::from)
        });
        assert_eq!(mask, 1);
    }

    #[test]
    fn mixed_quest_does_not_infer_when_both_fields_are_unfinished() {
        let p = Progress::new("bff cac", HivePreset::Red);
        let mut tracker = Tracker::default();
        let mut labels = [
            "Collect 6,400,000 Goo. Complete!",
            "Collect 6,400,000 Goo. Complete!",
            "Collect 6,000,000 Pollen from the Blue Flower Field.",
            "Collect 12,000,000 Pollen from the Cactus Field.",
        ]
        .into_iter();
        let mask = p.read(&panel(&[192, 120, 0]), &mut tracker, |_, _, _| {
            labels.next().map(String::from)
        });
        assert_eq!(mask, 0);
    }

    #[test]
    fn tracker_bounds_anchors_on_header_and_quit_and_ignores_other_quests() {
        let (w, h) = (384usize, 720usize);
        let mut bgra = vec![0u8; w * h * 4];
        let mut fill = |x0: usize, y0: usize, x1: usize, y1: usize, rgb: [u8; 3]| {
            for y in y0..y1 {
                for x in x0..x1 {
                    let i = (y * w + x) * 4;
                    bgra[i..i + 4].copy_from_slice(&[rgb[2], rgb[1], rgb[0], 255]);
                }
            }
        };
        fill(164, 60, 380, 82, [110, 255, 96]);
        fill(164, 236, 384, 276, [74, 214, 83]);
        fill(176, 304, 372, 328, [110, 255, 96]);
        fill(176, 340, 260, 364, [110, 255, 96]);
        fill(260, 340, 372, 364, [244, 108, 85]);
        fill(296, 403, 364, 425, [230, 66, 44]);
        fill(164, 520, 380, 542, [244, 108, 85]);

        let img = CapturedImage {
            width: w as u32,
            height: h as u32,
            bgra,
        };
        let (bx, by, bw, bh) = tracker_bounds(&img).expect("expected RBC bounds");
        assert_eq!((bx, by, bw), (163, 235, 221));
        assert!(
            by + bh >= 420 && by + bh <= 425,
            "unexpected bottom {}",
            by + bh
        );
        assert!(tracker_bounds(&CapturedImage {
            width: 384,
            height: 720,
            bgra: vec![0; 384 * 720 * 4],
        })
        .is_none());
    }

    #[test]
    fn row_position_cache_confirms_full_green_bar_without_ocr() {
        let p = Progress::new("bff cac", HivePreset::Red);
        let mut tracker = Tracker::default();
        let unfinished = [
            "Collect 6,400,000 Goo.",
            "Collect 6,000,000 Pollen from the Blue Flower Field.",
            "Collect 12,000,000 Pollen from the Cactus Field.",
        ];
        for _ in 0..2 {
            let mut labels = unfinished.into_iter();
            let mask = p.read(&panel(&[10, 20, 30]), &mut tracker, |_, _, _| {
                labels.next().map(String::from)
            });
            assert_eq!(mask, 0);
            p.record(mask, &mut tracker, &logger());
        }
        for confirmed in [false, true] {
            let mask = p.read(&panel(&[10, 192, 30]), &mut tracker, |_, _, _| {
                panic!("cached row should not need OCR")
            });
            assert_eq!(mask, 1);
            p.record(mask, &mut tracker, &logger());
            assert_eq!(p.finished(FieldId::BlueFlower), confirmed);
            assert!(!p.finished(FieldId::Cactus));
        }
        let mask = p.read(&panel(&[192, 192, 30]), &mut tracker, |_, _, _| {
            Some("Collect 6,400,000 Goo. Complete!".into())
        });
        assert_eq!(mask, 0);
        p.record(mask, &mut tracker, &logger());
        assert!(!p.finished(FieldId::Cactus));
    }
}
