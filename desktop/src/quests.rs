use std::{collections::HashMap, sync::LazyLock};

use crate::{
    ocr::{edit_distance, ocr_fold_word, upscale_bgra, OcrResult, WinOcr},
    roblox::{
        capture_client_region, capture_window_frame, capture_window_region, crop_region,
        is_foreground, scale_rect_from_1080, CapturedImage, RobloxWindow,
    },
};

pub const QUEST_RECT_1080: (i32, i32, i32, i32) = (703, 334, 510, 375);

pub const QUEST_TRACKER_RECT_1080: (i32, i32, i32, i32) = (1550, 380, 365, 330);

const FIELDS: &[(&str, &str)] = &[
    ("sunflower", "sunf"),
    ("dandelion", "dand"),
    ("mushroom", "mush"),
    ("blue flower", "bff"),
    ("clover", "clov"),
    ("straw", "straw"),
    ("spider", "spid"),
    ("bam", "bamb"),
    ("pineapple", "pinap"),
    ("cactus", "cac"),
    ("pumpkin", "pump"),
    ("pine tree", "pine"),
    ("rose", "rose"),
    ("mountain top", "mtp"),
];

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum HivePreset {
    Red,
    Blue,
    White,
}

impl HivePreset {
    fn quest_profile(self) -> &'static str {
        match self {
            Self::Red => "red",
            Self::Blue => "blue",
            Self::White => "white",
        }
    }

    pub fn from_str(s: &str) -> Self {
        match s.to_ascii_lowercase().as_str() {
            "red" => Self::Red,
            "blue" => Self::Blue,
            "white" => Self::White,
            _ => Self::Blue,
        }
    }
}

#[derive(Debug, Clone, PartialEq)]
pub struct QuestEval {
    pub label: String,
    pub has_honey: bool,
    pub has_goo: bool,
    pub rating: f32,
}

#[derive(Debug, Clone)]
pub struct QuestChoice {
    pub quest_a: QuestEval,
    pub quest_b: QuestEval,
    pub picked: u8,
    pub raw_text: String,
    pub click_a: Option<(i32, i32)>,
    pub click_b: Option<(i32, i32)>,
}

const CONVERT: &str = "Convert at Hive";

impl QuestChoice {
    pub fn both_convert(&self) -> bool {
        self.quest_a.label == CONVERT && self.quest_b.label == CONVERT
    }

    pub fn enforce_playable_choice(&mut self, drive_round: bool) -> bool {
        if drive_round {
            return true;
        }
        match (self.quest_a.label.as_str(), self.quest_b.label.as_str()) {
            (CONVERT, CONVERT | "bad") | ("bad", CONVERT) => return false,
            (CONVERT, _) => self.picked = 2,
            (_, CONVERT) => self.picked = 1,
            _ => {}
        }
        true
    }

    pub fn prefer_r10_red(&mut self, preset: HivePreset, round: u32, already_rolled: bool) -> bool {
        if round != 10 || !matches!(preset, HivePreset::Red) {
            return false;
        }
        match (self.quest_a.label.as_str(), self.quest_b.label.as_str()) {
            ("red", "red") => {}
            ("red", _) => self.picked = 1,
            (_, "red") => self.picked = 2,
            ("blue", "white") | ("white", "blue") => return !already_rolled,
            _ => {}
        }
        false
    }
}

pub type QuestPriorities = HashMap<String, HashMap<String, i32>>;

#[derive(serde::Deserialize)]
struct QuestDefault {
    id: String,
    name: String,
    red: i32,
    blue: i32,
}

static QUEST_DEFAULTS: LazyLock<Vec<QuestDefault>> = LazyLock::new(|| {
    serde_json::from_str(include_str!("../../src/questPriorities.json"))
        .expect("invalid bundled quest priorities")
});

pub fn display_name(label: &str) -> String {
    let name = |id: &str| {
        QUEST_DEFAULTS
            .iter()
            .find(|q| q.id == id)
            .map(|q| q.name.as_str())
    };
    match label {
        CONVERT => CONVERT.to_owned(),
        "bad" => "Unknown Quest".into(),
        _ if priority_key(label) == "mixed" => label
            .split_whitespace()
            .filter_map(name)
            .collect::<Vec<_>>()
            .join(" + "),
        _ => name(priority_key(label)).unwrap_or(label).to_owned(),
    }
}

fn priority_key(label: &str) -> &str {
    match label {
        "blue red" => "red blue",
        "white red" => "red white",
        "white blue" => "blue white",
        "red blue" | "red white" | "blue white" => label,
        label if label.contains(' ') => {
            if label
                .split_whitespace()
                .all(|w| matches!(w, "red" | "blue" | "white"))
            {
                "red blue white"
            } else {
                "mixed"
            }
        }
        _ => label,
    }
}

fn rating_for(preset: HivePreset, label: &str, priorities: &QuestPriorities) -> f32 {
    if label == "bad" || label.is_empty() {
        return -1.0;
    }
    let profile = preset.quest_profile();
    let key = priority_key(label);
    if let Some(&value) = priorities.get(profile).and_then(|scores| scores.get(key)) {
        return value.clamp(0, 100) as f32;
    }
    QUEST_DEFAULTS
        .iter()
        .find(|q| q.id == key)
        .map_or(50.0, |q| {
            (if profile == "red" { q.red } else { q.blue }) as f32
        })
}

fn check_non_field_red(part: &str) -> String {
    if part.contains("convert") {
        return "bad".into();
    }
    if part.contains("pollen") {
        let has_red = part.contains("red");
        let has_blue = part.contains("blue");
        let has_white = part.contains("white");

        if has_red && has_blue && has_white {
            "red blue white".into()
        } else if has_red {
            if has_blue {
                "red blue".into()
            } else if has_white {
                "red white".into()
            } else {
                "red".into()
            }
        } else if has_blue {
            if has_white {
                "blue white".into()
            } else {
                "blue".into()
            }
        } else if has_white {
            "white".into()
        } else {
            "pollen".into()
        }
    } else if part.contains("honey") {
        "honey".into()
    } else {
        "bad".into()
    }
}

fn check_non_field_blue(part: &str) -> String {
    let mut positions: Vec<(usize, &str)> = Vec::new();
    if let Some(pos) = part.find("blue") {
        positions.push((pos, "blue"));
    }
    if let Some(pos) = part.find("red") {
        positions.push((pos, "red"));
    }
    if let Some(pos) = part.find("white") {
        positions.push((pos, "white"));
    }
    positions.sort_by_key(|(pos, _)| *pos);

    let result = positions
        .iter()
        .map(|(_, color)| *color)
        .collect::<Vec<_>>()
        .join(" ");

    if result.contains("red blue") || result.contains("blue red") {
        return result;
    }
    if result.contains("red white") || result.contains("white red") {
        return result;
    }
    if result.contains("blue white") || result.contains("white blue") {
        return result;
    }
    if matches!(result.as_str(), "blue" | "red" | "white") {
        return result;
    }
    if part.contains("convert") {
        return "bad".into();
    }
    if part.contains("pollen") {
        return "pollen".into();
    }
    if part.contains("honey") {
        return "honey".into();
    }
    "bad".into()
}

const OCR_VOCABULARY: &[&str] = &[
    "collect",
    "convert",
    "hive",
    "pollen",
    "honey",
    "goo",
    "red",
    "blue",
    "white",
    "sunflower",
    "dandelion",
    "mushroom",
    "flower",
    "clover",
    "spider",
    "pineapple",
    "cactus",
    "pumpkin",
    "pine",
    "tree",
    "rose",
    "mountain",
    "top",
    "straw",
    "bam",
];

