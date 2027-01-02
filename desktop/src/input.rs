use std::{
    mem::size_of,
    sync::atomic::{AtomicBool, Ordering},
    thread,
    time::{Duration, Instant},
};

use windows::Win32::{
    Foundation::POINT,
    UI::{
        Input::KeyboardAndMouse::{
            mouse_event, MapVirtualKeyW, SendInput, INPUT, INPUT_0, INPUT_KEYBOARD, KEYBDINPUT,
            KEYEVENTF_EXTENDEDKEY, KEYEVENTF_KEYUP, KEYEVENTF_SCANCODE, MAPVK_VK_TO_VSC,
            MOUSEEVENTF_ABSOLUTE, MOUSEEVENTF_LEFTDOWN, MOUSEEVENTF_LEFTUP, MOUSEEVENTF_MOVE,
            MOUSEEVENTF_VIRTUALDESK, MOUSEEVENTF_WHEEL, MOUSE_EVENT_FLAGS, VIRTUAL_KEY, VK_A, VK_D,
            VK_E, VK_ESCAPE, VK_LSHIFT, VK_NEXT, VK_O, VK_OEM_COMMA, VK_OEM_PERIOD, VK_PRIOR, VK_R,
            VK_RETURN, VK_S, VK_SPACE, VK_W,
        },
        WindowsAndMessaging::{
            GetCursorPos, GetForegroundWindow, GetSystemMetrics, SetCursorPos, SM_CXVIRTUALSCREEN,
            SM_CYVIRTUALSCREEN, SM_XVIRTUALSCREEN, SM_YVIRTUALSCREEN,
        },
    },
};

use crate::roblox::{
    capture_client_region, focus_roblox_window, scale_point_from_1080, RobloxWindow,
};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Key {
    W,
    A,
    S,
    D,
    Space,
    E,
    O,
    Comma,
    Period,
    Escape,
    R,
    Enter,
    Shift,
    PageUp,
    PageDown,
}

impl Key {
    pub const ALL: [Key; 15] = [
        Key::W,
        Key::A,
        Key::S,
        Key::D,
        Key::Space,
        Key::E,
        Key::O,
        Key::Comma,
        Key::Period,
        Key::Escape,
        Key::R,
        Key::Enter,
        Key::Shift,
        Key::PageUp,
        Key::PageDown,
    ];

    fn is_extended(self) -> bool {
        matches!(self, Key::PageUp | Key::PageDown)
    }

    fn vk(self) -> VIRTUAL_KEY {
        match self {
            Key::W => VK_W,
            Key::A => VK_A,
            Key::S => VK_S,
            Key::D => VK_D,
            Key::Space => VK_SPACE,
            Key::E => VK_E,
            Key::O => VK_O,
            Key::Comma => VK_OEM_COMMA,
            Key::Period => VK_OEM_PERIOD,
            Key::Escape => VK_ESCAPE,
            Key::R => VK_R,
            Key::Enter => VK_RETURN,
            Key::Shift => VK_LSHIFT,
            Key::PageUp => VK_PRIOR,
            Key::PageDown => VK_NEXT,
        }
    }
}

pub static REWARDS: AtomicBool = AtomicBool::new(false);
static STOP_REQUESTED: AtomicBool = AtomicBool::new(false);
pub static DISCONNECTED: AtomicBool = AtomicBool::new(false);
pub static DIED: AtomicBool = AtomicBool::new(false);
pub static LAST_RESET: std::sync::Mutex<Option<Instant>> = std::sync::Mutex::new(None);

pub static CLOSE_ON_RESUME: AtomicBool = AtomicBool::new(false);
static PAUSED: AtomicBool = AtomicBool::new(false);
pub static GATHERING: AtomicBool = AtomicBool::new(false);

thread_local! {
    static HELD: std::cell::Cell<u32> = const { std::cell::Cell::new(0) };
}

