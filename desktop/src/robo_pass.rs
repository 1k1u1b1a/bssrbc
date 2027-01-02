use super::*;
use crate::{
    ocr::{edit_distance, ocr_fold_word, upscale_bgra, OcrResult, OcrWord},
    roblox::{capture_client_region, CapturedImage},
};

#[derive(Debug, PartialEq, Eq, Clone, Copy)]
enum Entry {
    Available,
    Missing,
}

fn compact(text: &str) -> String {
    text.chars()
        .filter(char::is_ascii_alphanumeric)
        .map(|c| c.to_ascii_lowercase())
        .collect()
}

fn mask_dialogue(img: &CapturedImage) -> Vec<u8> {
    let mut mask = img.bgra.clone();
    for p in mask.chunks_exact_mut(4) {
        let ink = p[2] > 73 && p[0] > 155;
        p[..3].fill(if ink { 0 } else { 255 });
    }
    mask
}

const OCR_BASE_SCALE: f32 = 2.0;

fn normalize_ocr_scale(result: &mut OcrResult, scale: u32) {
    if scale == 2 {
        return;
    }
    let factor = OCR_BASE_SCALE / scale as f32;
    for line in &mut result.lines {
        for word in &mut line.words {
            word.x *= factor;
            word.y *= factor;
            word.width *= factor;
            word.height *= factor;
        }
    }
}

fn recognize_dialogue(
    ocr: &WinOcr,
    img: &CapturedImage,
    masked: bool,
    scale: u32,
) -> Option<OcrResult> {
    let masked_pixels = masked.then(|| mask_dialogue(img));
    let source = masked_pixels.as_deref().unwrap_or(&img.bgra);
    let (pixels, width, height) = upscale_bgra(source, img.width, img.height, scale);
    let mut result = ocr.recognize_bgra(&pixels, width, height).ok()?;
    normalize_ocr_scale(&mut result, scale);
    Some(result)
}

fn read_dialogue(ocr: &WinOcr, img: &CapturedImage) -> Option<OcrResult> {
    recognize_dialogue(ocr, img, true, 2)
}

fn word_center(word: &OcrWord) -> (i32, i32) {
    (
        ((word.x + word.width * 0.5) / 2.).round() as i32,
        ((word.y + word.height * 0.5) / 2.).round() as i32,
    )
}

fn row_state(img: &CapturedImage, word: &OcrWord) -> Option<Entry> {
    let mut white = 0;
    let mut muted = 0;
    let mut blue = 0;
    for y in (word.y / 2.) as u32..(((word.y + word.height) / 2.).ceil() as u32).min(img.height) {
        for x in (word.x / 2.) as u32..(((word.x + word.width) / 2.).ceil() as u32).min(img.width) {
            let i = ((y * img.width + x) * 4) as usize;
            let (b, g, r) = (img.bgra[i], img.bgra[i + 1], img.bgra[i + 2]);
            if r > 190 && g > 200 && b > 215 {
                white += 1;
            }
            if r.abs_diff(104) < 18 && g.abs_diff(143) < 18 && b.abs_diff(198) < 18 {
                muted += 1;
            }
            if r.abs_diff(34) < 20 && g.abs_diff(87) < 20 && b.abs_diff(168) < 20 {
                blue += 1;
            }
        }
    }
    if blue < 15 {
        None
    } else if white >= 8 {
        Some(Entry::Available)
    } else if white == 0 && muted >= 12 {
        Some(Entry::Missing)
    } else {
        None
    }
}

fn entry(img: &CapturedImage, result: &OcrResult) -> Option<(Entry, (i32, i32))> {
    let text = compact(&result.text);
    if !text.contains("robopass") || !text.contains("robobear") {
        return None;
    }
    let find = |name: &str| {
        result
            .lines
            .iter()
            .flat_map(|l| &l.words)
            .find(|w| compact(&w.text).trim_start_matches(|c: char| c.is_ascii_digit()) == name)
    };
    let spend = find("spend")?;
    let cancel = find("cancel")?;
    if cancel.y <= spend.y
        || (cancel.x - spend.x).abs() > spend.height * 2.
        || row_state(img, cancel) != Some(Entry::Available)
    {
        return None;
    }
    let state = row_state(img, spend)?;
    Some((
        state,
        word_center(if state == Entry::Available {
            spend
        } else {
            cancel
        }),
    ))
}

#[derive(Debug, PartialEq, Eq)]
enum DialogueStep {
    QuestsVisible,
    StartRound((i32, i32)),
    Continue((i32, i32)),
    Wait,
}

fn tokens(text: &str) -> impl Iterator<Item = &str> {
    text.split(|c: char| !c.is_ascii_alphanumeric())
        .filter(|token| !token.is_empty())
}

