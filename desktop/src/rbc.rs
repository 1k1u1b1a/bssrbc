#[path = "reward_dialog.rs"]
pub mod reward_dialog;

use crate::{
    detector::{Detection, DetectionKind, YoloDetector},
    input::{
        click_1080_careful, click_1080_quick, click_client_careful, hyper_sleep, rot_left,
        rot_right, walk, Key,
    },
    ocr::WinOcr,
    paths::{goto_field, FieldId},
    quests::{check_quest_completion, HivePreset, QuestChoice},
    roblox::{
        capture_client_region, capture_window_region, is_foreground, scale_rect_from_1080,
        CapturedImage, RobloxWindow,
    },
};

pub const ROBO_DIALOGUE_1080: (i32, i32) = (971, 790);
pub const ROBO_DIALOGUE_SPAM_CLIENT: (i32, i32) = (1171, 729);
pub const QUEST_A_1080: (i32, i32) = (810, 512);
pub const QUEST_B_1080: (i32, i32) = (1081, 479);
pub const START_ROUND_1080: (i32, i32) = (1058, 750);

pub const BEE_CARDS_RECT_1080: (i32, i32, i32, i32) = (650, 320, 620, 420);

#[derive(Debug, Clone, Copy, PartialEq, Eq, serde::Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum DriveToBuy {
    Red,
    White,
    Blue,
}

impl DriveToBuy {
    pub fn from_str(s: &str) -> Self {
        match s.to_ascii_lowercase().as_str() {
            "white" => Self::White,
            "blue" => Self::Blue,
            _ => Self::Red,
        }
    }

    pub fn ocr_name(self) -> &'static str {
        match self {
            Self::Red => "red drive",
            Self::White => "white drive",
            Self::Blue => "blue drive",
        }
    }
}

pub fn click_robo_dialogue(rbx: &RobloxWindow) {
    for _ in 0..15 {
        click_1080_quick(rbx, ROBO_DIALOGUE_1080.0, ROBO_DIALOGUE_1080.1);
        hyper_sleep(110);
    }
}

fn quest_choice_client_point(rbx: &RobloxWindow, choice: &QuestChoice) -> (i32, i32) {
    let ocr_pt = if choice.picked == 2 {
        choice.click_b
    } else {
        choice.click_a
    };
    if let Some((cx, cy)) = ocr_pt {
        return (
            cx.clamp(0, (rbx.width - 1).max(0)),
            cy.clamp(0, (rbx.height - 1).max(0)),
        );
    }
    let (x, y) = if choice.picked == 2 {
        QUEST_B_1080
    } else {
        QUEST_A_1080
    };
    crate::roblox::scale_point_from_1080(rbx.width, rbx.height, x, y)
}

pub fn click_quest_choice(rbx: &RobloxWindow, choice: &QuestChoice) {
    let (x, y) = quest_choice_client_point(rbx, choice);
    click_client_careful(rbx, x, y);
}

pub fn click_start_round(rbx: &RobloxWindow) {
    click_1080_careful(rbx, START_ROUND_1080.0, START_ROUND_1080.1);
}

const KNOWN_BEES: &[(&str, i32, i32)] = &[
    ("digital", 100, 100),
    ("bear", 99, 98),
    ("vicious", 90, 96),
    ("tabby", 98, 94),
    ("windy", 70, 86),
    ("gummy", 74, 76),
    ("festive", 78, 68),
    ("crimson", 82, 42),
    ("cobalt", 42, 81),
    ("photon", 72, 72),
    ("puppy", 30, 30),
    ("precise", 96, 52),
    ("spicy", 84, 24),
    ("vector", 83, 36),
    ("buoyant", 34, 83),
    ("tadpole", 62, 80),
    ("fuzzy", 76, 78),
    ("music", 68, 74),
    ("carpenter", 66, 56),
    ("baby", 64, 64),
    ("lion", 54, 54),
    ("ninja", 48, 66),
    ("diamond", 36, 70),
    ("demon", 56, 20),
    ("shy", 58, 28),
    ("rage", 60, 88),
    ("commander", 44, 44),
    ("demo", 1, 1),
    ("bubble", 26, 85),
    ("bucko", 28, 67),
    ("frosty", 24, 62),
    ("riley", 52, 22),
    ("fire", 50, 18),
    ("shocked", 46, 48),
    ("exhausted", 38, 38),
    ("honey", 32, 32),
    ("hasty", 81, 34),
    ("looker", 40, 41),
    ("brave", 45, 82),
    ("cool", 20, 58),
    ("bumble", 18, 55),
    ("rad", 47, 16),
    ("rascal", 43, 14),
    ("bomber", 33, 40),
    ("stubborn", 35, 35),
    ("basic", 97, 84),
];

