use std::{
    collections::HashMap,
    sync::{
        atomic::{AtomicBool, Ordering},
        Arc,
    },
};

use serde::Deserialize;

use crate::{
    detector::{Detection, DetectionKind, YoloDetector},
    input::hyper_sleep,
    paths::FieldId,
    roblox::{
        capture_client_region, capture_game_frame, capture_window_client, CapturedImage,
        RobloxWindow,
    },
};

pub const DEFAULT_AERIAL_CONF: f32 = 0.30;
pub const SCAN_MS: u64 = 5000;
pub const DEFAULT_SCAN_GAP_MS: u64 = 160;
pub const DEFAULT_MIN_HITS: u32 = 2;
pub const CACTUS_MATCH_RADIUS: f32 = 0.03;
pub const CACTUS_MIN_DRIFT: f32 = 0.006;
pub const CACTUS_MIN_HITS: u32 = 3;

#[derive(Debug, Clone, Copy)]
struct TrackCluster {
    first: [f32; 2],
    last: [f32; 2],
    max_drift: f32,
    hits: u32,
    last_frame: u32,
}

pub struct MotionTracker {
    clusters: HashMap<FieldId, Vec<TrackCluster>>,
    match_radius: f32,
    min_drift: f32,
    min_hits: u32,
    frame_idx: u32,
}

impl MotionTracker {
    pub fn new(match_radius: f32, min_drift: f32, min_hits: u32) -> Self {
        Self {
            clusters: HashMap::new(),
            match_radius,
            min_drift,
            min_hits,
            frame_idx: 0,
        }
    }

    pub fn observe_points(&mut self, points_by_field: &HashMap<FieldId, Vec<[f32; 2]>>) {
        self.frame_idx = self.frame_idx.wrapping_add(1);
        let fi = self.frame_idx;
        for (&field, pts) in points_by_field {
            let clusters = self.clusters.entry(field).or_default();
            for &p in pts {
                let best = clusters
                    .iter()
                    .enumerate()
                    .filter(|(_, c)| c.last_frame != fi)
                    .filter_map(|(ci, c)| {
                        let d = (p[0] - c.last[0]).hypot(p[1] - c.last[1]);
                        (d <= self.match_radius).then_some((ci, d))
                    })
                    .min_by(|a, b| a.1.total_cmp(&b.1))
                    .map(|(ci, _)| ci);
                if let Some(ci) = best {
                    let c = &mut clusters[ci];
                    c.last = p;
                    c.last_frame = fi;
                    c.hits = c.hits.saturating_add(1);
                    let drift = (p[0] - c.first[0]).hypot(p[1] - c.first[1]);
                    if drift > c.max_drift {
                        c.max_drift = drift;
                    }
                } else {
                    clusters.push(TrackCluster {
                        first: p,
                        last: p,
                        max_drift: 0.0,
                        hits: 1,
                        last_frame: fi,
                    });
                }
            }
        }
    }

    pub fn moving_counts(&self) -> HashMap<FieldId, u32> {
        let mut counts = HashMap::new();
        for (&field, clusters) in &self.clusters {
            let hits: u32 = clusters
                .iter()
                .filter(|c| c.hits >= self.min_hits && c.max_drift >= self.min_drift)
                .map(|c| c.hits)
                .sum();
            if hits > 0 {
                counts.insert(field, hits);
            }
        }
        counts
    }
}

#[derive(Debug, Clone, Default, Deserialize)]
pub struct CactusZones {
    #[serde(default)]
    pub view1: HashMap<String, Vec<[f32; 2]>>,
    #[serde(default)]
    pub view2: HashMap<String, Vec<[f32; 2]>>,
}

impl CactusZones {
    pub fn load_default() -> Result<Self, String> {
        let bytes = &include_bytes!("../../model/roof_zones.json")[..];
        let mut zones: Self = serde_json::from_slice(bytes)
            .map_err(|e| format!("Invalid embedded field borders: {e}"))?;
        zones
            .view1
            .retain(|name, p| matches!(name.as_str(), "Bamboo" | "Clover") && p.len() >= 3);
        zones
            .view2
            .retain(|name, p| matches!(name.as_str(), "Sunflower" | "Dandelion") && p.len() >= 3);
        if zones.view1.len() != 2 || zones.view2.len() != 2 {
            return Err("Missing Cactus polygons".into());
        }
        Ok(zones)
    }

    pub fn polygons_for(&self, view: &str) -> &HashMap<String, Vec<[f32; 2]>> {
        match view {
            "view2" => &self.view2,
            _ => &self.view1,
        }
    }
}

