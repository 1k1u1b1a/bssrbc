use std::time::{Duration, Instant};

use crate::{
    input::{
        self, hold_for_ms, hyper_sleep, key_down, key_up, move_to_gather_position, rot_left,
        rot_right, tap_key, walk, Key,
    },
    ocr::WinOcr,
    paths::{goto_cannon_verified, goto_ramp, interaction_frame},
    roblox::RobloxWindow,
};

use super::data::PlanterField;

fn active() -> bool {
    !input::stop_requested()
}

fn air_sleep(ms: u64) {
    hold_for_ms(ms);
}

fn space_tap(ms: u64) {
    key_down(Key::Space);
    air_sleep(ms);
    key_up(Key::Space);
}

fn double_space() {
    tap_key(Key::Space, 35);
    hyper_sleep(45);
    tap_key(Key::Space, 35);
}

fn w_walk(tiles: f64, speed: f64) {
    input::walk_sleep(tiles, speed);
}

fn align_hive_end(hive_slot: u8, speed: f64) {
    if hive_slot == 3 {
        walk(2.7, &[Key::S], speed);
    } else {
        walk(1.5, &[Key::S], speed);
        walk(35.0, &[Key::D], speed);
        walk(2.7, &[Key::S], speed);
    }
}

fn blue_portal_to_hive(speed: f64) {
    rot_right(2);
    hyper_sleep(200);
    tap_key(Key::E, 50);
    hyper_sleep(1500);
    walk(5.0, &[Key::D], speed);
    walk(2.0, &[Key::A], speed);
    walk(5.0, &[Key::S, Key::A], speed);
    walk(22.0, &[Key::A], speed);
    walk(3.0, &[Key::D], speed);
    walk(8.0, &[Key::S], speed);
    walk(10.0, &[Key::A], speed);
    walk(10.0, &[Key::D], speed);
    walk(5.0, &[Key::W], speed);
    walk(4.0, &[Key::S], speed);
}

fn yellow_cannon_to_hive(speed: f64) {
    space_tap(50);
    walk(4.0, &[Key::D], speed);
    hyper_sleep(1100);
    tap_key(Key::E, 100);
    hyper_sleep(3000);
    walk(34.0, &[Key::W], speed);
}

pub fn needs_cannon(field: PlanterField) -> bool {
    !matches!(
        field,
        PlanterField::Dandelion
            | PlanterField::Sunflower
            | PlanterField::Mushroom
            | PlanterField::Coconut
            | PlanterField::Pepper
    )
}

pub fn goto_planter(
    ocr: &WinOcr,
    rbx: &RobloxWindow,
    field: PlanterField,
    speed: f64,
    hive_slot: u8,
) -> bool {
    goto_planter_inner(ocr, rbx, field, speed, hive_slot, false)
}

pub fn goto_planter_from_cannon(
    ocr: &WinOcr,
    rbx: &RobloxWindow,
    field: PlanterField,
    speed: f64,
    hive_slot: u8,
) -> bool {
    goto_planter_inner(ocr, rbx, field, speed, hive_slot, needs_cannon(field))
}

