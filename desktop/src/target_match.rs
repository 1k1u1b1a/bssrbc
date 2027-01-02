use crate::detector::{Detection, DetectionKind};

pub const NORM_HEIGHT: f32 = 1009.0;

const STEP: usize = 4;

const RING_POINTS: usize = 24;
const POINTS_PER_QUAD: usize = RING_POINTS / 4;
const MIN_QUAD_HITS: u8 = 2;

const INNER_POINTS: usize = 8;
const INNER_PENALTY: f32 = 0.85;

const RADII_1009: [f32; 6] = [28.0, 34.0, 40.0, 46.0, 52.0, 58.0];

pub const DEFAULT_THRESHOLD: f32 = 0.65;

struct RingStencil {
    radius_px: i32,
    grid_r: i32,
    ring: [(i32, i32); RING_POINTS],
    band: [[(i32, i32); 3]; RING_POINTS],
    inner: [(i32, i32); INNER_POINTS],
}

impl RingStencil {
    fn new(radius_1009: f32, scale: f32) -> Option<Self> {
        let grid_r = (radius_1009 * scale / STEP as f32).round() as i32;
        if grid_r < 3 {
            return None;
        }
        let mut ring = [(0, 0); RING_POINTS];
        let mut band = [[(0, 0); 3]; RING_POINTS];
        for (k, slot) in ring.iter_mut().enumerate() {
            let ang = 2.0 * std::f32::consts::PI * k as f32 / RING_POINTS as f32;
            let (s, c) = ang.sin_cos();
            let at = |r: f32| ((c * r).round() as i32, (s * r).round() as i32);
            *slot = at(grid_r as f32);
            band[k] = [0.90, 1.0, 1.10].map(|r| at(r * radius_1009 * scale));
        }
        let mut inner = [(0i32, 0i32); INNER_POINTS];
        for (k, slot) in inner.iter_mut().enumerate() {
            let ang = 2.0 * std::f32::consts::PI * k as f32 / INNER_POINTS as f32;
            let (s, c) = ang.sin_cos();
            let ri = grid_r as f32 * 0.42;
            *slot = ((c * ri).round() as i32, (s * ri).round() as i32);
        }
        Some(Self {
            radius_px: (radius_1009 * scale).round() as i32,
            grid_r,
            band,
            ring,
            inner,
        })
    }
}

#[inline]
pub fn is_orange_target_pixel(b: u8, g: u8, r: u8) -> bool {
    (r >= 242 && (175..=220).contains(&g) && (80..=135).contains(&b))
        || (r >= 214 && (190..=211).contains(&g) && (96..=113).contains(&b))
}

#[inline]
pub fn is_neon_target_pixel(b: u8, g: u8, r: u8) -> bool {
    b >= 242 && ((r >= 200 && (95..=168).contains(&g)) || (r >= 248 && (52..95).contains(&g)))
}

pub fn detect_targets(bgra: &[u8], width: u32, height: u32) -> Vec<Detection> {
    detect_targets_with_threshold(bgra, width, height, DEFAULT_THRESHOLD)
}

