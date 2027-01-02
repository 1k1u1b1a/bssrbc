use super::*;
use crate::ocr::upscale_bgra;

const MASKS: &[u8; 14385] = include_bytes!("drive_masks.bin");
const AFFORD: usize = 183 * 28;
const COG: usize = AFFORD + 113 * 28;
const ICONS: usize = COG + 37 * 21;
const ICON_BYTES: usize = 20 * 14 * 3;

fn rgb(img: &CapturedImage, x: i32, y: i32) -> [u8; 3] {
    if x < 0 || y < 0 || x >= img.width as i32 || y >= img.height as i32 {
        return [0; 3];
    }
    let i = (y as usize * img.width as usize + x as usize) * 4;
    [img.bgra[i + 2], img.bgra[i + 1], img.bgra[i]]
}

#[derive(Clone, Copy, Debug)]
pub(super) struct Spot {
    pub x: i32,
    pub y: i32,
    pub scale: f32,
}

impl Spot {
    pub fn offset(self, x: i32, y: i32) -> Self {
        Self {
            x: self.x + (x as f32 * self.scale).round() as i32,
            y: self.y + (y as f32 * self.scale).round() as i32,
            ..self
        }
    }

    fn pixel(self, img: &CapturedImage, x: i32, y: i32) -> [u8; 3] {
        let p = self.offset(x, y);
        rgb(img, p.x, p.y)
    }

    fn label(self, img: &CapturedImage, mask: &[u8], width: usize, margin: usize) -> bool {
        let height = mask.len() / width;
        let mut errors = 0;
        let limit = (height - 2 * margin) * width / 10;
        for row in margin..height - margin {
            for col in 0..width {
                let actual = self.pixel(img, col as i32, row as i32)[1];
                if (actual > 145) != (mask[row * width + col] > 145) {
                    errors += 1;
                    if errors > limit {
                        return false;
                    }
                }
            }
        }
        true
    }

    pub fn stop_label(self, img: &CapturedImage) -> Option<Stop> {
        for (result, mask, width, dx) in [
            (Stop::Capacity, &MASKS[..AFFORD], 183, -92),
            (Stop::Unaffordable, &MASKS[AFFORD..COG], 113, -55),
        ] {
            for dy in -3..=3 {
                for shift in -4..=4 {
                    if self.offset(dx + shift, -13 + dy).label(img, mask, width, 5) {
                        return Some(result);
                    }
                }
            }
        }
        None
    }

    pub fn enabled(self, img: &CapturedImage) -> bool {
        let green = [-75, 75].iter().all(|&x| {
            let [r, g, b] = self.pixel(img, x, 12);
            g > 85 && g > r.saturating_add(35) && g > b.saturating_add(30)
        });
        let mask = &MASKS[ICONS + 3 * ICON_BYTES..];
        green
            && (-3..=3).any(|dy| {
                (-4..=4).any(|dx| self.offset(-51 + dx, -13 + dy).label(img, mask, 100, 5))
            })
    }

    pub fn count(
        self,
        ocr: &WinOcr,
        img: &CapturedImage,
        drive: Option<DriveToBuy>,
    ) -> Option<u32> {
        let (corner, w, h) = if drive.is_some() {
            (self.offset(35, 38), 48, 32)
        } else {
            (self.offset(-171, 42), 75, 27)
        };
        let mut pixels = vec![255; ((w + 12) * (h + 12) * 4) as usize];
        for y in 0..h {
            for x in 0..w {
                if corner.pixel(img, x, y).iter().all(|&v| v > 228) {
                    let i = (((y + 6) * (w + 12) + x + 6) * 4) as usize;
                    pixels[i..i + 3].fill(0);
                }
            }
        }
        let repeated: Vec<u8> = pixels
            .chunks_exact((w + 12) as usize * 4)
            .flat_map(|row| row.repeat(4))
            .collect();
        for factor in [2, 3, 1, 4] {
            let (buf, width, height) =
                upscale_bgra(&repeated, (w + 12) as u32 * 4, (h + 12) as u32, factor);
            let res = ocr.recognize_bgra(&buf, width, height).ok()?;
            if let Some(n) = agreed_count(&res.text, drive) {
                return Some(n);
            }
        }
        None
    }
}