fn goto_planter_inner(
    ocr: &WinOcr,
    rbx: &RobloxWindow,
    field: PlanterField,
    speed: f64,
    hive_slot: u8,
    from_cannon: bool,
) -> bool {
    if !active() {
        return false;
    }
    let use_cannon = needs_cannon(field);

    if !from_cannon {
        goto_ramp(hive_slot, speed);
        if !active() {
            return false;
        }
        if use_cannon && !goto_cannon_verified(ocr, rbx, speed, hive_slot) {
            return false;
        }
        if !active() {
            return false;
        }
    }

    match field {
        PlanterField::Dandelion => {
            rot_right(1);
            walk(39.0, &[Key::S], speed);
            rot_left(3);
            walk(51.0, &[Key::W], speed);
            walk(6.0, &[Key::D], speed);
            walk(9.0, &[Key::S], speed);
        }
        PlanterField::Sunflower => {
            walk(14.0, &[Key::S], speed);
            rot_right(1);
            walk(25.0, &[Key::D], speed);
            walk(15.0, &[Key::W], speed);
            walk(9.0, &[Key::S], speed);
            rot_right(1);
        }
        PlanterField::Mushroom => {
            walk(36.0, &[Key::S, Key::A], speed);
            rot_right(4);
            walk(47.0, &[Key::W], speed);
            walk(23.0, &[Key::D], speed);
            walk(3.0, &[Key::S, Key::A], speed);
        }
        PlanterField::Bamboo => {
            rot_left(2);
            tap_key(Key::E, 100);
            key_down(Key::W);
            air_sleep(800);
            double_space();
            air_sleep(3000);
            key_up(Key::W);
            key_down(Key::A);
            air_sleep(1000);
            tap_key(Key::Space, 35);
            key_up(Key::A);
            hyper_sleep(1000);
            walk(25.0, &[Key::A], speed);
            walk(30.0, &[Key::W], speed);
            walk(1.0, &[Key::D], speed);
            walk(3.0, &[Key::S], speed);
        }
        PlanterField::BlueFlower => {
            tap_key(Key::E, 100);
            key_down(Key::A);
            air_sleep(700);
            double_space();
            air_sleep(4450);
            key_up(Key::A);
            tap_key(Key::Space, 35);
            hyper_sleep(1000);
            rot_left(2);
            walk(20.0, &[Key::A], speed);
            walk(20.0, &[Key::W], speed);
            walk(10.0, &[Key::S], speed);
        }
        PlanterField::Cactus => {
            tap_key(Key::E, 100);
            key_down(Key::D);
            key_down(Key::S);
            air_sleep(890);
            double_space();
            air_sleep(2500);
            key_up(Key::D);
            air_sleep(1100);
            key_up(Key::S);
            tap_key(Key::Space, 35);
            rot_left(4);
            hyper_sleep(600);
            walk(20.0, &[Key::W, Key::D], speed);
            walk(15.0, &[Key::D], speed);
            walk(30.0, &[Key::S], speed);
            walk(3.0, &[Key::A], speed);
        }
        PlanterField::Clover => {
            tap_key(Key::E, 100);
            key_down(Key::A);
            key_down(Key::W);
            air_sleep(525);
            double_space();
            air_sleep(1250);
            key_up(Key::W);
            air_sleep(3000);
            key_up(Key::A);
            tap_key(Key::Space, 35);
            hyper_sleep(700);
            walk(20.0, &[Key::W, Key::A], speed);
            walk(3.0, &[Key::W], speed);
            walk(3.0, &[Key::A], speed);
            walk(5.0, &[Key::D], speed);
            walk(10.0, &[Key::D, Key::W], speed);
            walk(3.0, &[Key::S], speed);
        }
        PlanterField::Coconut => {
            key_down(Key::Space);
            key_down(Key::D);
            air_sleep(100);
            key_up(Key::Space);
            w_walk(2.0, speed);
            key_down(Key::W);
            w_walk(1.8, speed);
            key_up(Key::W);
            w_walk(30.0, speed);
            key_up(Key::D);
            space_tap(300);
            walk(4.0, &[Key::D], speed);
            walk(5.0, &[Key::W], speed);
            walk(3.0, &[Key::D], speed);
            space_tap(300);
            walk(5.0, &[Key::W], speed);
            walk(2.0, &[Key::A, Key::W], speed);
            walk(8.0, &[Key::W], speed);
            key_down(Key::W);
            key_down(Key::D);
            w_walk(11.0, speed);
            key_down(Key::Space);
            key_up(Key::D);
            air_sleep(200);
            key_up(Key::Space);
            air_sleep(1100);
            space_tap(200);
            w_walk(18.0, speed);
            key_up(Key::W);
            walk(7.0, &[Key::A], speed);
        }
        PlanterField::MountainTop => {
            tap_key(Key::E, 100);
            hyper_sleep(2750);
        }
        PlanterField::Pepper => {
            key_down(Key::Space);
            key_down(Key::D);
            air_sleep(100);
            key_up(Key::Space);
            w_walk(2.0, speed);
            key_down(Key::W);
            w_walk(1.8, speed);
            key_up(Key::W);
            w_walk(30.0, speed);
            key_up(Key::D);
            space_tap(300);
            walk(4.0, &[Key::D], speed);
            walk(5.0, &[Key::W], speed);
            walk(3.0, &[Key::D], speed);
            space_tap(300);
            walk(6.0, &[Key::W], speed);
            walk(2.0, &[Key::A, Key::W], speed);
            walk(8.0, &[Key::W], speed);
            key_down(Key::W);
            key_down(Key::D);
            w_walk(11.0, speed);
            key_down(Key::Space);
            key_up(Key::D);
            air_sleep(200);
            key_up(Key::Space);
            air_sleep(1100);
            space_tap(200);
            w_walk(18.0, speed);
            space_tap(200);
            w_walk(20.0, speed);
            key_down(Key::D);
            w_walk(9.0, speed);
            space_tap(300);
            w_walk(1.0, speed);
            key_up(Key::W);
            w_walk(33.0, speed);
            space_tap(300);
            w_walk(6.0, speed);
            rot_right(2);
            walk(30.0, &[Key::W], speed);
            key_up(Key::D);
            walk(10.0, &[Key::W], speed);
            walk(10.0, &[Key::S, Key::A], speed);
            walk(4.0, &[Key::S], speed);
        }
        PlanterField::Pineapple => {
            tap_key(Key::E, 100);
            hyper_sleep(500);
            rot_right(4);
            key_down(Key::D);
            air_sleep(1000);
            tap_key(Key::Space, 35);
            air_sleep(500);
            tap_key(Key::Space, 35);
            air_sleep(2900);
            key_up(Key::D);
            key_down(Key::W);
            key_down(Key::A);
            air_sleep(1600);
            tap_key(Key::Space, 35);
            hyper_sleep(1000);
            key_up(Key::W);
            key_up(Key::A);
            walk(14.0, &[Key::W, Key::A], speed);
            walk(10.0, &[Key::W], speed);
            walk(7.0, &[Key::S, Key::D], speed);
        }
        PlanterField::PineTree => {
            tap_key(Key::E, 100);
            key_down(Key::D);
            key_down(Key::S);
            air_sleep(925);
            double_space();
            air_sleep(5000);
            key_up(Key::S);
            key_up(Key::D);
            tap_key(Key::Space, 35);
            hyper_sleep(1000);
            rot_right(3);
            key_down(Key::W);
            space_tap(300);
            tap_key(Key::Space, 35);
            air_sleep(2000);
            key_up(Key::W);
            rot_left(1);
            walk(15.0, &[Key::D], speed);
            walk(15.0, &[Key::W], speed);
            walk(3.0, &[Key::A], speed);
            walk(3.0, &[Key::S], speed);
        }
        PlanterField::Pumpkin => {
            tap_key(Key::E, 100);
            key_down(Key::D);
            key_down(Key::S);
            air_sleep(890);
            double_space();
            air_sleep(2500);
            key_up(Key::D);
            air_sleep(1100);
            key_up(Key::S);
            tap_key(Key::Space, 35);
            rot_left(4);
            hyper_sleep(600);
            walk(35.0, &[Key::W], speed);
            walk(30.0, &[Key::D], speed);
            walk(3.0, &[Key::A], speed);
            walk(3.0, &[Key::S], speed);
        }
        PlanterField::Rose => {
            tap_key(Key::E, 100);
            key_down(Key::D);
            air_sleep(550);
            double_space();
            air_sleep(2500);
            key_up(Key::D);
            tap_key(Key::Space, 35);
            rot_left(4);
            hyper_sleep(1000);
            walk(17.0, &[Key::W], speed);
            walk(10.0, &[Key::D], speed);
            walk(8.0, &[Key::W, Key::D], speed);
            walk(8.0, &[Key::W], speed);
            walk(7.0, &[Key::S, Key::A], speed);
            rot_left(2);
        }
        PlanterField::Spider => {
            tap_key(Key::E, 100);
            key_down(Key::S);
            air_sleep(1050);
            double_space();
            air_sleep(300);
            key_up(Key::S);
            tap_key(Key::Space, 35);
            rot_left(4);
            hyper_sleep(1500);
            walk(20.0, &[Key::W], speed);
            walk(10.0, &[Key::W, Key::A], speed);
            walk(10.0, &[Key::A], speed);
            walk(9.0, &[Key::S, Key::D], speed);
        }
        PlanterField::Strawberry => {
            tap_key(Key::E, 100);
            key_down(Key::D);
            key_down(Key::S);
            air_sleep(750);
            double_space();
            air_sleep(1000);
            key_up(Key::D);
            key_up(Key::S);
            air_sleep(800);
            tap_key(Key::Space, 35);
            rot_right(2);
            hyper_sleep(2000);
            walk(10.0, &[Key::W, Key::D], speed);
            walk(15.0, &[Key::D], speed);
            walk(15.0, &[Key::W], speed);
            walk(3.0, &[Key::S, Key::A], speed);
        }
        PlanterField::Stump => {
            tap_key(Key::E, 100);
            key_down(Key::A);
            air_sleep(1800);
            double_space();
            air_sleep(2750);
            key_up(Key::A);
            rot_left(2);
            key_down(Key::W);
            key_down(Key::A);
            air_sleep(900);
            key_up(Key::A);
            air_sleep(1500);
            key_up(Key::W);
            tap_key(Key::Space, 35);
            hyper_sleep(1000);
        }
    }
    active()
}

