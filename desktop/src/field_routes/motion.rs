use crate::{
    input::{self, Key},
    roblox::RobloxWindow,
};
use std::time::{Duration, Instant};
use windows::Win32::UI::WindowsAndMessaging::GetForegroundWindow;

#[path = "consumables.rs"]
mod consumables;
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) enum Step {
    Down(Key),
    Up(Key),
    Hold(u64),
    Tap(Key, u32),
    Left(u32),
    Right(u32),
    Walk(f64, &'static [Key]),
    Glide(&'static [Key], u32),
}

pub(crate) fn active(rbx: &RobloxWindow) -> bool {
    !input::stop_requested() && unsafe { GetForegroundWindow().0 as isize == rbx.hwnd }
}

struct Motion<'a> {
    rbx: &'a RobloxWindow,
    speed: f64,
    consumable: f64,
    held: Vec<Key>,
}

impl Drop for Motion<'_> {
    fn drop(&mut self) {
        for key in self.held.drain(..).rev() {
            input::key_up(key);
        }
    }
}

fn glide_steps(keys: &'static [Key], repeats: u32, bear: bool) -> Vec<Step> {
    use Step::*;
    let mut steps = Vec::new();
    for _ in 0..repeats {
        steps.extend(keys.iter().copied().map(Down));
        steps.extend([
            Hold(50),
            Down(Key::Space),
            Hold(60),
            Up(Key::Space),
            Hold(if bear { 200 } else { 300 }),
            Down(Key::Space),
            Hold(60),
            Up(Key::Space),
            Hold(800),
        ]);
        steps.extend(keys.iter().copied().map(Up));
    }
    steps
}

impl Motion<'_> {
    fn hold(&self, ms: u64) -> bool {
        let mut deadline = Instant::now() + Duration::from_millis(ms);
        while active(self.rbx) {
            if input::is_paused() {
                let pause = Instant::now();
                input::hyper_sleep(1);
                deadline += pause.elapsed();
                continue;
            }
            let left = deadline.saturating_duration_since(Instant::now());
            if left.is_zero() {
                return true;
            }
            if left > Duration::from_millis(20) {
                std::thread::sleep(Duration::from_millis(10));
            } else {
                std::thread::yield_now();
            }
        }
        false
    }

    fn execute(&mut self, steps: &[Step]) -> bool {
        use Step::*;
        for &step in steps {
            if !active(self.rbx) {
                return false;
            }
            match step {
                Down(key) => {
                    self.held.push(key);
                    input::key_down(key);
                }
                Up(key) => {
                    input::key_up(key);
                    self.held.retain(|&k| k != key);
                }
                Hold(ms) => {
                    if !self.hold(ms) {
                        return false;
                    }
                }
                Tap(key, n) => input::tap_key_times(key, n, 15, 15),
                Right(n) => input::rot_right(n),
                Left(n) => input::rot_left(n),
                Walk(tiles, keys) => {
                    let distance = (tiles - 0.45 / 4.0).max(0.0) / self.consumable;
                    for &key in keys {
                        input::key_down(key);
                    }
                    let mut focused = true;
                    input::walk_while(distance, self.speed, || {
                        focused = active(self.rbx);
                        focused
                    });
                    for &key in keys {
                        input::key_up(key);
                    }
                    if !focused {
                        return false;
                    }
                }
                Glide(keys, n) => {
                    let bear = input::hud::inspect_live_speed(self.rbx, self.speed).bear_morph;
                    if !self.execute(&glide_steps(keys, n, bear)) {
                        return false;
                    }
                }
            }
        }
        active(self.rbx)
    }
}

pub(crate) fn follow(steps: &[Step], rbx: &RobloxWindow, speed: f64) -> Result<(), &'static str> {
    let consumable = if steps.iter().any(|s| matches!(s, Step::Walk(..))) {
        consumables::read(rbx)
    } else {
        1.0
    };
    let mut motion = Motion {
        rbx,
        speed,
        consumable,
        held: Vec::new(),
    };
    if !motion.execute(steps) {
        return Err("Stopped or Roblox lost focus");
    }
    Ok(())
}
#[cfg(test)]
mod tests {
    use super::*;
    use Step::*;
    #[test]
    fn repeated_glides_hold_both_directions_through_both_taps() {
        use Key::{Space, A, W};
        for (bear, delay) in [(true, 200), (false, 300)] {
            let one = [
                Down(W),
                Down(A),
                Hold(50),
                Down(Space),
                Hold(60),
                Up(Space),
                Hold(delay),
                Down(Space),
                Hold(60),
                Up(Space),
                Hold(800),
                Up(W),
                Up(A),
            ];
            assert_eq!(glide_steps(&[W, A], 3, bear), one.repeat(3));
        }
    }
}