fn score_bee(
    word: &str,
    preset: HivePreset,
    priorities: &std::collections::HashMap<String, i32>,
    digital_only: bool,
) -> Option<(&'static str, f32)> {
    let name = word
        .trim_matches(|c: char| !c.is_ascii_alphabetic())
        .to_ascii_lowercase();
    let name = name.strip_suffix("bee").unwrap_or(&name);
    if digital_only && name != "digital" {
        return None;
    }
    let &(id, red, blue) = KNOWN_BEES.iter().find(|&&(id, _, _)| id == name)?;
    let default = match preset {
        HivePreset::Red => red,
        HivePreset::Blue | HivePreset::White => blue,
    };
    Some((
        id,
        priorities.get(id).copied().unwrap_or(default).clamp(0, 100) as f32,
    ))
}

#[derive(Clone, Debug)]
pub struct BeeCard {
    pub id: &'static str,
    pub weight: f32,
    pub point: (i32, i32),
}

#[derive(Default)]
pub struct BeeDeal {
    pub cards: [Option<BeeCard>; 3],
    pub text: String,
}

impl BeeDeal {
    pub fn visible(&self) -> bool {
        let text = self.text.to_ascii_lowercase();
        let n = self.cards.iter().flatten().count();
        n > 0
            && !text.contains("quest")
            && (n >= 2
                || text.contains("bee")
                || text.contains("reroll")
                || self
                    .cards
                    .iter()
                    .flatten()
                    .any(|c| text.lines().any(|line| line.trim() == c.id)))
    }

    pub fn signature(&self) -> [Option<&'static str>; 3] {
        self.cards
            .each_ref()
            .map(|card| card.as_ref().map(|c| c.id))
    }

    pub fn best(&self, digital_only: bool) -> Option<&BeeCard> {
        self.cards
            .iter()
            .flatten()
            .filter(|c| !digital_only || c.id == "digital")
            .reduce(|a, b| {
                if b.weight > a.weight || (b.weight == a.weight && b.id == "digital") {
                    b
                } else {
                    a
                }
            })
    }
}

fn parse_deal(
    res: crate::ocr::OcrResult,
    origin: (i32, i32),
    scale: u32,
    preset: HivePreset,
    priorities: &std::collections::HashMap<String, i32>,
) -> BeeDeal {
    let mut deal = BeeDeal {
        text: res.text,
        ..Default::default()
    };
    let mut titles = Vec::new();
    for line in &res.lines {
        let lower = line.text.to_ascii_lowercase();
        if lower.contains("beequip") || lower.contains("mutation") {
            continue;
        }
        for (i, w) in line.words.iter().enumerate() {
            let Some((id, weight)) = score_bee(&w.text, preset, priorities, false) else {
                continue;
            };
            let x = (w.x + w.width * 0.5) / scale as f32;
            let y = (w.y + w.height * 0.5) / scale as f32;
            let named = w
                .text
                .trim_end_matches(|c: char| !c.is_ascii_alphabetic())
                .to_ascii_lowercase()
                .ends_with("bee")
                || line.words.get(i + 1).is_some_and(|next| {
                    next.text
                        .trim_matches(|c: char| !c.is_ascii_alphabetic())
                        .eq_ignore_ascii_case("bee")
                });
            if !named && line.words.len() != 1 && !lower.contains("lv") {
                continue;
            }
            titles.push((
                named,
                BeeCard {
                    id,
                    weight,
                    point: (origin.0 + x.round() as i32, origin.1 + y.round() as i32),
                },
            ));
        }
    }
    titles.sort_by_key(|(named, card)| (!named, card.point.1, card.point.0));
    let mut cards = Vec::<BeeCard>::new();
    for (_, card) in titles {
        if cards.iter().any(|c| {
            c.point.1.abs_diff(card.point.1) < 12 && c.point.0.abs_diff(card.point.0) < 100
        }) {
            continue;
        }
        cards.push(card);
        if cards.len() == 3 {
            break;
        }
    }
    cards.sort_by_key(|c| (c.point.1, c.point.0));
    for (slot, card) in deal.cards.iter_mut().zip(cards) {
        *slot = Some(card);
    }
    deal
}