const OCR_STOP_WORDS: &[&str] = &[
    "a", "an", "and", "are", "as", "at", "by", "for", "from", "in", "is", "it", "of", "on", "or",
    "that", "the", "this", "to", "with", "you", "your",
];

static OCR_STOP_WORDS_FOLDED: LazyLock<Vec<String>> =
    LazyLock::new(|| OCR_STOP_WORDS.iter().map(|w| ocr_fold_word(w)).collect());

fn vocabulary_match(token: &str) -> Option<&'static str> {
    if token.chars().all(|c| c.is_ascii_digit()) {
        return None;
    }
    let folded = ocr_fold_word(token);
    if folded.len() < 3 || OCR_STOP_WORDS_FOLDED.contains(&folded) {
        return None;
    }
    let mut best: Option<(&'static str, usize, usize)> = None;
    for &word in OCR_VOCABULARY {
        let target = ocr_fold_word(word);
        let distance = edit_distance(&folded, &target);
        let rank = if folded == target {
            Some((0usize, 0usize))
        } else if distance <= 1 {
            Some((1, distance))
        } else if target.len() >= 8 && distance <= 2 {
            Some((2, distance))
        } else if target.len() >= 3 && folded.starts_with(&target) {
            Some((3, folded.len() - target.len()))
        } else {
            None
        };
        let Some((tier, penalty)) = rank else {
            continue;
        };
        let better = match best {
            None => true,
            Some((current, ctier, cpenalty)) => {
                (tier, penalty) < (ctier, cpenalty)
                    || ((tier, penalty) == (ctier, cpenalty) && word.len() > current.len())
            }
        };
        if better {
            best = Some((word, tier, penalty));
        }
    }
    best.map(|(word, _, _)| word)
}

fn repair_ocr_text(text: &str) -> String {
    let mut repaired = String::with_capacity(text.len());
    let mut tokens = text
        .split(|c: char| !c.is_ascii_alphanumeric())
        .filter(|token| !token.is_empty())
        .peekable();
    while let Some(token) = tokens.next() {
        if !repaired.is_empty() {
            repaired.push(' ');
        }
        let lower = token.to_ascii_lowercase();
        if lower == "cottect" {
            repaired.push_str("collect");
            continue;
        }
        if lower == "600"
            && repaired.split_ascii_whitespace().next_back() == Some("collect")
            && tokens
                .peek()
                .is_some_and(|s| s.eq_ignore_ascii_case("reward"))
        {
            repaired.push_str("goo");
            continue;
        }
        let folded = ocr_fold_word(&lower);
        if lower.chars().all(|c| c.is_ascii_digit()) || OCR_STOP_WORDS_FOLDED.contains(&folded) {
            repaired.push_str(&lower);
            continue;
        }
        match vocabulary_match(&lower) {
            Some(word) => repaired.push_str(word),
            None => repaired.push_str(&lower),
        }
    }
    repaired
}

fn objective_evidence_count(text: &str) -> usize {
    let repaired = repair_ocr_text(&text.to_ascii_lowercase());
    let keywords = ["pollen", "honey", "goo", "convert", "hive"]
        .iter()
        .filter(|keyword| repaired.contains(**keyword))
        .count();
    let fields = FIELDS
        .iter()
        .filter(|(name, _)| repaired.contains(name))
        .count();
    keywords + fields
}

fn has_objective_evidence(text: &str) -> bool {
    objective_evidence_count(text) > 0
}

fn compact_lower(text: &str) -> String {
    text.chars()
        .filter(|c| c.is_ascii_alphanumeric())
        .map(|c| c.to_ascii_lowercase())
        .collect()
}

fn is_quest_prefix(token: &str) -> bool {
    matches!(
        token,
        "quest" | "ouest" | "qvest" | "quast" | "qu3st" | "qest" | "qust" | "cuest"
    )
}

fn normalize_quest_heading_tokens(raw: &str) -> String {
    let tokens: Vec<String> = raw
        .split(|c: char| !c.is_ascii_alphanumeric())
        .filter(|s| !s.is_empty())
        .map(|s| s.to_ascii_lowercase())
        .collect();
    let mut out = Vec::with_capacity(tokens.len());
    let mut i = 0;
    while i < tokens.len() {
        let tok = tokens[i].as_str();
        if let Some(rest) = ["quest", "ouest", "qvest", "quast", "qu3st", "qest", "ques"]
            .iter()
            .find_map(|p| tok.strip_prefix(p))
        {
            match rest {
                "a" | "4" => {
                    out.push("quest".to_string());
                    out.push("a".to_string());
                    i += 1;
                    continue;
                }
                "b" | "8" => {
                    out.push("quest".to_string());
                    out.push("b".to_string());
                    i += 1;
                    continue;
                }
                "" => {
                    if let Some(next) = tokens.get(i + 1) {
                        if matches!(next.as_str(), "a" | "4") {
                            out.push("quest".to_string());
                            out.push("a".to_string());
                            i += 2;
                            continue;
                        }
                        if matches!(next.as_str(), "b" | "8") {
                            out.push("quest".to_string());
                            out.push("b".to_string());
                            i += 2;
                            continue;
                        }
                    }
                }
                _ => {}
            }
        }
        out.push(tokens[i].clone());
        i += 1;
    }
    out.join(" ")
}

fn quest_lower(raw_text: &str) -> String {
    normalize_quest_heading_tokens(raw_text)
}

fn split_quest_sides(lower: &str) -> Option<(&str, &str)> {
    lower
        .split_once("quest b")
        .or_else(|| lower.split_once("questb"))
}

fn quest_headings_present(raw_text: &str) -> bool {
    let compact = compact_lower(&normalize_quest_heading_tokens(raw_text));
    compact.contains("questa") && compact.contains("questb")
}

fn has_any_quest_word(raw_text: &str) -> bool {
    raw_text
        .split(|c: char| !c.is_ascii_alphanumeric())
        .filter(|s| !s.is_empty())
        .any(|tok| {
            let lower = tok.to_ascii_lowercase();
            is_quest_prefix(&lower)
                || ["quest", "ouest", "qvest", "quast", "qu3st", "qest"]
                    .iter()
                    .any(|p| lower.starts_with(p) && lower.len() <= p.len() + 1)
        })
}

pub(crate) fn objective_tokens(text: &str) -> Vec<&'static str> {
    let repaired = repair_ocr_text(&text.to_ascii_lowercase());
    let mut tokens = Vec::new();
    for part in repaired.split("collect").flat_map(|s| s.split(" and ")) {
        let mut named = false;
        for &(name, abbr) in FIELDS {
            if part.contains(name) {
                named = true;
                if !tokens.contains(&abbr) {
                    tokens.push(abbr);
                }
            }
        }
        if !named && ["pollen", "goo"].iter().any(|kw| part.contains(kw)) {
            for color in ["red", "blue", "white"] {
                if part.split_ascii_whitespace().any(|w| w == color) && !tokens.contains(&color) {
                    tokens.push(color);
                }
            }
        }
    }
    tokens
}

