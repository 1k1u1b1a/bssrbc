use super::*;
use crate::{
    input::{click_client, hold_for_ms, mouse_wheel},
    roblox::{capture_client_region, ocr_client_region, scale_rect_from_1080, CapturedImage},
};
#[path = "drive_tests.rs"]
pub(crate) mod diagnostics;
#[path = "drive_vision.rs"]
mod vision;
use vision::Spot;

#[derive(Debug, PartialEq, Eq, Clone, Copy)]
enum Stop {
    Capacity,
    Unaffordable,
}

impl Stop {
    fn refill(self, cogs: Option<u32>, previous: Option<u32>) -> Option<u32> {
        let _ = self;
        cogs.filter(|&n| n >= 50 && previous.is_none_or(|old| n < old))
    }
}

type Step<T> = Result<T, &'static str>;

fn ready(rbx: &RobloxWindow) -> Step<()> {
    if input::stop_requested() || !gathering::focused(rbx) {
        return Err("Drive round interrupted or Roblox lost focus.");
    }
    Ok(())
}

fn capture(rbx: &RobloxWindow, x: i32, y: i32, w: i32, h: i32) -> Step<CapturedImage> {
    ready(rbx)?;
    capture_client_region(rbx.hwnd, x, y, w, h).map_err(|_| "Could not capture the Roblox window.")
}

fn click(rbx: &RobloxWindow, x: i32, y: i32) -> Step<()> {
    ready(rbx)?;
    click_client(rbx, x, y);
    ready(rbx)?;
    move_1080(rbx, 1240, 670);
    Ok(())
}

fn shop_item(text: &str) -> Option<DriveToBuy> {
    let lower = text.to_ascii_lowercase();
    let mut matches = [DriveToBuy::Red, DriveToBuy::White, DriveToBuy::Blue]
        .into_iter()
        .filter(|d| {
            lower.lines().any(|line| {
                let title = line.trim_matches(|c: char| !c.is_ascii_alphabetic());
                title == d.ocr_name()
                    || title.strip_suffix('s') == Some(d.ocr_name())
                    || crate::rbc::drive_quantity(line, *d).is_some()
            })
        });
    let first = matches.next()?;
    matches.next().is_none().then_some(first)
}

fn buy_button(text: &str) -> bool {
    let lower = text.to_ascii_lowercase();
    lower.lines().any(|line| {
        (matches!(line.split_whitespace().next(), Some("buy" | "purchase"))
            || line.split_whitespace().collect::<String>() == "craftitem")
            && ![
                "insufficient",
                "not enough",
                "full",
                "sold out",
                "unavailable",
                "cannot",
                "afford",
                "capacity",
                "max",
            ]
            .iter()
            .any(|s| lower.contains(s))
    })
}

fn title_rect(w: i32, h: i32) -> (i32, i32, i32, i32) {
    let (_, y, width, height) = scale_rect_from_1080(w, h, 0, 180, 270, 240);
    let width = width.max(250).min(w);
    (w - width, y, width, height)
}

fn shop_title(ocr: &WinOcr, rbx: &RobloxWindow) -> Option<DriveToBuy> {
    let (x, y, w, h) = title_rect(rbx.width, rbx.height);
    let res = ocr_client_region(ocr, rbx.hwnd, x, y, w, h, 2).ok()?;
    header_item(&res)
}

fn header_item(res: &crate::ocr::OcrResult) -> Option<DriveToBuy> {
    let lines = res
        .lines
        .iter()
        .map(|l| l.text.as_str())
        .collect::<Vec<_>>()
        .join("\n");
    shop_item(&lines)
}

fn read_stop(text: &str) -> Option<Stop> {
    let letters: String = text.chars().filter(char::is_ascii_alphabetic).collect();
    match letters.to_ascii_lowercase().as_str() {
        "capacityexceeded" => Some(Stop::Capacity),
        "cantafford" | "cannotafford" => Some(Stop::Unaffordable),
        _ => None,
    }
}

fn next_drive(current: DriveToBuy) -> Option<DriveToBuy> {
    match current {
        DriveToBuy::Red => Some(DriveToBuy::White),
        DriveToBuy::White => Some(DriveToBuy::Blue),
        DriveToBuy::Blue => None,
    }
}

