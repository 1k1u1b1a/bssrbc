use crate::{
    input::{click_1080_careful, click_client_careful},
    ocr::{upscale_bgra, OcrResult, WinOcr},
    roblox::{
        capture_window_frame, crop_region, is_foreground, scale_rect_from_1080, CapturedImage,
        RobloxWindow,
    },
};

pub const UPGRADES_CARDS_RECT_1080: (i32, i32, i32, i32) = (690, 360, 500, 290);
pub const UPGRADES_COGS_RECT_1080: (i32, i32, i32, i32) = (520, 705, 210, 105);
pub const UPGRADES_MODAL_RECT_1080: (i32, i32, i32, i32) = (650, 250, 740, 560);
pub const UPGRADES_ACTIONS_RECT_1080: (i32, i32, i32, i32) = (700, 680, 520, 140);

pub const CARD_CLICK_X_1080: i32 = 931;
pub const LOCK_CLICK_X_1080: i32 = 1191;

pub const REROLL_TO_START_DX: i32 = 291;

pub const START_ROUND_MAXIMIZED_1080P_CLIENT: (i32, i32) = (1058, 727);

pub const KNOWN_UPGRADE_IDS: &[&str] = &[
    "botnet",
    "credit",
    "defragment",
    "homepage",
    "iterate",
    "overfit-blue",
    "overfit-red",
    "overfit-white",
    "sharpen",
    "apm",
    "blue-screen",
    "crypto",
    "commit",
    "dynamo",
    "equalize",
    "expansion",
    "gpu",
    "multithread",
    "nullify",
    "outsource",
    "ram",
    "router",
    "saturate",
    "ssd-blue",
    "ssd-red",
    "ssd-white",
    "subscribe",
    "virus",
    "vpn",
    "bandwidth",
    "base-15",
    "beebay",
    "client-side",
    "demarcate",
    "f5",
    "fission",
    "fov",
    "furnace",
    "hdd",
    "inject",
    "invert",
    "malware",
    "nft",
    "normalize",
    "pop-up",
    "proxy",
    "refractor",
    "respec-blue",
    "respec-red",
    "respec-white",
    "rgb",
    "synchronize",
    "torrent",
    "trojan",
    "network",
    "white-noise",
    "virtual-pet",
    "bluetooth",
    "bruteforce",
    "codec",
    "corrupt",
    "fluid-simulation",
    "optimize",
    "overclock",
    "pseudo-rng",
    "reboot",
    "stack-overflow",
    "the-cloud",
    "wifi",
];

pub fn normalize_upgrade_id(raw: &str) -> String {
    let mut out = String::new();
    let mut pending_dash = false;
    for ch in raw.to_ascii_lowercase().chars() {
        if ch.is_ascii_alphanumeric() {
            if pending_dash && !out.is_empty() {
                out.push('-');
            }
            pending_dash = false;
            out.push(ch);
        } else {
            pending_dash = true;
        }
    }
    match out.replace('-', "").as_str() {
        "stackoverflow" => "stack-overflow".into(),
        "botnet" | "b0tnet" | "8otnet" | "botnetl" | "botneti" | "lbotnet" | "ibotnet" => {
            "botnet".into()
        }
        _ => out,
    }
}

pub fn is_known_upgrade_id(id: &str) -> bool {
    KNOWN_UPGRADE_IDS.contains(&id)
}

#[derive(Debug, Clone, PartialEq)]
pub struct UpgradeOffer {
    pub id: String,
    pub name: String,
    pub cost: Option<u32>,
    pub level: Option<u32>,
    pub max_level: Option<u32>,
    pub click_y_1080: f32,
}

impl UpgradeOffer {
    pub fn maxed(&self) -> bool {
        matches!((self.level, self.max_level), (Some(level), Some(max)) if level > max)
    }
}

#[derive(Debug, Clone, PartialEq)]
pub struct UpgradeScreen {
    pub cogs: Option<u32>,
    pub offers: Vec<UpgradeOffer>,
}

fn parse_level_token(raw: &str) -> Option<u32> {
    let cleaned: String = raw
        .chars()
        .filter(|c| c.is_ascii_alphanumeric())
        .collect::<String>()
        .to_ascii_lowercase();
    if cleaned.is_empty() {
        return None;
    }
    if let Ok(n) = cleaned.parse::<u32>() {
        return Some(n);
    }
    match cleaned.as_str() {
        "i" | "l" => Some(1),
        "ii" => Some(2),
        "iii" => Some(3),
        _ => None,
    }
}

fn parse_digits(raw: &str) -> Option<u32> {
    let digits: String = raw.chars().filter(|c| c.is_ascii_digit()).collect();
    if digits.is_empty() {
        None
    } else {
        digits.parse::<u32>().ok()
    }
}

fn is_lvl_token(raw: &str) -> bool {
    let lower = raw.to_ascii_lowercase();
    lower.starts_with("lvl")
        || lower.starts_with("i-vl")
        || lower.starts_with("1vl")
        || lower.starts_with("level")
        || lower.starts_with("lvi")
}

#[derive(Debug, Clone)]
struct RefWord {
    text: String,
    x: f32,
    y: f32,
    w: f32,
    h: f32,
}

impl RefWord {
    fn cx(&self) -> f32 {
        self.x + self.w * 0.5
    }
    fn cy(&self) -> f32 {
        self.y + self.h * 0.5
    }
}

fn ref_words(
    res: &OcrResult,
    rect: (i32, i32, i32, i32),
    client_w: i32,
    client_h: i32,
    upscale: u32,
) -> Vec<RefWord> {
    let scale = upscale.max(1) as f32;
    let fx = 1920.0 / client_w.max(1) as f32;
    let fy = 1080.0 / client_h.max(1) as f32;
    let mut words = Vec::new();
    for line in &res.lines {
        for word in &line.words {
            let text = word.text.trim().to_string();
            if text.is_empty() {
                continue;
            }
            words.push(RefWord {
                text,
                x: rect.0 as f32 + (word.x / scale) * fx,
                y: rect.1 as f32 + (word.y / scale) * fy,
                w: (word.width / scale) * fx,
                h: (word.height / scale) * fy,
            });
        }
    }
    words
}

fn parse_cogs_text(text: &str) -> Option<u32> {
    let text = text.to_ascii_lowercase();
    if !text.contains("cog")
        || ["cost", "reroll", "per", "round", "quest", "max", "lvl"]
            .iter()
            .any(|word| text.contains(word))
    {
        return None;
    }
    let mut numbers = text
        .split(|c: char| !c.is_ascii_digit())
        .filter(|s| !s.is_empty());
    let value = numbers.next()?.parse().ok()?;
    numbers.next().is_none().then_some(value)
}

pub fn parse_cogs_from_ocr(res: &OcrResult) -> Option<u32> {
    parse_cogs_text(&res.text)
}

fn parse_cogs_from_native_lines(res: &OcrResult) -> Option<u32> {
    for line in &res.lines {
        if let Some(value) = parse_cogs_text(&line.text) {
            return Some(value);
        }
    }
    for lines in res.lines.windows(2) {
        if let Some(value) = parse_cogs_text(&format!("{} {}", lines[0].text, lines[1].text)) {
            return Some(value);
        }
    }
    None
}

pub fn parse_offers(
    res: &OcrResult,
    rect: (i32, i32, i32, i32),
    client_w: i32,
    client_h: i32,
    upscale: u32,
) -> Vec<UpgradeOffer> {
    let words = ref_words(res, rect, client_w, client_h, upscale);
    parse_offers_from_words(&words)
}

