use crate::{
    input::{
        hyper_sleep, key_down, key_up, rot_left, rot_right, tap_key, tap_key_times, walk, Key,
    },
    ocr::WinOcr,
    roblox::{ocr_1080_region, RobloxWindow},
};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum FieldId {
    Bamboo,
    BlueFlower,
    Cactus,
    Clover,
    Dandelion,
    MountainTop,
    Mushroom,
    Pineapple,
    PineTree,
    Pumpkin,
    Rose,
    Spider,
    Strawberry,
    Sunflower,
}

impl FieldId {
    pub fn from_config_slug(slug: &str) -> Option<Self> {
        Some(match slug.trim().to_ascii_lowercase().as_str() {
            "bamboo" => Self::Bamboo,
            "blue-flower" => Self::BlueFlower,
            "cactus" => Self::Cactus,
            "clover" => Self::Clover,
            "dandelion" => Self::Dandelion,
            "mountain-top" => Self::MountainTop,
            "mushroom" => Self::Mushroom,
            "pineapple" => Self::Pineapple,
            "pine-tree" => Self::PineTree,
            "pumpkin" => Self::Pumpkin,
            "rose" => Self::Rose,
            "spider" => Self::Spider,
            "strawberry" => Self::Strawberry,
            "sunflower" => Self::Sunflower,
            _ => return None,
        })
    }

    pub fn display_name(self) -> &'static str {
        match self {
            Self::Bamboo => "Bamboo Field",
            Self::BlueFlower => "Blue Flower Field",
            Self::Cactus => "Cactus Field",
            Self::Clover => "Clover Field",
            Self::Dandelion => "Dandelion Field",
            Self::MountainTop => "Mountain Top Field",
            Self::Mushroom => "Mushroom Field",
            Self::Pineapple => "Pineapple Patch",
            Self::PineTree => "Pine Tree Forest",
            Self::Pumpkin => "Pumpkin Patch",
            Self::Rose => "Rose Field",
            Self::Spider => "Spider Field",
            Self::Strawberry => "Strawberry Field",
            Self::Sunflower => "Sunflower Field",
        }
    }
}

include!("cannon_common.rs");

#[path = "field_routes/mod.rs"]
pub(crate) mod field_routes;

include!("hive_common.rs");

fn air_hold(ms: u64, keys: &[Key]) {
    for &key in keys {
        key_down(key);
    }
    crate::input::hold_for_ms(ms);
    for &key in keys.iter().rev() {
        key_up(key);
    }
}

fn double_space(first_ms: u64, gap_ms: u64, second_ms: u64, movement: &[Key]) {
    key_down(Key::Space);
    air_hold(first_ms, movement);
    key_up(Key::Space);
    air_hold(gap_ms, movement);
    key_down(Key::Space);
    air_hold(second_ms, movement);
    key_up(Key::Space);
}

fn rot_right_air(ms: u64) {
    hold_pair(Key::Period, Key::W, ms);
}

fn rot_left_air(ms: u64) {
    hold_pair(Key::Comma, Key::W, ms);
}

fn rot_right_r10(count: u32) {
    tap_key_times(Key::Period, count, 40, 40);
}

fn hold_pair(first: Key, second: Key, ms: u64) {
    key_down(first);
    tap_key(second, ms);
    key_up(first);
}

pub fn deploy_sprinkler() {
    if crate::input::stop_requested() {
        return;
    }
    hyper_sleep(400);
    crate::input::tap_slot(1);
    field_camera_up();
}

pub fn goto_field(
    ocr: &WinOcr,
    rbx: &RobloxWindow,
    field: FieldId,
    movespeed: f64,
    hive_slot: u8,
) -> bool {
    if !travel_to_field(ocr, rbx, field, movespeed, hive_slot) {
        return false;
    }
    deploy_sprinkler();
    !crate::input::stop_requested()
}

pub fn travel_to_field(
    ocr: &WinOcr,
    rbx: &RobloxWindow,
    field: FieldId,
    movespeed: f64,
    hive_slot: u8,
) -> bool {
    if follow_from_hive(ocr, rbx, movespeed, hive_slot, field_trip(field)).is_err() {
        return false;
    }
    if field == FieldId::MountainTop {
        hyper_sleep(2800);
    }
    field_routes::active(rbx)
}