#[derive(Clone, Copy, Debug)]
enum Button {
    Craft(i32, i32),
    Blocked(Stop),
}

fn selected_button(
    ocr: &WinOcr,
    rbx: &RobloxWindow,
    drive: DriveToBuy,
    mut expected: DriveToBuy,
) -> Step<Button> {
    let (x, y, w, h) = scale_rect_from_1080(rbx.width, rbx.height, 580, 630, 760, 435);
    let mut misses = 0;
    while misses < 6 {
        ready(rbx)?;
        hyper_sleep(180);
        misses += 1;
        if shop_title(ocr, rbx) != Some(expected) {
            continue;
        }
        let img = capture(rbx, x, y, w, h)?;
        let Some(bar) = vision::bar(&img) else {
            continue;
        };
        if expected != drive {
            let (next, offset) = shop_step(expected, drive).ok_or("Drive shop order changed.")?;
            let arrow = bar.offset(offset, 0);
            click(rbx, x + arrow.x, y + arrow.y)?;
            expected = next;
            hyper_sleep(400);
            misses = 0;
            continue;
        }
        if let Some(reason) = bar.stop_label(&img) {
            return Ok(Button::Blocked(reason));
        }
        if !bar.enabled(&img) {
            let start = bar.offset(-102, -23);
            let end = bar.offset(102, 23);
            let Ok(res) = ocr_client_region(
                ocr,
                rbx.hwnd,
                x + start.x,
                y + start.y,
                end.x - start.x,
                end.y - start.y,
                2,
            ) else {
                continue;
            };
            if let Some(reason) = read_stop(&res.text) {
                return Ok(Button::Blocked(reason));
            }
            if !buy_button(&res.text) {
                continue;
            }
        }
        let button = bar.offset(5, 10);
        return Ok(Button::Craft(x + button.x, y + button.y));
    }
    Err("Could not verify the selected drive or the shop button.")
}

fn shop_step(current: DriveToBuy, target: DriveToBuy) -> Option<(DriveToBuy, i32)> {
    use DriveToBuy::*;
    match (current, target) {
        (a, b) if a == b => None,
        (Blue, _) => Some((White, -140)),
        (White, Red) => Some((Red, -140)),
        _ => next_drive(current).map(|d| (d, 140)),
    }
}

fn buy(ocr: &WinOcr, rbx: &RobloxWindow, drive: DriveToBuy) -> Step<Stop> {
    let mut page = DriveToBuy::Red;
    for clicks in 0..=7 {
        match selected_button(ocr, rbx, drive, page)? {
            Button::Blocked(stop) => return Ok(stop),
            Button::Craft(x, y) if clicks < 7 => {
                click(rbx, x, y)?;
                page = drive;
                hyper_sleep(240);
            }
            _ => break,
        }
    }
    Err("No final shop message after seven clicks.")
}

fn shop(ocr: &WinOcr, rbx: &RobloxWindow, settings: &ChallengeSettings, log: &LogFn) -> Step<Stop> {
    ready(rbx)?;
    robo_to_driveshop(settings.movespeed);
    ready(rbx)?;
    for _ in 0..5 {
        if crate::paths::top_prompt_contains(ocr, rbx, "shop") {
            ready(rbx)?;
            tap_key(Key::E, 100);
            hyper_sleep(600);
            let reason = buy(ocr, rbx, settings.drive);
            ready(rbx)?;
            if reason.is_ok() || shop_title(ocr, rbx).is_some() {
                tap_key(Key::E, 100);
                hyper_sleep(500);
            }
            let reason = reason?;
            say(
                log,
                "INFO",
                match reason {
                    Stop::Capacity => "Drive shop showed Capacity Exceeded.",
                    Stop::Unaffordable => "Drive shop showed Can't afford.",
                },
            );
            return Ok(reason);
        }
        hyper_sleep(180);
        ready(rbx)?;
    }
    Err("No drive shop prompt after landing.")
}

fn tab(rbx: &RobloxWindow) -> Step<Option<(i32, i32)>> {
    let img = capture(rbx, 0, 0, 350, 172)?;
    Ok(input::hud::active_tab(&img.bgra).filter(|&(x, _)| x == 30))
}

