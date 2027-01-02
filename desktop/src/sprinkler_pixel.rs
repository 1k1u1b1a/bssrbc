use std::collections::HashMap;

const MIN_CYAN: u8 = 238;
const MAX_R: u8 = 72;
const MAX_CHANNEL_GAP: u8 = 14;

pub const ANCHOR_X: f32 = crate::roblox::PLAYER_ANCHOR_X;
pub const ANCHOR_Y: f32 = crate::roblox::PLAYER_ANCHOR_Y;

pub const NORM_HEIGHT: f32 = 1009.0;
pub const ALIGN_RADIUS: f32 = 45.0;
pub const AXIS_DEADZONE: f32 = 31.5;

#[derive(Debug, Clone, PartialEq)]
pub struct SprinklerMatch {
    pub x: i32,
    pub y: i32,
    pub width: i32,
    pub height: i32,
    pub pixels: usize,
    pub center_x: f32,
    pub center_y: f32,
    pub offset_x: f32,
    pub offset_y: f32,
    pub distance: f32,
    pub aligned: bool,
    pub keys: &'static str,
}

#[inline]
pub fn is_sprinkler_pixel(b: u8, g: u8, r: u8) -> bool {
    b >= MIN_CYAN && g >= MIN_CYAN && r <= MAX_R && b.abs_diff(g) <= MAX_CHANNEL_GAP
}

pub fn alignment_keys(offset_x: f32, offset_y: f32, distance: f32) -> &'static str {
    if distance <= ALIGN_RADIUS {
        return "";
    }
    let horiz = if offset_x < -AXIS_DEADZONE {
        -1
    } else if offset_x > AXIS_DEADZONE {
        1
    } else {
        0
    };
    let vert = if offset_y < -AXIS_DEADZONE {
        -1
    } else if offset_y > AXIS_DEADZONE {
        1
    } else {
        0
    };
    match (horiz, vert) {
        (-1, -1) => "A+W",
        (1, -1) => "D+W",
        (-1, 1) => "A+S",
        (1, 1) => "D+S",
        (-1, 0) => "A",
        (1, 0) => "D",
        (0, -1) => "W",
        (0, 1) => "S",
        _ => "",
    }
}

struct CellStats {
    count: usize,
    min_x: i32,
    max_x: i32,
    min_y: i32,
    max_y: i32,
}

struct Component {
    count: usize,
    min_x: i32,
    max_x: i32,
    min_y: i32,
    max_y: i32,
}

pub fn detect_sprinklers(bgra: &[u8], width: u32, height: u32) -> Vec<SprinklerMatch> {
    let neon = find_clusters(bgra, width, height, false);
    if !neon.is_empty() {
        return neon;
    }
    find_clusters(bgra, width, height, true)
}

