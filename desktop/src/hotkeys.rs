use std::{
    sync::{mpsc::Sender, Arc, Mutex},
    thread,
    time::Duration,
};

use windows::Win32::UI::Input::KeyboardAndMouse::GetAsyncKeyState;

use crate::{config::MacroConfig, engine::EngineCommand};

#[derive(Debug, Clone, Copy)]
pub struct Bindings {
    start: Option<i32>,
    pause: Option<i32>,
    stop: Option<i32>,
}

impl Bindings {
    pub fn from_config(cfg: &MacroConfig) -> Self {
        Self {
            start: vk_from_name(&cfg.hotkey_start),
            pause: vk_from_name(&cfg.hotkey_pause),
            stop: vk_from_name(&cfg.hotkey_stop),
        }
    }
}

pub fn vk_from_name(name: &str) -> Option<i32> {
    let upper = name.trim().to_ascii_uppercase();
    if let Some(num) = upper.strip_prefix('F') {
        if let Ok(n) = num.parse::<i32>() {
            if (1..=12).contains(&n) {
                return Some(0x70 + n - 1);
            }
        }
    }
    if upper.len() == 1 {
        let c = upper.chars().next()?;
        if c.is_ascii_alphanumeric() {
            return Some(c as i32);
        }
    }
    match upper.as_str() {
        "SPACE" => Some(0x20),
        "TAB" => Some(0x09),
        "ESC" | "ESCAPE" => Some(0x1B),
        "ENTER" => Some(0x0D),
        _ => None,
    }
}

fn pressed(vk: i32) -> bool {
    unsafe { (GetAsyncKeyState(vk) as u16 & 0x8000) != 0 }
}

pub fn spawn(tx: Sender<EngineCommand>, bindings: Arc<Mutex<Bindings>>) {
    thread::spawn(move || {
        let mut prev = [false; 3];
        loop {
            let b = bindings.lock().map(|g| *g).unwrap_or(Bindings {
                start: None,
                pause: None,
                stop: None,
            });
            let keys = [b.start, b.pause, b.stop];
            for (i, key) in keys.iter().enumerate() {
                let down = matches!(key, Some(vk) if pressed(*vk));
                if down && !prev[i] {
                    let cmd = match i {
                        0 => {
                            let focused = unsafe {
                                windows::Win32::UI::WindowsAndMessaging::GetForegroundWindow()
                            };
                            let in_game = crate::roblox::find_roblox_window()
                                .is_some_and(|w| w.hwnd == focused.0 as isize);
                            EngineCommand::Start(in_game)
                        }
                        1 => EngineCommand::Pause,
                        _ => EngineCommand::Stop,
                    };
                    let _ = tx.send(cmd);
                }
                prev[i] = down;
            }
            thread::sleep(Duration::from_millis(15));
        }
    });
}