fn inventory(rbx: &RobloxWindow, open: bool) -> Step<()> {
    let current = tab(rbx)?;
    if current.is_some() == open {
        return Ok(());
    }
    let (x, y) = current.unwrap_or((28, 127));
    click(rbx, x, y)?;
    for _ in 0..6 {
        hyper_sleep(110);
        if tab(rbx)?.is_some() == open {
            hyper_sleep(150);
            return Ok(());
        }
    }
    Err("Could not verify the Eggs / Items tab.")
}

fn rows(rbx: &RobloxWindow) -> Step<CapturedImage> {
    let frame = capture(rbx, 0, 0, 350, rbx.height)?;
    if input::hud::active_tab(&frame.bgra).is_none_or(|(x, _)| x != 30) {
        return Err("Eggs / Items closed during the drive scan.");
    }
    Ok(frame)
}

fn scroll_up(rbx: &RobloxWindow) -> Step<()> {
    ready(rbx)?;
    move_1080(rbx, 160, 578);
    for _ in 0..100 {
        ready(rbx)?;
        mouse_wheel(1);
        hold_for_ms(20);
    }
    hyper_sleep(220);
    Ok(())
}

fn read_cogs(ocr: &WinOcr, rbx: &RobloxWindow) -> Step<Option<u32>> {
    scroll_up(rbx)?;
    let read = || -> Step<Option<u32>> {
        let img = rows(rbx)?;
        Ok(vision::find_cog(&img, 1.).and_then(|p| p.count(ocr, &img, None)))
    };
    let mut first = read()?;
    if first.is_none() {
        scroll_up(rbx)?;
        first = read()?;
    }
    hyper_sleep(100);
    let second = read()?;
    Ok(first.filter(|&n| second == Some(n)))
}

struct Item {
    icon: Spot,
    count: Option<u32>,
}

fn find_item(
    ocr: &WinOcr,
    rbx: &RobloxWindow,
    drive: DriveToBuy,
    first: bool,
) -> Step<Option<Item>> {
    inventory(rbx, true)?;
    let current = rows(rbx)?;
    let need_top = if first {
        vision::find_cog(&current, 1.).is_none()
    } else {
        vision::find_drive(&current, drive, 1.).is_none()
    };
    if need_top {
        scroll_up(rbx)?;
    } else {
        move_1080(rbx, 160, 578);
    }
    for tick in 0..=135 {
        let start = Instant::now();
        let img = rows(rbx)?;
        if let Some(icon) = vision::find_drive(&img, drive, 1.) {
            hyper_sleep(140);
            let settled = rows(rbx)?;
            let Some(still) = vision::find_drive(&settled, drive, 1.) else {
                continue;
            };
            if still.y.abs_diff(icon.y) > 2 {
                continue;
            }
            let n = icon.count(ocr, &img, Some(drive));
            let count = n.filter(|&v| v <= 5 && still.count(ocr, &settled, Some(drive)) == Some(v));
            return Ok(Some(Item { icon: still, count }));
        }
        if tick == 135 {
            break;
        }
        ready(rbx)?;
        mouse_wheel(-1);
        hold_for_ms(50u64.saturating_sub(start.elapsed().as_millis() as u64));
    }
    Ok(None)
}

fn open_use_prompt(
    ocr: &WinOcr,
    rbx: &RobloxWindow,
    drive: DriveToBuy,
    icon: Spot,
) -> Step<(i32, i32)> {
    let target = icon.offset(30, 21);
    click(rbx, target.x, target.y)?;
    let (x, y, w, h) = scale_rect_from_1080(rbx.width, rbx.height, 510, 245, 900, 590);
    for _ in 0..5 {
        hyper_sleep(150);
        let img = capture(rbx, x, y, w, h)?;
        if let Some((cx, cy)) = vision::confirm(ocr, &img, drive) {
            return Ok((x + cx, y + cy));
        }
    }
    Err("Use Drive confirmation missing or wrong color. Left it untouched.")
}