fn fuzzy_word(token: &str, target: &str, min_len: usize, max_distance: usize) -> bool {
    let folded = ocr_fold_word(token);
    folded.len() >= min_len && edit_distance(&folded, &ocr_fold_word(target)) <= max_distance
}

fn is_click_word(text: &str) -> bool {
    fuzzy_word(text, "click", 4, 1)
}

fn is_to_word(text: &str) -> bool {
    let alnum = text.chars().filter(|c| c.is_ascii_alphanumeric()).count();
    alnum > 0 && alnum <= 2 && ocr_fold_word(text) == ocr_fold_word("to")
}

fn is_continue_word(text: &str) -> bool {
    fuzzy_word(text, "continue", 5, 2)
}

fn is_spend_word(text: &str) -> bool {
    fuzzy_word(text, "spend", 4, 1)
}

fn is_forbidden_word(text: &str) -> bool {
    is_spend_word(text) || fuzzy_word(text, "cancel", 5, 2) || fuzzy_word(text, "explain", 6, 2)
}

fn page_has_spend_or_pass(result: &OcrResult) -> bool {
    tokens(&result.text).any(is_spend_word) || compact(&result.text).contains("robopass")
}

fn page_has_forbidden_word(result: &OcrResult) -> bool {
    tokens(&result.text).any(is_forbidden_word)
}

fn is_start_word(text: &str) -> bool {
    let clean: String = text
        .chars()
        .filter(|c| c.is_ascii_alphanumeric())
        .map(|c| match c.to_ascii_lowercase() {
            '5' => 's',
            '4' => 'a',
            '7' => 't',
            other => other,
        })
        .collect();
    clean == "start" || clean == "stakt"
}

fn is_round_word(text: &str) -> bool {
    let clean: String = text
        .chars()
        .filter(|c| c.is_ascii_alphanumeric())
        .map(|c| match c.to_ascii_lowercase() {
            '0' => 'o',
            '4' => 'a',
            other => other,
        })
        .collect();
    clean == "round" || clean == "roun" || clean == "rcund"
}

fn words_center(first: &OcrWord, last: &OcrWord) -> (i32, i32) {
    let min_x = first.x.min(last.x);
    let max_x = (first.x + first.width).max(last.x + last.width);
    let min_y = first.y.min(last.y);
    let max_y = (first.y + first.height).max(last.y + last.height);
    (
        ((min_x + max_x) * 0.25).round() as i32,
        ((min_y + max_y) * 0.25).round() as i32,
    )
}

fn start_round_click(result: &OcrResult, expected_round: Option<u32>) -> Option<(i32, i32)> {
    if page_has_spend_or_pass(result) {
        return None;
    }
    for line in &result.lines {
        let words: Vec<&OcrWord> = line
            .words
            .iter()
            .filter(|w| w.text.chars().any(|c| c.is_ascii_alphanumeric()))
            .collect();
        for (i, w) in words.iter().enumerate() {
            if !is_start_word(&w.text) {
                continue;
            }
            let Some(round_idx) =
                (i + 1..words.len().min(i + 3)).find(|&j| is_round_word(&words[j].text))
            else {
                continue;
            };
            let mut number = None;
            if let Some(num_word) = words.get(round_idx + 1) {
                let digits: String = num_word
                    .text
                    .chars()
                    .filter(|c| c.is_ascii_digit())
                    .collect();
                if let Ok(n) = digits.parse::<u32>() {
                    if let Some(expected) = expected_round {
                        if n != expected {
                            continue;
                        }
                    }
                    number = Some(*num_word);
                } else if expected_round.is_some() {
                    let text = compact(&result.text);
                    if !text.contains("robobear") && !text.contains("challenge") {
                        continue;
                    }
                }
            }
            if expected_round == Some(1) && number.is_none() {
                continue;
            }
            return Some(words_center(w, number.unwrap_or(words[round_idx])));
        }
    }
    None
}

fn line_continue_click(words: &[&OcrWord]) -> Option<(i32, i32)> {
    for (index, word) in words.iter().enumerate() {
        if !is_click_word(&word.text) {
            continue;
        }
        let Some(to_index) =
            (index + 1..words.len().min(index + 3)).find(|&next| is_to_word(&words[next].text))
        else {
            continue;
        };
        if let Some(cont) = words[to_index + 1..]
            .iter()
            .find(|next| is_continue_word(&next.text))
        {
            return Some(word_center(cont));
        }
        return Some(word_center(words[to_index]));
    }
    None
}