pub fn parse_field_name(name: &str) -> Option<FieldId> {
    match name.trim().to_ascii_lowercase().as_str() {
        "bamboo" => Some(FieldId::Bamboo),
        "clover" => Some(FieldId::Clover),
        "pineapple" => Some(FieldId::Pineapple),
        "dandelion" => Some(FieldId::Dandelion),
        "sunflower" => Some(FieldId::Sunflower),
        "strawberry" => Some(FieldId::Strawberry),
        "cactus" => Some(FieldId::Cactus),
        "pumpkin" => Some(FieldId::Pumpkin),
        "pinetree" | "pine_tree" | "pine-tree" | "pine tree" => Some(FieldId::PineTree),
        _ => None,
    }
}

pub fn point_in_polygon(px: f32, py: f32, poly: &[[f32; 2]]) -> bool {
    if poly.len() < 3 {
        return false;
    }
    let mut inside = false;
    let mut j = poly.len() - 1;
    for i in 0..poly.len() {
        let [xi, yi] = poly[i];
        let [xj, yj] = poly[j];
        if (yi > py) != (yj > py) && px < (xj - xi) * (py - yi) / (yj - yi + 1e-12) + xi {
            inside = !inside;
        }
        j = i;
    }
    inside
}

pub fn collect_view_points(
    dets: &[Detection],
    frame_w: u32,
    frame_h: u32,
    polygons: &HashMap<String, Vec<[f32; 2]>>,
) -> HashMap<FieldId, Vec<[f32; 2]>> {
    let mut out: HashMap<FieldId, Vec<[f32; 2]>> = HashMap::new();
    if frame_w == 0 || frame_h == 0 {
        return out;
    }
    let fw = frame_w as f32;
    let fh = frame_h as f32;
    for det in dets {
        if det.kind != DetectionKind::Cogmower {
            continue;
        }
        let gx = (det.x as f32 + det.width as f32 * 0.5) / fw;
        let gy = (det.y as f32 + det.height as f32 * 0.8) / fh;
        for (name, poly) in polygons {
            if let Some(field) = parse_field_name(name) {
                if point_in_polygon(gx, gy, poly) {
                    out.entry(field).or_default().push([gx, gy]);
                    break;
                }
            }
        }
    }
    out
}

pub fn tally_view_hits(
    dets: &[Detection],
    frame_w: u32,
    frame_h: u32,
    polygons: &HashMap<String, Vec<[f32; 2]>>,
    counts: &mut HashMap<FieldId, u32>,
) {
    for field in collect_view_points(dets, frame_w, frame_h, polygons).into_keys() {
        *counts.entry(field).or_insert(0) += 1;
    }
}

pub const COGMOWER_SETS_R10: [&[FieldId]; 3] = [
    &[FieldId::Bamboo, FieldId::Clover, FieldId::Pineapple],
    &[FieldId::Dandelion, FieldId::Sunflower, FieldId::Strawberry],
    &[FieldId::Cactus, FieldId::Pumpkin, FieldId::PineTree],
];

pub fn group(field: FieldId) -> usize {
    COGMOWER_SETS_R10
        .iter()
        .rev()
        .position(|set| set.contains(&field))
        .expect("Round 10 route must use a Cogmower field")
}

pub fn targets(counts: &HashMap<FieldId, u32>) -> [FieldId; 2] {
    use FieldId::*;
    let pick = |a, b, fallback| {
        let x = counts.get(&a).copied().unwrap_or(0);
        let y = counts.get(&b).copied().unwrap_or(0);
        if x.max(y) < DEFAULT_MIN_HITS || x == y {
            fallback
        } else if x > y {
            a
        } else {
            b
        }
    };
    [
        pick(Sunflower, Dandelion, Strawberry),
        pick(Bamboo, Clover, Pineapple),
    ]
}

pub struct CactusCapture {
    pub local: Arc<AtomicBool>,
    pub save: Arc<dyn Fn(&str, &CapturedImage) + Send + Sync>,
    pub log: crate::cogmower_watch::LogFn,
}

fn daylight_view(
    detector: &mut YoloDetector,
    img: &CapturedImage,
) -> Result<Vec<Detection>, String> {
    let mut pixels = img.bgra.clone();
    for p in pixels.chunks_exact_mut(4) {
        if p[2] >= 242 && (26..148).contains(&p[1]) && p[0] < 112 {
            p[2] = 255;
            p[1] /= 4;
            p[0] /= 4;
        } else {
            for c in &mut p[..3] {
                *c /= 2;
            }
        }
    }
    detector.detect(&pixels, img.width, img.height, DEFAULT_AERIAL_CONF)
}

fn missing_group(
    polygons: &HashMap<String, Vec<[f32; 2]>>,
    mapped: &HashMap<FieldId, u32>,
    matched: &HashMap<FieldId, u32>,
) -> bool {
    polygons
        .keys()
        .filter_map(|s| parse_field_name(s))
        .any(|field| {
            let i = group(field);
            !matched.keys().any(|&f| group(f) == i)
                && !mapped
                    .iter()
                    .any(|(&f, &n)| group(f) == i && n >= DEFAULT_MIN_HITS)
        })
}

