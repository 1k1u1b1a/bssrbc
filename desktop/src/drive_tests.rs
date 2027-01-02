use super::*;
use crate::roblox::{find_roblox_window, focus_roblox_window};

#[derive(Debug, serde::Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum Action {
    Cogs,
    Inventory,
    Shop,
    Popup,
    CraftOne,
}

#[derive(Debug, serde::Deserialize)]
pub struct Request {
    action: Action,
    drive: DriveToBuy,
}

fn balance(ocr: &WinOcr, rbx: &RobloxWindow) -> Step<u32> {
    inventory(rbx, true)?;
    read_cogs(ocr, rbx)?
        .ok_or("Could not verify the Cog count twice. Check Eggs / Items in Roblox.")
}

fn page(ocr: &WinOcr, rbx: &RobloxWindow) -> Step<DriveToBuy> {
    ready(rbx)?;
    shop_title(ocr, rbx).ok_or("Open the Drive Shop on Red, White or Blue Drive, then retry.")
}

fn describe(button: Button) -> &'static str {
    match button {
        Button::Craft(..) => "Craft Item is enabled",
        Button::Blocked(Stop::Capacity) => "Capacity Exceeded",
        Button::Blocked(Stop::Unaffordable) => "Can't afford",
    }
}

fn purchase_result(drive: DriveToBuy, before: u32, after: Option<u32>) -> Result<String, String> {
    match after {
        Some(n) if before.checked_sub(50)==Some(n) => Ok(format!(
            "Crafted 1 {drive:?} Drive. Cogs dropped from {before} to {n}."
        )),
        Some(n) => Err(format!("Clicked once. Cogs changed from {before} to {n}. Purchase unconfirmed. Check inventory before retrying.")),
        None => Err(format!("Clicked once with {before} Cogs. Could not read the new balance. Check inventory before retrying.")),
    }
}

fn craft_one(ocr: &WinOcr, rbx: &RobloxWindow, drive: DriveToBuy) -> Result<String, String> {
    let current = page(ocr, rbx)?;
    if current != drive {
        return Err(format!(
            "Shop shows {current:?} Drive. Run Check shop to select {drive:?} Drive first."
        ));
    }
    let before = balance(ocr, rbx)?;
    if before < 50 {
        return Err(format!("Only {before} Cogs. Crafting needs 50."));
    }
    let button = selected_button(ocr, rbx, drive, drive)?;
    let Button::Craft(x, y) = button else {
        return Err(format!(
            "{drive:?} Drive. {}. No click sent.",
            describe(button)
        ));
    };
    click(rbx, x, y)?;
    hyper_sleep(650);
    let after = read_cogs(ocr, rbx).ok().flatten();
    purchase_result(drive, before, after)
}

pub fn run(Request { action, drive }: Request) -> Result<String, String> {
    let ocr = WinOcr::new()?;
    let window = find_roblox_window().ok_or("Open Bee Swarm Simulator first.")?;
    if !focus_roblox_window(window.hwnd) {
        return Err("Could not focus Roblox.".into());
    }
    hyper_sleep(250);
    let rbx = &find_roblox_window()
        .filter(|w| w.hwnd == window.hwnd)
        .ok_or("Roblox window changed. Try again.")?;
    ready(rbx)?;
    match action {
        Action::Cogs => {
            let count = balance(&ocr, rbx)?;
            let info = if count >= 50 {
                format!(
                    "Enough Cogs for {} drive(s) before Honey and capacity checks.",
                    count / 50
                )
            } else {
                format!("{} more needed for one drive.", 50 - count)
            };
            Ok(format!("{count} Cogs. {info}"))
        }
        Action::Inventory | Action::Popup => {
            let preview = matches!(action, Action::Popup);
            if preview && !check_quest_completion(&ocr, rbx).active {
                return Err("Close the shop and start an RBC round with Digital Bee before testing the prompt.".into());
            }
            let item = find_item(&ocr, rbx, drive, true)?
                .ok_or_else(|| format!("{drive:?} Drive was not found in Eggs / Items."))?;
            if preview {
                open_use_prompt(&ocr, rbx, drive, item.icon)?;
                return Ok(format!(
                    "Verified Use {drive:?} Drive? Choose Yes or No in Roblox. No automatic reset."
                ));
            }
            let amount = item
                .count
                .map(|n| format!("{n}/5"))
                .unwrap_or_else(|| "count unreadable".into());
            Ok(format!("Found {drive:?} Drive in Eggs / Items ({amount})."))
        }
        Action::Shop => {
            move_1080(rbx, 1240, 670);
            let current = page(&ocr, rbx)?;
            let button = selected_button(&ocr, rbx, drive, current)?;
            Ok(format!(
                "{drive:?} Drive. {}. No purchase made.",
                describe(button)
            ))
        }
        Action::CraftOne => craft_one(&ocr, rbx, drive),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn only_a_fifty_cog_drop_confirms_one_craft() {
        let result = |n| purchase_result(DriveToBuy::White, 77, n);
        assert!(result(Some(27)).is_ok());
        assert!(result(Some(77)).is_err());
        assert!(result(Some(26)).is_err());
        assert!(result(None).is_err());
        assert!(purchase_result(DriveToBuy::Red, 50, Some(0)).is_ok());
    }
    #[test]
    fn test_request_requires_explicit_valid_action_and_color() {
        let parse = serde_json::from_str::<Request>;
        assert!(parse(r#"{"action":"craftOne","drive":"white"}"#).is_ok());
        assert!(parse(r#"{"action":"craftOne"}"#).is_err());
        assert!(parse(r#"{"action":"craftOne","drive":"glitched"}"#).is_err());
        assert!(parse(r#"{"action":"buy","drive":"red"}"#).is_err());
    }
}