fn continue_click(result: &OcrResult) -> Option<(i32, i32)> {
    for line in &result.lines {
        let words: Vec<&OcrWord> = line
            .words
            .iter()
            .filter(|w| w.text.chars().any(|c| c.is_ascii_alphanumeric()))
            .collect();
        if let Some(center) = line_continue_click(&words) {
            return Some(center);
        }
    }
    let header_or_click = compact(&result.text).contains("robobear")
        || result
            .lines
            .iter()
            .flat_map(|line| &line.words)
            .any(|w| is_click_word(&w.text));
    if header_or_click {
        if let Some(word) = result
            .lines
            .iter()
            .flat_map(|line| &line.words)
            .find(|w| is_continue_word(&w.text))
        {
            return Some(word_center(word));
        }
    }
    None
}

fn dialogue_step(result: &OcrResult) -> DialogueStep {
    dialogue_step_for_round(result, None)
}

fn dialogue_step_for_round(result: &OcrResult, start_round: Option<u32>) -> DialogueStep {
    let text = compact(&result.text);
    if text.contains("questa") && text.contains("questb") {
        return DialogueStep::QuestsVisible;
    }
    if let Some(round) = start_round {
        if let Some(center) = start_round_click(result, Some(round)) {
            return DialogueStep::StartRound(center);
        }
    }
    if page_has_forbidden_word(result) {
        return DialogueStep::Wait;
    }
    if let Some(center) = continue_click(result) {
        return DialogueStep::Continue(center);
    }
    DialogueStep::Wait
}

fn continuation_hint(result: &OcrResult, start_round: Option<u32>) -> bool {
    if page_has_spend_or_pass(result) {
        return false;
    }
    let text = compact(&result.text);
    if start_round.is_some()
        && (text.contains("start") || text.contains("round") || text.contains("robo"))
    {
        return true;
    }
    if page_has_forbidden_word(result) {
        return false;
    }
    text.contains("click")
        || text.contains("contin")
        || text.contains("quest")
        || text.contains("robo")
        || tokens(&result.text).any(|t| is_click_word(t) || is_continue_word(t))
}

fn blue_dialogue_continue_point(img: &CapturedImage) -> Option<(i32, i32)> {
    let w = img.width as usize;
    let h = img.height as usize;
    let mut rows = 0usize;
    let mut min_x = w;
    let mut max_x = 0usize;
    let mut bottom_y = 0usize;
    for y in 0..h {
        let row = &img.bgra[y * w * 4..(y + 1) * w * 4];
        let mut run = 0usize;
        let mut best_run = 0usize;
        let mut best_end = 0usize;
        for (x, p) in row.chunks_exact(4).enumerate() {
            let blue =
                p[2].abs_diff(34) <= 22 && p[1].abs_diff(87) <= 22 && p[0].abs_diff(168) <= 22;
            if blue {
                run += 1;
                if run > best_run {
                    best_run = run;
                    best_end = x;
                }
            } else {
                run = 0;
            }
        }
        if best_run >= 120 {
            rows += 1;
            min_x = min_x.min(best_end + 1 - best_run);
            max_x = max_x.max(best_end);
            bottom_y = y;
        }
    }
    if rows < 40 || max_x <= min_x {
        return None;
    }
    Some((
        ((min_x + max_x) / 2) as i32,
        bottom_y.saturating_sub(18) as i32,
    ))
}

fn dialogue_step_with_fallback(
    ocr: &WinOcr,
    img: &CapturedImage,
    primary: Option<&OcrResult>,
    allow_fallbacks: bool,
) -> DialogueStep {
    dialogue_step_with_fallback_for_round(ocr, img, primary, allow_fallbacks, None, false)
}

fn dialogue_step_with_fallback_for_round(
    ocr: &WinOcr,
    img: &CapturedImage,
    primary: Option<&OcrResult>,
    allow_fallbacks: bool,
    start_round: Option<u32>,
    force_fallbacks: bool,
) -> DialogueStep {
    let mut try_fallbacks = primary.is_none() || force_fallbacks;
    if let Some(result) = primary {
        let step = dialogue_step_for_round(result, start_round);
        if step != DialogueStep::Wait {
            return step;
        }
        if page_has_spend_or_pass(result) || page_has_forbidden_word(result) {
            return DialogueStep::Wait;
        }
        if !force_fallbacks {
            try_fallbacks = continuation_hint(result, start_round);
        }
    }
    if !try_fallbacks || !(allow_fallbacks || primary.is_none() || force_fallbacks) {
        return DialogueStep::Wait;
    }
    for &(masked, scale) in &[(true, 1u32), (true, 3), (false, 2), (false, 3)] {
        let Some(result) = recognize_dialogue(ocr, img, masked, scale) else {
            continue;
        };
        let step = dialogue_step_for_round(&result, start_round);
        if step != DialogueStep::Wait {
            return step;
        }
    }
    DialogueStep::Wait
}