fn merge_retry_points(
    hits: &[Detection],
    img: &CapturedImage,
    polygons: &HashMap<String, Vec<[f32; 2]>>,
    matched_pts: &mut HashMap<FieldId, Vec<[f32; 2]>>,
) {
    let extra = collect_view_points(hits, img.width, img.height, polygons);
    for (f, pts) in extra {
        if !matched_pts
            .keys()
            .any(|&original| group(original) == group(f))
        {
            matched_pts.insert(f, pts);
        }
    }
}

fn zoomed_view(
    detector: &mut YoloDetector,
    img: &CapturedImage,
    polygons: &HashMap<String, Vec<[f32; 2]>>,
) -> Result<Vec<Detection>, String> {
    let (left, right) = polygons
        .values()
        .flatten()
        .fold((1f32, 0f32), |(lo, hi), p| (lo.min(p[0]), hi.max(p[0])));
    let start = ((left - 0.04).max(0.) * img.width as f32) as usize;
    let end = ((right + 0.04).min(1.) * img.width as f32).ceil() as usize;
    if end <= start || end - start >= img.width as usize {
        return Ok(Vec::new());
    }
    let mut crop = Vec::with_capacity((end - start) * img.height as usize * 4);
    for row in img.bgra.chunks_exact(img.width as usize * 4) {
        crop.extend_from_slice(&row[start * 4..end * 4]);
    }
    let mut hits = detector.detect(&crop, (end - start) as u32, img.height, DEFAULT_AERIAL_CONF)?;
    for hit in &mut hits {
        hit.x += start as i32;
    }
    Ok(hits)
}