fn native_ref_words(
    res: &OcrResult,
    rect: (i32, i32, i32, i32),
    client_w: i32,
    client_h: i32,
    upscale: u32,
) -> Vec<RefWord> {
    let scale = upscale.max(1) as f32;
    let fx = 1920.0 / client_w.max(1) as f32;
    let fy = 1080.0 / client_h.max(1) as f32;
    let mut words = Vec::new();
    for line in &res.lines {
        for word in &line.words {
            let text = word.text.trim().to_string();
            if text.is_empty() {
                continue;
            }
            words.push(RefWord {
                text,
                x: (rect.0 as f32 + word.x / scale) * fx,
                y: (rect.1 as f32 + word.y / scale) * fy,
                w: (word.width / scale) * fx,
                h: (word.height / scale) * fy,
            });
        }
    }
    words
}

fn parse_offers_native(
    res: &OcrResult,
    rect: (i32, i32, i32, i32),
    client_w: i32,
    client_h: i32,
    upscale: u32,
) -> Vec<UpgradeOffer> {
    parse_offers_from_words(&native_ref_words(res, rect, client_w, client_h, upscale))
}

fn botnet_effect(words: &[RefWord], header_y: f32) -> bool {
    let effects = words
        .iter()
        .filter(|w| (19.0..65.0).contains(&(w.cy() - header_y)))
        .map(|w| w.text.as_str())
        .collect::<String>()
        .to_ascii_lowercase();
    let compact: String = effects
        .chars()
        .filter(char::is_ascii_alphanumeric)
        .collect();
    compact.contains("25beegatherpollen") && compact.contains("1cogsround")
}

fn parse_offers_from_words(words: &[RefWord]) -> Vec<UpgradeOffer> {
    let mut sorted: Vec<&RefWord> = words.iter().collect();
    sorted.sort_by(|a, b| {
        a.cy()
            .partial_cmp(&b.cy())
            .unwrap_or(std::cmp::Ordering::Equal)
    });
    let mut clusters: Vec<Vec<&RefWord>> = Vec::new();
    for word in sorted {
        let joins = clusters.last().map_or(false, |cluster| {
            let max_cy = cluster
                .iter()
                .map(|w| w.cy())
                .fold(f32::MIN, |a, b| a.max(b));
            word.cy() - max_cy <= 22.0
        });
        if joins {
            if let Some(last) = clusters.last_mut() {
                last.push(word);
            }
        } else {
            clusters.push(vec![word]);
        }
    }

    let mut offers = Vec::new();
    for cluster in clusters {
        let has_lvl = cluster.iter().any(|w| is_lvl_token(&w.text));
        let has_cost = cluster
            .iter()
            .any(|w| w.text.to_ascii_lowercase().starts_with("cost"));
        if !has_lvl && !has_cost {
            continue;
        }

        let mut row: Vec<&RefWord> = cluster;
        row.sort_by(|a, b| {
            a.cx()
                .partial_cmp(&b.cx())
                .unwrap_or(std::cmp::Ordering::Equal)
        });

        let lvl_idx = row.iter().position(|w| is_lvl_token(&w.text));
        let cost_idx = row
            .iter()
            .position(|w| w.text.to_ascii_lowercase().starts_with("cost"));

        let name_end = lvl_idx.or(cost_idx).unwrap_or(row.len());
        let name = row[..name_end]
            .iter()
            .map(|w| w.text.trim())
            .filter(|t| !t.is_empty())
            .collect::<Vec<_>>()
            .join(" ");
        let name = name
            .split_once('[')
            .map_or(name.as_str(), |(_, title)| title);
        let name = name.split_once(']').map_or(name, |(title, _)| title);
        let mut id = normalize_upgrade_id(name);
        if !is_known_upgrade_id(&id) && cost_idx.is_some() && botnet_effect(words, row[0].cy()) {
            id = "botnet".into();
        }
        if !is_known_upgrade_id(&id) {
            continue;
        }
        if row.iter().any(|w| {
            matches!(
                normalize_upgrade_id(&w.text).as_str(),
                "maxed" | "sold" | "owned" | "purchased"
            )
        }) {
            continue;
        }

        let level = lvl_idx
            .and_then(|i| row.get(i + 1))
            .and_then(|w| parse_level_token(&w.text));

        let max_level = row
            .iter()
            .position(|w| {
                let lower = w.text.to_ascii_lowercase();
                lower.starts_with("(max") || lower.starts_with("max")
            })
            .and_then(|i| {
                parse_digits(&row[i].text)
                    .or_else(|| row.get(i + 1).and_then(|w| parse_digits(&w.text)))
            });

        let cost = cost_idx
            .and_then(|i| {
                if let Some(n) = parse_digits(&row[i].text) {
                    return Some(n);
                }
                row[i + 1..]
                    .iter()
                    .filter(|w| {
                        id != "botnet"
                            || ((w.cy() - row[i].cy()).abs() <= 16.0
                                && !w.text.contains(['+', '%', '/']))
                    })
                    .find_map(|w| parse_digits(&w.text))
            })
            .filter(|&cost| id != "botnet" || cost > 0);

        let click_y_1080 = row.iter().map(|w| w.cy()).sum::<f32>() / row.len() as f32 + 22.0;

        offers.push(UpgradeOffer {
            name: if id == "botnet" {
                "Botnet".into()
            } else {
                name.trim_matches(|c: char| !c.is_ascii_alphanumeric())
                    .to_string()
            },
            id,
            cost,
            level,
            max_level,
            click_y_1080,
        });
    }
    offers.sort_by(|a, b| {
        a.click_y_1080
            .partial_cmp(&b.click_y_1080)
            .unwrap_or(std::cmp::Ordering::Equal)
    });
    offers
}

fn normalize_button_token(raw: &str) -> String {
    raw.chars()
        .filter(|c| c.is_ascii_alphanumeric())
        .map(|c| match c.to_ascii_lowercase() {
            '0' => 'o',
            '4' => 'a',
            '5' => 's',
            '7' => 't',
            other => other,
        })
        .collect()
}

fn is_start_label(clean: &str) -> bool {
    clean.starts_with("start") || clean == "stakt"
}

fn is_round_label(clean: &str) -> bool {
    clean.starts_with("round") || clean.starts_with("roun") || clean == "rcund"
}

fn upgrade_labels(text: &str) -> bool {
    let folded = normalize_button_token(text);
    (folded.contains("purchase") && folded.contains("upgrade"))
        || folded.contains("startround")
        || folded.contains("startroun")
        || (folded.contains("upgrade") && folded.contains("cost") && folded.contains("cogs"))
}

fn upgrades_lower_half_region(client_w: i32, client_h: i32) -> (i32, i32, i32, i32) {
    let w = client_w.min(900);
    let x = (client_w - w) / 2;
    let y = client_h / 2;
    let h = (client_h - y).max(1);
    (x, y, w, h)
}

fn ocr_rect_with_frame(
    ocr: &WinOcr,
    rbx: &RobloxWindow,
    rect: (i32, i32, i32, i32),
    upscale: u32,
    frame: Option<&CapturedImage>,
) -> Result<OcrResult, String> {
    if let Some(full) = frame {
        let img = crop_region(full, rect.0, rect.1, rect.2, rect.3)?;
        if img.is_black() {
            return Err("Direct window crop returned a black frame".into());
        }
        let (pixels, w, h) = upscale_bgra(&img.bgra, img.width, img.height, upscale);
        ocr.recognize_bgra(&pixels, w, h)
    } else {
        crate::roblox::ocr_client_region(ocr, rbx.hwnd, rect.0, rect.1, rect.2, rect.3, upscale)
    }
}

fn ocr_1080_with_frame(
    ocr: &WinOcr,
    rbx: &RobloxWindow,
    rect_1080: (i32, i32, i32, i32),
    upscale: u32,
    frame: Option<&CapturedImage>,
) -> Result<OcrResult, String> {
    let rect = scale_rect_from_1080(
        rbx.width,
        rbx.height,
        rect_1080.0,
        rect_1080.1,
        rect_1080.2,
        rect_1080.3,
    );
    ocr_rect_with_frame(ocr, rbx, rect, upscale, frame)
}