fn find_clusters(bgra: &[u8], width: u32, height: u32, tolerant: bool) -> Vec<SprinklerMatch> {
    let w = width as usize;
    let h = height as usize;
    if w == 0 || h == 0 || bgra.len() < w * h * 4 {
        return Vec::new();
    }

    let cell = (h as i32 / 64).clamp(6, 24);
    let mut grid: HashMap<(i32, i32), CellStats> = HashMap::new();

    for y in 0..h {
        let row_start = y * w * 4;
        let cy = y as i32 / cell;
        let row = &bgra[row_start..row_start + w * 4];
        for (x, px) in row.chunks_exact(4).enumerate() {
            let cyan = if tolerant {
                is_sprinkler_pixel(px[0], px[1], px[2])
            } else {
                px[0] >= 254 && px[1] >= 254 && px[2] <= 50
            };
            if cyan {
                let xi = x as i32;
                let yi = y as i32;
                let key = (xi / cell, cy);
                grid.entry(key)
                    .and_modify(|s| {
                        s.count += 1;
                        s.min_x = s.min_x.min(xi);
                        s.max_x = s.max_x.max(xi);
                        s.min_y = s.min_y.min(yi);
                        s.max_y = s.max_y.max(yi);
                    })
                    .or_insert(CellStats {
                        count: 1,
                        min_x: xi,
                        max_x: xi,
                        min_y: yi,
                        max_y: yi,
                    });
            }
        }
    }

    if grid.is_empty() {
        return Vec::new();
    }

    let keys: Vec<(i32, i32)> = grid.keys().copied().collect();
    let mut visited: HashMap<(i32, i32), ()> = HashMap::with_capacity(grid.len());
    let mut comps: Vec<Component> = Vec::new();

    for start in keys {
        if visited.contains_key(&start) {
            continue;
        }
        visited.insert(start, ());
        let mut stack = vec![start];
        let mut comp = Component {
            count: 0,
            min_x: i32::MAX,
            max_x: i32::MIN,
            min_y: i32::MAX,
            max_y: i32::MIN,
        };
        while let Some((cx, cy)) = stack.pop() {
            if let Some(s) = grid.get(&(cx, cy)) {
                comp.count += s.count;
                comp.min_x = comp.min_x.min(s.min_x);
                comp.max_x = comp.max_x.max(s.max_x);
                comp.min_y = comp.min_y.min(s.min_y);
                comp.max_y = comp.max_y.max(s.max_y);
            }
            for dx in -1..=1 {
                for dy in -1..=1 {
                    if dx == 0 && dy == 0 {
                        continue;
                    }
                    let nk = (cx + dx, cy + dy);
                    if grid.contains_key(&nk) && !visited.contains_key(&nk) {
                        visited.insert(nk, ());
                        stack.push(nk);
                    }
                }
            }
        }
        if comp.count >= 4 {
            comps.push(comp);
        }
    }

    let hf = h as f32;
    let merge_gap = (hf * 0.05).round() as i32;
    let max_span = (hf * 0.16).round() as i32;
    loop {
        let mut merged_any = false;
        'outer: for i in 0..comps.len() {
            for j in (i + 1)..comps.len() {
                let (a, b) = (&comps[i], &comps[j]);
                let gap_x = (a.min_x.max(b.min_x) - a.max_x.min(b.max_x)).max(0);
                let gap_y = (a.min_y.max(b.min_y) - a.max_y.min(b.max_y)).max(0);
                let min_x = a.min_x.min(b.min_x);
                let max_x = a.max_x.max(b.max_x);
                let min_y = a.min_y.min(b.min_y);
                let max_y = a.max_y.max(b.max_y);
                let span_w = max_x - min_x + 1;
                let span_h = max_y - min_y + 1;
                if gap_x <= merge_gap
                    && gap_y <= merge_gap
                    && span_w <= max_span
                    && span_h <= max_span
                {
                    comps[i] = Component {
                        count: a.count + b.count,
                        min_x,
                        max_x,
                        min_y,
                        max_y,
                    };
                    comps.swap_remove(j);
                    merged_any = true;
                    break 'outer;
                }
            }
        }
        if !merged_any {
            break;
        }
    }

    let scale_from_1080 = hf / 1080.0;
    let min_pixels = (48.0 * scale_from_1080 * scale_from_1080).round().max(16.0) as usize;
    let norm_scale = NORM_HEIGHT / hf;
    let (anchor_x, anchor_y) = crate::roblox::player_anchor(w as f32, hf);

    let mut matches: Vec<SprinklerMatch> = comps
        .into_iter()
        .filter(|c| {
            if !tolerant {
                return c.count >= min_pixels;
            }
            let w = c.max_x - c.min_x + 1;
            let h = c.max_y - c.min_y + 1;
            c.count >= 2 * min_pixels
                && w.max(h) <= max_span
                && w.max(h) <= 7 * w.min(h)
                && w.min(h) as f32 >= 4.0 * scale_from_1080
                && c.count * 10 >= (w * h) as usize
        })
        .map(|c| {
            let bw = c.max_x - c.min_x + 1;
            let bh = c.max_y - c.min_y + 1;
            let center_x = c.min_x as f32 + bw as f32 * 0.5;
            let center_y = c.min_y as f32 + bh as f32 * 0.5;
            let offset_x = (center_x - anchor_x) * norm_scale;
            let offset_y = (center_y - anchor_y) * norm_scale;
            let distance = offset_x.hypot(offset_y);
            let aligned = distance <= ALIGN_RADIUS;
            let keys = alignment_keys(offset_x, offset_y, distance);
            SprinklerMatch {
                x: c.min_x,
                y: c.min_y,
                width: bw,
                height: bh,
                pixels: c.count,
                center_x,
                center_y,
                offset_x,
                offset_y,
                distance,
                aligned,
                keys,
            }
        })
        .collect();

    matches.sort_by(|a, b| {
        a.distance
            .total_cmp(&b.distance)
            .then_with(|| b.pixels.cmp(&a.pixels))
    });
    matches
}

