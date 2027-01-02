const OIL: &[[u8; 3]] = &[
    [254, 198, 80],
    [254, 198, 80],
    [252, 196, 79],
    [214, 167, 69],
    [173, 137, 61],
    [131, 107, 56],
    [115, 95, 53],
    [96, 84, 59],
    [77, 70, 57],
    [74, 68, 57],
    [74, 68, 57],
    [74, 68, 57],
    [87, 77, 58],
    [112, 94, 56],
    [121, 100, 54],
    [158, 126, 59],
    [198, 155, 66],
    [236, 184, 75],
    [254, 198, 80],
    [254, 198, 80],
];
const SMOOTHIE: &[[u8; 3]] = &[
    [254, 198, 80],
    [250, 195, 79],
    [232, 181, 74],
    [164, 131, 60],
    [121, 99, 55],
    [99, 86, 59],
    [74, 69, 57],
    [74, 68, 57],
    [74, 68, 57],
    [74, 68, 57],
    [74, 68, 57],
    [74, 68, 57],
    [74, 68, 57],
    [74, 68, 57],
    [74, 68, 57],
    [88, 78, 58],
    [111, 94, 56],
    [117, 96, 53],
    [118, 97, 53],
    [141, 114, 57],
    [176, 139, 61],
    [207, 162, 68],
    [244, 190, 77],
    [254, 198, 80],
];

fn contains(row: &[u8], pattern: &[[u8; 3]]) -> bool {
    row.windows(pattern.len() * 4).step_by(4).any(|window| {
        window.chunks_exact(4).zip(pattern).all(|(px, target)| {
            px[2].abs_diff(target[0]) <= 4
                && px[1].abs_diff(target[1]) <= 4
                && px[0].abs_diff(target[2]) <= 4
        })
    })
}

fn multiplier(bgra: &[u8], width: usize) -> f64 {
    let mut oil = false;
    for row in bgra.chunks_exact(width * 4) {
        if contains(row, SMOOTHIE) {
            return 1.25;
        }
        oil |= contains(row, OIL);
    }
    if oil {
        1.2
    } else {
        1.0
    }
}

pub(super) fn read(rbx: &crate::roblox::RobloxWindow) -> f64 {
    crate::roblox::capture_client_region(rbx.hwnd, 0, 48, rbx.width, 54)
        .ok()
        .filter(|img| img.width > 0)
        .map_or(1.0, |img| multiplier(&img.bgra, img.width as usize))
}

#[test]
fn smoothie_takes_priority_over_oil() {
    fn row(pattern: &[[u8; 3]]) -> Vec<u8> {
        pattern
            .iter()
            .flat_map(|&[r, g, b]| [b, g, r, 255])
            .collect()
    }
    let mut data = row(OIL);
    data.resize(128, 0);
    assert_eq!(multiplier(&data, 32), 1.2);
    data.extend(row(SMOOTHIE));
    data.resize(256, 0);
    assert_eq!(multiplier(&data, 32), 1.25);
    assert_eq!(multiplier(&[0; 128], 32), 1.0);
}