fn use_one(ocr: &WinOcr, rbx: &RobloxWindow, drive: DriveToBuy, icon: Spot) -> Step<()> {
    let (cx, cy) = open_use_prompt(ocr, rbx, drive, icon)?;
    click(rbx, cx, cy)?;
    hyper_sleep(450);
    let (x, y, w, h) = scale_rect_from_1080(rbx.width, rbx.height, 510, 245, 900, 590);
    if vision::confirm(ocr, &capture(rbx, x, y, w, h)?, drive).is_some() {
        return Err("Use Drive confirmation stayed open.");
    }
    ready(rbx)?;
    if !crate::paths::reset_and_wait_hive(ocr, rbx, 9000) {
        return Err("Could not confirm hive respawn after using a drive.");
    }
    Ok(())
}

fn run(ocr: &WinOcr, rbx: &RobloxWindow, s: &ChallengeSettings, log: &LogFn) -> Step<()> {
    let mut previous = None;
    loop {
        let mut active = false;
        for _ in 0..6 {
            ready(rbx)?;
            if check_quest_completion(ocr, rbx).active {
                active = true;
                break;
            }
            hyper_sleep(180);
        }
        if !active {
            return Err("No active round detected. Skipping drive purchases.");
        }
        let stop = shop(ocr, rbx, s, log)?;
        let mut item = find_item(ocr, rbx, s.drive, true)?;
        let mut uses = 0;
        while let Some(found) = item {
            if found.count == Some(0) {
                break;
            }
            if uses >= 5 {
                return Err("Drive still visible after five uses. Stopped to avoid a loop.");
            }
            use_one(ocr, rbx, s.drive, found.icon)?;
            uses += 1;
            item = find_item(ocr, rbx, s.drive, false)?;
            let after = item.as_ref().map_or(Some(0), |row| row.count);
            if let (Some(before), Some(left)) = (found.count, after) {
                if left >= before {
                    return Err("Drive count did not drop after confirmation.");
                }
                if before == left + 1 {
                    (s.event)(RunEvent::Drive(s.drive));
                    say(
                        log,
                        "SUCCESS",
                        format!("Used a {:?} Drive. {left} left.", s.drive),
                    );
                }
            } else {
                say(
                    log,
                    "WARN",
                    "Drive count unreadable. Skipped this statistics update.",
                );
            }
        }
        let cogs = if uses > 0 {
            let count = read_cogs(ocr, rbx)?;
            if count.is_none() {
                say(log, "WARN", "Cog balance unclear. Skipping refill.");
            }
            count
        } else {
            None
        };
        inventory(rbx, false)?;
        let Some(balance) = stop.refill(cogs, previous) else {
            if let Some(n) = cogs.filter(|&n| n < 50) {
                say(
                    log,
                    "INFO",
                    format!("{n} Cogs left (below 50). Finishing Smart Drives."),
                );
            }
            return Ok(());
        };
        previous = Some(balance);
        say(
            log,
            "INFO",
            format!("{balance} Cogs left. Returning to the drive shop."),
        );
        ready(rbx)?;
        if !reset_to_cannon(ocr, rbx, s, true) || !to_robo_bear(ocr, rbx, s.movespeed, s.hive_slot)
        {
            return Err("Could not return to Robo Bear for a drive refill.");
        }
    }
}