fn upgrades_screen_visible_with_frame(
    ocr: &WinOcr,
    rbx: &RobloxWindow,
    frame: Option<&CapturedImage>,
) -> bool {
    let check_1080 = || {
        if ocr_1080_with_frame(ocr, rbx, UPGRADES_ACTIONS_RECT_1080, 2, frame)
            .is_ok_and(|r| upgrade_labels(&r.text))
        {
            return true;
        }
        ocr_1080_with_frame(ocr, rbx, UPGRADES_MODAL_RECT_1080, 1, frame)
            .is_ok_and(|r| upgrade_labels(&r.text))
    };
    let check_native = || {
        let lower = upgrades_lower_half_region(rbx.width, rbx.height);
        for upscale in [2, 1] {
            if ocr_rect_with_frame(ocr, rbx, lower, upscale, frame)
                .is_ok_and(|r| upgrade_labels(&r.text))
            {
                return true;
            }
        }
        let cards = cards_region_native(rbx.width, rbx.height);
        ocr_rect_with_frame(ocr, rbx, cards, 2, frame).is_ok_and(|r| upgrade_labels(&r.text))
    };
    if rbx.width >= 1900 && rbx.height >= 1000 {
        check_1080() || check_native()
    } else {
        check_native() || check_1080()
    }
}

pub fn upgrades_screen_visible(ocr: &WinOcr, rbx: &RobloxWindow) -> bool {
    let focused = is_foreground(rbx.hwnd);
    if focused && upgrades_screen_visible_with_frame(ocr, rbx, None) {
        return true;
    }
    if let Ok(frame) = capture_window_frame(rbx) {
        if upgrades_screen_visible_with_frame(ocr, rbx, Some(&frame)) {
            return true;
        }
    }
    !focused && upgrades_screen_visible_with_frame(ocr, rbx, None)
}

fn reconcile_offers(
    mut offers: Vec<UpgradeOffer>,
    mut retry: Vec<UpgradeOffer>,
) -> Vec<UpgradeOffer> {
    let quality = |cards: &[UpgradeOffer]| {
        (
            cards.iter().filter(|o| o.cost.is_some()).count(),
            cards.len(),
        )
    };
    if quality(&retry) > quality(&offers) {
        std::mem::swap(&mut offers, &mut retry);
    }
    let same_row =
        |a: &UpgradeOffer, b: &UpgradeOffer| (a.click_y_1080 - b.click_y_1080).abs() < 32.;
    let mut matched = false;
    for other in &retry {
        if let Some(first) = offers.iter().find(|f| same_row(f, other)) {
            if first.id != other.id
                || matches!((first.cost, other.cost), (Some(a), Some(b)) if a != b)
            {
                return offers;
            }
            matched = true;
        }
    }
    if matched {
        for card in retry.into_iter().filter(|o| o.cost.is_some()) {
            if let Some(existing) = offers.iter_mut().find(|o| o.id == card.id) {
                if existing.cost.is_none() && same_row(existing, &card) {
                    *existing = card;
                }
            } else if card.id == "botnet" && offers.len() < 3 {
                offers.push(card);
                offers.sort_by(|a, b| a.click_y_1080.total_cmp(&b.click_y_1080));
            }
        }
    }
    offers
}

fn offers_incomplete(offers: &[UpgradeOffer]) -> bool {
    offers.len() < 3 || offers.iter().any(|o| o.cost.is_none())
}

fn cards_region_native(client_w: i32, client_h: i32) -> (i32, i32, i32, i32) {
    let x = (client_w / 2 - 285).max(0);
    let right = (client_w / 2 + 250).min(client_w);
    let y = (client_h / 2 - 150).max(0);
    let bottom = (client_h / 2 + 150).min(client_h);
    (x, y, (right - x).max(1), (bottom - y).max(1))
}

fn cogs_region_native(client_w: i32, client_h: i32) -> (i32, i32, i32, i32) {
    let x = (client_w as f64 * 0.10).round() as i32;
    let right = (client_w as f64 * 0.42).round() as i32;
    let y = (client_h as f64 * 0.62).round() as i32;
    let bottom = (client_h as f64 * 0.96).round() as i32;
    (x, y, (right - x).max(1), (bottom - y).max(1))
}

fn read_cogs_1080(ocr: &WinOcr, rbx: &RobloxWindow, frame: Option<&CapturedImage>) -> Option<u32> {
    ocr_1080_with_frame(ocr, rbx, UPGRADES_COGS_RECT_1080, 2, frame)
        .ok()
        .and_then(|res| parse_cogs_from_ocr(&res))
        .or_else(|| {
            ocr_1080_with_frame(ocr, rbx, UPGRADES_COGS_RECT_1080, 3, frame)
                .ok()
                .and_then(|res| parse_cogs_from_ocr(&res))
        })
}

fn read_cogs_native(
    ocr: &WinOcr,
    rbx: &RobloxWindow,
    frame: Option<&CapturedImage>,
) -> Option<u32> {
    let rect = cogs_region_native(rbx.width, rbx.height);
    for upscale in [2, 1] {
        if let Ok(res) = ocr_rect_with_frame(ocr, rbx, rect, upscale, frame) {
            if let Some(value) = parse_cogs_from_native_lines(&res) {
                return Some(value);
            }
        }
    }
    None
}

fn read_offers_1080(
    ocr: &WinOcr,
    rbx: &RobloxWindow,
    frame: Option<&CapturedImage>,
) -> Vec<UpgradeOffer> {
    let rect = UPGRADES_CARDS_RECT_1080;
    let mut offers = ocr_1080_with_frame(ocr, rbx, rect, 2, frame)
        .map(|cards| parse_offers(&cards, rect, rbx.width, rbx.height, 2))
        .unwrap_or_default();
    if offers_incomplete(&offers) {
        let retry_rect = (670, 330, 580, 350);
        if let Ok(retry) = ocr_1080_with_frame(ocr, rbx, retry_rect, 3, frame) {
            let alternate = parse_offers(&retry, retry_rect, rbx.width, rbx.height, 3);
            offers = reconcile_offers(offers, alternate);
        }
    }
    offers
}

fn read_offers_native(
    ocr: &WinOcr,
    rbx: &RobloxWindow,
    frame: Option<&CapturedImage>,
) -> Vec<UpgradeOffer> {
    let rect = cards_region_native(rbx.width, rbx.height);
    let mut offers = Vec::new();
    for upscale in [2, 3] {
        if let Ok(res) = ocr_rect_with_frame(ocr, rbx, rect, upscale, frame) {
            let next = parse_offers_native(&res, rect, rbx.width, rbx.height, upscale);
            offers = reconcile_offers(offers, next);
            if !offers_incomplete(&offers) {
                break;
            }
        }
    }
    offers
}

fn read_upgrades_screen_with_frame(
    ocr: &WinOcr,
    rbx: &RobloxWindow,
    frame: Option<&CapturedImage>,
) -> Option<UpgradeScreen> {
    let prefer_1080 = rbx.width >= 1900 && rbx.height >= 1000;
    let (cogs, offers) = if prefer_1080 {
        let mut offers = read_offers_1080(ocr, rbx, frame);
        if offers_incomplete(&offers) {
            let alternate = read_offers_native(ocr, rbx, frame);
            offers = reconcile_offers(offers, alternate);
        }
        let cogs = read_cogs_1080(ocr, rbx, frame).or_else(|| read_cogs_native(ocr, rbx, frame));
        (cogs, offers)
    } else {
        let mut offers = read_offers_native(ocr, rbx, frame);
        if offers_incomplete(&offers) {
            let alternate = read_offers_1080(ocr, rbx, frame);
            offers = reconcile_offers(offers, alternate);
        }
        let cogs = read_cogs_native(ocr, rbx, frame).or_else(|| read_cogs_1080(ocr, rbx, frame));
        (cogs, offers)
    };
    if offers.is_empty() {
        return None;
    }
    Some(UpgradeScreen { cogs, offers })
}