pub fn detect_targets_with_threshold(
    bgra: &[u8],
    width: u32,
    height: u32,
    threshold: f32,
) -> Vec<Detection> {
    let w = width as usize;
    let h = height as usize;
    if w == 0 || h == 0 || bgra.len() < w * h * 4 {
        return Vec::new();
    }

    let sw = w / STEP;
    let sh = h / STEP;
    if sw < 16 || sh < 16 {
        return Vec::new();
    }

    let grid_len = sw * sh;
    let mut orange_mask = vec![0u8; grid_len];
    let mut neon_mask = vec![0u8; grid_len];
    let mut orange_bounds = [sw, sh, 0usize, 0usize];
    let mut neon_bounds = [sw, sh, 0usize, 0usize];
    let mut orange_count = 0usize;
    let mut neon_count = 0usize;

    for gy in 0..sh {
        let row_off = gy * STEP * w;
        let out_off = gy * sw;
        for gx in 0..sw {
            let i = (row_off + gx * STEP) * 4;
            let b = bgra[i];
            let g = bgra[i + 1];
            let r = bgra[i + 2];
            if is_orange_target_pixel(b, g, r) {
                orange_mask[out_off + gx] = 1;
                orange_count += 1;
                if gx < orange_bounds[0] {
                    orange_bounds[0] = gx;
                }
                if gy < orange_bounds[1] {
                    orange_bounds[1] = gy;
                }
                if gx > orange_bounds[2] {
                    orange_bounds[2] = gx;
                }
                if gy > orange_bounds[3] {
                    orange_bounds[3] = gy;
                }
            }
            if is_neon_target_pixel(b, g, r) {
                neon_mask[out_off + gx] = 1;
                neon_count += 1;
                if gx < neon_bounds[0] {
                    neon_bounds[0] = gx;
                }
                if gy < neon_bounds[1] {
                    neon_bounds[1] = gy;
                }
                if gx > neon_bounds[2] {
                    neon_bounds[2] = gx;
                }
                if gy > neon_bounds[3] {
                    neon_bounds[3] = gy;
                }
            }
        }
    }

    let scale = height as f32 / NORM_HEIGHT;
    let mut stencils: Vec<RingStencil> = Vec::with_capacity(RADII_1009.len());
    for &r1009 in &RADII_1009 {
        if let Some(st) = RingStencil::new(r1009, scale) {
            if stencils.last().is_none_or(|prev| prev.grid_r != st.grid_r) {
                stencils.push(st);
            }
        }
    }

    let mut out = Vec::new();
    if orange_count >= 12 {
        out.extend(scan_mask(
            bgra,
            w,
            h,
            &orange_mask,
            orange_bounds,
            sw,
            sh,
            &stencils,
            DetectionKind::TargetOrange,
            threshold,
        ));
    }
    if neon_count >= 12 {
        out.extend(scan_mask(
            bgra,
            w,
            h,
            &neon_mask,
            neon_bounds,
            sw,
            sh,
            &stencils,
            DetectionKind::TargetNeon,
            threshold,
        ));
    }
    out
}

fn refine_center(
    bgra: &[u8],
    w: usize,
    h: usize,
    cx: i32,
    cy: i32,
    rad: i32,
    kind: DetectionKind,
) -> (i32, i32) {
    let mut ring_pts = [(0i32, 0i32); RING_POINTS];
    let r = rad as f32;
    for (k, slot) in ring_pts.iter_mut().enumerate() {
        let ang = 2.0 * std::f32::consts::PI * k as f32 / RING_POINTS as f32;
        let (s, c) = ang.sin_cos();
        *slot = ((c * r).round() as i32, (s * r).round() as i32);
    }
    let is_match = |px, py| matches_at(bgra, w, h, px, py, kind);
    let score_at = |x: i32, y: i32| -> u32 {
        let mut hits = 0u32;
        for &(dx, dy) in &ring_pts {
            let px = x + dx;
            let py = y + dy;
            if is_match(px, py)
                || is_match(px + 1, py)
                || is_match(px - 1, py)
                || is_match(px, py + 1)
                || is_match(px, py - 1)
            {
                hits += 1;
            }
        }
        hits
    };

    let (mut best_x, mut best_y) = (cx, cy);
    let mut best_score = score_at(cx, cy);
    for dy in [-4, -2, 0, 2, 4] {
        for dx in [-4, -2, 0, 2, 4] {
            if dx == 0 && dy == 0 {
                continue;
            }
            let sc = score_at(cx + dx, cy + dy);
            if sc > best_score {
                best_score = sc;
                best_x = cx + dx;
                best_y = cy + dy;
            }
        }
    }
    let (bx, by) = (best_x, best_y);
    for dy in -1..=1 {
        for dx in -1..=1 {
            if dx == 0 && dy == 0 {
                continue;
            }
            let sc = score_at(bx + dx, by + dy);
            if sc > best_score {
                best_score = sc;
                best_x = bx + dx;
                best_y = by + dy;
            }
        }
    }
    (best_x, best_y)
}