fn deal_score(deal: &BeeDeal) -> (bool, usize) {
    (deal.visible(), deal.cards.iter().flatten().count())
}

fn read_bee_deal_image(
    ocr: &WinOcr,
    image: &CapturedImage,
    origin: (i32, i32),
    preset: HivePreset,
    priorities: &std::collections::HashMap<String, i32>,
) -> Result<BeeDeal, String> {
    let read = |scale| {
        let (pixels, w, h) =
            crate::ocr::upscale_bgra(&image.bgra, image.width, image.height, scale);
        ocr.recognize_bgra(&pixels, w, h)
            .map(|res| parse_deal(res, origin, scale, preset, priorities))
    };
    let mut best = read(2)?;
    if !best.visible() || best.signature().contains(&None) {
        for scale in [3, 1] {
            if let Ok(other) = read(scale) {
                if deal_score(&other) > deal_score(&best) {
                    best = other;
                }
                if best.visible() && !best.signature().contains(&None) {
                    break;
                }
            }
        }
    }
    Ok(best)
}

fn read_bee_deal_rect(
    ocr: &WinOcr,
    rbx: &RobloxWindow,
    rect: (i32, i32, i32, i32),
    preset: HivePreset,
    priorities: &std::collections::HashMap<String, i32>,
) -> Result<BeeDeal, String> {
    let (sx, sy, sw, sh) = rect;
    let capture = |use_desktop: bool| {
        if use_desktop {
            capture_client_region(rbx.hwnd, sx, sy, sw, sh)
        } else {
            capture_window_region(rbx, sx, sy, sw, sh)
        }
    };
    let order = if is_foreground(rbx.hwnd) {
        [true, false]
    } else {
        [false, true]
    };
    let mut best: Option<BeeDeal> = None;
    let mut last_err = None;
    for use_desktop in order {
        let image = match capture(use_desktop) {
            Ok(img) => img,
            Err(err) => {
                last_err = Some(err);
                continue;
            }
        };
        match read_bee_deal_image(ocr, &image, (sx, sy), preset, priorities) {
            Ok(deal) => {
                let complete = deal.visible() && !deal.signature().contains(&None);
                if best
                    .as_ref()
                    .map_or(true, |b| deal_score(&deal) > deal_score(b))
                {
                    best = Some(deal);
                }
                if complete {
                    return Ok(best.unwrap());
                }
            }
            Err(err) => last_err = Some(err),
        }
    }
    best.ok_or_else(|| last_err.unwrap_or_else(|| "Could not read bee cards.".into()))
}

pub fn read_bee_deal(
    ocr: &WinOcr,
    rbx: &RobloxWindow,
    preset: HivePreset,
    priorities: &std::collections::HashMap<String, i32>,
) -> Result<BeeDeal, String> {
    let (rx, ry, rw, rh) = BEE_CARDS_RECT_1080;
    let scaled = scale_rect_from_1080(rbx.width, rbx.height, rx, ry, rw, rh);
    read_bee_deal_rect(ocr, rbx, scaled, preset, priorities)
}