fn merge_upgrade_screens(
    first: Option<UpgradeScreen>,
    second: Option<UpgradeScreen>,
) -> Option<UpgradeScreen> {
    match (first, second) {
        (Some(a), Some(b)) => {
            let offers = reconcile_offers(a.offers, b.offers);
            let cogs = a.cogs.or(b.cogs);
            Some(UpgradeScreen { cogs, offers })
        }
        (a, b) => a.or(b),
    }
}

pub fn read_upgrades_screen(ocr: &WinOcr, rbx: &RobloxWindow) -> Option<UpgradeScreen> {
    let focused = is_foreground(rbx.hwnd);
    let primary = if focused {
        read_upgrades_screen_with_frame(ocr, rbx, None)
    } else {
        capture_window_frame(rbx)
            .ok()
            .and_then(|f| read_upgrades_screen_with_frame(ocr, rbx, Some(&f)))
    };
    if primary
        .as_ref()
        .is_some_and(|s| s.cogs.is_some() && !offers_incomplete(&s.offers))
    {
        return primary;
    }
    let fallback = if focused {
        capture_window_frame(rbx)
            .ok()
            .and_then(|f| read_upgrades_screen_with_frame(ocr, rbx, Some(&f)))
    } else {
        read_upgrades_screen_with_frame(ocr, rbx, None)
    };
    merge_upgrade_screens(primary, fallback)
}

pub fn click_upgrade_card(rbx: &RobloxWindow, offer: &UpgradeOffer) {
    click_1080_careful(rbx, CARD_CLICK_X_1080, offer.click_y_1080.round() as i32);
}

fn lock_side_class(p: &[u8]) -> u8 {
    if p[0] >= 185 && p[1] >= 185 && p[2] >= 185 {
        2
    } else if p[0].abs_diff(78) <= 14
        && p[1].abs_diff(122) <= 14
        && p[2].abs_diff(79) <= 14
        && p[1] > p[0].saturating_add(25)
    {
        1
    } else {
        0
    }
}

fn is_keyhole_pixel(p: &[u8]) -> bool {
    p[0].abs_diff(56) <= 12 && p[1].abs_diff(103) <= 12 && p[2].abs_diff(45) <= 12
}

fn lock_body(width: usize, pixels: &[u8], radius: usize) -> Option<(i32, i32, bool)> {
    let mut hits = [0usize; 2];
    let (mut sx, mut sy) = (0, 0);
    for (y, row) in pixels.chunks_exact(width * 4).enumerate() {
        let color = |x: usize| lock_side_class(&row[x * 4..]);
        for x in radius..width - radius {
            if x.abs_diff(width / 2) > radius + 3 {
                continue;
            }
            let side = color(x - radius);
            if side != 0 && side == color(x + radius) && is_keyhole_pixel(&row[x * 4..]) {
                hits[side as usize - 1] += 1;
                sx += x;
                sy += y;
            }
        }
    }
    let count = hits[0] + hits[1];
    if count < radius.max(3) || hits[0].min(hits[1]) * 5 > count {
        return None;
    }
    Some(((sx / count) as i32, (sy / count) as i32, hits[1] > hits[0]))
}

fn lock_body_wide(width: usize, pixels: &[u8], radius: usize) -> Option<(i32, i32, bool)> {
    if width <= radius * 2 {
        return None;
    }
    let mut hits = [0usize; 2];
    let (mut sx, mut sy) = (0, 0);
    for (y, row) in pixels.chunks_exact(width * 4).enumerate() {
        for x in radius..width - radius {
            if !is_keyhole_pixel(&row[x * 4..]) {
                continue;
            }
            let side = lock_side_class(&row[(x - radius) * 4..]);
            if side != 0 && side == lock_side_class(&row[(x + radius) * 4..]) {
                hits[side as usize - 1] += 1;
                sx += x;
                sy += y;
            }
        }
    }
    let count = hits[0] + hits[1];
    if count < radius.max(3) || hits[0].min(hits[1]) * 5 > count {
        return None;
    }
    Some(((sx / count) as i32, (sy / count) as i32, hits[1] > hits[0]))
}

pub fn locate_upgrade_lock(rbx: &RobloxWindow, offer: &UpgradeOffer) -> Option<(i32, i32, bool)> {
    let est_y = (offer.click_y_1080 * rbx.height as f32 / 1080.0).round() as i32;
    let expected_x = rbx.width / 2 + 230;
    let x = (expected_x - 45).clamp(0, rbx.width - 1);
    let right = (expected_x + 45).clamp(x + 1, rbx.width);
    let y = (est_y - 32).clamp(0, rbx.height - 1);
    let bottom = (est_y + 52).clamp(y + 1, rbx.height);
    let radius = ((rbx.height as f32 * 9.0 / 1080.0).round() as usize).clamp(3, 14);
    if let Ok(frame) = crate::roblox::capture_client_region(rbx.hwnd, x, y, right - x, bottom - y) {
        if let Some((dx, dy, bright)) = lock_body_wide(frame.width as usize, &frame.bgra, radius) {
            return Some((x + dx, y + dy, bright));
        }
    }

    let (x, y, w, h) = scale_rect_from_1080(
        rbx.width,
        rbx.height,
        LOCK_CLICK_X_1080 - 42,
        offer.click_y_1080.round() as i32 - 28,
        84,
        64,
    );
    let frame = crate::roblox::capture_client_region(rbx.hwnd, x, y, w, h).ok()?;
    let radius = (w.min(h) * 9 / 64).max(1) as usize;
    let (dx, dy, bright) = lock_body(frame.width as usize, &frame.bgra, radius)?;
    Some((x + dx, y + dy, bright))
}

#[derive(Debug, Clone)]
struct ClientWord {
    text: String,
    x: f32,
    y: f32,
    w: f32,
    h: f32,
}

impl ClientWord {
    fn cx(&self) -> f32 {
        self.x + self.w * 0.5
    }
    fn cy(&self) -> f32 {
        self.y + self.h * 0.5
    }
    fn clean(&self) -> String {
        normalize_button_token(&self.text)
    }
}

fn client_words_from_origin(res: &OcrResult, sx: i32, sy: i32, upscale: u32) -> Vec<ClientWord> {
    let scale = upscale.max(1) as f32;
    let mut words = Vec::new();
    for line in &res.lines {
        for word in &line.words {
            let text = word.text.trim().to_string();
            if text.is_empty() {
                continue;
            }
            words.push(ClientWord {
                text,
                x: sx as f32 + word.x / scale,
                y: sy as f32 + word.y / scale,
                w: word.width / scale,
                h: word.height / scale,
            });
        }
    }
    words
}