fn robo_dialogue_spam_point(client_w: i32, client_h: i32) -> (i32, i32) {
    let x = ((crate::rbc::ROBO_DIALOGUE_SPAM_CLIENT.0 as f64 / 1920.0) * client_w as f64).round()
        as i32;
    let y = crate::rbc::ROBO_DIALOGUE_SPAM_CLIENT.1 + (client_h - 1009);
    (
        x.clamp(0, client_w.saturating_sub(1)),
        y.clamp(0, client_h.saturating_sub(1)),
    )
}

pub(super) fn advance_dialogue_for_round(
    ocr: &WinOcr,
    rbx: &RobloxWindow,
    target_round: u32,
    log: &LogFn,
) {
    let target = robo_dialogue_spam_point(rbx.width, rbx.height);
    say(
        log,
        "INFO",
        format!(
            "Clicking Robo Bear dialogue for round {target_round} at ({}, {}) until quest cards appear.",
            target.0, target.1
        ),
    );
    for click in 1..=50u32 {
        if !active(rbx) || input::is_paused() || crate::quests::quest_cards_visible(ocr, rbx) {
            return;
        }
        if !active(rbx) || input::is_paused() {
            return;
        }
        input::click_client_quick(rbx, target.0, target.1);
        if click % 10 == 0 {
            say(
                log,
                "INFO",
                format!("Waiting for round {target_round} quest cards (click {click})."),
            );
        }
        hyper_sleep(140);
    }
}

fn advance_opening_dialogue(ocr: &WinOcr, rbx: &RobloxWindow, log: &LogFn) -> bool {
    let w = rbx.width.min(900);
    let x = (rbx.width - w) / 2;
    let y = rbx.height * 2 / 5;
    let mut warned = false;
    let mut started = false;
    let start = Instant::now();
    while !input::stop_requested() && start.elapsed() < Duration::from_secs(25) {
        if !active(rbx) || input::is_paused() {
            hyper_sleep(200);
            continue;
        }
        if crate::quests::quest_cards_visible(ocr, rbx) {
            return true;
        }
        if !warned && start.elapsed() >= Duration::from_secs(5) {
            warned = true;
            say(
                log,
                "WARN",
                "Still waiting for round 1. Checking Robo Bear dialogue again.",
            );
        }
        let Ok(img) = capture_client_region(rbx.hwnd, x, y, w, rbx.height - y) else {
            hyper_sleep(160);
            continue;
        };
        let dialogue = read_dialogue(ocr, &img);
        let blue = blue_dialogue_continue_point(&img).is_some();
        let step = dialogue_step_with_fallback_for_round(
            ocr,
            &img,
            dialogue.as_ref(),
            true,
            Some(1),
            blue,
        );
        let (cx, cy) = match step {
            DialogueStep::StartRound(pt) if !started => pt,
            DialogueStep::Continue(pt) => pt,
            _ => {
                hyper_sleep(160);
                continue;
            }
        };
        if crate::quests::quest_cards_visible(ocr, rbx) {
            return true;
        }
        if !active(rbx) || input::is_paused() {
            continue;
        }
        if matches!(step, DialogueStep::StartRound(_)) {
            started = true;
            input::click_client_careful(rbx, x + cx, y + cy);
            say(log, "INFO", "Clicked Start Round 1 in Robo Bear dialogue.");
        } else {
            input::click_client_quick(rbx, x + cx, y + cy);
        }
        hyper_sleep(200);
    }
    if !input::stop_requested() {
        say(
            log,
            "ERROR",
            "Robo Bear dialogue did not reach the round 1 quest picker.",
        );
    }
    false
}

fn active(rbx: &RobloxWindow) -> bool {
    !input::stop_requested() && gathering::focused(rbx)
}

fn choose_entry(ocr: &WinOcr, rbx: &RobloxWindow) -> Option<Entry> {
    if !active(rbx) || input::is_paused() {
        return None;
    }
    move_1080(rbx, 1650, 340);
    let w = rbx.width.min(900);
    let x = (rbx.width - w) / 2;
    let y = rbx.height * 2 / 5;
    let mut previous = None;
    for attempt in 0..26 {
        hyper_sleep(140);
        if !active(rbx) {
            return None;
        }
        let Ok(img) = capture_client_region(rbx.hwnd, x, y, w, rbx.height - y) else {
            previous = None;
            continue;
        };
        let Some(result) = read_dialogue(ocr, &img) else {
            previous = None;
            continue;
        };
        if !active(rbx) {
            return None;
        }
        let current = entry(&img, &result).or_else(|| {
            if attempt % 3 == 0 {
                return None;
            }
            let raw = recognize_dialogue(ocr, &img, false, 2)?;
            entry(&img, &raw)
        });
        if !active(rbx) || input::is_paused() {
            return None;
        }
        if let Some((state, (cx, cy))) = current {
            if previous == Some(state) {
                match state {
                    Entry::Available => input::click_client_careful(rbx, x + cx, y + cy),
                    Entry::Missing => {
                        if !input::click_cancel_burst(rbx, x + cx, y + cy) {
                            return None;
                        }
                    }
                }
                hyper_sleep(400);
                return Some(state);
            }
        } else {
            let step = dialogue_step_with_fallback(ocr, &img, Some(&result), attempt % 3 == 1);
            if let DialogueStep::Continue((cx, cy)) = step {
                input::click_client_quick(rbx, x + cx, y + cy);
            }
        }
        previous = current.map(|(state, _)| state);
    }
    None
}