#[inline]
fn matches_at(bgra: &[u8], w: usize, h: usize, px: i32, py: i32, kind: DetectionKind) -> bool {
    if px < 0 || py < 0 || px >= w as i32 || py >= h as i32 {
        return false;
    }
    let i = (py as usize * w + px as usize) * 4;
    let b = bgra[i];
    let g = bgra[i + 1];
    let r = bgra[i + 2];
    match kind {
        DetectionKind::TargetOrange => is_orange_target_pixel(b, g, r),
        DetectionKind::TargetNeon => is_neon_target_pixel(b, g, r),
        _ => false,
    }
}

fn scan_mask(
    bgra: &[u8],
    w: usize,
    h: usize,
    mask: &[u8],
    bounds: [usize; 4],
    sw: usize,
    sh: usize,
    stencils: &[RingStencil],
    kind: DetectionKind,
    threshold: f32,
) -> Vec<Detection> {
    let mut candidates: Vec<(i32, i32, i32, f32)> = Vec::new();
    let max_y = sh as i32;
    let max_x = sw as i32;
    let sw_i = sw as i32;

    let mut dil = vec![0u8; sw * sh];
    let by0 = bounds[1].max(1);
    let by1 = (bounds[3] + 1).min(sh.saturating_sub(1));
    let bx0 = bounds[0].max(1);
    let bx1 = (bounds[2] + 1).min(sw.saturating_sub(1));
    for gy in by0..by1 {
        let row = gy * sw;
        for gx in bx0..bx1 {
            if mask[row + gx] != 0 {
                let rm = row - sw;
                let rp = row + sw;
                dil[rm + gx - 1] = 1;
                dil[rm + gx] = 1;
                dil[rm + gx + 1] = 1;
                dil[row + gx - 1] = 1;
                dil[row + gx] = 1;
                dil[row + gx + 1] = 1;
                dil[rp + gx - 1] = 1;
                dil[rp + gx] = 1;
                dil[rp + gx + 1] = 1;
            }
        }
    }

    let coarse_threshold = threshold - 0.12;
    for st in stencils {
        let pad = st.grid_r + 2;
        if max_y <= 2 * pad || max_x <= 2 * pad {
            continue;
        }
        let y_start = (bounds[1] as i32).max(pad);
        let y_end = (bounds[3] as i32 + 1).min(max_y - pad);
        let x_start = (bounds[0] as i32).max(pad);
        let x_end = (bounds[2] as i32 + 1).min(max_x - pad);
        if y_start >= y_end || x_start >= x_end {
            continue;
        }

        let rad = st.radius_px;
        let mut flat = [0isize; RING_POINTS];
        for (k, slot) in flat.iter_mut().enumerate() {
            let (dx, dy) = st.ring[k];
            *slot = (dy * sw_i + dx) as isize;
        }
        let c0 = flat[0];
        let c1 = flat[6];
        let c2 = flat[12];
        let c3 = flat[18];

        for gy in y_start..y_end {
            let row_base = (gy * sw_i) as isize;
            for gx in x_start..x_end {
                let center = row_base + gx as isize;
                let cardinal = dil[(center + c0) as usize]
                    + dil[(center + c1) as usize]
                    + dil[(center + c2) as usize]
                    + dil[(center + c3) as usize];
                if cardinal < 2 {
                    continue;
                }

                let mut quad = [0u8; 4];
                let mut quadrants = 0;
                for q in 0..4 {
                    let base = q * POINTS_PER_QUAD;
                    let hits = dil[(center + flat[base]) as usize]
                        + dil[(center + flat[base + 1]) as usize]
                        + dil[(center + flat[base + 2]) as usize]
                        + dil[(center + flat[base + 3]) as usize]
                        + dil[(center + flat[base + 4]) as usize]
                        + dil[(center + flat[base + 5]) as usize];
                    quadrants += usize::from(hits >= MIN_QUAD_HITS);
                    quad[q] = hits;
                }
                if quadrants < 3 {
                    continue;
                }
                let ring_hits = (quad[0] + quad[1] + quad[2] + quad[3]) as f32;
                let ring_score = ring_hits / RING_POINTS as f32;
                if ring_score < coarse_threshold {
                    continue;
                }

                let mut inner_hits = 0u8;
                for &(dx, dy) in &st.inner {
                    let idx = (center + (dy * sw_i + dx) as isize) as usize;
                    inner_hits += mask[idx];
                }
                let score = ring_score - INNER_PENALTY * (inner_hits as f32 / INNER_POINTS as f32);
                if score >= coarse_threshold {
                    let cx = gx * STEP as i32;
                    let cy = gy * STEP as i32;
                    let mut thick = [0u8; 4];
                    for (k, ray) in st.band.iter().enumerate() {
                        let hits =
                            ray.map(|(dx, dy)| matches_at(bgra, w, h, cx + dx, cy + dy, kind));
                        if hits[1] && (hits[0] || hits[2]) {
                            thick[k / POINTS_PER_QUAD] += 1;
                        }
                    }
                    let support = thick.iter().sum::<u8>();
                    if support >= 10 && thick.iter().filter(|&&n| n >= 2).count() >= 3 {
                        let quality = (support as f32 / 18.).min(1.);
                        let verified = score * 0.55 + quality * 0.45;
                        if verified >= threshold {
                            candidates.push((cx, cy, rad, verified));
                        }
                    }
                }
            }
        }
    }

    candidates.sort_by(|a, b| b.3.total_cmp(&a.3));
    let mut kept: Vec<Detection> = Vec::new();
    for (cx, cy, rad, score) in candidates {
        let suppressed = kept.iter().any(|d| {
            let ex = d.x + d.width / 2;
            let ey = d.y + d.height / 2;
            let er = d.width.max(d.height) / 2;
            let dx = (cx - ex) as f32;
            let dy = (cy - ey) as f32;
            let dist = (dx * dx + dy * dy).sqrt();
            dist < (rad.max(er) as f32) * 1.55
        });
        if suppressed {
            continue;
        }
        let (rx, ry) = refine_center(bgra, w, h, cx, cy, rad, kind);
        let size = rad * 2;
        kept.push(Detection {
            kind,
            x: rx - rad,
            y: ry - rad,
            width: size,
            height: size,
            confidence: score.clamp(0.0, 1.0),
        });
    }
    kept
}