pub(super) fn finish(
    ocr: &WinOcr,
    rbx: &RobloxWindow,
    s: &ChallengeSettings,
    picked_bees: bool,
    digital: bool,
    stack_overflow: bool,
    base_scale: f64,
    log: &LogFn,
) -> bool {
    if ready(rbx).is_err() {
        return false;
    }
    if !picked_bees {
        if upgrades_screen_visible(ocr, rbx) {
            if !start_round_verified(ocr, rbx, true, log) {
                return false;
            }
            say(
                log,
                "WARN",
                "Could not confirm the final bee picks. Started the round to quit.",
            );
        } else {
            say(
                log,
                "WARN",
                "Could not confirm the final bee picks. Quitting the challenge.",
            );
        }
    } else if !digital {
        if !start_round_verified(ocr, rbx, false, log) {
            return false;
        }
        say(
            log,
            "WARN",
            "Digital Bee was not found. Started the round to quit.",
        );
    } else {
        if !start_round_verified(ocr, rbx, false, log) {
            return false;
        }
        say(
            log,
            "INFO",
            format!(
                "Digital Bee confirmed. Starting {:?} Drives in the active round.",
                s.drive
            ),
        );
        round_vision::set_active_round(0);
        (s.event)(RunEvent::DrivesStarted {
            round: 0,
            drive: s.drive,
        });
        let mut result = Ok(());
        let ended = round_vision::watch_rewards(
            rbx,
            &objectives::Progress::default(),
            log,
            || {},
            || {
                let _round = input::hud::round_speed_scaled(stack_overflow, base_scale);
                result = run(ocr, rbx, s, log);
                false
            },
        );
        if ready(rbx).is_err() {
            return false;
        }
        if ended {
            say(
                log,
                "INFO",
                "Round ended during Smart Drives. Checking rewards.",
            );
            return crate::rbc::reward_dialog::claim_rewards(ocr, rbx, log)
                && quit::verified_closed(ocr, rbx);
        }
        if let Err(message) = result {
            say(log, "WARN", message);
            return false;
        }
    }
    let enabled = || {
        s.reward_screenshots
            .load(std::sync::atomic::Ordering::Acquire)
    };
    let captured = std::cell::Cell::new(false);
    let send = |frame| {
        if enabled() {
            (s.event)(RunEvent::Rewards(frame));
            captured.set(true);
        }
    };
    let receiver = enabled().then_some(&send as &dyn Fn(CapturedImage));
    let result = quit::finish(ocr, rbx, log, receiver);
    if result && !captured.get() && enabled() && !input::stop_requested() {
        say(
            log,
            "WARN",
            "No visible rewards screenshot. Sending a text summary.",
        );
    }
    result
}

#[cfg(test)]
mod tests {
    use super::*;
    use DriveToBuy::*;

    #[test]
    fn shop_order_stops_before_glitched() {
        let pages: Vec<_> = std::iter::successors(Some(Red), |&d| next_drive(d)).collect();
        assert_eq!(pages, [Red, White, Blue]);
    }

    #[test]
    fn refill_requires_at_least_fifty_cogs_and_lower_balance() {
        assert_eq!(Stop::Unaffordable.refill(Some(500), None), Some(500));
        assert_eq!(Stop::Capacity.refill(None, None), None);
        assert_eq!(Stop::Capacity.refill(Some(49), None), None);
        assert_eq!(Stop::Capacity.refill(Some(50), None), Some(50));
        assert_eq!(Stop::Capacity.refill(Some(51), Some(301)), Some(51));
        assert_eq!(Stop::Capacity.refill(Some(51), Some(51)), None);
        assert_eq!(read_stop("Can't afford"), Some(Stop::Unaffordable));
        assert_eq!(read_stop("Capacity\nExceeded"), Some(Stop::Capacity));
        assert_eq!(read_stop("Buy"), None);
    }

    #[test]
    fn reject_ambiguous_orders_and_disabled_buttons() {
        assert_eq!(shop_item("Blue Drive\nOwned: 2/5"), Some(DriveToBuy::Blue));
        assert_eq!(shop_item("Blue Drive\nWhite Drive"), None);
        assert_eq!(shop_item("White Drive x1"), Some(DriveToBuy::White));
        assert_eq!(shop_item("Requires a Red Drive"), None);
        assert!(buy_button("Buy for 50 Cogs"));
        assert!(buy_button("Craft Item"));
        assert!(!buy_button("Buy\nNot enough Cogs"));
        assert!(!buy_button("Cannot purchase"));
        assert!(!buy_button("Buy Can't afford"));
        assert!(!buy_button("Buy Capacity Exceeded"));
    }

    fn image(id: &str, width: u32, start: usize, height: u32) -> CapturedImage {
        let path = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("target/drive-tests")
            .join(format!("{id}.bgra"));
        let src = std::fs::read(path).unwrap();
        let stride = 4 * width as usize;
        CapturedImage {
            width,
            height,
            bgra: src[start * stride..(start + height as usize) * stride].to_vec(),
        }
    }

    fn crop(img: &CapturedImage, (x, y, w, h): (i32, i32, i32, i32)) -> CapturedImage {
        let mut bgra = Vec::new();
        for row in y..y + h {
            let start = 4 * (row as usize * img.width as usize + x as usize);
            bgra.extend_from_slice(&img.bgra[start..start + 4 * w as usize]);
        }
        CapturedImage {
            width: w as u32,
            height: h as u32,
            bgra,
        }
    }