fn field_code(field: FieldId) -> &'static str {
    use FieldId::*;
    match field {
        Bamboo => "bamb",
        BlueFlower => "flower",
        Cactus => "cac",
        Clover => "clov",
        Dandelion => "dand",
        MountainTop => "mount",
        Mushroom => "mush",
        Pineapple => "app",
        PineTree => "tree",
        Pumpkin => "pump",
        Rose => "rose",
        Spider => "spid",
        Strawberry => "straw",
        Sunflower => "sunf",
    }
}

fn field_trip(field: FieldId) -> &'static field_routes::Trip {
    field_routes::find(field_code(field)).expect("missing field route")
}

pub fn field_hop(from: FieldId, to: FieldId) -> Option<&'static field_routes::Trip> {
    let code = |field| {
        if field == FieldId::PineTree {
            "pine"
        } else {
            field_code(field)
        }
    };
    field_routes::find(&format!("{}to{}", code(from), code(to)))
        .filter(|t| t.start == field_routes::Start::Hop)
}

pub fn field_heading(field: FieldId) -> u32 {
    field_trip(field).turns()
}

#[test]
fn quest_routes_exclude_test_detection_and_cover_real_transitions() {
    use FieldId::*;
    let fields = [
        Bamboo,
        BlueFlower,
        Cactus,
        Clover,
        Dandelion,
        MountainTop,
        Mushroom,
        Pineapple,
        PineTree,
        Pumpkin,
        Rose,
        Spider,
        Strawberry,
        Sunflower,
    ];
    let mut count = 0;
    for from in fields {
        assert!(matches!(
            field_trip(from).start,
            field_routes::Start::Ramp | field_routes::Start::Cannon
        ));
        for to in fields {
            if field_hop(from, to).is_some() {
                count += 1;
            }
        }
    }
    assert_eq!(count, 43);
    assert_eq!(field_hop(Cactus, Strawberry).unwrap().id, "cactostraw");
    assert_eq!(field_hop(PineTree, Pumpkin).unwrap().id, "pinetopump");
    assert_eq!(field_hop(Dandelion, Pineapple).unwrap().id, "dandtoapp");
    assert_eq!(field_hop(Dandelion, Bamboo).unwrap().id, "dandtobamb");
    assert!(field_hop(Clover, Bamboo).is_none());
}

fn robo_interaction(text: &str, require_key: bool, frame: bool) -> bool {
    let lower = text.to_ascii_lowercase();
    if cannon_text(text)
        || lower.contains("shop")
        || lower.contains("dispenser")
        || HivePrompt::from_text(text) != HivePrompt::Other
    {
        return false;
    }
    let has_key = lower
        .split(|c: char| !c.is_ascii_alphanumeric())
        .any(|word| matches!(word, "e" | "etalk" | "etalkto"));
    let compact: String = lower.chars().filter(char::is_ascii_alphabetic).collect();
    frame
        || has_key
        || compact.contains("talktorobobear")
        || (!require_key && (lower.contains("talk") || lower.contains("robo")))
}

fn robo_prompt_visible(ocr: &WinOcr, rbx: &RobloxWindow, require_key: bool) -> bool {
    let narrow = ocr_1080_region(ocr, rbx, 760, 0, 400, 125, 2)
        .map(|res| res.text)
        .unwrap_or_default();
    if robo_interaction(&narrow, require_key, false) {
        return true;
    }
    let wide = crate::roblox::top_center_ocr(ocr, rbx)
        .map(|res| res.text)
        .unwrap_or_default();
    robo_interaction(
        &format!("{narrow} {wide}"),
        require_key,
        interaction_frame(rbx),
    )
}

pub fn to_robo_bear(ocr: &WinOcr, rbx: &RobloxWindow, movespeed: f64, hive_slot: u8) -> bool {
    for _attempt in 0..3 {
        rot_right(2);
        hyper_sleep(106);
        tap_key(Key::E, 90);
        key_down(Key::E);
        air_hold(16, &[Key::W]);
        key_up(Key::E);
        air_hold(377, &[Key::W]);
        double_space(115, 172, 74, &[Key::W]);
        air_hold(3066, &[Key::W]);
        air_hold(58, &[Key::W, Key::A]);
        air_hold(395, &[Key::W]);
        air_hold(66, &[Key::W, Key::A]);
        air_hold(1100, &[Key::W]);
        key_down(Key::Space);
        key_up(Key::Space);
        hyper_sleep(500);

        for frame in 0..3 {
            if frame > 0 {
                hyper_sleep(80);
            }
            if crate::input::stop_requested() {
                return false;
            }
            if robo_prompt_visible(ocr, rbx, true) {
                return !crate::input::stop_requested();
            }
        }

        hyper_sleep(107);
        walk(12.67, &[Key::D], movespeed);
        walk(8.19, &[Key::W], movespeed);
        hyper_sleep(16);
        walk(5.35, &[Key::A], movespeed);
        key_down(Key::Space);
        walk(0.63, &[Key::A], movespeed);
        key_up(Key::Space);
        walk(7.57, &[Key::A], movespeed);
        hyper_sleep(509);

        for _ in 0..10 {
            if crate::input::stop_requested() {
                return false;
            }
            if robo_prompt_visible(ocr, rbx, false) {
                return !crate::input::stop_requested();
            }
            hyper_sleep(80);
        }

        reset_character();
        hyper_sleep(5250);
        tap_key_times(Key::O, 8, 25, 30);
        goto_ramp(hive_slot, movespeed);
        if !goto_cannon_verified(ocr, rbx, movespeed, hive_slot) {
            return false;
        }
    }
    false
}