fn evaluate_part(
    part: &str,
    preset: HivePreset,
    round: u32,
    current_minute: u32,
    priorities: &QuestPriorities,
) -> QuestEval {
    let red = preset.quest_profile() == "red";
    let lower = repair_ocr_text(&part.to_ascii_lowercase());
    let has_goo = lower.contains("goo");

    let compact: String = lower.chars().filter(char::is_ascii_alphanumeric).collect();
    if compact
        .split_once("convert")
        .is_some_and(|(_, rest)| rest.contains("hive") || rest.contains("h1ve"))
    {
        return QuestEval {
            label: CONVERT.into(),
            has_honey: lower.contains("honey"),
            has_goo,
            rating: -2.0,
        };
    }

    let tokens = objective_tokens(&lower);
    let named = tokens
        .iter()
        .any(|t| !matches!(*t, "red" | "blue" | "white"));

    let (label, has_honey) = match tokens.len() {
        1..=3 if named => (tokens.join(" "), lower.contains("honey")),
        4.. => ("bad".to_string(), false),
        _ => {
            let non_field = if red {
                check_non_field_red(&lower)
            } else {
                check_non_field_blue(&lower)
            };
            let label = if non_field == "bad" && has_goo {
                "pollen".to_owned()
            } else {
                non_field
            };
            (label, false)
        }
    };

    let base = rating_for(preset, &label, priorities);
    let rating = if named && tokens.len() <= 3 {
        let mut scores = tokens
            .iter()
            .map(|&token| {
                let priority = if tokens.len() == 1 {
                    base
                } else {
                    (base + rating_for(preset, token, priorities)) / 2.0
                };
                let mondo = token == "mtp" && (current_minute > 54 || current_minute < 15);
                let unfavorable = round > 7
                    && if red {
                        matches!(token, "bff" | "bamb" | "pine")
                    } else {
                        matches!(token, "mush" | "straw" | "rose")
                    };
                let color_penalty = round > 6 && red && token == "blue";
                if mondo || unfavorable || color_penalty {
                    priority * 0.1
                } else {
                    priority
                }
            })
            .collect::<Vec<_>>();
        scores.sort_by(f32::total_cmp);
        scores.iter().sum::<f32>() / scores.len() as f32
    } else if round > 6
        && if red {
            label.contains("blue")
        } else {
            label.contains("red") && label.contains(' ')
        }
    {
        base * 0.1
    } else {
        base
    };
    QuestEval {
        label,
        has_honey,
        has_goo,
        rating,
    }
}

pub fn evaluate_quests_from_text(
    raw_text: &str,
    preset: HivePreset,
    round: u32,
    current_minute: u32,
    priorities: &QuestPriorities,
) -> QuestChoice {
    let lower = quest_lower(raw_text);
    let (part1, part2) = split_quest_sides(&lower).unwrap_or((&lower, ""));

    let quest_a = evaluate_part(part1, preset, round, current_minute, priorities);
    let quest_b = evaluate_part(part2, preset, round, current_minute, priorities);

    let picked = if quest_b.rating > quest_a.rating
        || (quest_b.rating == quest_a.rating && quest_a.has_goo && !quest_b.has_goo)
    {
        2
    } else {
        1
    };

    QuestChoice {
        quest_a,
        quest_b,
        picked,
        raw_text: raw_text.to_string(),
        click_a: None,
        click_b: None,
    }
}

pub fn quest_text_looks_complete(raw_text: &str) -> bool {
    if !quest_headings_present(raw_text) || compact_lower(raw_text).len() <= 18 {
        return false;
    }
    let lower = quest_lower(raw_text);
    let Some((part_a, part_b)) = split_quest_sides(&lower) else {
        return false;
    };
    has_objective_evidence(part_a) && has_objective_evidence(part_b)
}

fn quest_region_native(client_w: i32, client_h: i32) -> (i32, i32, i32, i32) {
    let x = (client_w / 2 - 285).max(0);
    let right = (client_w / 2 + 285).min(client_w);
    let y = (client_h / 2 - 215).max(0);
    let bottom = (client_h / 2 + 215).min(client_h);
    (x, y, (right - x).max(1), (bottom - y).max(1))
}

fn quest_region_scaled(client_w: i32, client_h: i32) -> (i32, i32, i32, i32) {
    let (x, y, w, h) = QUEST_RECT_1080;
    scale_rect_from_1080(client_w, client_h, x, y, w, h)
}

fn ocr_image(ocr: &WinOcr, img: &CapturedImage, upscale: u32) -> Option<OcrResult> {
    let (pixels, width, height) = upscale_bgra(&img.bgra, img.width, img.height, upscale);
    ocr.recognize_bgra(&pixels, width, height).ok()
}

fn quest_layout_present(img: &CapturedImage) -> bool {
    let (w, h) = (img.width as usize, img.height as usize);
    if w < 490 || h < 400 {
        return false;
    }
    let pixel = |x: usize, y: usize| {
        let i = (y * w + x) * 4;
        &img.bgra[i..i + 3]
    };
    let (cx, cy) = (w / 2, h / 2);
    let divider = (cy - 100..cy + 120).step_by(10).filter(|&y| {
        let p = pixel(cx - 4, y);
        p[2].abs_diff(45) < 20 && p[1].abs_diff(103) < 20 && p[0].abs_diff(56) < 20
    });
    if divider.count() < 18 {
        return false;
    }
    [cx - 225, cx + 20].into_iter().all(|left| {
        let mut fill = 0;
        let mut reward = 0;
        for y in (cy - 115..cy + 125).step_by(10) {
            for x in (left..left + 200).step_by(10) {
                let p = pixel(x, y);
                if p[2].abs_diff(136) < 40 && p[1].abs_diff(189) < 40 && p[0].abs_diff(149) < 40 {
                    fill += 1;
                }
            }
        }
        for y in (cy + 132..cy + 180).step_by(2) {
            for x in (left..left + 200).step_by(2) {
                let p = pixel(x, y);
                if p[2] > 220 && p[1] > 210 && p[0] < 105 {
                    reward += 1;
                }
            }
        }
        fill >= 300 && reward >= 40
    })
}

fn quest_title_round(text: &str) -> Option<u32> {
    let title = compact_lower(text);
    let digits = title.strip_prefix("robobearchallengeround")?;
    let round = digits.parse::<u32>().ok()?;
    (1..=25).contains(&round).then_some(round)
}

pub(crate) fn read_quest_title(ocr: &WinOcr, mut title: CapturedImage) -> Option<u32> {
    for p in title.bgra.chunks_exact_mut(4) {
        let white = p[0] > 180 && p[2] > 180;
        p[..3].fill(if white { 0 } else { 255 });
    }
    let mut readings = [2, 3, 1]
        .into_iter()
        .filter_map(|scale| quest_title_round(&ocr_image(ocr, &title, scale)?.text));
    let a = readings.next()?;
    let b = readings.next()?;
    if a == b {
        return Some(a);
    }
    readings.find(|&n| n == a || n == b)
}

fn read_separate_cards(
    ocr: &WinOcr,
    img: &CapturedImage,
    rect: (i32, i32, i32, i32),
    preset: HivePreset,
    round: u32,
    current_minute: u32,
    priorities: &QuestPriorities,
) -> Option<QuestChoice> {
    if !quest_layout_present(img) {
        return None;
    }
    let (cx, cy) = (rect.2 / 2, rect.3 / 2);
    let read = |x| {
        let mut fallback = None;
        for (green, red, scale) in [(105, 100, 2), (135, 125, 3), (80, 80, 3)] {
            let mut card = crop_region(img, x, cy - 150, 236, 294).ok()?;
            for p in card.bgra.chunks_exact_mut(4) {
                let ink = p[1] < green && p[2] < red;
                p[..3].fill(if ink { 0 } else { 255 });
            }
            let Some(result) = ocr_image(ocr, &card, scale) else {
                continue;
            };
            let text = result.text;
            if has_objective_evidence(&text) {
                let quest = evaluate_part(&text, preset, round, current_minute, priorities);
                if quest.label != "bad" {
                    return Some(text);
                }
                fallback = Some(text);
            }
        }
        fallback
    };
    let left = read(cx - 245)?;
    let right = read(cx)?;
    let raw = quest_ocr_text_from_columns(&format!("{left} {right}"), &left, &right);
    if !quest_text_looks_complete(&raw) {
        return None;
    }
    let mut choice = evaluate_quests_from_text(&raw, preset, round, current_minute, priorities);
    choice.click_a = Some((rect.0 + cx - 127, rect.1 + cy));
    choice.click_b = Some((rect.0 + cx + 117, rect.1 + cy));
    Some(choice)
}