pub fn inspect_bee_cards(
    ocr: &WinOcr,
    rbx: &RobloxWindow,
    preset: HivePreset,
    priorities: &std::collections::HashMap<String, i32>,
    digital_only: bool,
) -> Result<(Option<(String, f32, i32, i32)>, String), String> {
    let deal = read_bee_deal(ocr, rbx, preset, priorities)?;
    Ok((
        deal.best(digital_only)
            .map(|c| (c.id.to_string(), c.weight, c.point.0, c.point.1)),
        deal.text,
    ))
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct FavoriteFields {
    pub red: FieldId,
    pub blue: FieldId,
    pub white: FieldId,
}

impl Default for FavoriteFields {
    fn default() -> Self {
        Self {
            red: FieldId::Rose,
            blue: FieldId::PineTree,
            white: FieldId::Spider,
        }
    }
}

impl FavoriteFields {
    pub fn from_config(cfg: &crate::config::MacroConfig) -> Self {
        Self {
            red: FieldId::from_config_slug(&cfg.fav_field_red).unwrap_or(FieldId::Rose),
            blue: FieldId::from_config_slug(&cfg.fav_field_blue).unwrap_or(FieldId::PineTree),
            white: FieldId::from_config_slug(&cfg.fav_field_white).unwrap_or(FieldId::Spider),
        }
    }
}

pub fn quest_label_to_fields_with_favorites(
    label: &str,
    preset: HivePreset,
    favorites: FavoriteFields,
) -> Vec<FieldId> {
    let mut out = Vec::new();
    for token in label.split_whitespace() {
        let field = match token {
            "sunf" => FieldId::Sunflower,
            "dand" => FieldId::Dandelion,
            "mush" => FieldId::Mushroom,
            "bff" => FieldId::BlueFlower,
            "clov" => FieldId::Clover,
            "straw" => FieldId::Strawberry,
            "spid" => FieldId::Spider,
            "bamb" => FieldId::Bamboo,
            "pinap" => FieldId::Pineapple,
            "cac" => FieldId::Cactus,
            "pump" => FieldId::Pumpkin,
            "pine" => FieldId::PineTree,
            "rose" => FieldId::Rose,
            "mtp" => FieldId::MountainTop,
            "blue" => favorites.blue,
            "red" => favorites.red,
            "white" => favorites.white,
            "honey" | "pollen" => match preset {
                HivePreset::Red => favorites.red,
                HivePreset::Blue => favorites.blue,
                HivePreset::White => favorites.white,
            },
            _ => continue,
        };
        if !out.contains(&field) {
            out.push(field);
        }
    }
    out
}

#[allow(dead_code)]
pub fn quest_label_to_fields(label: &str, preset: HivePreset) -> Vec<FieldId> {
    quest_label_to_fields_with_favorites(label, preset, FavoriteFields::default())
}

pub fn parse_cogs_from_ocr(text: &str) -> Option<u32> {
    let lines: Vec<&str> = text.lines().collect();
    for (i, line) in lines.iter().enumerate() {
        let lower = line.to_ascii_lowercase();
        if lower.contains("cog") {
            let mut combined = lower.clone();
            if let Some(next) = lines.get(i + 1) {
                combined.push(' ');
                combined.push_str(&next.to_ascii_lowercase());
            }
            let nums: Vec<u32> = combined
                .split(|c: char| !c.is_ascii_digit())
                .filter(|s| !s.is_empty())
                .filter_map(|s| s.parse::<u32>().ok())
                .collect();
            if let Some(&val) = nums.last() {
                return Some(val);
            }
        }
    }
    None
}

pub fn drive_quantity(text: &str, drive: DriveToBuy) -> Option<u32> {
    let lower = text.to_ascii_lowercase();
    let (a, b) = lower.split_once(drive.ocr_name())?;
    let number = if a.trim().is_empty() {
        b.strip_prefix('s').unwrap_or(b)
    } else if b.trim().is_empty() {
        a
    } else {
        return None;
    };
    let raw = number.trim_matches(|c: char| c.is_whitespace() || "x×()[]".contains(c));
    let mut counts = raw.split('/').map(|s| s.trim().parse::<u32>().ok());
    let qty = counts.next()??;
    if let Some(cap) = counts.next() {
        if qty > cap? || counts.next().is_some() {
            return None;
        }
    }
    (qty <= 999).then_some(qty)
}

pub use crate::cactus_scan::COGMOWER_SETS_R10;

pub const COGMOWER_FIELDS_R20: &[FieldId] = &[
    FieldId::Bamboo,
    FieldId::Clover,
    FieldId::Pineapple,
    FieldId::Dandelion,
    FieldId::Sunflower,
    FieldId::Strawberry,
    FieldId::Cactus,
    FieldId::Pumpkin,
    FieldId::PineTree,
    FieldId::Rose,
];

fn detect_best_cogmower(detector: &mut YoloDetector, rbx: &RobloxWindow) -> Option<Detection> {
    let img = capture_client_region(rbx.hwnd, 0, 0, rbx.width, rbx.height).ok()?;
    let dets = detector
        .detect(&img.bgra, img.width, img.height, 0.35)
        .ok()?;
    dets.into_iter()
        .filter(|d| d.kind == DetectionKind::Cogmower)
        .max_by(|a, b| {
            a.confidence
                .partial_cmp(&b.confidence)
                .unwrap_or(std::cmp::Ordering::Equal)
        })
}

pub fn scan_field_for_cogmower(
    detector: &mut YoloDetector,
    rbx: &RobloxWindow,
) -> Option<Detection> {
    for step in 0..4 {
        if let Some(det) = detect_best_cogmower(detector, rbx) {
            return Some(det);
        }
        if step < 3 {
            rot_right(2);
            hyper_sleep(180);
        }
    }
    None
}

pub fn chase_and_kill_cogmowers(
    detector: &mut YoloDetector,
    rbx: &RobloxWindow,
    movespeed: f64,
    max_steps: usize,
) -> usize {
    let mut kills_or_engagements = 0;
    let (center_x, _) = crate::roblox::player_anchor(rbx.width as f32, rbx.height as f32);
    let deadzone = rbx.width as f32 * 0.12;

    for _ in 0..max_steps {
        let Some(det) = scan_field_for_cogmower(detector, rbx) else {
            break;
        };
        kills_or_engagements += 1;

        let det_cx = det.x as f32 + det.width as f32 * 0.5;
        let offset = det_cx - center_x;
        if offset < -deadzone {
            rot_left(1);
            hyper_sleep(80);
        } else if offset > deadzone {
            rot_right(1);
            hyper_sleep(80);
        }

        walk(2.5, &[Key::W], movespeed);
        hyper_sleep(250);
    }

    kills_or_engagements
}

fn scout_and_clear_field(
    detector: &mut YoloDetector,
    ocr: &WinOcr,
    rbx: &RobloxWindow,
    field: FieldId,
    movespeed: f64,
    hive_slot: u8,
) -> (usize, bool) {
    if !crate::paths::reset_and_wait_hive(ocr, rbx, 7500) {
        return (0, false);
    }
    if !goto_field(ocr, rbx, field, movespeed, hive_slot) {
        return (0, false);
    }
    hyper_sleep(400);

    let engagements = chase_and_kill_cogmowers(detector, rbx, movespeed, 24);
    let status = check_quest_completion(ocr, rbx);
    (engagements, status.is_complete)
}

pub fn hunt_cogmowers_across_fields(
    detector: &mut YoloDetector,
    ocr: &WinOcr,
    rbx: &RobloxWindow,
    movespeed: f64,
    hive_slot: u8,
    round: u32,
) -> bool {
    if round >= 20 {
        for &field in COGMOWER_FIELDS_R20 {
            let (_, done) = scout_and_clear_field(detector, ocr, rbx, field, movespeed, hive_slot);
            if done {
                return true;
            }
        }
        return false;
    }

    for set in COGMOWER_SETS_R10 {
        for &field in set {
            let (engagements, done) =
                scout_and_clear_field(detector, ocr, rbx, field, movespeed, hive_slot);
            if done {
                return true;
            }
            if engagements > 0 {
                break;
            }
        }
    }
    false
}

#[cfg(test)]
mod tests {
    #[test]
    fn stacked_bees_follow_priority_and_click_the_correct_row() {
        use crate::ocr::{OcrLine, OcrResult, OcrWord};
        let line = |name: &str, y: f32| OcrLine {
            text: format!("* {name} Bee (Lvl 21)"),
            words: [name, "Bee"]
                .into_iter()
                .map(|word| OcrWord {
                    text: word.into(),
                    x: 434.,
                    y,
                    width: 120.,
                    height: 24.,
                })
                .collect(),
        };
        let frame = OcrResult {
            text: "Choose a Bee!".into(),
            lines: vec![
                line("Precise", 526.),
                line("Brave", 194.),
                line("Commander", 360.),
            ],
        };
        let parse = |prefs| parse_deal(frame.clone(), (333, 235), 2, HivePreset::Red, &prefs);
        let deal = parse(Default::default());
        assert_eq!(
            deal.signature(),
            [Some("brave"), Some("commander"), Some("precise")]
        );
        let best = deal.best(false).unwrap();
        assert_eq!(best.id, "precise");
        assert!((479..557).contains(&best.point.1));
        let custom = parse(std::collections::HashMap::from([("commander".into(), 100)]));
        assert_eq!(custom.best(false).unwrap().id, "commander");
        assert!((396..474).contains(&custom.best(false).unwrap().point.1));
        let repeated = parse_deal(
            OcrResult {
                text: frame.text,
                lines: vec![
                    line("Brave", 194.),
                    line("Brave", 360.),
                    line("Precise", 526.),
                ],
            },
            (333, 235),
            2,
            HivePreset::Red,
            &Default::default(),
        );
        assert_eq!(
            repeated.signature(),
            [Some("brave"), Some("brave"), Some("precise")]
        );
    }

    #[test]
    fn one_card_is_enough_only_outside_quest_screen() {
        let mut deal = super::BeeDeal::default();
        deal.cards[1] = Some(super::BeeCard {
            id: "brave",
            weight: 46.,
            point: (10, 20),
        });
        deal.text = "Brave Bee".into();
        assert!(deal.visible());
        deal.text = "Quest A\nBrave Bee".into();
        assert!(!deal.visible());
        deal.text = "Brave".into();
        assert!(deal.visible());
    }

    #[test]
    fn bee_preferences_and_digital_search() {
        let prefs = std::collections::HashMap::from([("precise".to_string(), 0)]);
        let score = |word, only| super::score_bee(word, super::HivePreset::Red, &prefs, only);
        assert_eq!(score("Precise", false), Some(("precise", 0.0)));
        assert_eq!(score("FuzzyBee!", false), Some(("fuzzy", 76.0)));
        assert_eq!(score("Precise", true), None);
        assert_eq!(score("DIGITAL", true), Some(("digital", 100.0)));
        assert_eq!(score("upgrade", false), None);
    }

    use super::*;

    #[test]
    fn deals_use_scaled_card_positions_and_explicit_names() {
        use crate::ocr::{OcrLine, OcrResult, OcrWord};
        let line = |x: f32, name: &str| OcrLine {
            text: name.to_owned(),
            words: vec![OcrWord {
                x,
                y: 40.,
                width: 40.,
                height: 20.,
                text: name.to_owned(),
            }],
        };
        let frame = OcrResult {
            text: String::new(),
            lines: vec![
                line(60., "Honey"),
                line(60., "DigitalBee"),
                line(400., "Basic"),
                line(710., "Vector"),
            ],
        };
        let priorities = std::collections::HashMap::from([
            ("digital".to_string(), 0),
            ("basic".to_string(), 100),
        ]);
        let deal = parse_deal(frame, (300, 205), 2, HivePreset::Red, &priorities);
        assert_eq!(
            deal.signature(),
            [Some("digital"), Some("basic"), Some("vector")]
        );
        assert_eq!(deal.best(false).unwrap().id, "basic");
        assert_eq!(deal.best(true).unwrap().point, (340, 230));
    }
    #[test]
    fn inventory_counts_are_color_specific() {
        assert_eq!(drive_quantity("Blue Drive x3", DriveToBuy::Blue), Some(3));
        assert_eq!(drive_quantity("x1 Red Drive", DriveToBuy::Red), Some(1));
        assert_eq!(drive_quantity("Blue Drive 0", DriveToBuy::Blue), Some(0));
        assert_eq!(
            drive_quantity("Blue Drives (2/5)", DriveToBuy::Blue),
            Some(2)
        );
        assert_eq!(drive_quantity("Blue Drive 7/5", DriveToBuy::Blue), None);
        assert_eq!(drive_quantity("Blue Drive 5", DriveToBuy::White), None);
        assert_eq!(drive_quantity("Blue Drive 50 Cogs", DriveToBuy::Blue), None);
    }
    #[test]
    fn maps_double_field_and_color_quests() {
        for label in ["pollen", "honey"] {
            assert_eq!(
                quest_label_to_fields(label, HivePreset::Red),
                vec![FieldId::Rose]
            );
        }
        assert_eq!(
            quest_label_to_fields("sunf bamb", HivePreset::Blue),
            vec![FieldId::Sunflower, FieldId::Bamboo]
        );
        assert_eq!(
            quest_label_to_fields("pollen", HivePreset::Red),
            vec![FieldId::Rose]
        );
        assert_eq!(
            quest_label_to_fields("honey", HivePreset::Blue),
            vec![FieldId::PineTree]
        );
        let custom = FavoriteFields {
            red: FieldId::Strawberry,
            blue: FieldId::Bamboo,
            white: FieldId::Dandelion,
        };
        assert_eq!(
            quest_label_to_fields_with_favorites("red blue white", HivePreset::Red, custom),
            vec![FieldId::Strawberry, FieldId::Bamboo, FieldId::Dandelion]
        );
        assert_eq!(
            quest_label_to_fields_with_favorites("pollen", HivePreset::White, custom),
            vec![FieldId::Dandelion]
        );
    }

    #[test]
    fn parses_cogs_from_inventory_ocr() {
        assert_eq!(parse_cogs_from_ocr("Cogs\n85\nWhite Drive\n3"), Some(85));
        assert_eq!(parse_cogs_from_ocr("Cog x42"), Some(42));
        assert_eq!(parse_cogs_from_ocr("Honey\n1000"), None);
    }

    #[test]
    fn deal_score_prefers_visible_complete_deals() {
        let mut hidden = BeeDeal::default();
        hidden.cards[0] = Some(BeeCard {
            id: "brave",
            weight: 45.,
            point: (10, 10),
        });
        hidden.cards[1] = Some(BeeCard {
            id: "basic",
            weight: 51.,
            point: (10, 50),
        });
        hidden.text = "Quest A Brave Basic".into();
        let mut visible_one = BeeDeal::default();
        visible_one.cards[0] = Some(BeeCard {
            id: "precise",
            weight: 98.,
            point: (10, 10),
        });
        visible_one.text = "Precise Bee".into();
        let mut visible_two = BeeDeal::default();
        visible_two.cards[0] = visible_one.cards[0].clone();
        visible_two.cards[1] = Some(BeeCard {
            id: "spicy",
            weight: 84.,
            point: (10, 50),
        });
        visible_two.text = "Precise Bee\nSpicy Bee".into();
        assert!(deal_score(&visible_one) > deal_score(&hidden));
        assert!(deal_score(&visible_two) > deal_score(&visible_one));
    }

    #[test]
    fn recognizes_demo_bee_and_all_46_bees() {
        assert_eq!(KNOWN_BEES.len(), 46);
        assert_eq!(
            score_bee("Demo", HivePreset::Red, &Default::default(), false),
            Some(("demo", 1.0))
        );
        assert_eq!(
            score_bee("DemoBee", HivePreset::Blue, &Default::default(), false),
            Some(("demo", 1.0))
        );
        assert_eq!(
            score_bee("Demon", HivePreset::Red, &Default::default(), false),
            Some(("demon", 56.0))
        );
    }

    #[test]
    fn quest_click_prefers_ocr_then_1080_reference() {
        let rbx = RobloxWindow {
            hwnd: 0,
            title: String::new(),
            x: 0,
            y: 0,
            width: 1920,
            height: 1009,
        };
        let mut choice = crate::quests::evaluate_quests_from_text(
            "Quest A Blue Pollen Quest B Red Pollen",
            HivePreset::Red,
            1,
            30,
            &Default::default(),
        );
        assert_eq!(quest_choice_client_point(&rbx, &choice), (1081, 448));
        choice.picked = 1;
        assert_eq!(quest_choice_client_point(&rbx, &choice), (810, 478));
        choice.click_a = Some((815, 490));
        assert_eq!(quest_choice_client_point(&rbx, &choice), (815, 490));
    }
}