#[cfg(test)]
mod tests {
    use super::*;

    fn draw_ring(
        buf: &mut [u8],
        w: usize,
        h: usize,
        cx: f32,
        cy: f32,
        r: f32,
        thick: f32,
        rgb: [u8; 3],
    ) {
        for y in 0..h {
            for x in 0..w {
                let d = ((x as f32 - cx).powi(2) + (y as f32 - cy).powi(2)).sqrt();
                if (d - r).abs() <= thick * 0.5 {
                    let i = (y * w + x) * 4;
                    buf[i] = rgb[2];
                    buf[i + 1] = rgb[1];
                    buf[i + 2] = rgb[0];
                    buf[i + 3] = 255;
                }
            }
        }
    }

    fn draw_disc(buf: &mut [u8], w: usize, h: usize, cx: f32, cy: f32, r: f32, rgb: [u8; 3]) {
        for y in 0..h {
            for x in 0..w {
                let d = ((x as f32 - cx).powi(2) + (y as f32 - cy).powi(2)).sqrt();
                if d <= r {
                    let i = (y * w + x) * 4;
                    buf[i] = rgb[2];
                    buf[i + 1] = rgb[1];
                    buf[i + 2] = rgb[0];
                    buf[i + 3] = 255;
                }
            }
        }
    }