fn split_quest_columns_with_centers(
    result: &OcrResult,
    rect: (i32, i32, i32, i32),
    upscale: u32,
) -> ((String, Option<(i32, i32)>), (String, Option<(i32, i32)>)) {
    let scale = upscale.max(1) as f32;
    let split = rect.2 as f32 * scale / 2.0;
    let mut columns = [String::new(), String::new()];
    let mut bounds = [(f32::MAX, f32::MAX, f32::MIN, f32::MIN); 2];
    let mut counts = [0usize; 2];
    for word in result.lines.iter().flat_map(|line| &line.words) {
        let text = word.text.trim();
        if text.is_empty() {
            continue;
        }
        let side = usize::from(word.x + word.width * 0.5 >= split);
        if !columns[side].is_empty() {
            columns[side].push(' ');
        }
        columns[side].push_str(text);
        let b = &mut bounds[side];
        b.0 = b.0.min(word.x);
        b.1 = b.1.min(word.y);
        b.2 = b.2.max(word.x + word.width);
        b.3 = b.3.max(word.y + word.height);
        counts[side] += 1;
    }
    let to_center = |side: usize| {
        if counts[side] == 0 {
            return None;
        }
        let (min_x, min_y, max_x, max_y) = bounds[side];
        let cx = rect.0 + (((min_x + max_x) * 0.5) / scale).round() as i32;
        let cy = rect.1 + (((min_y + max_y) * 0.5) / scale).round() as i32;
        Some((cx, cy))
    };
    let [left, right] = columns;
    ((left, to_center(0)), (right, to_center(1)))
}

#[cfg(test)]
fn split_quest_columns(result: &OcrResult, crop_width: i32, upscale: u32) -> (String, String) {
    let ((left, _), (right, _)) =
        split_quest_columns_with_centers(result, (0, 0, crop_width, 1), upscale);
    (left, right)
}

fn quest_ocr_text_from_columns(raw_text: &str, left: &str, right: &str) -> String {
    let left_heading = compact_lower(&normalize_quest_heading_tokens(left)).contains("questa");
    let right_heading = compact_lower(&normalize_quest_heading_tokens(right)).contains("questb");
    let left_evidence = has_objective_evidence(left);
    let right_evidence = has_objective_evidence(right);
    match (left_heading, right_heading, left_evidence, right_evidence) {
        (true, true, _, _) => format!("{left}\n{right}"),
        (true, false, _, true) => format!("{left}\nQuest B {right}"),
        (false, true, true, _) => format!("Quest A {left}\n{right}"),
        (false, false, true, true) if has_any_quest_word(raw_text) => {
            format!("Quest A {left}\nQuest B {right}")
        }
        _ => raw_text.to_string(),
    }
}

#[cfg(test)]
fn quest_ocr_text(result: &OcrResult, crop_width: i32, upscale: u32) -> String {
    let (left, right) = split_quest_columns(result, crop_width, upscale);
    quest_ocr_text_from_columns(&result.text, &left, &right)
}

fn result_shows_quest_cards(
    result: &OcrResult,
    rect: (i32, i32, i32, i32),
    upscale: u32,
) -> (bool, bool) {
    if quest_headings_present(&result.text) {
        return (true, true);
    }
    let ((left, _), (right, _)) = split_quest_columns_with_centers(result, rect, upscale);
    let left_ev = has_objective_evidence(&left);
    let right_ev = has_objective_evidence(&right);
    if has_any_quest_word(&result.text) && left_ev && right_ev {
        return (true, true);
    }
    let maybe_visible = has_any_quest_word(&result.text) || (left_ev && right_ev);
    (false, maybe_visible)
}

fn frame_shows_quest_cards(ocr: &WinOcr, img: &CapturedImage, rect: (i32, i32, i32, i32)) -> bool {
    if quest_layout_present(img) {
        return true;
    }
    let Some(first) = ocr_image(ocr, img, 2) else {
        return false;
    };
    let (visible, retry) = result_shows_quest_cards(&first, rect, 2);
    if visible {
        return true;
    }
    if !retry {
        return false;
    }
    for upscale in [3u32, 1u32] {
        if let Some(res) = ocr_image(ocr, img, upscale) {
            if result_shows_quest_cards(&res, rect, upscale).0 {
                return true;
            }
        }
    }
    false
}

pub(crate) fn visible_quest_title(ocr: &WinOcr, rbx: &RobloxWindow) -> Option<CapturedImage> {
    let rect @ (x, y, w, h) = quest_region_native(rbx.width, rbx.height);
    let above = y.min(59);
    let foreground = is_foreground(rbx.hwnd);
    for desktop in [foreground, !foreground] {
        let panel = if desktop {
            capture_client_region(rbx.hwnd, x, y - above, w, h + above)
        } else {
            capture_window_region(rbx, x, y - above, w, h + above)
        };
        let Ok(panel) = panel else { continue };
        let Ok(cards) = crop_region(&panel, 0, above, w, h) else {
            continue;
        };
        if !cards.is_black() && frame_shows_quest_cards(ocr, &cards, rect) {
            return crop_region(&panel, 0, 0, w, above + 31).ok();
        }
    }
    None
}

pub fn quest_cards_visible(ocr: &WinOcr, rbx: &RobloxWindow) -> bool {
    visible_quest_title(ocr, rbx).is_some()
}

type QuestScore = (bool, u8, usize, usize);

fn eval_quest_result(
    res: &OcrResult,
    rect: (i32, i32, i32, i32),
    upscale: u32,
    preset: HivePreset,
    round: u32,
    current_minute: u32,
    priorities: &QuestPriorities,
) -> (QuestChoice, QuestScore) {
    let ((left, click_a), (right, click_b)) = split_quest_columns_with_centers(res, rect, upscale);
    let raw = quest_ocr_text_from_columns(&res.text, &left, &right);
    let mut choice = evaluate_quests_from_text(&raw, preset, round, current_minute, priorities);
    let mid_x = rect.0 + rect.2 / 2;
    if has_objective_evidence(&left) && click_a.is_some_and(|(x, _)| x < mid_x) {
        choice.click_a = click_a;
    }
    if has_objective_evidence(&right) && click_b.is_some_and(|(x, _)| x >= mid_x) {
        choice.click_b = click_b;
    }
    let complete = quest_text_looks_complete(&raw);
    let usable = u8::from(choice.quest_a.label != "bad") + u8::from(choice.quest_b.label != "bad");
    let evidence = objective_evidence_count(&raw);
    let score = (complete, usable, evidence, raw.len());
    (choice, score)
}

fn update_best_quest(
    best: &mut Option<(QuestChoice, QuestScore)>,
    choice: QuestChoice,
    score: QuestScore,
) -> bool {
    let perfect = score.0 && score.1 == 2;
    if best
        .as_ref()
        .map_or(true, |(_, best_score)| score > *best_score)
    {
        *best = Some((choice, score));
    }
    perfect
}

