use crate::roblox::CapturedImage;

const EDGE: [u8; 3] = [149, 144, 144];
const FILL: [u8; 3] = [242, 238, 238];

fn near(pixel: &[u8], color: [u8; 3]) -> bool {
    (0..3).all(|c| pixel[c].abs_diff(color[c]) <= 12)
}

pub(super) fn matches(image: &CapturedImage) -> bool {
    let (w, h) = (image.width as usize, image.height as usize);
    let at = |x: usize, y: usize| &image.bgra[4 * (y * w + x)..][..3];
    for (edge, inside, rows, strip, depth) in
        [(3, 8, 6, 50, 4), (2, 5, 4, 33, 3), (4, 11, 8, 67, 5)]
    {
        if w < strip || h < edge + rows {
            continue;
        }
        for y in rows..=h - edge {
            for x in edge..=w - inside {
                if !near(at(x, y), EDGE)
                    || !near(at(x, y - 1), FILL)
                    || !near(at(x - 1, y - 1), EDGE)
                {
                    continue;
                }
                let corner = (y - rows..y + edge).all(|j| {
                    (x - edge..x + inside)
                        .all(|i| near(at(i, j), if i < x || j >= y { EDGE } else { FILL }))
                });
                if !corner {
                    continue;
                }

                for j in (y.saturating_sub(24 * edge)..=y - depth).rev() {
                    let mut run = 0;
                    for i in x..w.min(x + 4 * strip) {
                        if (j..j + depth).all(|row| near(at(i, row), FILL)) {
                            run += 1;
                            if run == strip {
                                return true;
                            }
                        } else {
                            run = 0;
                        }
                    }
                }
            }
        }
    }
    false
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn both_samples_must_be_near_each_other() {
        let mut img = CapturedImage {
            width: 320,
            height: 100,
            bgra: vec![0; 320 * 100 * 4],
        };
        let paint = |img: &mut CapturedImage, x, y, color: [u8; 3]| {
            let start: usize = (y * 320usize + x) * 4usize;
            img.bgra[start..start + 3].copy_from_slice(&color);
        };
        let strip = |img: &mut CapturedImage, left: usize| {
            for y in 55..59 {
                for x in left..left + 50 {
                    paint(img, x, y, FILL);
                }
            }
        };
        strip(&mut img, 255);
        assert!(!matches(&img));
        for y in 0..9 {
            for x in 0..11 {
                paint(
                    &mut img,
                    20 + x,
                    70 + y,
                    if x < 3 || y >= 6 { EDGE } else { FILL },
                );
            }
        }
        assert!(!matches(&img));
        strip(&mut img, 60);
        assert!(matches(&img));
        for byte in &mut img.bgra {
            *byte = byte.saturating_sub(6);
        }
        assert!(matches(&img));
    }
}