    #[test]
    fn detects_orange_and_neon_rings_and_rejects_filled_blob() {
        let (w, h) = (960usize, 504usize);
        let scale = h as f32 / NORM_HEIGHT;
        let mut buf = vec![30u8; w * h * 4];
        draw_ring(
            &mut buf,
            w,
            h,
            260.0,
            250.0,
            42.0 * scale,
            10.0 * scale,
            [255, 200, 105],
        );
        draw_ring(
            &mut buf,
            w,
            h,
            560.0,
            250.0,
            42.0 * scale,
            10.0 * scale,
            [255, 134, 255],
        );
        draw_disc(&mut buf, w, h, 760.0, 250.0, 48.0 * scale, [255, 200, 105]);

        let dets = detect_targets(&buf, w as u32, h as u32);
        assert_eq!(dets.len(), 2, "expected 2 rings, got {dets:?}");

        let orange = dets
            .iter()
            .find(|d| d.kind == DetectionKind::TargetOrange)
            .unwrap();
        let neon = dets
            .iter()
            .find(|d| d.kind == DetectionKind::TargetNeon)
            .unwrap();
        let ocx = orange.x + orange.width / 2;
        let ocy = orange.y + orange.height / 2;
        let ncx = neon.x + neon.width / 2;
        let ncy = neon.y + neon.height / 2;
        assert!(
            (ocx - 260).abs() <= 8 && (ocy - 250).abs() <= 8,
            "orange center ({ocx},{ocy})"
        );
        assert!(
            (ncx - 560).abs() <= 8 && (ncy - 250).abs() <= 8,
            "neon center ({ncx},{ncy})"
        );
    }

    #[test]
    fn rejects_parallel_beams_but_keeps_segmented_rings_at_client_scales() {
        for (w, h) in [(1920usize, 1009usize), (1920, 1080), (1366, 768)] {
            let scale = h as f32 / NORM_HEIGHT;
            let mut buf = vec![24u8; w * h * 4];
            for x in 0..w / 2 {
                for shift in [-36, 0, 36] {
                    let y = h as i32 / 2 + w as i32 / 4 - x as i32 + shift;
                    for row in y..y + 6 {
                        if (0..h as i32).contains(&row) {
                            let i = (row as usize * w + x) * 4;
                            buf[i..i + 3].copy_from_slice(&[255, 134, 255]);
                        }
                    }
                }
            }
            let (cx, cy) = (w * 3 / 4, h / 2);
            draw_ring(
                &mut buf,
                w,
                h,
                cx as f32,
                cy as f32,
                43. * scale,
                17. * scale,
                [222, 203, 105],
            );
            for y in cy - 65..cy + 65 {
                for x in cx - 65..cx + 65 {
                    if x.abs_diff(cx).abs_diff(y.abs_diff(cy)) < 7 {
                        let i = (y * w + x) * 4;
                        buf[i..i + 3].fill(24);
                    }
                }
            }
            draw_ring(
                &mut buf,
                w,
                h,
                cx as f32,
                (cy + 200) as f32,
                43. * scale,
                17. * scale,
                [255, 62, 255],
            );
            let found = detect_targets(&buf, w as u32, h as u32);
            assert_eq!(found.len(), 2, "{w}x{h}: {found:?}");
            for (kind, y) in [
                (DetectionKind::TargetOrange, cy),
                (DetectionKind::TargetNeon, cy + 200),
            ] {
                assert!(found.iter().any(|d| d.kind == kind
                    && (d.x + d.width / 2 - cx as i32).abs() <= 10
                    && (d.y + d.height / 2 - y as i32).abs() <= 10));
            }
        }
    }

    #[test]
    fn rejects_straight_laser_beam() {
        let (w, h) = (960usize, 504usize);
        let mut buf = vec![20u8; w * h * 4];
        for x in 100..860 {
            let y = 100 + (x - 100) / 2;
            if y + 4 < h {
                for dy in 0..5 {
                    let i = ((y + dy) * w + x) * 4;
                    buf[i] = 105;
                    buf[i + 1] = 200;
                    buf[i + 2] = 255;
                    buf[i + 3] = 255;
                }
            }
        }
        assert!(detect_targets(&buf, w as u32, h as u32).is_empty());
    }
}