fn wait_for_resume() {
    if !PAUSED.load(Ordering::SeqCst) {
        return;
    }
    let held = HELD.get();
    let gathering = GATHERING.load(Ordering::Acquire);
    for key in Key::ALL {
        if held & (1 << key as u32) != 0 {
            send_key_event(key, true);
        }
    }
    if gathering {
        send_mouse_input(MOUSEEVENTF_LEFTUP, 0, 0, 0);
    }
    while PAUSED.load(Ordering::SeqCst) && !stop_requested() {
        thread::sleep(Duration::from_millis(25));
    }
    if stop_requested() {
        return;
    }
    if CLOSE_ON_RESUME.swap(false, Ordering::AcqRel) {
        if let Some(window) = crate::roblox::find_roblox_window() {
            hud::close_menu(&window);
            if gathering && !stop_requested() {
                move_to_gather_position(&window);
            }
        }
    }
    for key in Key::ALL {
        if held & (1 << key as u32) != 0 {
            send_key_event(key, false);
        }
    }
    if gathering {
        send_mouse_input(MOUSEEVENTF_LEFTDOWN, 0, 0, 0);
    }
}

pub fn set_stop_requested(on: bool) {
    STOP_REQUESTED.store(on, Ordering::SeqCst);
}

pub fn stop_requested() -> bool {
    round_interrupted() || DIED.load(Ordering::Acquire)
}

pub fn round_interrupted() -> bool {
    REWARDS.load(Ordering::Acquire)
        || STOP_REQUESTED.load(Ordering::SeqCst)
        || DISCONNECTED.load(Ordering::Acquire)
}

pub fn set_paused(on: bool) {
    PAUSED.store(on, Ordering::SeqCst);
}

pub fn is_paused() -> bool {
    PAUSED.load(Ordering::SeqCst)
}

pub fn hyper_sleep(ms: u64) {
    hold_for_ms(ms);
}

pub fn release_all_keys() {
    for key in Key::ALL {
        send_key_event(key, true);
    }
}

fn send_key_event(key: Key, up: bool) {
    if !up && stop_requested() {
        return;
    }
    send_virtual_key(key.vk(), up, key.is_extended());
}

pub fn tap_slot(slot: u8) {
    if !(1..=7).contains(&slot) {
        return;
    }
    wait_for_resume();
    if stop_requested() {
        return;
    }
    let vk = VIRTUAL_KEY(u16::from(b'0' + slot));
    send_virtual_key(vk, false, false);
    hyper_sleep(40);
    send_virtual_key(vk, true, false);
}

fn send_virtual_key(vk: VIRTUAL_KEY, up: bool, extended: bool) {
    let scan = unsafe { MapVirtualKeyW(vk.0 as u32, MAPVK_VK_TO_VSC) } as u16;
    let mut flags = KEYEVENTF_SCANCODE;
    if extended {
        flags |= KEYEVENTF_EXTENDEDKEY;
    }
    if up {
        flags |= KEYEVENTF_KEYUP;
    }
    let input = INPUT {
        r#type: INPUT_KEYBOARD,
        Anonymous: INPUT_0 {
            ki: KEYBDINPUT {
                wVk: VIRTUAL_KEY(0),
                wScan: scan,
                dwFlags: flags,
                time: 0,
                dwExtraInfo: 0,
            },
        },
    };
    unsafe {
        let _ = SendInput(&[input], size_of::<INPUT>() as i32);
    }
}

pub fn key_down(key: Key) {
    wait_for_resume();
    HELD.set(HELD.get() | (1 << key as u32));
    send_key_event(key, false);
}

pub fn key_up(key: Key) {
    HELD.set(HELD.get() & !(1 << key as u32));
    send_key_event(key, true);
}

pub fn tap_key(key: Key, hold_ms: u64) {
    key_down(key);
    hyper_sleep(hold_ms);
    key_up(key);
}

pub fn tap_key_times(key: Key, count: u32, hold_ms: u64, gap_ms: u64) {
    for i in 0..count {
        tap_key(key, hold_ms);
        if i + 1 < count && gap_ms > 0 {
            hyper_sleep(gap_ms);
        }
    }
}

pub fn rot_left(count: u32) {
    tap_key_times(Key::Comma, count, 40, 40);
}

pub fn rot_right(count: u32) {
    tap_key_times(Key::Period, count, 40, 40);
}

pub fn walk_sleep(tiles: f64, movespeed: f64) {
    walk_while(tiles, movespeed, || true);
}

pub fn walk_while(tiles: f64, movespeed: f64, mut steer: impl FnMut() -> bool) -> f64 {
    let mut distance = WalkDistance(tiles * 4.0);
    while distance.0 > 0.0 && !stop_requested() {
        wait_for_resume();
        if stop_requested() || !steer() {
            break;
        }
        let speed = hud::current_speed(movespeed);
        let Some(step) = distance.next_step(speed) else {
            break;
        };
        let start = Instant::now();
        thread::sleep(step);
        distance.advance(speed, hud::current_speed(movespeed), start.elapsed());
    }
    tiles - distance.0 / 4.0
}