pub fn walk_from_field(field: PlanterField, speed: f64, hive_slot: u8) -> bool {
    if !active() {
        return false;
    }
    match field {
        PlanterField::Bamboo => {
            walk(15.0, &[Key::A], speed);
            walk(25.0, &[Key::W], speed);
            walk(7.0, &[Key::D], speed);
            walk(5.0, &[Key::S], speed);
            walk(15.0, &[Key::D], speed);
            walk(3.0, &[Key::W], speed);
            walk(17.0, &[Key::D], speed);
            walk(8.0, &[Key::A], speed);
            walk(8.0, &[Key::D], speed);
            walk(45.0, &[Key::W], speed);
            walk(10.0, &[Key::D], speed);
            walk(4.0, &[Key::S], speed);
            walk(3.0, &[Key::A], speed);
            blue_portal_to_hive(speed);
        }
        PlanterField::BlueFlower => {
            walk(18.0, &[Key::D], speed);
            walk(8.0, &[Key::A], speed);
            walk(65.0, &[Key::W], speed);
            walk(10.0, &[Key::D], speed);
            walk(4.0, &[Key::S], speed);
            walk(3.0, &[Key::A], speed);
            blue_portal_to_hive(speed);
        }
        PlanterField::Cactus => {
            walk(8.0, &[Key::S], speed);
            walk(10.0, &[Key::A, Key::S], speed);
            walk(14.5, &[Key::S], speed);
            walk(28.0, &[Key::A], speed);
            walk(36.0, &[Key::W], speed);
            walk(3.0, &[Key::D], speed);
            walk(4.0, &[Key::W], speed);
            walk(4.0, &[Key::A], speed);
            walk(27.0, &[Key::W], speed);
            walk(2.75, &[Key::W, Key::A], speed);
            walk(90.0, &[Key::W], speed);
            align_hive_end(hive_slot, speed);
        }
        PlanterField::Clover => {
            walk(18.0, &[Key::W], speed);
            walk(36.0, &[Key::D], speed);
            walk(4.5, &[Key::S], speed);
            walk(50.5, &[Key::D], speed);
            walk(36.0, &[Key::W], speed);
            align_hive_end(hive_slot, speed);
        }
        PlanterField::Coconut => {
            walk(20.25, &[Key::D], speed);
            key_down(Key::S);
            w_walk(22.5, speed);
            space_tap(50);
            w_walk(31.5, speed);
            key_up(Key::S);
            walk(33.75, &[Key::A], speed);
            walk(13.5, &[Key::W], speed);
            walk(1.5, &[Key::S], speed);
            walk(10.0, &[Key::D], speed);
            walk(2.7, &[Key::S], speed);
        }
        PlanterField::Dandelion => {
            rot_right(2);
            walk(13.5, &[Key::W], speed);
            walk(42.0, &[Key::D], speed);
            walk(28.0, &[Key::W], speed);
            walk(1.5, &[Key::S], speed);
            walk(35.0, &[Key::D], speed);
            walk(2.7, &[Key::S], speed);
        }
        PlanterField::MountainTop => {
            for _ in 0..15 {
                if !active() {
                    return false;
                }
                walk(3.0, &[Key::S], speed);
                walk(1.0, &[Key::A], speed);
            }
            walk(36.0, &[Key::W, Key::D], speed);
            walk(100.0, &[Key::W], speed);
            walk(32.0, &[Key::D], speed);
            walk(37.0, &[Key::W], speed);
            align_hive_end(hive_slot, speed);
        }
        PlanterField::Mushroom => {
            walk(13.5, &[Key::W], speed);
            walk(27.0, &[Key::A], speed);
            rot_left(4);
            walk(11.5, &[Key::A], speed);
            walk(72.0, &[Key::W], speed);
            align_hive_end(hive_slot, speed);
        }
        PlanterField::Pepper => {
            walk(42.0, &[Key::D], speed);
            rot_left(4);
            walk(45.0, &[Key::W], speed);
            walk(50.0, &[Key::A], speed);
            walk(49.0, &[Key::W], speed);
            rot_right(2);
            walk(13.5, &[Key::W], speed);
            walk(1.5, &[Key::S], speed);
            walk(10.0, &[Key::D], speed);
            walk(2.7, &[Key::S], speed);
        }
        PlanterField::Pineapple => {
            walk(18.0, &[Key::W], speed);
            walk(31.5, &[Key::D], speed);
            walk(4.0, &[Key::A], speed);
            walk(10.0, &[Key::S], speed);
            walk(4.0, &[Key::D], speed);
            rot_left(4);
            walk(60.0, &[Key::W], speed);
            walk(5.5, &[Key::S], speed);
            walk(10.0, &[Key::D], speed);
            yellow_cannon_to_hive(speed);
            align_hive_end(hive_slot, speed);
        }
        PlanterField::PineTree => {
            walk(31.0, &[Key::W], speed);
            walk(75.0, &[Key::D], speed);
            rot_left(4);
            hyper_sleep(50);
            walk(20.0, &[Key::W], speed);
            walk(3.0, &[Key::W, Key::A], speed);
            walk(18.0, &[Key::W], speed);
            walk(6.0, &[Key::W, Key::D], speed);
            walk(10.0, &[Key::D], speed);
            walk(2.0, &[Key::A], speed);
            key_down(Key::W);
            w_walk(6.0, speed);
            space_tap(200);
            air_sleep(200);
            space_tap(200);
            air_sleep(3000);
            key_up(Key::W);
            hyper_sleep(2600);
            walk(15.0, &[Key::W], speed);
            align_hive_end(hive_slot, speed);
        }
        PlanterField::Pumpkin => {
            walk(9.0, &[Key::D], speed);
            rot_left(4);
            walk(9.0, &[Key::S], speed);
            key_down(Key::S);
            key_down(Key::A);
            air_sleep(2000);
            space_tap(200);
            air_sleep(2000);
            key_up(Key::S);
            key_up(Key::A);
            walk(36.0, &[Key::W], speed);
            walk(4.5, &[Key::W, Key::D], speed);
            walk(4.5, &[Key::W, Key::A], speed);
            walk(27.0, &[Key::W], speed);
            walk(3.0, &[Key::W, Key::A], speed);
            walk(85.5, &[Key::W], speed);
            align_hive_end(hive_slot, speed);
        }
        PlanterField::Rose => {
            walk(12.0, &[Key::W], speed);
            walk(20.0, &[Key::A], speed);
            walk(8.0, &[Key::D], speed);
            rot_left(2);
            walk(35.0, &[Key::A], speed);
            walk(41.0, &[Key::W], speed);
            walk(9.0, &[Key::A], speed);
            walk(28.0, &[Key::W], speed);
            walk(8.0, &[Key::A], speed);
            walk(6.0, &[Key::W, Key::A], speed);
            walk(6.0, &[Key::W], speed);
            walk(1.5, &[Key::S], speed);
            walk(35.0, &[Key::D], speed);
            walk(2.7, &[Key::S], speed);
        }
        PlanterField::Spider => {
            walk(22.5, &[Key::W], speed);
            walk(27.0, &[Key::A], speed);
            rot_left(4);
            walk(64.0, &[Key::W], speed);
            walk(5.5, &[Key::W, Key::D], speed);
            walk(36.0, &[Key::W], speed);
            align_hive_end(hive_slot, speed);
        }
        PlanterField::Strawberry => {
            rot_left(2);
            walk(12.0, &[Key::S], speed);
            walk(15.0, &[Key::S, Key::A], speed);
            walk(18.0, &[Key::A], speed);
            walk(15.0, &[Key::W], speed);
            walk(6.0, &[Key::A], speed);
            walk(95.0, &[Key::W], speed);
            align_hive_end(hive_slot, speed);
        }
        PlanterField::Stump => {
            walk(40.5, &[Key::D], speed);
            rot_right(2);
            walk(22.5, &[Key::D], speed);
            walk(22.5, &[Key::S], speed);
            walk(13.0, &[Key::D], speed);
            walk(40.5, &[Key::W], speed);
            walk(5.5, &[Key::S], speed);
            walk(10.0, &[Key::D], speed);
            yellow_cannon_to_hive(speed);
            align_hive_end(hive_slot, speed);
        }
        PlanterField::Sunflower => {
            rot_left(2);
            walk(13.5, &[Key::D], speed);
            walk(45.0, &[Key::W], speed);
            walk(2.25, &[Key::S], speed);
            walk(25.0, &[Key::W, Key::A], speed);
            walk(13.5, &[Key::W], speed);
            walk(1.5, &[Key::S], speed);
            walk(10.0, &[Key::D], speed);
            walk(2.7, &[Key::S], speed);
        }
    }
    active()
}