pub fn scan_view(
    detector: &mut YoloDetector,
    rbx: &RobloxWindow,
    zones: &CactusZones,
    view: &'static str,
    capture: Option<&CactusCapture>,
    counts: &mut HashMap<FieldId, u32>,
) {
    let polygons = zones.polygons_for(view);
    let mut local_frame = None;
    let mut mapped = HashMap::new();
    let mut tracker = MotionTracker::new(CACTUS_MATCH_RADIUS, CACTUS_MIN_DRIFT, CACTUS_MIN_HITS);
    let (mut frames, mut boxes, mut daylight, mut zooms) = (0, 0, 0, 0);
    let mut error = None;
    let scan_started = std::time::Instant::now();
    let mut remaining = std::time::Duration::from_millis(SCAN_MS);
    let mut attempts = 0;
    let mut previous = Vec::new();
    let mut exited_early = false;
    while !remaining.is_zero() {
        let started = std::time::Instant::now();
        attempts += 1;
        if !crate::paths::field_routes::active(rbx) {
            return;
        }
        let local = capture.is_some_and(|c| c.local.load(Ordering::Acquire));
        let isolated = if local && local_frame.is_none() {
            capture_game_frame(rbx)
                .ok()
                .filter(|frame| !frame.is_black())
        } else {
            None
        };
        let validated = isolated.is_some();
        let frame = isolated.map(Ok).unwrap_or_else(|| {
            capture_window_client(rbx.hwnd, rbx.width, rbx.height)
                .and_then(|img| {
                    if img.is_black() {
                        Err("Black frame".into())
                    } else {
                        Ok(img)
                    }
                })
                .or_else(|_| capture_client_region(rbx.hwnd, 0, 0, rbx.width, rbx.height))
        });
        match frame {
            Ok(img) if !img.is_black() => {
                if img.bgra != previous {
                    previous.clone_from(&img.bgra);
                    match detector.detect(&img.bgra, img.width, img.height, DEFAULT_AERIAL_CONF) {
                        Ok(hits) => {
                            frames += 1;
                            boxes += hits.len();
                            let mut frame_pts =
                                collect_view_points(&hits, img.width, img.height, polygons);
                            let confirmed = tracker.moving_counts();
                            let raw_keys: HashMap<FieldId, u32> =
                                frame_pts.keys().map(|&f| (f, 1)).collect();
                            if missing_group(polygons, &confirmed, &raw_keys) {
                                let retry = if remaining.as_millis() > u128::from(SCAN_MS / 2) {
                                    daylight += 1;
                                    daylight_view(detector, &img)
                                } else {
                                    zooms += 1;
                                    zoomed_view(detector, &img, polygons)
                                };
                                match retry {
                                    Ok(extra) => {
                                        merge_retry_points(&extra, &img, polygons, &mut frame_pts)
                                    }
                                    Err(e) => error = Some(e),
                                }
                            }
                            for &field in frame_pts.keys() {
                                *mapped.entry(field).or_insert(0u32) += 1;
                            }
                            tracker.observe_points(&frame_pts);
                            if !tracker.moving_counts().is_empty() {
                                exited_early = true;
                            }
                        }
                        Err(e) => error = Some(e),
                    }
                }
                if validated && local_frame.is_none() {
                    local_frame = Some(img);
                }
            }
            Ok(_) => error = Some("Black frame".into()),
            Err(e) => error = Some(e),
        }
        if exited_early {
            break;
        }
        remaining = remaining.saturating_sub(started.elapsed());
        let gap = remaining.min(std::time::Duration::from_millis(DEFAULT_SCAN_GAP_MS));
        if !gap.is_zero() {
            hyper_sleep(gap.as_nanos().div_ceil(1_000_000) as u64);
            remaining -= gap;
        }
    }
    let moving = tracker.moving_counts();
    let elapsed_s = scan_started.elapsed().as_secs_f64();
    if let Some(c) = capture {
        let detail = error.map_or(String::new(), |e| format!(" Last error: {e}"));
        let early = if exited_early { " (early exit)" } else { "" };
        (c.log)(if frames == 0 { "WARN" } else { "INFO" }, format!(
            "R10 Cactus {view}: {frames}/{attempts} frames in {elapsed_s:.1}s{early}, {boxes} raw boxes, {daylight} contrast and {zooms} zoom retries, moving hits {moving:?} (raw: {mapped:?}).{detail}"
        ));
    }
    for (field, n) in moving {
        *counts.entry(field).or_default() += n;
    }
    if let Some(c) = capture.filter(|c| c.local.load(Ordering::Acquire)) {
        if let Some(img) = local_frame {
            (c.save)(view, &img);
        } else {
            (c.log)(
                "WARN",
                format!("R10 Cactus {view}: no valid Roblox frame to save."),
            );
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn cactus_views_and_elimination() {
        use FieldId::*;
        let zones = CactusZones::load_default().unwrap();
        assert_eq!((zones.view1.len(), zones.view2.len()), (2, 2));
        assert_eq!(targets(&HashMap::new()), [Strawberry, Pineapple]);
        assert_eq!(
            targets(&HashMap::from([
                (Bamboo, 1),
                (Sunflower, 2),
                (Dandelion, 2)
            ])),
            [Strawberry, Pineapple]
        );
        for a in [Sunflower, Dandelion] {
            for b in [Bamboo, Clover] {
                assert_eq!(targets(&HashMap::from([(a, 2), (b, 3)])), [a, b]);
            }
        }
    }

    #[test]
    fn two_boxes_in_one_frame_count_as_one_sighting() {
        let zones = HashMap::from([(
            "Cactus".to_owned(),
            vec![[0., 0.], [1., 0.], [1., 1.], [0., 1.]],
        )]);
        let mower = Detection {
            kind: DetectionKind::Cogmower,
            x: 50,
            y: 30,
            width: 20,
            height: 20,
            confidence: 0.85,
        };
        let mut counts = HashMap::new();
        tally_view_hits(
            &[mower.clone(), mower.clone()],
            200,
            150,
            &zones,
            &mut counts,
        );
        assert_eq!(counts[&FieldId::Cactus], 1);
        tally_view_hits(&[mower], 200, 150, &zones, &mut counts);
        assert_eq!(counts[&FieldId::Cactus], DEFAULT_MIN_HITS);
    }

    #[test]
    fn point_in_polygon_ignores_outside_detections() {
        let poly = [[0.1, 0.1], [0.3, 0.1], [0.3, 0.3], [0.1, 0.3]];
        assert!(point_in_polygon(0.2, 0.2, &poly));
        assert!(!point_in_polygon(0.5, 0.5, &poly));
    }

    #[test]
    fn cactus_motion_tracker_filters_static_planter_and_catches_distant_mower() {
        use FieldId::*;
        let mut tracker =
            MotionTracker::new(CACTUS_MATCH_RADIUS, CACTUS_MIN_DRIFT, CACTUS_MIN_HITS);
        for i in 0..10 {
            let j = if i % 2 == 0 { 0.0012 } else { -0.0012 };
            tracker.observe_points(&HashMap::from([(Bamboo, vec![[0.54 + j, 0.24]])]));
        }
        assert!(tracker.moving_counts().is_empty());
        assert_eq!(targets(&tracker.moving_counts()), [Strawberry, Pineapple]);

        for i in 0..5 {
            tracker.observe_points(&HashMap::from([
                (Bamboo, vec![[0.54, 0.24]]),
                (Clover, vec![[0.74 + i as f32 * 0.0035, 0.19]]),
            ]));
            let moving = tracker.moving_counts();
            if i < 2 {
                assert!(moving.is_empty());
            } else if i == 2 {
                assert_eq!(moving.get(&Bamboo), None);
                assert_eq!(moving.get(&Clover), Some(&3));
                assert_eq!(targets(&moving), [Strawberry, Clover]);
            }
        }
    }
}