fn paid_prompt(text: &str) -> bool {
    let label = compact(text).replace("robopassdisenser", "robopassdispenser");
    label.contains("spend50ticketstousetherobopassdispenser")
        && !["free", "full", "notenough", "insufficient", "cooldown"]
            .iter()
            .any(|s| label.contains(s))
}

const PASS_INTERVAL: Duration = Duration::from_millis(100);
const PASS_HOLD_MS: u64 = 30;

fn pass_wait_ms(elapsed: Duration) -> u64 {
    PASS_INTERVAL
        .saturating_sub(elapsed)
        .as_nanos()
        .div_ceil(1_000_000) as u64
}

fn refill(
    ocr: &WinOcr,
    rbx: &RobloxWindow,
    s: &ChallengeSettings,
    log: &LogFn,
    requested: &mut bool,
) -> bool {
    if !active(rbx)
        || !crate::paths::reset_and_wait_hive(ocr, rbx, 8000)
        || !crate::paths::gtc_robopass_ticket(ocr, rbx, s.movespeed, s.hive_slot)
    {
        say(log, "WARN", "Could not reach the ticket dispenser.");
        return false;
    }
    let mut last_press: Option<Instant> = None;
    let mut presses = 0;
    let mut consecutive = 0;
    let mut misses = 0;
    while presses < 15 && misses < 6 {
        if consecutive == 0 {
            hyper_sleep(100);
        }
        if !active(rbx) {
            return false;
        }
        let valid = crate::roblox::top_center_ocr(ocr, rbx).is_ok_and(|r| paid_prompt(&r.text));
        if !valid {
            consecutive = 0;
            misses += 1;
            continue;
        }
        consecutive += 1;
        if consecutive < 2 {
            hyper_sleep(60);
            continue;
        }
        if let Some(last) = last_press {
            hyper_sleep(pass_wait_ms(last.elapsed()));
        }
        if !active(rbx) || input::is_paused() {
            return false;
        }
        *requested = true;
        last_press = Some(Instant::now());
        tap_key(Key::E, PASS_HOLD_MS);
        presses += 1;
        misses = 0;
        say(
            log,
            "INFO",
            format!("Requested Robo Pass {presses}/15 for 50 tickets."),
        );
    }
    if presses == 0 {
        say(
            log,
            "WARN",
            "Could not verify the 50-ticket Robo Pass prompt. No tickets spent.",
        );
        return false;
    }
    say(
        log,
        "INFO",
        "Returning to Robo Bear to verify pass availability.",
    );
    active(rbx)
}

#[derive(Debug, PartialEq, Eq)]
enum Next {
    Start,
    Refill,
    Retry,
}

fn next_step(entry: Option<Entry>, buy: bool, requested: bool) -> Next {
    match entry {
        Some(Entry::Available) => Next::Start,
        Some(Entry::Missing) if buy && !requested => Next::Refill,
        _ => Next::Retry,
    }
}