struct WalkDistance(f64);

impl WalkDistance {
    fn next_step(&self, speed: f64) -> Option<Duration> {
        let ms = (self.0 * 1000.0 / speed).round();
        (ms >= 1.0).then(|| Duration::from_millis(ms.min(10.0) as u64))
    }

    fn advance(&mut self, start_speed: f64, end_speed: f64, elapsed: Duration) {
        self.0 -= (start_speed + end_speed) * 0.5 * elapsed.as_secs_f64();
    }
}

#[cfg(test)]
mod walk_tests {
    use super::*;

    #[test]
    fn integrates_haste_gain_and_loss_over_actual_intervals() {
        let mut leg = WalkDistance(4.0);
        leg.advance(20.0, 40.0, Duration::from_millis(10));
        assert!((leg.0 - 3.7).abs() < 1e-10);
        leg.advance(40.0, 20.0, Duration::from_millis(15));
        assert!((leg.0 - 3.25).abs() < 1e-10);
    }

    #[test]
    fn haste_changes_mid_leg_and_late_wakeups_count_toward_distance() {
        let mut leg = WalkDistance(4.0);
        leg.advance(25.0, 25.0, Duration::from_millis(40));
        for _ in 0..4 {
            assert_eq!(leg.next_step(50.0), Some(Duration::from_millis(10)));
            leg.advance(50.0, 50.0, Duration::from_millis(13));
        }
        assert_eq!(leg.next_step(50.0), Some(Duration::from_millis(8)));
        leg.advance(50.0, 50.0, Duration::from_millis(8));
        assert_eq!(leg.next_step(50.0), None);
    }
}

pub fn walk_duration_ms(tiles: f64, movespeed: f64) -> u64 {
    if tiles <= 0.0 {
        return 0;
    }
    let speed = hud::current_speed(movespeed);
    ((tiles * 4000.0) / speed).round().max(1.0) as u64
}

pub fn walk_spawn_distance(tiles: f64, movespeed: f64) {
    let studs = (tiles * 4.0 - 0.125).max(0.0);
    hold_for(Duration::from_secs_f64(studs / movespeed.max(1.0)));
}

pub fn hold_for_ms(ms: u64) {
    hold_for(Duration::from_millis(ms));
}

fn hold_for(mut remaining: Duration) {
    let mut started = Instant::now();
    while !stop_requested() {
        let left = remaining.saturating_sub(started.elapsed());
        if left.is_zero() {
            break;
        }
        if is_paused() {
            remaining = left;
            wait_for_resume();
            started = Instant::now();
        } else if left > Duration::from_millis(20) {
            thread::sleep(Duration::from_millis(10));
        } else {
            thread::yield_now();
        }
    }
}

pub fn walk(tiles: f64, keys: &[Key], movespeed: f64) {
    if keys.is_empty() || tiles <= 0.0 {
        return;
    }
    for &k in keys {
        key_down(k);
    }
    walk_sleep(tiles, movespeed);
    for &k in keys.iter().rev() {
        key_up(k);
    }
}

#[path = "hud.rs"]
pub mod hud;

fn send_mouse_input(flags: MOUSE_EVENT_FLAGS, dx: i32, dy: i32, mouse_data: i32) {
    unsafe {
        mouse_event(flags, dx, dy, mouse_data, 0);
    }
}

fn current_cursor_pos() -> (i32, i32) {
    let mut point = POINT::default();
    unsafe {
        let _ = GetCursorPos(&mut point);
    }
    (point.x, point.y)
}

fn normalized_screen_coords(screen_x: i32, screen_y: i32) -> (i32, i32) {
    unsafe {
        let vx = GetSystemMetrics(SM_XVIRTUALSCREEN);
        let vy = GetSystemMetrics(SM_YVIRTUALSCREEN);
        let vw = GetSystemMetrics(SM_CXVIRTUALSCREEN).max(2);
        let vh = GetSystemMetrics(SM_CYVIRTUALSCREEN).max(2);
        let nx = (((screen_x - vx) as i64 * 65535) / (vw as i64 - 1)).clamp(0, 65535) as i32;
        let ny = (((screen_y - vy) as i64 * 65535) / (vh as i64 - 1)).clamp(0, 65535) as i32;
        (nx, ny)
    }
}