    #[test]
    #[ignore = "requires local reference captures and Windows OCR"]
    fn supplied_craft_item_and_balance() {
        let ocr = WinOcr::new().unwrap();
        let img = image("fe5485e0", 1920, 0, 1009);
        let items = crop(&img, (0, 0, 350, 1009));
        assert_eq!(input::hud::active_tab(&items.bgra).unwrap().0, 30);
        let cog = vision::find_cog(&items, 1.).unwrap();
        assert_eq!(cog.count(&ocr, &items, None), Some(77));
        let header = crop(&img, title_rect(1920, 1009));
        let (buf, w, h) = crate::ocr::upscale_bgra(&header.bgra, header.width, header.height, 2);
        let text = ocr.recognize_bgra(&buf, w, h).unwrap();
        assert_eq!(header_item(&text), Some(White));
        let area = scale_rect_from_1080(1920, 1009, 580, 630, 760, 435);
        let buttons = crop(&img, area);
        let bar = vision::bar(&buttons).unwrap();
        assert_eq!(bar.stop_label(&buttons), None);
        assert!(bar.enabled(&buttons));
        let button = bar.offset(5, 10);
        assert_eq!((button.x + area.0, button.y + area.1 + 23), (936, 859));
    }

    #[test]
    #[ignore = "requires local reference captures and Windows OCR"]
    fn supplied_shop_frames() {
        let ocr = WinOcr::new().unwrap();
        for (id, drive, stop) in [
            ("9fa64c4c", Red, Stop::Capacity),
            ("2e290104", White, Stop::Unaffordable),
        ] {
            let img = image(id, 1920, 0, 1009);
            let area = scale_rect_from_1080(1920, 1009, 580, 630, 760, 435);
            let buttons = crop(&img, area);
            let bar = vision::bar(&buttons).unwrap();
            let button = bar.offset(5, 10);
            assert_eq!((button.x + area.0, button.y + area.1 + 23), (936, 859));
            assert_eq!(bar.stop_label(&buttons), Some(stop));
            assert!(!bar.enabled(&buttons));
            let header = crop(&img, title_rect(1920, 1009));
            let (buf, w, h) =
                crate::ocr::upscale_bgra(&header.bgra, header.width, header.height, 2);
            let text = ocr.recognize_bgra(&buf, w, h).unwrap();
            assert_eq!(header_item(&text), Some(drive), "{text:?}");
        }
    }

    #[test]
    #[ignore = "requires local reference captures and Windows OCR"]
    fn supplied_inventory_frames() {
        let ocr = WinOcr::new().unwrap();
        let items = crop(&image("2e290104", 1920, 0, 1009), (0, 0, 350, 1009));
        let cogs = crop(&image("68567d02", 1916, 23, 1009), (0, 0, 350, 1009));
        for img in [&items, &cogs] {
            assert_eq!(input::hud::active_tab(&img.bgra).unwrap().0, 30);
        }
        assert!(vision::find_cog(&items, 1.).is_none());
        let cog = vision::find_cog(&cogs, 1.).unwrap();
        assert_eq!(cog.count(&ocr, &cogs, None), Some(44), "{cog:?}");
        for (drive, y, n) in [(Red, 415, 5), (White, 325, 1), (Blue, 505, 1)] {
            assert!(vision::find_drive(&cogs, drive, 1.).is_none());
            let item = vision::find_drive(&items, drive, 1.).unwrap();
            assert_eq!(item.y, y);
            assert_eq!(item.count(&ocr, &items, Some(drive)), Some(n), "{drive:?}");
            let glitched = crop(&items, (0, 590, 350, 140));
            assert!(vision::find_drive(&glitched, drive, 1.).is_none());
        }
    }

    #[test]
    #[ignore = "requires local reference captures and Windows OCR"]
    fn supplied_confirmation() {
        let ocr = WinOcr::new().unwrap();
        let img = image("953bd59f", 645, 0, 279);
        assert!(vision::confirm(&ocr, &img, White).is_none());
        assert!(vision::confirm(&ocr, &img, Blue).is_none());
        let (x, y) = vision::confirm(&ocr, &img, Red).expect("Red Drive popup");
        assert!((101..267).contains(&x) && (155..205).contains(&y));
    }
}