fn agreed_count(text: &str, drive: Option<DriveToBuy>) -> Option<u32> {
    let parse = |token: &str| {
        if let Some(d) = drive {
            let (n, capacity) = token.split_once('/')?;
            if capacity != "5" {
                return None;
            }
            return crate::rbc::drive_quantity(&format!("{} {n}/5", d.ocr_name()), d);
        }
        let digits = token.trim_start_matches(['x', 'X', '×']);
        if digits.is_empty() || digits.len() > 4 || !digits.bytes().all(|b| b.is_ascii_digit()) {
            return None;
        }
        digits.parse::<u32>().ok()
    };
    let mut counts = text.split_whitespace().filter_map(parse);
    let first = counts.next()?;
    (counts.next()? == first && counts.all(|n| n == first)).then_some(first)
}

pub(super) fn bar(img: &CapturedImage) -> Option<Spot> {
    let blue = |x, y| {
        let [r, g, b] = rgb(img, x, y);
        r.abs_diff(50) <= 14 && g.abs_diff(131) <= 22 && b > 213
    };
    let mid = img.width as i32 / 2;
    for y in (0..img.height as i32).rev() {
        if !blue(mid, y) || blue(mid, y + 1) {
            continue;
        }
        let mut left = mid;
        let mut right = mid;
        while blue(left - 1, y) {
            left -= 1;
        }
        while blue(right + 1, y) {
            right += 1;
        }
        let width = right - left + 1;
        if !(175..=465).contains(&width) {
            continue;
        }
        let scale = if width.abs_diff(306) <= 5 {
            1.
        } else {
            width as f32 / 306.
        };
        let center = Spot {
            x: (left + right + 1) / 2,
            y,
            scale,
        }
        .offset(0, -39);
        if [-140, 140]
            .iter()
            .all(|&dx| center.pixel(img, dx, 0).iter().all(|&v| v > 185))
        {
            return Some(center);
        }
    }
    None
}

pub(super) fn find_cog(img: &CapturedImage, scale: f32) -> Option<Spot> {
    let x = (191. * scale).round() as i32;
    for y in 0..img.height as i32 / 2 {
        for x in x - 4..=x + 4 {
            let p = Spot { x, y, scale };
            if p.pixel(img, 0, 0)[1] > 205
                && p.pixel(img, 2, 9)[1] < 145
                && p.label(img, &MASKS[COG..ICONS], 37, 0)
            {
                return Some(p);
            }
        }
    }
    None
}

pub(super) fn find_drive(img: &CapturedImage, drive: DriveToBuy, scale: f32) -> Option<Spot> {
    let index = match drive {
        DriveToBuy::Red => 0,
        DriveToBuy::White => 1,
        DriveToBuy::Blue => 2,
    };
    let start = ICONS + ICON_BYTES * index;
    let mask = &MASKS[start..start + ICON_BYTES];
    let x = (10. * scale).round() as i32;
    let mut best = None;
    let mut limit = 20 * 14 / 5;
    for y in 0..img.height as i32 - (65. * scale) as i32 {
        let p = Spot { x, y, scale };
        let matches = |i: usize| {
            let px = p.pixel(img, (i % 20) as i32 * 3, (i / 20) as i32 * 3);
            (0..3).all(|c| px[c].abs_diff(mask[3 * i + c]) <= 38)
        };
        if !matches(6 * 20 + 6) || !matches(7 * 20 + 13) {
            continue;
        }
        let errors = (0..280).filter(|&i| !matches(i)).take(limit).count();
        if errors < limit {
            best = Some(p);
            if errors == 0 {
                break;
            }
            limit = errors;
        }
    }
    best
}