fn send_move_to_screen(screen_x: i32, screen_y: i32) {
    let (nx, ny) = normalized_screen_coords(screen_x, screen_y);
    send_mouse_input(
        MOUSEEVENTF_MOVE | MOUSEEVENTF_ABSOLUTE | MOUSEEVENTF_VIRTUALDESK,
        nx,
        ny,
        0,
    );
}

fn smooth_move_cursor(screen_x: i32, screen_y: i32, max_duration_ms: u64) {
    let (start_x, start_y) = current_cursor_pos();
    let dx = screen_x - start_x;
    let dy = screen_y - start_y;
    let distance = ((dx as f64 * dx as f64) + (dy as f64 * dy as f64)).sqrt();

    if distance < 2.0 {
        send_mouse_input(MOUSEEVENTF_MOVE, 1, 0, 0);
        send_mouse_input(MOUSEEVENTF_MOVE, -1, 0, 0);
        unsafe {
            let _ = SetCursorPos(screen_x, screen_y);
        }
        return;
    }

    let natural_ms = (80.0 + distance * 0.32).clamp(100.0, 380.0) as u64;
    let duration_ms = natural_ms.min(max_duration_ms.max(40));
    let steps = ((duration_ms + 9) / 10).max(4) as i32;
    let step_delay = (duration_ms / steps as u64).max(1);

    for step in 1..=steps {
        if stop_requested() {
            break;
        }
        let t = step as f64 / steps as f64;
        let eased = 1.0 - (1.0 - t).powi(3);
        let x = start_x + (dx as f64 * eased).round() as i32;
        let y = start_y + (dy as f64 * eased).round() as i32;
        send_move_to_screen(x, y);
        thread::sleep(Duration::from_millis(step_delay));
    }
    send_move_to_screen(screen_x, screen_y);
    unsafe {
        let _ = SetCursorPos(screen_x, screen_y);
    }
}

fn ensure_roblox_foreground(rbx: &RobloxWindow) {
    let target_hwnd = rbx.hwnd as *mut core::ffi::c_void;
    let is_foreground = unsafe { GetForegroundWindow().0 == target_hwnd };
    if !is_foreground && focus_roblox_window(rbx.hwnd) {
        thread::sleep(Duration::from_millis(90));
    }
}

fn click_client_timed(
    rbx: &RobloxWindow,
    client_x: i32,
    client_y: i32,
    max_move_ms: u64,
    settle_ms: u64,
    hold_ms: u64,
    after_ms: u64,
) {
    wait_for_resume();
    if stop_requested() {
        return;
    }
    ensure_roblox_foreground(rbx);
    let screen_x = rbx.x + client_x;
    let screen_y = rbx.y + client_y;
    smooth_move_cursor(screen_x, screen_y, max_move_ms);
    thread::sleep(Duration::from_millis(settle_ms));
    if stop_requested() || is_paused() || unsafe { GetForegroundWindow().0 as isize != rbx.hwnd } {
        return;
    }
    send_mouse_input(MOUSEEVENTF_LEFTDOWN, 0, 0, 0);
    thread::sleep(Duration::from_millis(hold_ms));
    send_mouse_input(MOUSEEVENTF_LEFTUP, 0, 0, 0);
    thread::sleep(Duration::from_millis(after_ms));
}

pub fn click_client(rbx: &RobloxWindow, client_x: i32, client_y: i32) {
    click_client_timed(rbx, client_x, client_y, 360, 45, 50, 20);
}

pub fn click_client_careful(rbx: &RobloxWindow, client_x: i32, client_y: i32) {
    click_client_timed(rbx, client_x, client_y, 420, 90, 70, 45);
}

pub fn click_client_quick(rbx: &RobloxWindow, client_x: i32, client_y: i32) {
    click_client_timed(rbx, client_x, client_y, 90, 12, 30, 8);
}