pub const R10_CHAIN: [FieldId; 8] = {
    use FieldId::*;
    [
        Pumpkin, Cactus, Strawberry, Sunflower, Dandelion, Clover, Bamboo, Pineapple,
    ]
};

pub fn shortest_hops(from: FieldId, target: FieldId) -> Option<Vec<FieldId>> {
    use FieldId::*;
    if from == Mushroom
        && target == Clover
        && field_hop(Mushroom, Dandelion).is_some()
        && field_hop(Dandelion, Clover).is_some()
    {
        return Some(vec![Dandelion, Clover]);
    }
    if from == Strawberry
        && target == Pineapple
        && field_hop(Strawberry, Spider).is_some()
        && field_hop(Spider, Bamboo).is_some()
        && field_hop(Bamboo, Pineapple).is_some()
    {
        return Some(vec![Spider, Bamboo, Pineapple]);
    }
    let mut queue = std::collections::VecDeque::from([(from, Vec::new())]);
    let mut seen = std::collections::HashSet::from([from]);
    while let Some((at, route)) = queue.pop_front() {
        if at == target {
            return Some(route);
        }
        for next in [
            Bamboo,
            BlueFlower,
            Cactus,
            Clover,
            Dandelion,
            MountainTop,
            Mushroom,
            Pineapple,
            PineTree,
            Pumpkin,
            Rose,
            Spider,
            Strawberry,
            Sunflower,
        ] {
            if !seen.contains(&next) && field_hop(at, next).is_some() {
                seen.insert(next);
                let mut path = route.clone();
                path.push(next);
                queue.push_back((next, path));
            }
        }
    }
    None
}

pub fn follow_hops(rbx: &RobloxWindow, speed: f64, mut at: FieldId, route: &[FieldId]) -> bool {
    for &next in route {
        let Some(trip) = field_hop(at, next) else {
            return false;
        };
        if !field_routes::active(rbx) || trip.follow(rbx, speed).is_err() {
            return false;
        }
        at = next;
    }
    field_routes::active(rbx)
}