pub(super) fn start_challenge(
    ocr: &WinOcr,
    rbx: &RobloxWindow,
    s: &ChallengeSettings,
    log: &LogFn,
    mut at_hive: bool,
    pass_due: &mut u64,
) -> Result<bool, &'static str> {
    let mut requested = false;
    while !input::stop_requested() {
        if !active(rbx) {
            hyper_sleep(300);
            continue;
        }
        let reached = reach_robo_bear(ocr, rbx, s, log, at_hive);
        at_hive = false;
        let entry = if reached {
            choose_entry(ocr, rbx)
        } else {
            None
        };
        if input::stop_requested() {
            return Ok(false);
        }
        match next_step(entry, s.buy_passes, requested) {
            Next::Start => {
                say(log, "INFO", "Robo Pass available. Starting challenge.");
                return Ok(advance_opening_dialogue(ocr, rbx, log));
            }
            Next::Refill => {
                say(
                    log,
                    "INFO",
                    "No Robo Pass. Cancelled dialogue. Visiting the ticket dispenser.",
                );
                if refill(ocr, rbx, s, log, &mut requested) {
                    continue;
                }
            }
            Next::Retry => {}
        }
        if input::stop_requested() {
            return Ok(false);
        }
        if active(rbx) {
            if crate::upgrades::upgrades_screen_visible(ocr, rbx) {
                say(
                    log,
                    "WARN",
                    "Detected leftover Upgrades screen while trying to start a run. Starting and quitting cleanly.",
                );
                if !start_round_verified(ocr, rbx, true, log) || !quit::finish(ocr, rbx, log, None)
                {
                    return quit::blocked();
                }
                at_hive = false;
                continue;
            }
            match crate::rbc::reward_dialog::claim_if_open(ocr, rbx, log) {
                Some(true) => {
                    say(
                        log,
                        "INFO",
                        "Cleared open rewards dialog. Retrying Robo Bear entry.",
                    );
                    at_hive = false;
                    continue;
                }
                Some(false) => return Ok(false),
                None => {}
            }
        }
        say(
            log,
            "WARN",
            if entry == Some(Entry::Missing) {
                "Robo Pass unavailable. Retrying entry in 30 seconds."
            } else {
                "Could not verify Robo Bear entry. Retrying in 30 seconds."
            },
        );
        input::hold_for_ms(30_000);
        if active(rbx) && s.collect_pass && now_secs() >= *pass_due {
            *pass_due = visit_dispenser(ocr, rbx, s, log, false);
        }
    }
    Ok(false)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn ticket_cadence_includes_the_key_hold_and_ocr_time() {
        assert_eq!(pass_wait_ms(Duration::from_millis(PASS_HOLD_MS)), 70);
        assert_eq!(pass_wait_ms(Duration::from_millis(65)), 35);
        assert_eq!(pass_wait_ms(Duration::from_millis(125)), 0);
    }

    #[test]
    fn retries_do_not_rearm_paid_refills() {
        assert_eq!(next_step(None, true, false), Next::Retry);
        assert_eq!(next_step(Some(Entry::Missing), false, false), Next::Retry);
        assert_eq!(next_step(Some(Entry::Missing), true, false), Next::Refill);
        assert_eq!(next_step(Some(Entry::Missing), true, true), Next::Retry);
        assert_eq!(next_step(None, true, true), Next::Retry);
        assert_eq!(next_step(Some(Entry::Available), true, true), Next::Start);
    }
    #[test]
    fn exact_ticket_price_and_machine_required() {
        assert!(paid_prompt(
            "E Spend 50 Tickets to Use\nthe Robo Pass Dispenser"
        ));
        for text in [
            "Use the Free Robo Pass Dispenser",
            "Spend 150 Tickets to Use the Robo Pass Dispenser",
            "Spend 50 Tickets to Use the Ant Pass Dispenser",
            "Spend 50 Tickets to Use the Robo Pass Dispenser Full",
        ] {
            assert!(!paid_prompt(text));
        }
    }

    #[test]
    fn only_a_clear_disabled_row_counts_as_missing() {
        let word = OcrWord {
            text: "Spend".into(),
            x: 0.,
            y: 0.,
            width: 80.,
            height: 32.,
        };
        let mut img = CapturedImage {
            width: 40,
            height: 16,
            bgra: [168, 87, 34, 255].repeat(640),
        };
        assert_eq!(row_state(&img, &word), None);
        for p in img.bgra.chunks_exact_mut(4).take(100) {
            p.copy_from_slice(&[198, 143, 104, 255]);
        }
        assert_eq!(row_state(&img, &word), Some(Entry::Missing));
        for p in img.bgra.chunks_exact_mut(4).take(100) {
            p.copy_from_slice(&[255, 247, 234, 255]);
        }
        assert_eq!(row_state(&img, &word), Some(Entry::Available));
        assert!(!crate::config::MacroConfig::default().buy_robo_passes);
        assert!(paid_prompt(
            "Spend 50 Tickets to Use the Robo Pass Dis enser"
        ));
    }

    #[test]
    fn dialogue_step_stops_on_quests_and_clicks_only_continue() {
        let make = |words: &[(&str, f32, f32)]| OcrResult {
            text: words
                .iter()
                .map(|(t, _, _)| *t)
                .collect::<Vec<_>>()
                .join(" "),
            lines: vec![crate::ocr::OcrLine {
                text: String::new(),
                words: words
                    .iter()
                    .map(|(t, x, y)| OcrWord {
                        text: (*t).into(),
                        x: *x,
                        y: *y,
                        width: 80.,
                        height: 24.,
                    })
                    .collect(),
            }],
        };

        let quests = make(&[
            ("Quest", 100., 20.),
            ("A", 160., 20.),
            ("Quest", 400., 20.),
            ("B", 460., 20.),
        ]);
        assert_eq!(dialogue_step(&quests), DialogueStep::QuestsVisible);
        assert_eq!(
            dialogue_step_for_round(&quests, Some(1)),
            DialogueStep::QuestsVisible
        );

        let opening = make(&[("Start", 40., 20.), ("Round", 130., 20.), ("1", 220., 20.)]);
        assert_eq!(dialogue_step(&opening), DialogueStep::Wait);
        assert!(matches!(
            dialogue_step_for_round(&opening, Some(1)),
            DialogueStep::StartRound(_)
        ));
        for last in ["2", "10", "of", ""] {
            let other = make(&[("Start", 40., 20.), ("Round", 130., 20.), (last, 220., 20.)]);
            assert_eq!(dialogue_step_for_round(&other, Some(1)), DialogueStep::Wait);
        }
        let mut spend = opening;
        spend.text.push_str(" Spend 1 Robo Pass");
        assert_eq!(dialogue_step_for_round(&spend, Some(1)), DialogueStep::Wait);

        let intro = make(&[
            ("Robo", 40., 20.),
            ("Bear", 90., 20.),
            ("Click", 200., 120.),
            ("to", 260., 120.),
            ("continue", 300., 120.),
        ]);
        assert_eq!(dialogue_step(&intro), DialogueStep::Continue((170, 66)));

        let no_header = make(&[
            ("Click", 200., 120.),
            ("to", 260., 120.),
            ("continue", 300., 120.),
        ]);
        assert_eq!(dialogue_step(&no_header), DialogueStep::Continue((170, 66)));

        let spend = make(&[
            ("Robo", 40., 20.),
            ("Bear", 90., 20.),
            ("Spend", 120., 80.),
            ("continue", 200., 120.),
        ]);
        assert_eq!(dialogue_step(&spend), DialogueStep::Wait);
        let unknown = make(&[("Something", 40., 20.), ("else", 120., 20.)]);
        assert_eq!(dialogue_step(&unknown), DialogueStep::Wait);
    }

    #[test]
    fn dialogue_step_tolerates_ocr_misreads_of_continue() {
        let make = |words: &[(&str, f32, f32)]| OcrResult {
            text: words
                .iter()
                .map(|(t, _, _)| *t)
                .collect::<Vec<_>>()
                .join(" "),
            lines: vec![crate::ocr::OcrLine {
                text: String::new(),
                words: words
                    .iter()
                    .map(|(t, x, y)| OcrWord {
                        text: (*t).into(),
                        x: *x,
                        y: *y,
                        width: 80.,
                        height: 24.,
                    })
                    .collect(),
            }],
        };
        for text in [
            "continue",
            "continLE",
            "continte",
            "ontince",
            "Continua",
            "continues",
        ] {
            let result = make(&[
                ("Click", 200., 120.),
                ("to", 260., 120.),
                (text, 300., 120.),
            ]);
            assert_eq!(
                dialogue_step(&result),
                DialogueStep::Continue((170, 66)),
                "{text}"
            );
        }
        let partial = make(&[
            ("Robo", 40., 20.),
            ("Bear", 90., 20.),
            ("Click", 200., 120.),
            ("to", 260., 120.),
        ]);
        assert_eq!(dialogue_step(&partial), DialogueStep::Continue((150, 66)));
        for forbidden in ["Spend", "5pend", "Cancel", "Cance1", "Explain", "Expiain"] {
            let result = make(&[
                ("Robo", 40., 20.),
                ("Bear", 90., 20.),
                (forbidden, 160., 120.),
                ("Click", 200., 120.),
                ("to", 260., 120.),
                ("continue", 300., 120.),
            ]);
            assert_eq!(dialogue_step(&result), DialogueStep::Wait, "{forbidden}");
        }
        let quests = make(&[
            ("Quest", 100., 20.),
            ("A", 160., 20.),
            ("Quest", 400., 20.),
            ("B", 460., 20.),
            ("Click", 200., 120.),
            ("to", 260., 120.),
        ]);
        assert_eq!(dialogue_step(&quests), DialogueStep::QuestsVisible);
    }

    #[test]
    fn ocr_scale_is_normalized_to_the_two_x_coordinate_system() {
        let mut result = OcrResult {
            text: "continue".into(),
            lines: vec![crate::ocr::OcrLine {
                text: "continue".into(),
                words: vec![OcrWord {
                    text: "continue".into(),
                    x: 450.,
                    y: 180.,
                    width: 120.,
                    height: 36.,
                }],
            }],
        };
        normalize_ocr_scale(&mut result, 3);
        assert_eq!(word_center(&result.lines[0].words[0]), (170, 66));
    }

    #[test]
    fn clicks_start_round_2_dialogue_option_even_with_explain_and_cancel() {
        let word = |t: &str, x: f32, y: f32, w: f32| OcrWord {
            text: t.into(),
            x,
            y,
            width: w,
            height: 24.,
        };
        let make_line = |words: Vec<OcrWord>| crate::ocr::OcrLine {
            text: words
                .iter()
                .map(|w| w.text.as_str())
                .collect::<Vec<_>>()
                .join(" "),
            words,
        };
        let lines = vec![
            make_line(vec![
                word("Robo", 40., 20., 60.),
                word("Bear", 110., 20., 60.),
            ]),
            make_line(vec![
                word("Start", 60., 100., 60.),
                word("Round", 130., 100., 70.),
                word("2", 210., 100., 20.),
                word("of", 240., 100., 25.),
                word("Robo", 275., 100., 60.),
            ]),
            make_line(vec![
                word("Explain", 60., 160., 80.),
                word("the", 150., 160., 40.),
                word("rules.", 200., 160., 60.),
            ]),
            make_line(vec![word("Cancel", 60., 220., 80.)]),
        ];
        let result = OcrResult {
            text: lines
                .iter()
                .map(|l| l.text.as_str())
                .collect::<Vec<_>>()
                .join("\n"),
            lines,
        };
        assert_eq!(dialogue_step(&result), DialogueStep::Wait);
        assert_eq!(
            dialogue_step_for_round(&result, Some(2)),
            DialogueStep::StartRound((73, 56))
        );
        assert_eq!(
            dialogue_step_for_round(&result, Some(3)),
            DialogueStep::Wait
        );
        let mut spend = result.clone();
        spend.text.push_str("\nSpend 1 Robo Pass");
        assert_eq!(dialogue_step_for_round(&spend, Some(2)), DialogueStep::Wait);
        assert!(continuation_hint(&result, Some(2)));
        assert!(!continuation_hint(&result, None));
        let mut panel = CapturedImage {
            width: 300,
            height: 150,
            bgra: vec![0; 300 * 150 * 4],
        };
        assert_eq!(blue_dialogue_continue_point(&panel), None);
        for y in 40..120 {
            for x in 50..250 {
                let i = (y * 300 + x) * 4;
                panel.bgra[i..i + 4].copy_from_slice(&[168, 87, 34, 255]);
            }
        }
        assert_eq!(blue_dialogue_continue_point(&panel), Some((149, 101)));
    }

    #[test]
    fn robo_dialogue_spam_point_matches_ahk_spy_client_coords() {
        assert_eq!(robo_dialogue_spam_point(1920, 1009), (1171, 729));
        assert_eq!(robo_dialogue_spam_point(1920, 1008), (1171, 728));
        assert_eq!(robo_dialogue_spam_point(1920, 1080), (1171, 800));
    }

    #[test]
    #[ignore = "requires local BGRA reference captures of dialogue and dispenser"]
    fn reference_frames() {
        let ocr = WinOcr::new().unwrap();
        let img = CapturedImage {
            width: 722,
            height: 342,
            bgra: std::fs::read("target/entry.bgra").unwrap(),
        };
        let result = read_dialogue(&ocr, &img).unwrap();
        println!("entry: {:?}", result.text);
        let mut available = CapturedImage {
            bgra: img.bgra.clone(),
            ..img
        };
        for p in available.bgra.chunks_exact_mut(4) {
            if p[2].abs_diff(104) < 18 && p[1].abs_diff(143) < 18 && p[0].abs_diff(198) < 18 {
                p[..3].fill(255);
            }
        }
        let mut enabled = read_dialogue(&ocr, &available).unwrap();
        enabled.text = enabled.text.replace("Explain", "");
        assert_eq!(entry(&available, &enabled).unwrap().0, Entry::Available);
        let full = std::fs::read("target/ticket.bgra").unwrap();
        let raw: Vec<u8> = (23..208)
            .flat_map(|y| {
                full[4 * (y * 1920 + 580)..4 * (y * 1920 + 1340)]
                    .iter()
                    .copied()
            })
            .collect();
        let (p, w, h) = upscale_bgra(&raw, 760, 185, 3);
        let ticket = ocr.recognize_bgra(&p, w, h).unwrap();
        println!("ticket: {:?}", ticket.text);
        println!("decision {:?}", entry(&img, &result));
        assert_eq!(entry(&img, &result).unwrap().0, Entry::Missing);
        assert!(paid_prompt(&ticket.text));
    }
}