fn client_words(
    res: &OcrResult,
    rect: (i32, i32, i32, i32),
    rbx: &RobloxWindow,
    upscale: u32,
) -> Vec<ClientWord> {
    let (sx, sy, _, _) =
        scale_rect_from_1080(rbx.width, rbx.height, rect.0, rect.1, rect.2, rect.3);
    client_words_from_origin(res, sx, sy, upscale)
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct ModalButtonPoints {
    pub start_round: Option<(i32, i32)>,
    pub reroll: Option<(i32, i32)>,
}

fn union_center(words: &[&ClientWord]) -> Option<(i32, i32)> {
    let mut min_x = f32::MAX;
    let mut min_y = f32::MAX;
    let mut max_x = f32::MIN;
    let mut max_y = f32::MIN;
    for w in words {
        min_x = min_x.min(w.x);
        min_y = min_y.min(w.y);
        max_x = max_x.max(w.x + w.w);
        max_y = max_y.max(w.y + w.h);
    }
    if words.is_empty() || min_x == f32::MAX {
        None
    } else {
        Some((
            ((min_x + max_x) * 0.5).round() as i32,
            ((min_y + max_y) * 0.5).round() as i32,
        ))
    }
}

fn is_reroll_label(clean: &str) -> bool {
    clean.starts_with("rer") || clean.contains("roll")
}

fn button_points_from_words(words: &[ClientWord]) -> ModalButtonPoints {
    let starts: Vec<&ClientWord> = words
        .iter()
        .filter(|w| is_start_label(&w.clean()))
        .collect();
    let rounds: Vec<&ClientWord> = words
        .iter()
        .filter(|w| is_round_label(&w.clean()))
        .collect();

    let mut start_targets: Vec<&ClientWord> = Vec::new();
    if let Some(combined) = starts
        .iter()
        .copied()
        .filter(|w| {
            let c = w.clean();
            c.contains("round") || c.contains("roun") || c.contains("rcund")
        })
        .max_by(|a, b| a.cy().total_cmp(&b.cy()))
    {
        start_targets.push(combined);
    } else {
        let mut pairs: Vec<(&ClientWord, &ClientWord)> = Vec::new();
        for s in starts.iter().copied() {
            if let Some(r) = rounds
                .iter()
                .copied()
                .filter(|r| r.cx() > s.cx() && (r.cy() - s.cy()).abs() <= 45.0)
                .min_by(|a, b| {
                    let da = (a.cx() - s.cx()).abs();
                    let db = (b.cx() - s.cx()).abs();
                    da.partial_cmp(&db).unwrap_or(std::cmp::Ordering::Equal)
                })
            {
                pairs.push((s, r));
            }
        }
        if let Some((s, r)) = pairs.into_iter().max_by(|a, b| {
            a.0.cy()
                .total_cmp(&b.0.cy())
                .then_with(|| a.1.cx().total_cmp(&b.1.cx()))
        }) {
            start_targets = vec![s, r];
            if let Some(num) = words.iter().find(|w| {
                w.cx() > r.cx()
                    && w.cx() - (r.x + r.w) <= r.h.max(20.0) * 2.0
                    && (w.cy() - r.cy()).abs() <= 20.0
                    && !w.text.is_empty()
                    && w.text.chars().all(|c| c.is_ascii_digit())
            }) {
                start_targets.push(num);
            }
        } else if let Some(s) = starts
            .iter()
            .copied()
            .max_by(|a, b| a.cy().total_cmp(&b.cy()))
        {
            start_targets.push(s);
        }
    }
    let start_round = union_center(&start_targets);

    let rerolls: Vec<&ClientWord> = words
        .iter()
        .filter(|w| is_reroll_label(&w.clean()))
        .collect();
    let reroll = if let Some((sx, sy)) = start_round {
        rerolls
            .iter()
            .copied()
            .filter(|w| w.cx() < sx as f32 && (w.cy() - sy as f32).abs() <= 30.0)
            .min_by(|a, b| {
                (a.cy() - sy as f32)
                    .abs()
                    .total_cmp(&(b.cy() - sy as f32).abs())
                    .then_with(|| b.cx().total_cmp(&a.cx()))
            })
            .map(|w| (w.cx().round() as i32, w.cy().round() as i32))
    } else {
        rerolls
            .iter()
            .copied()
            .max_by(|a, b| {
                a.cy()
                    .total_cmp(&b.cy())
                    .then_with(|| b.cx().total_cmp(&a.cx()))
            })
            .map(|w| (w.cx().round() as i32, w.cy().round() as i32))
    };

    ModalButtonPoints {
        start_round,
        reroll,
    }
}

fn scan_modal_buttons_native(
    ocr: &WinOcr,
    rbx: &RobloxWindow,
    frame: Option<&CapturedImage>,
) -> ModalButtonPoints {
    let rect = upgrades_lower_half_region(rbx.width, rbx.height);
    let mut points = ModalButtonPoints::default();
    for upscale in [2, 3, 1] {
        if let Ok(res) = ocr_rect_with_frame(ocr, rbx, rect, upscale, frame) {
            let found =
                button_points_from_words(&client_words_from_origin(&res, rect.0, rect.1, upscale));
            if found.start_round.is_some() {
                points.start_round = found.start_round;
                points.reroll = found.reroll.or_else(|| {
                    let (sx, sy) = points.start_round?;
                    points
                        .reroll
                        .filter(|&(rx, ry)| rx < sx && (ry - sy).abs() <= 45)
                });
            } else if points.start_round.is_none() && found.reroll.is_some() {
                points.reroll = found.reroll;
            } else if points.reroll.is_none() {
                points.reroll = found.reroll.filter(|&(rx, ry)| {
                    points
                        .start_round
                        .is_none_or(|(sx, sy)| rx < sx && (ry - sy).abs() <= 45)
                });
            }
        }
        if points.start_round.is_some() && points.reroll.is_some() {
            break;
        }
    }
    points
}

fn scan_modal_buttons_1080(
    ocr: &WinOcr,
    rbx: &RobloxWindow,
    frame: Option<&CapturedImage>,
) -> ModalButtonPoints {
    let rect = UPGRADES_ACTIONS_RECT_1080;
    ocr_1080_with_frame(ocr, rbx, rect, 2, frame)
        .map(|res| button_points_from_words(&client_words(&res, rect, rbx, 2)))
        .unwrap_or_default()
}

fn merge_modal_buttons(
    mut points: ModalButtonPoints,
    fallback: ModalButtonPoints,
) -> ModalButtonPoints {
    if points.start_round.is_none() && fallback.start_round.is_some() {
        points.start_round = fallback.start_round;
        points.reroll = fallback.reroll.or_else(|| {
            let (sx, sy) = points.start_round?;
            points
                .reroll
                .filter(|&(rx, ry)| rx < sx && (ry - sy).abs() <= 45)
        });
    } else if points.reroll.is_none() {
        points.reroll = fallback.reroll.filter(|&(rx, ry)| {
            points
                .start_round
                .is_none_or(|(sx, sy)| rx < sx && (ry - sy).abs() <= 45)
        });
    }
    points
}

fn locate_modal_buttons_with_frame(
    ocr: &WinOcr,
    rbx: &RobloxWindow,
    frame: Option<&CapturedImage>,
) -> ModalButtonPoints {
    let prefer_1080 = rbx.width >= 1900 && rbx.height >= 1000;
    let mut points = if prefer_1080 {
        scan_modal_buttons_1080(ocr, rbx, frame)
    } else {
        scan_modal_buttons_native(ocr, rbx, frame)
    };
    if points.start_round.is_none() || points.reroll.is_none() {
        let fallback = if prefer_1080 {
            scan_modal_buttons_native(ocr, rbx, frame)
        } else {
            scan_modal_buttons_1080(ocr, rbx, frame)
        };
        points = merge_modal_buttons(points, fallback);
    }
    points
}

pub fn locate_modal_buttons(ocr: &WinOcr, rbx: &RobloxWindow) -> ModalButtonPoints {
    let focused = is_foreground(rbx.hwnd);
    let mut points = if focused {
        locate_modal_buttons_with_frame(ocr, rbx, None)
    } else {
        capture_window_frame(rbx)
            .ok()
            .map(|f| locate_modal_buttons_with_frame(ocr, rbx, Some(&f)))
            .unwrap_or_default()
    };
    if points.start_round.is_none() || points.reroll.is_none() {
        let fallback = if focused {
            capture_window_frame(rbx)
                .ok()
                .map(|f| locate_modal_buttons_with_frame(ocr, rbx, Some(&f)))
                .unwrap_or_default()
        } else {
            locate_modal_buttons_with_frame(ocr, rbx, None)
        };
        points = merge_modal_buttons(points, fallback);
    }
    points
}

pub fn fallback_start_round_point(
    rbx: &RobloxWindow,
    reroll: Option<(i32, i32)>,
    attempt: u32,
) -> (i32, i32) {
    let clamp = |(x, y): (i32, i32)| {
        (
            x.clamp(0, (rbx.width - 1).max(0)),
            y.clamp(0, (rbx.height - 1).max(0)),
        )
    };
    if let Some((rx, ry)) = reroll {
        if attempt <= 2 {
            return clamp((rx + REROLL_TO_START_DX, ry));
        }
    }
    if is_maximized_1080p_client(rbx) {
        return START_ROUND_MAXIMIZED_1080P_CLIENT;
    }
    if rbx.width >= 1900 && rbx.height >= 1000 {
        return crate::roblox::scale_point_from_1080(
            rbx.width,
            rbx.height,
            crate::rbc::START_ROUND_1080.0,
            crate::rbc::START_ROUND_1080.1,
        );
    }
    let dy = match attempt {
        1 => 250,
        2 => 225,
        3 => 268,
        _ => 240,
    };
    clamp((rbx.width / 2 + 102, rbx.height / 2 + dy))
}

fn is_maximized_1080p_client(rbx: &RobloxWindow) -> bool {
    rbx.width == 1920 && (1000..=1040).contains(&rbx.height)
}

pub fn click_start_round_located(ocr: &WinOcr, rbx: &RobloxWindow) -> bool {
    let buttons = locate_modal_buttons(ocr, rbx);
    if let Some((cx, cy)) = buttons.start_round {
        click_client_careful(rbx, cx, cy);
        return true;
    }
    if is_maximized_1080p_client(rbx) {
        let (cx, cy) = START_ROUND_MAXIMIZED_1080P_CLIENT;
        click_client_careful(rbx, cx, cy);
        return true;
    }
    false
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ocr::{OcrLine, OcrWord};

    #[test]
    fn lock_body_distinguishes_dim_bright_and_missing_beside_white_card() {
        for (w, h) in [(1920, 1080), (1920, 1009), (1366, 768)] {
            let (_, _, a, b) = scale_rect_from_1080(w, h, 1149, 0, 84, 64);
            let r = b * 9 / 64;
            for bright in [false, true] {
                let mut pixels = vec![];
                for y in 0..b {
                    for x in 0..a {
                        let dx = (x - a / 2).abs();
                        let side = dx >= r / 2 && dx < r * 2 && (y - b / 2).abs() < r;
                        pixels.extend_from_slice(if x < a / 5 || (side && bright) {
                            &[232, 232, 232, 255]
                        } else if side {
                            &[82, 122, 73, 255]
                        } else {
                            &[56, 103, 45, 255]
                        });
                    }
                }
                let (x, y, lit) = lock_body(a as usize, &pixels, r as usize).unwrap();
                assert_eq!((x, y, lit), (a / 2, b / 2, bright));
                pixels.fill(0);
                assert!(lock_body(a as usize, &pixels, r as usize).is_none());
            }
        }
    }

    #[test]
    fn final_level_is_available_for_purchase() {
        let card = UpgradeOffer {
            id: "stack-overflow".into(),
            name: "Stack Overflow".into(),
            cost: Some(9),
            level: Some(1),
            max_level: Some(1),
            click_y_1080: 417.,
        };
        assert!(!card.maxed());
    }

    fn word(text: &str, x: f32, y: f32, w: f32, h: f32) -> OcrWord {
        OcrWord {
            text: text.to_string(),
            x,
            y,
            width: w,
            height: h,
        }
    }

    fn line(text: &str, words: Vec<OcrWord>) -> OcrLine {
        OcrLine {
            text: text.to_string(),
            words,
        }
    }

    #[test]
    fn normalizes_upgrade_names_to_config_ids() {
        assert_eq!(normalize_upgrade_id("[Overfit: Red]"), "overfit-red");
        assert_eq!(normalize_upgrade_id("[credit]"), "credit");
        assert_eq!(normalize_upgrade_id("[Defragment]"), "defragment");
        assert_eq!(normalize_upgrade_id("[beeBay]"), "beebay");
        assert_eq!(normalize_upgrade_id("[Base-15]"), "base-15");
        assert_eq!(normalize_upgrade_id("[Stack Overflow]"), "stack-overflow");
        assert_eq!(normalize_upgrade_id("[SSD: Blue]"), "ssd-blue");
        assert!(is_known_upgrade_id(&normalize_upgrade_id("[Pseudo-RNG]")));
    }

    #[test]
    fn botnet_recognizes_split_names_and_the_offered_level_in_each_row() {
        for (i, title) in ["[Bot Net]", "[B0tnet]", "[Botnet]"].iter().enumerate() {
            let y = 55.0 + 168.0 * i as f32;
            let mut words = title
                .split_whitespace()
                .enumerate()
                .map(|(n, t)| word(t, 40. + 80. * n as f32, y, 75., 36.))
                .collect::<Vec<_>>();
            words.extend([
                word("LVL", 240., y, 45., 28.),
                word("I", 298., y, 12., 28.),
                word("(Max", 336., y, 55., 28.),
                word("1)", 406., y, 27., 28.),
                word("Cost:", 640., y, 100., 31.),
                word("7", 775., y, 20., 30.),
            ]);
            let res = OcrResult {
                text: String::new(),
                lines: vec![line(title, words)],
            };
            let cards = parse_offers(&res, UPGRADES_CARDS_RECT_1080, 1920, 1080, 2);
            assert_eq!(cards.len(), 1);
            assert_eq!(cards[0].id, "botnet");
            assert_eq!(cards[0].name, "Botnet");
            assert_eq!(
                (cards[0].level, cards[0].max_level, cards[0].cost),
                (Some(1), Some(1), Some(7))
            );
            assert!(!cards[0].maxed());
            assert!((cards[0].click_y_1080 - (417. + 84. * i as f32)).abs() < 5.);
        }
    }

    #[test]
    fn botnet_fallback_needs_both_effects_on_this_card() {
        let parse = |title: &str, effect: &str, y: f32| {
            let res = OcrResult {
                text: String::new(),
                lines: vec![
                    line(
                        "",
                        vec![
                            word(title, 40., 50., 145., 32.),
                            word("Cost:", 640., 50., 100., 31.),
                            word("6", 775., 50., 20., 30.),
                        ],
                    ),
                    line("", vec![word(effect, 120., y, 605., 28.)]),
                ],
            };
            parse_offers(&res, UPGRADES_CARDS_RECT_1080, 1920, 1080, 2)
        };
        let effect = "+25% Bee Gather Pollen, +1 Cogs/Round";
        assert_eq!(parse("[???]", effect, 120.)[0].id, "botnet");
        assert!(parse("[???]", "+1 Cogs/Round", 120.).is_empty());
        assert!(parse("[???]", effect, 290.).is_empty());
        assert_eq!(parse("[Credit]", effect, 120.)[0].id, "credit");
    }

    #[test]
    fn botnet_does_not_take_a_price_from_effect_text_or_sold_cards() {
        let parse = |last: &str| {
            let res = OcrResult {
                text: String::new(),
                lines: vec![line(
                    "",
                    vec![
                        word("[Botnet]", 40., 50., 145., 32.),
                        word("Cost:", 640., 50., 100., 31.),
                        word(last, 775., 50., 50., 30.),
                    ],
                )],
            };
            parse_offers(&res, UPGRADES_CARDS_RECT_1080, 1920, 1080, 2)
        };
        assert!(parse("Sold").is_empty());
        assert!(parse("Maxed").is_empty());
        assert_eq!(parse("+25%")[0].cost, None);
        assert_eq!(parse("0")[0].cost, None);
    }

    #[test]
    fn complementary_read_recovers_botnet_without_overwriting_other_cards() {
        let card = |id: &str, y| UpgradeOffer {
            id: id.into(),
            name: id.into(),
            level: None,
            max_level: None,
            cost: Some(7),
            click_y_1080: y,
        };
        let first = vec![card("credit", 410.), card("ram", 580.)];
        let retry = vec![card("credit", 411.), card("botnet", 495.)];
        let cards = reconcile_offers(first.clone(), retry);
        assert_eq!(cards.len(), 3);
        assert_eq!(cards[1].id, "botnet");
        let conflict = vec![card("credit", 411.), card("botnet", 580.)];
        assert_eq!(reconcile_offers(first.clone(), conflict), first);
    }

    #[test]
    fn parses_cogs_value() {
        let res = OcrResult {
            text: "cogs: 10".into(),
            lines: vec![line(
                "cogs: 10",
                vec![
                    word("cogs:", 82.0, 74.0, 173.0, 69.0),
                    word("10", 273.0, 79.0, 67.0, 51.0),
                ],
            )],
        };
        assert_eq!(parse_cogs_from_ocr(&res), Some(10));
        for (text, expected) in [
            ("10 Cogs", Some(10)),
            ("Cogs\n24", Some(24)),
            ("Cogs 10 Reroll 3", None),
            ("Cost: 6 Cogs", None),
            ("Cogs 10 5", None),
        ] {
            assert_eq!(
                parse_cogs_from_ocr(&OcrResult {
                    text: text.into(),
                    lines: vec![]
                }),
                expected
            );
        }
    }

    #[test]
    fn recognizes_upgrade_transition_without_requiring_reroll() {
        assert!(upgrade_labels("START\nROUND"));
        assert!(upgrade_labels("Purchase Upgrades"));
        assert!(!upgrade_labels("Choose a Bee Reroll 3 Cogs"));
    }

    #[test]
    fn parses_three_upgrade_cards_from_ocr_words() {
        let rect = UPGRADES_CARDS_RECT_1080;
        let res = OcrResult {
            text: String::new(),
            lines: vec![
                line(
                    "[Overfit: Red] LVL I (Max 10) Cost:",
                    vec![
                        word("[Overfit:", 40.0, 56.0, 187.0, 39.0),
                        word("Red]", 257.0, 51.0, 84.0, 35.0),
                        word("LVL", 368.0, 63.0, 43.0, 19.0),
                        word("I", 430.0, 62.0, 7.0, 18.0),
                        word("(Max", 462.0, 59.0, 57.0, 26.0),
                        word("10)", 536.0, 56.0, 41.0, 25.0),
                        word("Cost:", 645.0, 42.0, 102.0, 31.0),
                    ],
                ),
                line(
                    "x1.25 Red Pollen, xO.9 Capacity",
                    vec![
                        word("x1.25", 301.0, 136.0, 72.0, 25.0),
                        word("Capacity", 607.0, 125.0, 110.0, 30.0),
                    ],
                ),
                line(
                    "[credit] LVL I (Max 3)",
                    vec![
                        word("[credit]", 46.0, 225.0, 169.0, 40.0),
                        word("LVL", 242.0, 237.0, 43.0, 20.0),
                        word("I", 304.0, 236.0, 7.0, 19.0),
                        word("(Max", 336.0, 233.0, 57.0, 26.0),
                        word("3)", 410.0, 230.0, 25.0, 26.0),
                        word("Cost:", 650.0, 212.0, 103.0, 31.0),
                    ],
                ),
                line(
                    "[Defragment] LVL 1 (Max 10)",
                    vec![
                        word("[Defragment]", 52.0, 392.0, 257.0, 44.0),
                        word("LVL", 335.0, 404.0, 44.0, 20.0),
                        word("1", 397.0, 403.0, 8.0, 19.0),
                        word("(Max", 430.0, 400.0, 56.0, 26.0),
                        word("10)", 504.0, 397.0, 40.0, 24.0),
                        word("Cost:", 656.0, 382.0, 102.0, 31.0),
                    ],
                ),
                line("7", vec![word("7", 778.0, 40.0, 18.0, 29.0)]),
                line("Cogs", vec![word("Cogs", 820.0, 39.0, 87.0, 35.0)]),
                line("6", vec![word("6", 784.0, 210.0, 18.0, 29.0)]),
                line("Cogs", vec![word("Cogs", 826.0, 208.0, 86.0, 36.0)]),
                line("6", vec![word("6", 789.0, 380.0, 19.0, 28.0)]),
                line("Cogs", vec![word("Cogs", 832.0, 378.0, 86.0, 35.0)]),
            ],
        };
        let offers = parse_offers(&res, rect, 1920, 1080, 2);
        assert_eq!(offers.len(), 3);
        assert_eq!(offers[0].id, "overfit-red");
        assert_eq!(offers[0].cost, Some(7));
        assert_eq!(offers[0].level, Some(1));
        assert_eq!(offers[0].max_level, Some(10));
        assert_eq!(offers[1].id, "credit");
        assert_eq!(offers[1].cost, Some(6));
        assert_eq!(offers[1].max_level, Some(3));
        assert_eq!(offers[2].id, "defragment");
        assert_eq!(offers[2].cost, Some(6));
        assert!(!offers[0].maxed());
        assert!(offers[0].click_y_1080 > 380.0 && offers[0].click_y_1080 < 458.0);
        assert!(offers[1].click_y_1080 > 463.0 && offers[1].click_y_1080 < 543.0);
        assert!(offers[2].click_y_1080 > 548.0 && offers[2].click_y_1080 < 628.0);
    }

    #[test]
    fn locates_start_round_and_reroll_from_live_ocr_words() {
        let words = vec![
            ClientWord {
                text: "Reroll".into(),
                x: 740.0,
                y: 715.0,
                w: 53.0,
                h: 15.5,
            },
            ClientWord {
                text: "START".into(),
                x: 982.5,
                y: 719.5,
                w: 68.5,
                h: 17.5,
            },
            ClientWord {
                text: "ROUND".into(),
                x: 1057.0,
                y: 721.0,
                w: 75.5,
                h: 18.0,
            },
        ];
        let pts = button_points_from_words(&words);
        let (sx, sy) = pts.start_round.expect("start round point");
        assert_eq!(sx, 1058);
        assert!((725..=735).contains(&sy), "start y was {sy}");
        let (rx, ry) = pts.reroll.expect("reroll point");
        assert_eq!(rx, 767);
        assert!((715..=730).contains(&ry), "reroll y was {ry}");
    }

    #[test]
    fn tolerates_ocr_misread_start_button() {
        let words = vec![ClientWord {
            text: "STARTROUND".into(),
            x: 980.0,
            y: 720.0,
            w: 140.0,
            h: 18.0,
        }];
        let pts = button_points_from_words(&words);
        let (sx, sy) = pts.start_round.expect("start round point");
        assert_eq!(sx, 1050);
        assert_eq!(sy, 729);
        assert!(pts.reroll.is_none());
    }

    #[test]
    fn card_description_never_matches_modal_buttons() {
        let strip = [
            ("+1", 561., 445., 14., 12.),
            ("Quest", 581., 445., 39., 13.),
            ("Reroll,", 624., 445., 41., 13.),
            ("-3", 673., 445., 13., 11.),
            ("Cogs", 691., 445., 30., 14.),
            ("Per", 727., 445., 20., 11.),
            ("Round", 752., 445., 41., 11.),
        ];
        let to_words = |rows: &[(&str, f32, f32, f32, f32)]| {
            rows.iter()
                .map(|&(text, x, y, w, h)| ClientWord {
                    text: text.into(),
                    x,
                    y,
                    w,
                    h,
                })
                .collect::<Vec<_>>()
        };
        let strip_words = to_words(&strip);
        assert!(button_points_from_words(&strip_words).start_round.is_none());

        let buttons = [
            ("Reroll", 471., 591., 53., 15.),
            ("START", 713., 591., 68., 16.),
            ("ROUND", 788., 591., 75., 16.),
        ];
        let mut all = strip_words.clone();
        all.extend(to_words(&buttons));
        let pts = button_points_from_words(&all);
        assert_eq!(pts.start_round, Some((788, 599)));
        let (rx, ry) = pts.reroll.expect("reroll button");
        assert!((496..=499).contains(&rx), "reroll x was {rx}");
        assert!((597..=600).contains(&ry), "reroll y was {ry}");

        let mut no_reroll = strip_words;
        no_reroll.extend(to_words(&buttons[1..]));
        assert!(button_points_from_words(&no_reroll).reroll.is_none());
    }

    #[test]
    fn parses_live_1364x697_cards_from_native_region() {
        let region = (397, 198, 535, 300);
        let w = |text: &str, x: f32, y: f32, width: f32, height: f32| {
            word(
                text,
                (x - region.0 as f32) * 3.0,
                (y - region.1 as f32) * 3.0,
                width * 3.0,
                height * 3.0,
            )
        };
        let res = OcrResult {
            text: String::new(),
            lines: vec![line(
                "",
                vec![
                    w("Purchase", 512., 198., 102., 17.),
                    w("Upgrades", 623., 198., 104., 23.),
                    w("with", 735., 198., 46., 17.),
                    w("cogs!", 790., 198., 59., 23.),
                    w("[Defragment]", 444., 232., 128., 20.),
                    w("I", 617., 239., 3., 9.),
                    w("(Max", 633., 238., 28., 13.),
                    w("10)", 670., 238., 20., 12.),
                    w("Cost:", 746., 234., 51., 14.),
                    w("7", 813., 234., 9., 14.),
                    w("cogs", 834., 234., 43., 18.),
                    w("x1.5", 566., 275., 28., 11.),
                    w("Capacitvr", 598., 275., 58., 14.),
                    w("[Sharpen]", 444., 317., 95., 20.),
                    w("I", 584., 324., 4., 9.),
                    w("(Max", 600., 322., 28., 13.),
                    w("10)", 637., 323., 20., 13.),
                    w("Cost:", 746., 319., 51., 14.),
                    w("6", 813., 319., 9., 14.),
                    w("Cogs", 834., 319., 43., 18.),
                    w("[F5]", 444., 402., 41., 17.),
                    w("LVL", 498., 409., 21., 9.),
                    w("I", 529., 409., 3., 9.),
                    w("(Max", 545., 408., 28., 13.),
                    w("1)", 582., 408., 12., 13.),
                    w("Cost:", 736., 404., 50., 14.),
                    w("13", 802., 404., 20., 14.),
                    w("Cogs", 834., 404., 43., 18.),
                    w("+1", 561., 445., 14., 11.),
                    w("Quest", 581., 445., 39., 13.),
                    w("Reroll,", 624., 445., 41., 13.),
                    w("Round", 752., 445., 41., 11.),
                ],
            )],
        };
        let offers = parse_offers_native(&res, region, 1364, 697, 3);
        assert_eq!(offers.len(), 3);
        assert_eq!(offers[0].id, "defragment");
        assert_eq!(offers[0].cost, Some(7));
        assert_eq!(offers[1].id, "sharpen");
        assert_eq!(offers[1].cost, Some(6));
        assert_eq!(offers[2].id, "f5");
        assert_eq!(offers[2].cost, Some(13));
        assert_eq!(offers[2].level, Some(1));
        assert_eq!(offers[2].max_level, Some(1));
        assert!(!offers[2].maxed());

        let click_y = |offer: &UpgradeOffer| offer.click_y_1080 * 697.0 / 1080.0;
        assert!((245.0..270.0).contains(&click_y(&offers[0])));
        assert!((330.0..355.0).contains(&click_y(&offers[1])));
        assert!((410.0..440.0).contains(&click_y(&offers[2])));
        let click_x = CARD_CLICK_X_1080 as f32 * 1364.0 / 1920.0;
        assert!((444.0..877.0).contains(&click_x));
    }

    #[test]
    fn reads_cogs_from_native_lines_and_ignores_other_ui_text() {
        let res = OcrResult {
            text: String::new(),
            lines: vec![
                line("-3 Cogs Per Round", vec![]),
                line("Cost: 7 Cogs", vec![]),
                line("+1 Quest Reroll, -3 Cogs Per Round", vec![]),
                line("Reroll (Cost: 4 Cogs)", vec![]),
                line("cogs: 10", vec![]),
            ],
        };
        assert_eq!(parse_cogs_from_native_lines(&res), Some(10));

        let separated = OcrResult {
            text: String::new(),
            lines: vec![line("Cogs:", vec![]), line("24", vec![])],
        };
        assert_eq!(parse_cogs_from_native_lines(&separated), Some(24));

        let only_noise = OcrResult {
            text: String::new(),
            lines: vec![
                line("-3 Cogs Per Round", vec![]),
                line("Cost: 7 Cogs", vec![]),
                line("Reroll (Cost: 4 Cogs)", vec![]),
            ],
        };
        assert_eq!(parse_cogs_from_native_lines(&only_noise), None);
    }

    #[test]
    fn lock_body_accepts_live_color_variants_and_wide_scan() {
        let (w, h, radius) = (100usize, 84usize, 6usize);
        let (cx, cy) = (60i32, 42i32);
        for bright in [false, true] {
            let mut pixels = Vec::new();
            for y in 0..h {
                for x in 0..w {
                    let dx = (x as i32 - cx).abs();
                    let dy = (y as i32 - cy).abs();
                    let side =
                        dx >= (radius / 2) as i32 && dx < (radius * 2) as i32 && dy < radius as i32;
                    let px: [u8; 4] = if side && bright {
                        [232, 232, 232, 255]
                    } else if side {
                        [75, 120, 84, 255]
                    } else {
                        [48, 101, 57, 255]
                    };
                    pixels.extend_from_slice(&px);
                }
            }
            let (x, y, lit) = lock_body_wide(w, &pixels, radius).expect("wide padlock");
            assert_eq!(lit, bright);
            assert!((x - cx).abs() <= 2, "x was {x}");
            assert!((y - cy).abs() <= 2, "y was {y}");
        }
        assert!(lock_body_wide(w, &vec![0u8; w * h * 4], radius).is_none());
    }

    #[test]
    fn native_regions_cover_small_window_upgrade_layout() {
        assert_eq!(cards_region_native(1364, 697), (397, 198, 535, 300));
        let (x, y, w, h) = cards_region_native(1364, 697);
        assert!(x <= 444 && x + w >= 897 && y <= 232 && y + h >= 460);
        assert_eq!(cogs_region_native(1364, 697), (136, 432, 437, 237));
        let (x, y, w, h) = cogs_region_native(1364, 697);
        assert!(x <= 291 && x + w >= 420 && y <= 588 && y + h >= 621);

        let (x, y, w, h) = cards_region_native(1366, 768);
        assert!(x <= 434 && x + w >= 897 && y <= 250 && y + h >= 500);
    }

    #[test]
    fn start_round_prefers_lowest_match_tolerates_typos_and_round_number() {
        let cw = |text: &str, x: f32, y: f32, w: f32, h: f32| ClientWord {
            text: text.into(),
            x,
            y,
            w,
            h,
        };
        let words = vec![
            cw("Start", 560., 445., 40., 12.),
            cw("Round", 610., 445., 40., 12.),
            cw("Reroll", 471., 591., 53., 15.),
            cw("5TART", 713., 591., 68., 16.),
            cw("R0UND", 788., 591., 75., 16.),
            cw("2", 870., 591., 14., 16.),
        ];
        let pts = button_points_from_words(&words);
        let (sx, sy) = pts.start_round.expect("start round 2");
        assert!((790..=805).contains(&sx), "sx was {sx}");
        assert!((595..=603).contains(&sy), "sy was {sy}");
        assert_eq!(pts.reroll, Some((498, 599)));
        assert!(upgrade_labels("5TART R0UND 2"));

        let rbx = RobloxWindow {
            hwnd: 0,
            title: String::new(),
            x: 0,
            y: 0,
            width: 1364,
            height: 697,
        };
        assert_eq!(
            fallback_start_round_point(&rbx, Some((497, 599)), 1),
            (788, 599)
        );
        assert_eq!(fallback_start_round_point(&rbx, None, 1), (784, 598));
        assert_eq!(fallback_start_round_point(&rbx, None, 2), (784, 573));
    }
}