pub fn format_report(
    matches: &[SprinklerMatch],
    width: u32,
    height: u32,
) -> (bool, String, String) {
    if matches.is_empty() {
        return (
            false,
            format!("Live overlay ON · No cyan sprinkler pixels found on {width}x{height}. Click again to stop."),
            format!("Neon first, then compact cyan clusters with B/G >= {MIN_CYAN}, gap <= {MAX_CHANNEL_GAP}, R <= {MAX_R}"),
        );
    }
    let best = &matches[0];
    let status = if best.aligned {
        "ALIGNED".to_string()
    } else {
        format!("move {}", best.keys)
    };
    let summary = format!(
        "Live overlay ON · {} sprinkler(s) on {width}x{height} · closest: {}px, dx={:+.0} dy={:+.0} ({status}). Click again to stop.",
        matches.len(),
        best.pixels,
        best.offset_x,
        best.offset_y,
    );
    let raw = matches
        .iter()
        .enumerate()
        .map(|(i, m)| {
            let action = if m.aligned { "ALIGNED" } else { m.keys };
            format!(
                "#{} {}px at x={} y={} {}x{} center=({:.0},{:.0}) offset=({:+.0},{:+.0}) dist={:.0} [{}]",
                i + 1,
                m.pixels,
                m.x,
                m.y,
                m.width,
                m.height,
                m.center_x,
                m.center_y,
                m.offset_x,
                m.offset_y,
                m.distance,
                action,
            )
        })
        .collect::<Vec<_>>()
        .join("\n");
    (true, summary, raw)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn blank_bgra(w: u32, h: u32) -> Vec<u8> {
        vec![0u8; (w * h * 4) as usize]
    }

    fn fill_rect(buf: &mut [u8], w: u32, x0: u32, y0: u32, rw: u32, rh: u32, bgr: [u8; 3]) {
        for y in y0..(y0 + rh) {
            for x in x0..(x0 + rw) {
                let i = ((y * w + x) * 4) as usize;
                buf[i] = bgr[0];
                buf[i + 1] = bgr[1];
                buf[i + 2] = bgr[2];
                buf[i + 3] = 255;
            }
        }
    }

    #[test]
    fn pixel_threshold_separates_sprinkler_from_field_colors() {
        assert!(is_sprinkler_pixel(255, 255, 4));
        assert!(is_sprinkler_pixel(255, 255, 14));
        assert!(is_sprinkler_pixel(255, 255, 42));
        assert!(is_sprinkler_pixel(254, 254, 50));
        assert!(is_sprinkler_pixel(255, 253, 11));
        assert!(is_sprinkler_pixel(242, 240, 66));
        assert!(!is_sprinkler_pixel(255, 239, 30));
        assert!(!is_sprinkler_pixel(255, 229, 38));
        assert!(!is_sprinkler_pixel(255, 224, 38));
        assert!(!is_sprinkler_pixel(213, 240, 236));
        assert!(!is_sprinkler_pixel(73, 240, 163));
        assert!(!is_sprinkler_pixel(232, 155, 75));
        assert!(!is_sprinkler_pixel(235, 227, 68));
        assert!(!is_sprinkler_pixel(255, 255, 255));
        assert!(!is_sprinkler_pixel(60, 255, 60));
        assert!(!is_sprinkler_pixel(255, 189, 124));
    }

    #[test]
    fn recovers_partially_hidden_tinted_bars_at_client_sizes() {
        for (w, h) in [(1920, 1080), (1920, 1009), (1366, 768)] {
            let (x, y) = crate::roblox::player_anchor(w as f32, h as f32);
            let (x, y) = (x.round() as u32, y.round() as u32);
            for color in [[255, 253, 11], [242, 240, 66]] {
                let mut frame = blank_bgra(w, h);
                fill_rect(&mut frame, w, x - 34, y - 10, 21, 20, color);
                fill_rect(&mut frame, w, x + 13, y - 10, 21, 20, color);
                assert!(find_clusters(&frame, w, h, false).is_empty());
                let found = detect_sprinklers(&frame, w, h);
                assert_eq!(found.len(), 1);
                assert!(found[0].aligned);
                assert_eq!(found[0].width, 68);
            }
        }
    }

    #[test]
    fn weak_cyan_never_beats_neon_or_accepts_beams_panels_and_specks() {
        let mut frame = blank_bgra(1920, 1009);
        let dim = [245, 248, 56];
        fill_rect(&mut frame, 1920, 540, 535, 6, 6, dim);
        fill_rect(&mut frame, 1920, 210, 505, 100, 6, dim);
        fill_rect(&mut frame, 1920, 800, 140, 320, 50, dim);
        fill_rect(&mut frame, 1920, 1100, 480, 50, 25, [255, 229, 38]);
        assert!(detect_sprinklers(&frame, 1920, 1009).is_empty());
        fill_rect(&mut frame, 1920, 938, 485, 40, 28, dim);
        fill_rect(&mut frame, 1920, 1340, 490, 73, 24, [255, 255, 10]);
        let found = detect_sprinklers(&frame, 1920, 1009);
        assert_eq!(found.len(), 1);
        assert_eq!(found[0].x, 1340);
    }

    #[test]
    fn detects_vertical_and_horizontal_bars_and_ignores_noise() {
        let mut frame = blank_bgra(1920, 1080);
        fill_rect(&mut frame, 1920, 1066, 517, 38, 81, [255, 255, 10]);
        fill_rect(&mut frame, 1920, 200, 200, 2, 1, [255, 255, 0]);
        let found = detect_sprinklers(&frame, 1920, 1080);
        assert_eq!(found.len(), 1);
        assert_eq!((found[0].width, found[0].height), (38, 81));
        assert_eq!(found[0].keys, "D");

        let mut horiz = blank_bgra(1920, 1080);
        fill_rect(&mut horiz, 1920, 915, 519, 84, 30, [255, 254, 20]);
        let found = detect_sprinklers(&horiz, 1920, 1080);
        assert_eq!(found.len(), 1);
        assert!(found[0].aligned);
        assert_eq!(found[0].keys, "");

        let mut client = blank_bgra(1920, 1009);
        fill_rect(&mut client, 1920, 937, 479, 40, 40, [255, 255, 10]);
        let found = detect_sprinklers(&client, 1920, 1009);
        assert_eq!(found.len(), 1);
        assert!(found[0].aligned);
        assert!(found[0].offset_x.abs() < 0.6 && found[0].offset_y.abs() < 0.6);
    }

    #[test]
    fn merges_split_bar_and_sorts_multiple_sprinklers_by_distance() {
        let mut frame = blank_bgra(1920, 1080);
        fill_rect(&mut frame, 1920, 925, 562, 34, 30, [255, 255, 20]);
        fill_rect(&mut frame, 1920, 979, 562, 29, 30, [255, 255, 20]);
        fill_rect(&mut frame, 1920, 1280, 350, 40, 85, [255, 255, 20]);

        let found = detect_sprinklers(&frame, 1920, 1080);
        assert_eq!(found.len(), 2);
        assert_eq!(found[0].x, 925);
        assert_eq!(found[0].width, 83);
        assert!(found[0].distance < found[1].distance);
        assert!(found[1].pixels > found[0].pixels);
    }

    #[test]
    fn scales_minimum_cluster_size_for_768p() {
        let mut frame = blank_bgra(1366, 768);
        fill_rect(&mut frame, 1366, 680, 420, 10, 4, [255, 255, 15]);
        let found = detect_sprinklers(&frame, 1366, 768);
        assert_eq!(found.len(), 1);
        assert_eq!(found[0].pixels, 40);
    }
}