pub fn click_cancel_burst(rbx: &RobloxWindow, client_x: i32, client_y: i32) -> bool {
    let target = (rbx.x + client_x, rbx.y + client_y);
    smooth_move_cursor(target.0, target.1, 180);
    hold_for_ms(30);
    for i in 0..10 {
        wait_for_resume();
        if stop_requested() || unsafe { GetForegroundWindow().0 as isize != rbx.hwnd } {
            return false;
        }
        let (x, y) = current_cursor_pos();
        if x.abs_diff(target.0) > 4 || y.abs_diff(target.1) > 4 {
            return false;
        }
        let start = Instant::now();
        send_mouse_input(MOUSEEVENTF_LEFTDOWN, 0, 0, 0);
        thread::sleep(Duration::from_millis(8));
        send_mouse_input(MOUSEEVENTF_LEFTUP, 0, 0, 0);
        if i < 9 {
            hold_for(Duration::from_millis(20).saturating_sub(start.elapsed()));
        }
    }
    true
}

pub fn left_button(down: bool) {
    if down {
        wait_for_resume();
    }
    if down && stop_requested() {
        return;
    }
    GATHERING.store(down, Ordering::Release);
    let flags = if down {
        MOUSEEVENTF_LEFTDOWN
    } else {
        MOUSEEVENTF_LEFTUP
    };
    send_mouse_input(flags, 0, 0, 0);
}

pub fn move_1080(rbx: &RobloxWindow, x_1080: i32, y_1080: i32) {
    ensure_roblox_foreground(rbx);
    let (rx, ry) = scale_point_from_1080(rbx.width, rbx.height, x_1080, y_1080);
    smooth_move_cursor(rbx.x + rx, rbx.y + ry, 360);
}

pub(crate) fn position_combat_cursor(rbx: &RobloxWindow) {
    if !stop_requested() && !is_paused() && crate::roblox::is_foreground(rbx.hwnd) {
        let (x, y) = scale_point_from_1080(rbx.width, rbx.height, 360, 165);
        send_move_to_screen(rbx.x + x, rbx.y + y);
    }
}

pub fn move_to_gather_position(rbx: &RobloxWindow) {
    ensure_roblox_foreground(rbx);
    smooth_move_cursor(
        rbx.x + 360.min(rbx.width - 1),
        rbx.y + 165.min(rbx.height - 1),
        360,
    );
}

pub fn mouse_wheel(delta_ticks: i32) {
    if stop_requested() {
        return;
    }
    send_mouse_input(MOUSEEVENTF_WHEEL, 0, 0, delta_ticks * 120);
}

pub fn scroll_up_at_1080(rbx: &RobloxWindow, x_1080: i32, y_1080: i32, duration_ms: u64) {
    move_1080(rbx, x_1080, y_1080);
    let steps = (duration_ms / 15).max(1);
    for _ in 0..steps {
        mouse_wheel(5);
        hyper_sleep(15);
    }
}

pub fn click_1080(rbx: &RobloxWindow, x_1080: i32, y_1080: i32) {
    let (rx, ry) = scale_point_from_1080(rbx.width, rbx.height, x_1080, y_1080);
    click_client(rbx, rx, ry);
}

pub fn click_1080_careful(rbx: &RobloxWindow, x_1080: i32, y_1080: i32) {
    let (rx, ry) = scale_point_from_1080(rbx.width, rbx.height, x_1080, y_1080);
    click_client_careful(rbx, rx, ry);
}

pub fn click_1080_quick(rbx: &RobloxWindow, x_1080: i32, y_1080: i32) {
    let (rx, ry) = scale_point_from_1080(rbx.width, rbx.height, x_1080, y_1080);
    click_client_quick(rbx, rx, ry);
}

pub fn drag_client(rbx: &RobloxWindow, from_x: i32, from_y: i32, to_x: i32, to_y: i32) {
    wait_for_resume();
    if stop_requested() {
        return;
    }
    ensure_roblox_foreground(rbx);
    smooth_move_cursor(rbx.x + from_x, rbx.y + from_y, 260);
    thread::sleep(Duration::from_millis(60));
    if stop_requested() {
        return;
    }
    send_mouse_input(MOUSEEVENTF_LEFTDOWN, 0, 0, 0);
    thread::sleep(Duration::from_millis(60));
    smooth_move_cursor(rbx.x + to_x, rbx.y + to_y, 320);
    thread::sleep(Duration::from_millis(60));
    send_mouse_input(MOUSEEVENTF_LEFTUP, 0, 0, 0);
    thread::sleep(Duration::from_millis(80));
}

const _: () = {
    let _ = KEYEVENTF_EXTENDEDKEY;
};