pub fn read_and_evaluate_quests(
    ocr: &WinOcr,
    rbx: &RobloxWindow,
    preset: HivePreset,
    round: u32,
    current_minute: u32,
    priorities: &QuestPriorities,
) -> Result<QuestChoice, String> {
    let native = quest_region_native(rbx.width, rbx.height);
    let scaled = quest_region_scaled(rbx.width, rbx.height);
    let mut best = None;
    let foreground = is_foreground(rbx.hwnd);
    for desktop in [foreground, !foreground] {
        let frame = if desktop {
            None
        } else {
            let Ok(frame) = capture_window_frame(rbx) else {
                continue;
            };
            Some(frame)
        };
        for rect in [native, scaled] {
            let (x, y, w, h) = rect;
            let img = match &frame {
                Some(frame) => crop_region(frame, x, y, w, h),
                None => capture_client_region(rbx.hwnd, x, y, w, h),
            };
            let Ok(img) = img else { continue };
            if img.is_black() {
                continue;
            }
            for upscale in [2, 3, 1] {
                if let Some(res) = ocr_image(ocr, &img, upscale) {
                    let (choice, score) = eval_quest_result(
                        &res,
                        rect,
                        upscale,
                        preset,
                        round,
                        current_minute,
                        priorities,
                    );
                    if update_best_quest(&mut best, choice, score) {
                        return Ok(best.unwrap().0);
                    }
                }
                if rect == native && upscale == 2 {
                    if let Some(choice) = read_separate_cards(
                        ocr,
                        &img,
                        rect,
                        preset,
                        round,
                        current_minute,
                        priorities,
                    ) {
                        if choice.quest_a.label != "bad" && choice.quest_b.label != "bad" {
                            return Ok(choice);
                        }
                    }
                }
            }
        }
    }
    best.map(|(choice, _)| choice)
        .ok_or_else(|| "Could not capture or recognize quest cards.".to_owned())
}

#[derive(Debug, Clone, Default)]
pub struct QuestCompletionStatus {
    pub active: bool,
    pub is_complete: bool,
    pub tracker_text: String,
}

fn has_active_fill(img: &CapturedImage) -> bool {
    let width = img.width as usize;
    let mut rows = 0;
    for row in img.bgra.chunks_exact(width * 4) {
        let mut run = 0;
        let found = row[(width / 3) * 4..].chunks_exact(4).any(|p| {
            let quit = p[2].abs_diff(230) <= 8 && p[1].abs_diff(66) <= 8 && p[0].abs_diff(44) <= 8;
            let task = p[2].abs_diff(244) <= 8 && p[1].abs_diff(108) <= 8 && p[0].abs_diff(85) <= 8;
            run = if quit || task { run + 1 } else { 0 };
            run >= 12
        });
        rows = if found { rows + 1 } else { 0 };
        if rows >= 3 {
            return true;
        }
    }
    false
}

fn tracker_status(text: String, red_fill: bool) -> QuestCompletionStatus {
    let lower = text.to_ascii_lowercase();
    let words = lower
        .split(|c: char| !c.is_ascii_alphanumeric())
        .filter(|s| !s.is_empty())
        .collect::<Vec<_>>();
    let normalized = words.join(" ");
    let active = red_fill
        || words.contains(&"quit")
        || (words.contains(&"time") && words.contains(&"round"));
    let return_prompt = ["return to robo", "talk to robo bear", "back to robo bear"]
        .iter()
        .any(|phrase| normalized.contains(phrase));
    let finished = words.iter().enumerate().any(|(i, word)| {
        if !matches!(*word, "complete" | "completed") {
            return false;
        }
        let prefix = &words[..i];
        let subject = prefix
            .iter()
            .rev()
            .find(|w| !w.bytes().all(|b| b.is_ascii_digit()));
        matches!(subject, Some(&"round" | &"quest" | &"challenge"))
    });
    QuestCompletionStatus {
        active,
        is_complete: !active && (return_prompt || finished),
        tracker_text: text,
    }
}

pub(crate) fn read_tracker(ocr: &WinOcr, img: &CapturedImage) -> QuestCompletionStatus {
    let (pixels, width, height) = upscale_bgra(&img.bgra, img.width, img.height, 2);
    let text = ocr
        .recognize_bgra(&pixels, width, height)
        .map(|r| r.text)
        .unwrap_or_default();
    tracker_status(text, has_active_fill(img))
}

