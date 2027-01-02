use crate::roblox::RobloxWindow;
pub(crate) use motion::{active, Step};
mod motion;
mod routes;

#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) enum Start {
    Cannon,
    Ramp,
    Hop,
    Here,
    Pass,
}

#[derive(Clone, Copy)]
pub(crate) struct Trip {
    pub(crate) id: &'static str,
    pub label: &'static str,
    pub(crate) start: Start,
    pub(crate) steps: &'static [Step],
}

pub(crate) fn find(id: &str) -> Option<&'static Trip> {
    routes::TRIPS.iter().find(|t| t.id == id)
}

impl Trip {
    pub(crate) fn follow(&self, rbx: &RobloxWindow, speed: f64) -> Result<(), &'static str> {
        motion::follow(self.steps, rbx, speed)
    }
    pub(crate) fn turns(&self) -> u32 {
        self.steps.iter().fold(0, |n, s| match s {
            Step::Right(k) => (n + k) % 8,
            Step::Left(k) => (n + 8 - k) % 8,
            _ => n,
        })
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    use crate::input::Key;
    use Step::*;
    #[test]
    fn all_routes_release_their_keys_and_avoid_extra_interactions() {
        let mut glides = 0;
        for trip in routes::TRIPS {
            let mut held = Vec::new();
            let mut fires = 0;
            for &step in trip.steps {
                match step {
                    Down(k) => {
                        assert!(!held.contains(&k), "{}", trip.id);
                        held.push(k);
                        if k == Key::E {
                            fires += 1;
                        }
                    }
                    Up(k) => held.retain(|&v| v != k),
                    Tap(Key::E, n) => fires += n,
                    Glide(keys, n) => {
                        glides += 1;
                        assert!(!keys.is_empty() && n > 0 && held.is_empty());
                    }
                    Walk(n, keys) => assert!(n > 0. && !keys.is_empty() && held.is_empty()),
                    _ => {}
                }
            }
            assert!(held.is_empty(), "{}", trip.id);
            let expected_fires = if matches!(trip.start, Start::Pass | Start::Cannon)
                || matches!(trip.id, "dandtoapp" | "dandtobamb")
            {
                1
            } else {
                0
            };
            assert_eq!(fires, expected_fires, "{}", trip.id);
        }
        assert!(glides > 0);
    }
}