pub fn cactus_scan(rbx: &RobloxWindow, speed: f64, scan: impl FnMut(&'static str)) -> bool {
    let trip = field_routes::find("cacdetecttostraw").unwrap();
    let approach = &trip.steps[..4];
    if (field_routes::Trip {
        steps: approach,
        ..*trip
    })
    .follow(rbx, speed)
    .is_err()
        || !field_routes::active(rbx)
    {
        return false;
    }
    scan_and_descend(rbx, speed, scan)
}

pub(crate) fn scan_and_descend(
    rbx: &RobloxWindow,
    speed: f64,
    mut scan: impl FnMut(&'static str),
) -> bool {
    let trip = field_routes::find("cacdetecttostraw").unwrap();
    let descent = &trip.steps[4..];
    if !field_routes::active(rbx) {
        return false;
    }
    tap_key_times(Key::PageDown, 3, 45, 45);
    hyper_sleep(180);
    scan("view1");
    if !field_routes::active(rbx) {
        return false;
    }
    rot_right_r10(2);
    hyper_sleep(180);
    scan("view2");
    if !field_routes::active(rbx) {
        return false;
    }
    tap_key_times(Key::PageUp, 3, 45, 45);
    if (field_routes::Trip {
        steps: descent,
        ..*trip
    })
    .follow(rbx, speed)
    .is_err()
        || !field_routes::active(rbx)
    {
        return false;
    }
    field_routes::active(rbx)
}

#[test]
fn recordings_connect_all_mower_fields() {
    use FieldId::*;
    assert_eq!(shortest_hops(Rose, PineTree).unwrap(), [PineTree]);
    assert_eq!(shortest_hops(PineTree, Cactus).unwrap(), [Cactus]);
    assert_eq!(
        shortest_hops(Strawberry, Pineapple).unwrap(),
        [Spider, Bamboo, Pineapple]
    );
    assert_eq!(shortest_hops(Dandelion, Pineapple).unwrap(), [Pineapple]);
    assert_eq!(shortest_hops(Dandelion, Bamboo).unwrap(), [Bamboo]);
    assert_eq!(
        shortest_hops(Sunflower, Pineapple).unwrap(),
        [Dandelion, Pineapple]
    );
    assert_eq!(
        shortest_hops(Sunflower, Bamboo).unwrap(),
        [Dandelion, Bamboo]
    );
    assert_eq!(
        shortest_hops(Mushroom, Clover).unwrap(),
        [Dandelion, Clover]
    );
    for a in crate::cactus_scan::COGMOWER_SETS_R10.into_iter().flatten() {
        for b in crate::cactus_scan::COGMOWER_SETS_R10.into_iter().flatten() {
            assert!(shortest_hops(*a, *b).is_some());
        }
    }
}

pub fn robo_to_rose(rbx: &RobloxWindow, movespeed: f64) -> bool {
    if field_routes::find("robotorose")
        .unwrap()
        .follow(rbx, movespeed)
        .is_err()
    {
        return false;
    }
    deploy_sprinkler();
    !crate::input::stop_requested()
}

pub fn robo_to_driveshop(movespeed: f64) {
    hyper_sleep(58);
    walk(5.74, &[Key::W], movespeed);
    walk(0.20, &[Key::W, Key::A], movespeed);
    walk(6.02, &[Key::A], movespeed);
    hyper_sleep(213);
    tap_key(Key::Space, 163);
    hyper_sleep(106);
    air_hold(335, &[Key::W]);
    hyper_sleep(353);
    walk(12.50, &[Key::D], movespeed);
}

pub fn gtc_robopass(ocr: &WinOcr, rbx: &RobloxWindow, movespeed: f64, hive_slot: u8) -> bool {
    for attempt in 0..3 {
        if crate::input::stop_requested() {
            return false;
        }
        if attempt > 0 {
            if !reset_and_wait_hive(ocr, rbx, 8000) {
                return false;
            }
        }
        goto_ramp(hive_slot, movespeed);
        if !goto_cannon_verified(ocr, rbx, movespeed, hive_slot) || crate::input::stop_requested() {
            return false;
        }
        tap_key(Key::E, 65);
        rot_right(4);
        hyper_sleep(2500);
        walk(17.49, &[Key::W], movespeed);
        walk(18.00, &[Key::D], movespeed);
        walk(3.00, &[Key::W], movespeed);
        walk(17.00, &[Key::A], movespeed);
        walk(0.20, &[Key::W, Key::A], movespeed);
        walk(16.42, &[Key::W], movespeed);
        hyper_sleep(24);
        rot_left(2);
        hyper_sleep(90);
        walk(30.00, &[Key::W], movespeed);
        walk(4.22, &[Key::W, Key::A], movespeed);
        if seek_prompt_timeout(ocr, rbx, std::time::Duration::from_millis(1800)) {
            return !crate::input::stop_requested();
        }
    }
    false
}

pub fn gtc_robopass_ticket(
    ocr: &WinOcr,
    rbx: &RobloxWindow,
    movespeed: f64,
    hive_slot: u8,
) -> bool {
    {
        goto_ramp(hive_slot, movespeed);
        if !goto_cannon_verified(ocr, rbx, movespeed, hive_slot) || crate::input::stop_requested() {
            return false;
        }
    }
    tap_key(Key::E, 65);
    rot_right(4);
    hyper_sleep(2500);
    walk(17.49, &[Key::W], movespeed);
    walk(18.00, &[Key::D], movespeed);
    walk(3.00, &[Key::W], movespeed);
    walk(17.00, &[Key::A], movespeed);
    walk(0.20, &[Key::W, Key::A], movespeed);
    walk(16.42, &[Key::W], movespeed);
    hyper_sleep(24);
    rot_left(2);
    hyper_sleep(90);
    walk(30.00, &[Key::W], movespeed);
    key_down(Key::W);
    key_down(Key::D);
    crate::input::walk_sleep(2.93, movespeed);
    key_up(Key::D);
    let found = seek_ticket_prompt(ocr, rbx);
    key_up(Key::W);
    found && !crate::input::stop_requested()
}

fn seek_ticket_prompt(ocr: &WinOcr, rbx: &RobloxWindow) -> bool {
    seek_prompt_timeout(ocr, rbx, std::time::Duration::from_secs(8))
}

fn seek_prompt_timeout(ocr: &WinOcr, rbx: &RobloxWindow, timeout: std::time::Duration) -> bool {
    use std::time::{Duration, Instant};
    use windows::Win32::UI::WindowsAndMessaging::GetForegroundWindow;

    let start = Instant::now();
    let mut next_ocr = start;
    while start.elapsed() < timeout {
        if crate::input::stop_requested() || unsafe { GetForegroundWindow().0 as isize != rbx.hwnd }
        {
            return false;
        }
        if interaction_frame(rbx) {
            return true;
        }
        if Instant::now() >= next_ocr {
            if crate::roblox::top_center_ocr(ocr, rbx).is_ok_and(|r| ticket_prompt(&r.text)) {
                return true;
            }
            next_ocr = Instant::now() + Duration::from_millis(150);
        }
        hyper_sleep(20);
    }
    false
}

fn ticket_prompt(text: &str) -> bool {
    let lower = text.to_ascii_lowercase();
    lower
        .split(|c: char| !c.is_ascii_alphanumeric())
        .any(|word| word == "e")
        || lower
            .split_whitespace()
            .collect::<String>()
            .contains("robopass")
}

#[cfg(test)]
mod prompt_tests {
    use super::*;
    #[test]
    fn ticket_approach_stops_on_key_or_dispenser_label() {
        assert!(ticket_prompt("Honey Pollen [E]"));
        assert!(ticket_prompt(
            "Spend 50 Tickets to Use the Robo Pass Dis enser"
        ));
        assert!(!ticket_prompt("Honey Pollen Bee"));
        assert!(!ticket_prompt(""));
    }
    #[test]
    fn landing_accepts_key_dialogue_or_frame_but_rejects_other_interactions() {
        for text in [
            "E",
            "[E] Talk to Robo Bear",
            "Honey 10\n(E)\nTalk",
            "ETalk to Robo Bear",
            "Talk to Robo Bear",
        ] {
            assert!(robo_interaction(text, true, false), "{text}");
        }
        for text in [
            "",
            "Honey Pollen",
            "Bee",
            "Talk",
            "E Fire Red Cannon",
            "E Claim Hive",
            "E Open Shop",
        ] {
            assert!(!robo_interaction(text, true, false), "{text}");
        }
        assert!(robo_interaction("Honey Pollen", true, true));
        assert!(robo_interaction("Talk", false, false));
        for other in [
            "E Fire Red Cannon",
            "E Claim Hive",
            "E Open Shop",
            "Robo Pass Dispenser",
        ] {
            assert!(!robo_interaction(other, true, true));
        }
    }

    #[test]
    fn recognizes_scaled_and_split_cannon_prompts() {
        for text in [
            "E Fire Red Cannon",
            "Honey 100 E Flre Red",
            "Red Can non",
            "E Red Cann0n",
            "E Red Canon",
            "F1re Red",
        ] {
            assert!(cannon_text(text), "{text}");
        }
        for text in ["Honey Pollen", "Fire Bee", "E Claim Hive", "Red Pollen", ""] {
            assert!(!cannon_text(text), "{text}");
        }
    }

    #[test]
    fn checks_before_moving_and_retries_dropped_frames_in_place() {
        let mut frames = [true, false, true].into_iter();
        assert!(scan_cannon(
            CANNON_STEPS[0],
            || frames.next().unwrap(),
            || panic!("overshot"),
            || {},
            || false
        ));
        let mut frames = [false, false, true, true].into_iter();
        let mut steps = 0;
        assert!(scan_cannon(
            CANNON_STEPS[0],
            || frames.next().unwrap(),
            || steps += 1,
            || {},
            || false
        ));
        assert_eq!(steps, 2);
        assert!(!scan_cannon(
            CANNON_STEPS[0],
            || true,
            || panic!("moved after stop"),
            || {},
            || true
        ));
        for steps in CANNON_STEPS {
            let mut advances = 0;
            assert!(!scan_cannon(
                steps,
                || false,
                || advances += 1,
                || {},
                || false
            ));
            assert_eq!(advances, steps);
        }
        assert_eq!(CANNON_STEPS[0], 6);
        assert_eq!(CANNON_STEPS[2], 24);
    }
}
