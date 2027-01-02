struct Glyph {
    width: usize,
    height: usize,
    points: &'static [u8],
}

const fn templates() -> [Glyph; 11] {
    let mut bytes = include_bytes!("digit_masks.bin") as &[u8];
    let mut out = [const {
        Glyph {
            width: 0,
            height: 0,
            points: &[],
        }
    }; 11];
    let mut i = 0;
    while i < 11 {
        let (header, rest) = bytes.split_at(3);
        let (points, next) = rest.split_at(header[2] as usize * 3);
        out[i] = Glyph {
            width: header[0] as usize,
            height: header[1] as usize,
            points,
        };
        bytes = next;
        i += 1;
    }
    out
}
static GLYPHS: [Glyph; 11] = templates();

const WIDTH: usize = 38;
const HEIGHT: usize = 19;
type Tile = [[u8; WIDTH]; HEIGHT];

impl Glyph {
    fn score(&self, tile: &Tile, x: usize, y: usize) -> usize {
        let count = self.points.len() / 3;
        let mut missed = 0;
        for p in self.points.chunks_exact(3) {
            let v = tile[y + p[1] as usize][x + p[0] as usize];
            if !(if p[2] != 0 { v < 100 } else { v >= 200 }) {
                missed += 1;
                if missed * 100 > 15 * count {
                    return 0;
                }
            }
        }
        (count - missed) * 1000 / count
    }
}

pub(super) fn multiplier(img: &[u8], stride: usize, left: usize, bottom: usize) -> Option<u32> {
    let mut tile = [[0; WIDTH]; HEIGHT];
    for (dy, row) in tile.iter_mut().enumerate() {
        let start = ((bottom + 1 - HEIGHT + dy) * stride + left) * 4;
        for (v, p) in row
            .iter_mut()
            .zip(img[start..start + WIDTH * 4].chunks_exact(4))
        {
            *v = ((p[0] as u16 + p[1] as u16 + p[2] as u16) / 3) as u8;
        }
    }
    read(&tile)
}

fn read(tile: &Tile) -> Option<u32> {
    let anchor = &GLYPHS[10];
    let mut best = 0;
    let mut pos = None;
    for y in 0..=HEIGHT - anchor.height {
        for x in 0..=WIDTH - anchor.width {
            let score = anchor.score(tile, x, y);
            if score > best {
                best = score;
                pos = Some((x + anchor.width - 2, y));
            }
        }
    }
    let (mut nx, mut ny) = pos?;
    let mut result = None;
    for index in 0..3 {
        let min_x = if index == 0 {
            nx.saturating_sub(3)
        } else {
            nx.saturating_sub(1)
        };
        let mut hit = None;
        best = 0;
        for (digit, g) in GLYPHS[..10].iter().enumerate() {
            for y in ny.saturating_sub(6)..=ny.min(HEIGHT - g.height) {
                for x in min_x..=(nx + 3).min(WIDTH - g.width) {
                    let score = g.score(tile, x, y);
                    if score > best {
                        best = score;
                        hit = Some((digit, x + g.width - 2, y));
                    }
                }
            }
        }
        let Some((digit, x, y)) = hit else { break };
        result = Some(result.unwrap_or(0) * 10 + digit as u32);
        nx = x;
        ny = y;
    }
    result
}

#[cfg(test)]
mod tests {
    use super::*;
    fn draw(tile: &mut Tile, id: usize, x: usize) -> usize {
        let g = &GLYPHS[id];
        for p in g.points.chunks_exact(3) {
            tile[17 - g.height + p[1] as usize][x + p[0] as usize] =
                if p[2] != 0 { 30 } else { 230 };
        }
        x + g.width
    }
    #[test]
    fn reads_haste_and_does_not_repeat_one() {
        for n in 1..=10 {
            let mut tile = [[140; WIDTH]; HEIGHT];
            let mut x = draw(&mut tile, 10, 5);
            for digit in n.to_string().bytes() {
                x = draw(&mut tile, (digit - b'0') as usize, x);
            }
            assert_eq!(read(&tile), Some(n));
        }
    }
    #[test]
    fn requires_both_anchor_and_number() {
        let mut tile = [[240; WIDTH]; HEIGHT];
        assert_eq!(read(&tile), None);
        draw(&mut tile, 10, 5);
        assert_eq!(read(&tile), None);
        let mut tile = [[140; WIDTH]; HEIGHT];
        draw(&mut tile, 6, 20);
        assert_eq!(read(&tile), None);
    }
}