pub fn loot_planter(speed: f64) {
    hyper_sleep(1000);
    walk(7.0, &[Key::S, Key::D], speed);
    for _ in 0..5 {
        if !active() {
            return;
        }
        walk(9.0, &[Key::W], speed);
        walk(1.5, &[Key::A], speed);
        walk(9.0, &[Key::S], speed);
        walk(1.5, &[Key::A], speed);
    }
}

pub fn convert_sidestep(speed: f64) {
    hyper_sleep(200);
    walk(6.75, &[Key::D], speed);
    hyper_sleep(200);
}

pub fn search_for_e(rbx: &RobloxWindow, speed: f64) -> bool {
    move_to_gather_position(rbx);
    let started = Instant::now();
    let timeout = Duration::from_secs(90);
    let mut found = false;

    'spiral: for i in 1..=8 {
        for _ in 0..2 {
            if !active() || started.elapsed() >= timeout {
                break 'spiral;
            }
            key_down(Key::W);
            input::walk_while(3.0 * i as f64, speed, || {
                if interaction_frame(rbx) {
                    found = true;
                    return false;
                }
                true
            });
            key_up(Key::W);
            if found {
                break 'spiral;
            }
            rot_right(2);
            if interaction_frame(rbx) {
                found = true;
                break 'spiral;
            }
        }
    }

    if !found {
        return false;
    }

    for attempt in 0..9 {
        if !active() {
            return false;
        }
        hyper_sleep(500);
        if interaction_frame(rbx) {
            return true;
        }
        if attempt < 8 {
            walk(1.5, &[Key::S], speed);
        }
    }
    false
}