pub(super) fn confirm(ocr: &WinOcr, img: &CapturedImage, drive: DriveToBuy) -> Option<(i32, i32)> {
    let expected = format!("use{}", drive.ocr_name().replace(' ', ""));
    let res = ocr.recognize_bgra(&img.bgra, img.width, img.height).ok()?;
    let title = res.lines.iter().find(|line| {
        let letters: String = line
            .text
            .chars()
            .filter(char::is_ascii_alphabetic)
            .collect();
        letters.eq_ignore_ascii_case(&expected)
    })?;
    let first = title.words.first()?;
    let last = title.words.last()?;
    let mid = (first.x + last.x + last.width) * 0.5;
    let yes = res.lines.iter().flat_map(|l| &l.words).find(|w| {
        w.text.eq_ignore_ascii_case("yes")
            && w.x < mid
            && (2.0..5.5).contains(&((w.y - first.y) / first.height))
    })?;
    let x = (yes.x + yes.width * 0.5) as i32;
    let y = (yes.y + yes.height * 0.5) as i32;
    let gap = mid as i32 - x;
    if !(2.5..5.5).contains(&(gap as f32 / first.height)) {
        return None;
    }
    let [r, g, b] = rgb(img, x - gap / 2, y);
    let [nr, ng, _] = rgb(img, x + gap * 5 / 2, y);
    (g > r.saturating_add(35) && g > b && nr > ng.saturating_add(65)).then_some((x, y))
}

#[cfg(test)]
mod tests {
    use super::*;
    use DriveToBuy::*;

    #[test]
    fn accept_consistent_counts_and_ignore_unreadable_or_conflicting_digits() {
        assert_eq!(agreed_count("x50 X50 x50 x50", None), Some(50));
        assert_eq!(agreed_count("x49 x49 x50", None), None);
        assert_eq!(agreed_count("x500", None), None);
        assert_eq!(agreed_count("1/5 1/5 1/5", Some(Red)), Some(1));
        assert_eq!(agreed_count("1/5 5/5", Some(White)), None);
        assert_eq!(agreed_count("7/5 7/5", Some(Blue)), None);
        assert_eq!(agreed_count("50 50", Some(Red)), None);
    }

    #[test]
    fn stop_labels_match_off_center_but_never_a_plain_button() {
        let mut img = CapturedImage {
            width: 340,
            height: 80,
            bgra: vec![0; 340 * 80 * 4],
        };
        let p = Spot {
            x: 170,
            y: 40,
            scale: 1.0,
        };
        assert_eq!(p.stop_label(&img), None);
        for (result, mask, width) in [
            (Stop::Capacity, &MASKS[..AFFORD], 183),
            (Stop::Unaffordable, &MASKS[AFFORD..COG], 113),
        ] {
            img.bgra.fill(0);
            for (i, &sample) in mask.iter().enumerate() {
                let x = 172 - width / 2 + i % width;
                let y = 25 + i / width;
                img.bgra[4 * (y * 340 + x) + 1] = sample;
            }
            assert_eq!(p.stop_label(&img), Some(result));
        }
    }

    #[test]
    fn icon_scan_ignores_quantity_and_other_drive_colors() {
        let mut img = CapturedImage {
            width: 100,
            height: 140,
            bgra: vec![0; 100 * 140 * 4],
        };
        let colors = [Red, White, Blue];
        for (index, drive) in colors.iter().enumerate() {
            let start = ICONS + index * ICON_BYTES;
            for (i, sample) in MASKS[start..start + ICON_BYTES].chunks_exact(3).enumerate() {
                let x = 10 + i % 20 * 3;
                let y = 40 + i / 20 * 3;
                let j = 4 * (y * 100 + x);
                img.bgra[j..j + 3].copy_from_slice(&[sample[2], sample[1], sample[0]]);
            }
            for other in colors {
                assert_eq!(
                    find_drive(&img, other, 1.).map(|p| p.y),
                    (other == *drive).then_some(40)
                );
            }
        }
    }
}