pub fn check_quest_completion(ocr: &WinOcr, rbx: &RobloxWindow) -> QuestCompletionStatus {
    let (x, y, w, h) = QUEST_TRACKER_RECT_1080;
    let (x, y, w, h) = scale_rect_from_1080(rbx.width, rbx.height, x, y, w, h);
    let img = if is_foreground(rbx.hwnd) {
        capture_client_region(rbx.hwnd, x, y, w, h)
            .or_else(|_| capture_window_region(rbx, x, y, w, h))
    } else {
        capture_window_region(rbx, x, y, w, h)
            .or_else(|_| capture_client_region(rbx.hwnd, x, y, w, h))
    };
    img.map(|img| read_tracker(ocr, &img)).unwrap_or_default()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn saved_priorities_override_only_the_selected_profile() {
        let mut cfg: crate::config::MacroConfig =
            serde_json::from_str(r#"{"preset":"red"}"#).unwrap();
        assert!(cfg.quest_priorities.is_empty());
        cfg.quest_priorities.insert(
            "red".into(),
            HashMap::from([
                ("blue".into(), 100),
                ("red".into(), 0),
                ("mixed".into(), 99),
            ]),
        );
        cfg.quest_priorities
            .insert("white".into(), HashMap::from([("blue".into(), 1)]));
        let saved = serde_json::to_string(&cfg).unwrap();
        let loaded: crate::config::MacroConfig = serde_json::from_str(&saved).unwrap();
        let pick = |preset| {
            evaluate_quests_from_text(
                "Quest A Blue Pollen Quest B Red Pollen",
                preset,
                3,
                30,
                &loaded.quest_priorities,
            )
        };
        let choice = pick(HivePreset::Red);
        assert_eq!(choice.picked, 1);
        assert_eq!(choice.quest_b.rating, 0.0);
        assert_eq!(
            rating_for(HivePreset::Red, "spid rose", &loaded.quest_priorities),
            99.0
        );
        assert_eq!(pick(HivePreset::Blue).quest_a.rating, 80.0);
        assert_eq!(pick(HivePreset::White).picked, 2);
    }

    #[test]
    fn color_order_does_not_change_custom_priorities_or_route_labels() {
        let prefs = HashMap::from([("blue".into(), HashMap::from([("red blue".into(), 95)]))]);
        let choice = evaluate_quests_from_text(
            "Quest A Blue and Red Pollen Quest B Pine Tree Forest",
            HivePreset::Blue,
            1,
            30,
            &prefs,
        );
        assert_eq!(choice.quest_a.label, "blue red");
        assert_eq!(choice.quest_a.rating, 95.0);
        assert_eq!(choice.picked, 1);
    }

    #[test]
    fn require_positive_round_evidence() {
        for text in [
            "",
            "Robo Bear Challenge",
            "Round 4 Time 4:27",
            "QUIT",
            "Collect 200,000 Pollen",
            "Task complete",
            "Round complete QUIT",
        ] {
            assert!(!tracker_status(text.into(), false).is_complete);
        }
        assert!(!tracker_status("Round complete".into(), true).is_complete);
        assert!(tracker_status("Round 4 Complete!".into(), false).is_complete);
        assert!(tracker_status("Return to Robo Bear".into(), false).is_complete);
    }

    #[test]
    fn round_12_prefers_one_unfavorable_field_over_three_in_either_order() {
        let a = "Blue Flower Field and Bamboo Field and Pine Tree Forest";
        let b = "Dandelion Field and Bamboo Field and Rose Field";
        for (first, second, expected) in [(a, b, 2), (b, a, 1)] {
            let choice = evaluate_quests_from_text(
                &format!("Quest A {first} Quest B {second}"),
                HivePreset::Red,
                12,
                30,
                &Default::default(),
            );
            assert_eq!(choice.picked, expected);
        }
    }

    #[test]
    fn mixed_scores_respect_custom_fields_round_boundaries_and_mondo() {
        for preset in [HivePreset::Blue, HivePreset::White] {
            let scores = HashMap::from([
                ("mixed".into(), 40),
                ("rose".into(), 80),
                ("mtp".into(), 60),
            ]);
            let prefs = HashMap::from([(preset.quest_profile().into(), scores)]);
            let score = |round, minute| {
                evaluate_part(
                    "Rose Field and Mountain Top Field",
                    preset,
                    round,
                    minute,
                    &prefs,
                )
                .rating
            };
            assert_eq!(score(7, 15), 55.0);
            assert_eq!(score(8, 15), 28.0);
            assert_eq!(score(7, 55), 32.5);
            assert_eq!(score(8, 14), 5.5);
        }
    }

    #[test]
    fn keeps_both_disfavored_routes_and_picks_the_higher_rating() {
        let choice = evaluate_quests_from_text(
            "Quest A Mushroom Field Quest B Rose Field",
            HivePreset::Blue,
            9,
            30,
            &QuestPriorities::new(),
        );
        assert_eq!(choice.picked, 2);
        assert_eq!(choice.quest_b.label, "rose");
    }

    #[test]
    fn reports_use_quest_names_without_changing_route_tokens() {
        assert_eq!(display_name("red"), "Collect Red Pollen");
        assert_eq!(display_name("blue red"), "Collect Red and Blue Pollen");
        assert_eq!(display_name("spid rose"), "Spider Field + Rose Field");
        assert_eq!(display_name(CONVERT), CONVERT);
    }

    #[test]
    fn conversion_is_excluded_only_when_playing_the_quest() {
        for (text, safe) in [
            ("Quest A Convert at Hive Quest B Blue Pollen", 2),
            (
                "Quest A Red Pollen Quest B Rose Field and Convert at H1ve",
                1,
            ),
        ] {
            let mut choice =
                evaluate_quests_from_text(text, HivePreset::Red, 10, 30, &Default::default());
            choice.picked = 3 - safe;
            assert!(choice.enforce_playable_choice(true));
            assert_eq!(choice.picked, 3 - safe);
            assert!(choice.enforce_playable_choice(false));
            assert_eq!(choice.picked, safe);
        }
        for other in ["Convert at Hive", "???"] {
            let text = format!("Quest A Convert at Hive Quest B {other}");
            let mut choice =
                evaluate_quests_from_text(&text, HivePreset::Blue, 2, 30, &Default::default());
            assert!(!choice.enforce_playable_choice(false));
            assert!(choice.enforce_playable_choice(true));
        }
    }

    #[test]
    fn double_conversion_is_independent_of_fields_colors_and_preset() {
        for preset in [HivePreset::Red, HivePreset::Blue, HivePreset::White] {
            let read = |s| evaluate_quests_from_text(s, preset, 10, 30, &QuestPriorities::new());
            let pair = read("Quest A Convert 1,000 Red Pollen at your Hive. Quest\nB Collect Goo from Rose Field and CONVERT at H1ve");
            assert!(pair.both_convert());
            let single = read("Quest A Convert at Hive QuestB Collect Blue Pollen");
            assert!(!single.both_convert());
            assert_eq!(single.picked, 2);
            assert!(
                !read("Quest A Convert at Hive and Convert at Hive Quest B ???").both_convert()
            );
            assert!(!read("Quest A ??? Quest B ???").both_convert());
        }
    }

    #[test]
    fn r10_red_reroll_is_limited_to_one_and_preserves_fallback_priority() {
        let offer = |a, b| {
            evaluate_quests_from_text(
                &format!("Quest A Collect {a} Pollen Quest B Collect {b} Pollen"),
                HivePreset::Red,
                10,
                30,
                &QuestPriorities::new(),
            )
        };
        let preset = HivePreset::Red;
        {
            for mut pair in [offer("Blue", "White"), offer("White", "Blue")] {
                let priority = pair.picked;
                assert!(pair.prefer_r10_red(preset, 10, false));
                assert!(!pair.prefer_r10_red(preset, 10, true));
                assert_eq!(pair.picked, priority);
                assert!(!pair.prefer_r10_red(preset, 9, false));
            }
            for (mut pair, red) in [(offer("Red", "White"), 1), (offer("Blue", "Red"), 2)] {
                pair.picked = 3 - red;
                assert!(!pair.prefer_r10_red(preset, 10, true));
                assert_eq!(pair.picked, red);
            }
            assert!(!offer("Blue Flower Field", "White").prefer_r10_red(preset, 10, false));
        }
        for preset in [HivePreset::Blue, HivePreset::White] {
            assert!(!offer("Blue", "White").prefer_r10_red(preset, 10, false));
        }
    }

    #[test]
    fn reads_joined_quest_headings() {
        let choice = evaluate_quests_from_text(
            "QuestA Blue Pollen QuestB Red Pollen",
            HivePreset::Red,
            2,
            30,
            &QuestPriorities::new(),
        );
        assert_eq!(choice.picked, 2);
        assert_eq!(choice.quest_a.label, "blue");
        assert_eq!(choice.quest_b.label, "red");
    }

    #[test]
    fn unfinished_bar_blocks_even_misread_completion_text() {
        let mut img = CapturedImage {
            bgra: vec![0; 80 * 20 * 4],
            width: 80,
            height: 20,
        };
        for color in [[85, 108, 244, 255], [44, 66, 230, 255]] {
            for y in 4..8 {
                for x in 40..66 {
                    let i = (80 * y + x) * 4;
                    img.bgra[i..i + 4].copy_from_slice(&color);
                }
            }
            assert!(has_active_fill(&img));
            assert!(!tracker_status("Round complete".into(), has_active_fill(&img)).is_complete);
        }
    }

    #[test]
    fn picks_pine_over_rose_for_blue_hive() {
        let text = "Quest A\nCollect 500,000 Pollen from Rose Field\nQuest B\nCollect 500,000 Pollen from Pine Tree Forest";
        let choice =
            evaluate_quests_from_text(text, HivePreset::Blue, 5, 30, &QuestPriorities::new());
        assert_eq!(choice.quest_a.label, "rose");
        assert_eq!(choice.quest_b.label, "pine");
        assert_eq!(choice.picked, 2);
    }

    #[test]
    fn excludes_mountain_top_during_mondo_window() {
        let text = "Quest A\nCollect Pollen from Mountain Top Field\nQuest B\nCollect Pollen from Clover Field";
        let choice =
            evaluate_quests_from_text(text, HivePreset::Blue, 4, 5, &QuestPriorities::new());
        assert_eq!(choice.quest_a.label, "mtp");
        assert_eq!(choice.quest_b.label, "clov");
        assert_eq!(choice.picked, 2);
    }

    #[test]
    fn keeps_three_fields_three_colors_and_mixed_objectives() {
        let label =
            |text| evaluate_part(text, HivePreset::Red, 3, 25, &QuestPriorities::new()).label;
        assert_eq!(
            label("Collect Red Pollen Collect Blue Pollen Collect White Pollen"),
            "red blue white"
        );
        assert_eq!(
            label("Collect pollen from Rose Field and Spider Field and Pine Tree Forest"),
            "rose spid pine"
        );
        assert_eq!(
            label("Collect 40,000 Red Pollen. Collect pollen from Blue Flower Field"),
            "red bff"
        );
        assert_eq!(
            label("Collect Blue Pollen from the Blue Flower Field"),
            "bff"
        );
    }

    #[test]
    fn detects_goo_and_two_field_honey() {
        let text = "Quest A\nCollect Goo from Sunflower Field and Bamboo Field Honey\nQuest B\nConvert 100,000 Pollen";
        let choice =
            evaluate_quests_from_text(text, HivePreset::Blue, 3, 25, &QuestPriorities::new());
        assert_eq!(choice.quest_a.label, "sunf bamb");
        assert!(choice.quest_a.has_goo);
        assert!(choice.quest_a.has_honey);
        assert_eq!(choice.quest_b.label, "bad");
        assert_eq!(choice.picked, 1);
    }

    #[test]
    fn detects_complete_quest_reads() {
        assert!(quest_text_looks_complete(
            "Quest A\nCollect 500,000 Pollen from Rose Field\nQuest B\nCollect 500,000 Pollen from Pine Tree Forest"
        ));
        assert!(!quest_text_looks_complete(""));
        assert!(!quest_text_looks_complete(
            "Collect 500,000 Pollen from Rose Field"
        ));
        assert!(!quest_text_looks_complete("Quest A\nCollect Pollen"));
    }

    #[test]
    fn heading_or_reward_only_reads_are_incomplete() {
        for text in [
            "Quest A Quest B",
            "Quest A Reward: 22 Cogs Quest B Reward: 20 Cogs",
            "Quest A Collect Pollen Quest B",
            "Quest A Quest B Collect Pollen",
            "Collect Pollen from Rose Field Quest B Collect Pollen",
        ] {
            assert!(!quest_text_looks_complete(text), "{text}");
        }
        assert!(quest_text_looks_complete(
            "Quest A Convert Petten at the H1ve Reward 22 Cogs\nQuest B Collect White Pollen Reward 20 Cogs"
        ));
    }

    #[test]
    fn recovers_round_six_goo_opposite_conversion_without_rewriting_amounts() {
        let raw = "Choose a Quest A \u{2022} cottect 600. Reward: 16 Cogs Quest! Quest B \u{2022} Convert 800,000 Polten at the Hive. Reward: 16 Cogs";
        for (text, expected) in [
            (raw, 1),
            (
                "Quest A Convert at Hive Quest B Collect 600. Reward: 16 Cogs",
                2,
            ),
        ] {
            assert!(quest_text_looks_complete(text));
            let mut pair =
                evaluate_quests_from_text(text, HivePreset::Red, 6, 48, &Default::default());
            assert!(pair.enforce_playable_choice(false));
            assert_eq!(pair.picked, expected);
            let goo = if expected == 1 {
                &pair.quest_a
            } else {
                &pair.quest_b
            };
            assert!(goo.has_goo);
            assert_eq!(goo.label, "pollen");
        }
        for text in [
            "Collect 600,000 Pollen",
            "Collect 600 Pollen Reward",
            "600 Reward",
            "Collect 600",
        ] {
            assert!(!repair_ocr_text(text).contains("goo"));
        }
        assert!(!quest_text_looks_complete(
            "Quest A ??? Reward 16 Cogs Quest B Convert at Hive"
        ));
    }

    #[test]
    fn quest_reads_tolerate_ocr_keyword_typos_and_keep_common_words() {
        assert_eq!(
            repair_ocr_text("Convert 100,000 Red Pollen at your Hive and from the"),
            "convert 100 000 red pollen at your hive and from the"
        );
        assert!(!repair_ocr_text("at your Hive and").contains("goo"));
        let defaults = QuestPriorities::new();
        let choice = evaluate_quests_from_text(
            "Quest A Collect 500,000 Petten from Rose Field Quest B Collect 500,000 Pollen from B1ue Flower Field",
            HivePreset::Blue,
            3,
            30,
            &defaults,
        );
        assert_eq!(choice.quest_a.label, "rose");
        assert_eq!(choice.quest_b.label, "bff");
        let both = evaluate_quests_from_text(
            "Quest A Convert 300,000.000 Pollen at the Hive. Reward: 22 Cogs Quest B Convert 300,000.000 Petten at the H1ve. Reward: 20 Cogs",
            HivePreset::Red,
            2,
            30,
            &defaults,
        );
        assert!(both.both_convert());
    }

    fn ocr_word(text: &str, x: f32, y: f32) -> crate::ocr::OcrWord {
        crate::ocr::OcrWord {
            text: text.into(),
            x,
            y,
            width: 80.,
            height: 24.,
        }
    }

    fn ocr_line(words: Vec<crate::ocr::OcrWord>) -> crate::ocr::OcrLine {
        crate::ocr::OcrLine {
            text: words
                .iter()
                .map(|w| w.text.as_str())
                .collect::<Vec<_>>()
                .join(" "),
            words,
        }
    }

    #[test]
    fn pending_round_requires_an_unambiguous_challenge_title() {
        assert_eq!(quest_title_round("Robo Bear Challenge: Round 1"), Some(1));
        assert_eq!(quest_title_round("Robo BearChallenge: RoUnd 10"), Some(10));
        for text in [
            "Round 1",
            "Start Round 1 of Robo Bear's Challenge",
            "Robo Bear Challenge: Round",
            "Robo Bear Challenge: Round 0",
            "Robo Bear Challenge: Round 26",
            "Robo Bear Challenge: Round 1O",
            "Robo Bear Challenge: Round 1 Reward 10",
        ] {
            assert_eq!(quest_title_round(text), None, "{text}");
        }
    }

    #[test]
    fn quest_layout_requires_both_card_fills_divider_and_rewards() {
        let mut img = CapturedImage {
            width: 570,
            height: 430,
            bgra: [56, 103, 45, 255].repeat(570 * 430),
        };
        let paint =
            |img: &mut CapturedImage, x: usize, y: usize, w: usize, h: usize, color: [u8; 4]| {
                for row in y..y + h {
                    for col in x..x + w {
                        let i: usize = (row * 570 + col) * 4;
                        img.bgra[i..i + 4].copy_from_slice(&color);
                    }
                }
            };
        assert!(!quest_layout_present(&img));
        paint(&mut img, 44, 68, 228, 331, [149, 189, 136, 255]);
        paint(&mut img, 65, 365, 165, 16, [51, 255, 255, 255]);
        assert!(!quest_layout_present(&img));
        paint(&mut img, 288, 68, 227, 331, [149, 189, 136, 255]);
        assert!(!quest_layout_present(&img));
        paint(&mut img, 309, 365, 165, 16, [51, 255, 255, 255]);
        assert!(quest_layout_present(&img));
        paint(&mut img, 270, 68, 20, 331, [149, 189, 136, 255]);
        assert!(!quest_layout_present(&img));
    }

    #[test]
    fn opening_offer_rejects_garbage_and_obeys_red_priorities() {
        assert!(!quest_text_looks_complete("cVvl 157? üt..ll•l"));
        let left = "Quest A • Collect 20,000 White Pollen. • Collect 20,000 Red Pollen.";
        let right = "Quest B • Collect 60,000 Pollen.";
        let raw = quest_ocr_text_from_columns("", left, right);
        assert!(quest_text_looks_complete(&raw));
        let pick = |priorities: &QuestPriorities| {
            evaluate_quests_from_text(&raw, HivePreset::Red, 1, 44, priorities)
        };
        let choice = pick(&QuestPriorities::new());
        assert_eq!(choice.quest_a.label, "red white");
        assert_eq!(choice.quest_b.label, "pollen");
        assert_eq!(choice.picked, 2);
        let custom = HashMap::from([("red".into(), HashMap::from([("red white".into(), 99)]))]);
        assert_eq!(pick(&custom).picked, 1);
    }

    #[test]
    fn native_quest_region_covers_fixed_modal_at_all_resolutions() {
        for (w, h) in [(1920, 1080), (1920, 1009), (1366, 768), (1364, 697)] {
            let (x, y, rw, rh) = quest_region_native(w, h);
            let cx = w / 2;
            let cy = h / 2;
            let card_left = cx - 235;
            let card_right = cx + 235;
            let card_top = cy - 166;
            let card_bottom = cy + 166;
            assert!(
                x <= card_left && x + rw >= card_right,
                "{w}x{h}: x {x}+{rw}"
            );
            assert!(
                y <= card_top && y + rh >= card_bottom,
                "{w}x{h}: y {y}+{rh}"
            );
            assert!(rw > 0 && rh > 0);
        }
        let (sx, _, sw, _) = quest_region_scaled(1364, 697);
        let (nx, _, nw, _) = quest_region_native(1364, 697);
        assert!(sx > 1364 / 2 - 235, "scaled crop starts inside left card");
        assert!(nx <= 1364 / 2 - 235, "native crop covers left card");
        assert!(
            sx + sw < 1364 / 2 + 235,
            "scaled crop ends inside right card"
        );
        assert!(nx + nw >= 1364 / 2 + 235, "native crop covers right card");
    }

    #[test]
    fn quest_columns_split_correctly_at_each_upscale() {
        for upscale in [2u32, 3u32] {
            let s = upscale as f32;
            let result = OcrResult {
                text: "Quest A Pollen Quest B Honey".into(),
                lines: vec![ocr_line(vec![
                    ocr_word("Quest", 90.0 * s, 30.0 * s),
                    ocr_word("A", 170.0 * s, 30.0 * s),
                    ocr_word("Pollen", 90.0 * s, 55.0 * s),
                    ocr_word("Quest", 360.0 * s, 30.0 * s),
                    ocr_word("B", 440.0 * s, 30.0 * s),
                    ocr_word("Honey", 360.0 * s, 55.0 * s),
                ])],
            };
            let (left, right) = split_quest_columns(&result, 570, upscale);
            assert_eq!(left, "Quest A Pollen");
            assert_eq!(right, "Quest B Honey");
            assert_eq!(
                quest_ocr_text(&result, 570, upscale),
                "Quest A Pollen\nQuest B Honey"
            );
        }
    }

    #[test]
    fn quest_ocr_text_synthesizes_missing_heading_from_evidence() {
        let s = 2.0f32;
        let result = OcrResult {
            text: "Quest A Convert Pollen at the Hive Collect White Pollen Collect 500,000 Petten from B1ue Flower Field Reward 20 Cogs".into(),
            lines: vec![
                ocr_line(vec![
                    ocr_word("Quest", 90. * s, 30. * s),
                    ocr_word("A", 170. * s, 30. * s),
                ]),
                ocr_line(vec![
                    ocr_word("Convert", 90. * s, 55. * s),
                    ocr_word("Pollen", 90. * s, 70. * s),
                    ocr_word("at", 150. * s, 70. * s),
                    ocr_word("the", 180. * s, 70. * s),
                    ocr_word("Hive", 220. * s, 70. * s),
                    ocr_word("Collect", 90. * s, 90. * s),
                    ocr_word("White", 90. * s, 105. * s),
                    ocr_word("Pollen", 160. * s, 105. * s),
                ]),
                ocr_line(vec![
                    ocr_word("Collect", 340. * s, 55. * s),
                    ocr_word("500,000", 420. * s, 55. * s),
                    ocr_word("Petten", 340. * s, 70. * s),
                    ocr_word("from", 420. * s, 70. * s),
                    ocr_word("B1ue", 340. * s, 85. * s),
                    ocr_word("Flower", 420. * s, 85. * s),
                    ocr_word("Field", 510. * s, 85. * s),
                    ocr_word("Reward", 340. * s, 100. * s),
                    ocr_word("20", 420. * s, 100. * s),
                    ocr_word("Cogs", 460. * s, 100. * s),
                ]),
            ],
        };
        let raw = quest_ocr_text(&result, 570, 2);
        assert!(raw.contains("Quest B Collect"), "{raw}");
        assert!(quest_text_looks_complete(&raw));
        let choice =
            evaluate_quests_from_text(&raw, HivePreset::Blue, 3, 30, &QuestPriorities::new());
        assert_eq!(choice.quest_a.label, CONVERT);
        assert_eq!(choice.quest_b.label, "bff");
    }

    #[test]
    fn tolerates_ocr_misreads_of_quest_headings() {
        let defaults = QuestPriorities::new();
        for text in [
            "Ouest A Blue Pollen Ouest B Red Pollen",
            "Quest 4 Blue Pollen Quest 8 Red Pollen",
            "QvestA Blue Pollen QvestB Red Pollen",
            "Ques A Blue Pollen Ques B Red Pollen",
        ] {
            assert!(quest_headings_present(text), "{text}");
            assert!(quest_text_looks_complete(text), "{text}");
            let choice = evaluate_quests_from_text(text, HivePreset::Red, 2, 30, &defaults);
            assert_eq!(choice.quest_a.label, "blue", "{text}");
            assert_eq!(choice.quest_b.label, "red", "{text}");
            assert_eq!(choice.picked, 2, "{text}");
        }
        assert!(!quest_text_looks_complete(
            "Choose Quest A • cottect 600. Potten. Reward: 13 Cogs"
        ));
        let defaults = QuestPriorities::new();
        let partial = evaluate_quests_from_text(
            "Choose Quest A • cottect 600. Potten. Reward: 13 Cogs",
            HivePreset::Red,
            9,
            30,
            &defaults,
        );
        let full = evaluate_quests_from_text(
            "Quest A • cottect 600. Potten. Reward: 13 Cogs\nQuest B • Collect 24,000,000 Red Pollen. Reward: 18 Cogs",
            HivePreset::Red,
            9,
            30,
            &defaults,
        );
        let mut best = None;
        assert!(!update_best_quest(&mut best, partial, (false, 1, 1, 53)));
        assert!(update_best_quest(&mut best, full, (true, 2, 2, 95)));
        assert_eq!(best.unwrap().0.quest_b.label, "red");
        let s = 2.0f32;
        let non_quest = OcrResult {
            text: "Collect Red Pollen Collect Blue Pollen".into(),
            lines: vec![ocr_line(vec![
                ocr_word("Collect", 60. * s, 40. * s),
                ocr_word("Red", 120. * s, 40. * s),
                ocr_word("Pollen", 160. * s, 40. * s),
                ocr_word("Collect", 340. * s, 40. * s),
                ocr_word("Blue", 400. * s, 40. * s),
                ocr_word("Pollen", 440. * s, 40. * s),
            ])],
        };
        assert!(!quest_text_looks_complete(&quest_ocr_text(
            &non_quest, 570, 2
        )));
        let garbled = OcrResult {
            text: "Ouest Collect Red Pollen Reward 20 Cogs Collect Blue Pollen".into(),
            lines: vec![ocr_line(vec![
                ocr_word("Ouest", 60. * s, 20. * s),
                ocr_word("Collect", 60. * s, 40. * s),
                ocr_word("Red", 120. * s, 40. * s),
                ocr_word("Pollen", 160. * s, 40. * s),
                ocr_word("Collect", 340. * s, 40. * s),
                ocr_word("Blue", 400. * s, 40. * s),
                ocr_word("Pollen", 440. * s, 40. * s),
            ])],
        };
        assert!(quest_text_looks_complete(&quest_ocr_text(&garbled, 570, 2)));
    }
}
