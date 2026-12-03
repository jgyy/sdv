//! Playing the fishing minigame: keep the green bar over the fish. The bar falls unless the button is held, which
//! pushes it up (0.25 px/frame², 60% of that while the fish is inside it), and it bounces off both ends.
//!
//! The controller looks ahead: it predicts the fish's path from its speed and the spot it is heading for (both read
//! from the game), and simulates the bar's exact physics for every "hold for a while, then let go" (and the reverse)
//! over the next [`HORIZON`] frames. The first move of the sequence that keeps the fish inside the bar longest wins.
//! Decisions already sent but not yet applied (the answer reaching the game a frame late) are played first.
//!
//! `Sim` is the game's own minigame (`BobberBar.update`), so the tests measure catch rates across difficulties,
//! fish behaviours and how many frames late each answer arrives.

use std::collections::VecDeque;

#[cfg(test)]
use crate::base::Random;
use crate::world::Bar;

/// The track's length in pixels; the bar's top runs from 0 to TRACK - height.
pub const TRACK: f64 = 568.0;
/// The fish runs from 0 to FISH_MAX.
pub const FISH_MAX: f64 = 532.0;
/// Frames looked ahead.
pub const HORIZON: usize = 36;
/// Each frame further ahead counts this much less (the fish's path grows less certain).
pub const DISCOUNT: f64 = 0.95;
/// What keeping the fish in the middle of the bar is worth beside keeping it in (it darts off at random).
pub const MARGIN: f64 = 0.5;
/// Frames between the switches of a two-switch plan are tried in steps of this.
pub const STRIDE: usize = 3;

/// The fish's and bar's downward acceleration for a frame, with the button held or not and the fish in the bar or not.
fn gravity(hold: bool, in_bar: bool) -> f64 {
    let g = if hold { -0.25 } else { 0.25 };
    if in_bar {
        g * 0.6
    } else {
        g
    }
}

/// Is the fish inside the bar? (The game's own test, with its bottom-edge allowance.)
pub fn inside(fish: f64, bar: f64, height: f64) -> bool {
    (fish + 12.0 <= bar - 32.0 + height && fish - 16.0 >= bar - 32.0) || (fish >= 548.0 - height && bar >= TRACK - height - 4.0)
}

/// How far outside the bar the fish is, in pixels (0 inside).
fn outside_by(fish: f64, bar: f64, height: f64) -> f64 {
    let lo = bar - 16.0;
    let hi = bar + height - 44.0;
    if fish < lo {
        lo - fish
    } else if fish > hi {
        fish - hi
    } else {
        0.0
    }
}

/// How deep inside the bar the fish is, 0 at an edge to 1 in the middle.
fn margin(fish: f64, bar: f64, height: f64) -> f64 {
    let lo = bar - 16.0;
    let hi = bar + height - 44.0;
    let half = ((hi - lo) / 2.0).max(1.0);
    ((fish - lo).min(hi - fish) / half).clamp(0.0, 1.0)
}

/// The bar's top that puts the fish in the middle of the zone that counts as inside it.
#[cfg(test)]
pub fn target_top(fish: f64, height: f64) -> f64 {
    // inside when fish - 16 >= top - 32 and fish + 12 <= top - 32 + height, i.e. top in [fish + 44 - height, fish + 16]
    (fish + 30.0 - height / 2.0).clamp(0.0, TRACK - height)
}

/// The fish's predicted positions for the next `n` frames (the game's own motion without its random retargeting).
pub fn predict_fish(bar: &Bar, n: usize) -> Vec<f64> {
    let mut out = Vec::with_capacity(n);
    let (mut fish, mut speed) = (bar.fish, bar.fish_speed);
    let target = bar.fish_target;
    let mut sink = bar.sink;
    let lag = 20.0 + (100.0 - bar.difficulty.min(100.0));
    for _ in 0..n {
        match bar.motion {
            4 => sink = (sink - 0.01).max(-1.5),
            3 => sink = (sink + 0.01).min(1.5),
            _ => {}
        }
        if target >= 0.0 && (fish - target).abs() > 3.0 {
            let accel = (target - fish) / lag;
            speed += (accel - speed) / 5.0;
        }
        fish = (fish + speed + sink).clamp(0.0, FISH_MAX);
        out.push(fish);
    }
    out
}

/// The bar after one frame.
fn bar_frame(pos: &mut f64, speed: &mut f64, hold: bool, in_bar: bool, height: f64) {
    if hold && (*pos == 0.0 || *pos == TRACK - height) {
        *speed = 0.0;
    }
    *speed += gravity(hold, in_bar);
    *pos += *speed;
    if *pos + height > TRACK {
        *pos = TRACK - height;
        *speed = -*speed * 2.0 / 3.0;
    } else if *pos < 0.0 {
        *pos = 0.0;
        *speed = -*speed * 2.0 / 3.0;
    }
}

/// How well a sequence of presses keeps the fish in the bar.
fn score(bar: &Bar, fish: &[f64], presses: impl Iterator<Item = bool>) -> f64 {
    let (mut pos, mut speed) = (bar.bar, bar.speed);
    let mut in_bar = bar.in_bar;
    let mut total = 0.0;
    let mut weight = 1.0;
    for (f, hold) in fish.iter().zip(presses) {
        bar_frame(&mut pos, &mut speed, hold, in_bar, bar.height);
        in_bar = inside(*f, pos, bar.height);
        total += weight * if in_bar { 1.0 + MARGIN * margin(*f, pos, bar.height) } else { -outside_by(*f, pos, bar.height) / 40.0 };
        weight *= DISCOUNT;
    }
    total
}

/// Plays the minigame one frame at a time.
#[derive(Clone, Debug, Default)]
pub struct Controller {
    /// frames between the state seen and the frame the answer applies to
    pub delay: usize,
    /// answers sent that have not reached the game yet, oldest first
    sent: VecDeque<bool>,
}

impl Controller {
    /// A controller that answers `delay` frames behind the state it sees.
    pub fn new(delay: usize) -> Controller {
        Controller { delay, sent: VecDeque::new() }
    }

    /// Hold the button for the frame this answer reaches?
    pub fn decide(&mut self, bar: &Bar) -> bool {
        let fish = predict_fish(bar, HORIZON + self.delay);
        let committed: Vec<bool> = self.sent.iter().copied().collect();
        let mut best = (f64::MIN, false);
        for first in [false, true] {
            // press `first` until `a`, the other until `b`, then `first` again (b == HORIZON: one switch)
            for a in (1..=HORIZON).step_by(STRIDE) {
                for b in (a..=HORIZON).step_by(STRIDE) {
                    let plan = committed.iter().copied().chain((0..HORIZON).map(|i| if i < a || i >= b { first } else { !first }));
                    let s = score(bar, &fish, plan);
                    if s > best.0 {
                        best = (s, first);
                    }
                }
            }
        }
        self.sent.push_back(best.1);
        while self.sent.len() > self.delay {
            self.sent.pop_front();
        }
        best.1
    }
}

/// The game's fishing minigame, frame by frame.
#[cfg(test)]
pub struct Sim {
    pub rng: Random,
    pub difficulty: f64,
    /// 0 mixed, 1 dart, 2 smooth, 3 sinker, 4 floater
    pub motion: i64,
    pub fish: f64,
    pub fish_speed: f64,
    pub fish_target: f64,
    pub fish_accel: f64,
    pub floater_sinker: f64,
    pub bar: f64,
    pub bar_speed: f64,
    pub height: f64,
    pub progress: f64,
    pub in_bar: bool,
}

#[cfg(test)]
impl Sim {
    pub fn new(seed: i128, difficulty: f64, motion: i64, fishing_level: i64) -> Sim {
        let height = 96.0 + fishing_level as f64 * 8.0;
        Sim {
            rng: Random::new(seed),
            difficulty,
            motion,
            fish: TRACK - 100.0,
            fish_speed: 0.0,
            fish_target: (100.0 - difficulty) / 100.0 * TRACK,
            fish_accel: 0.0,
            floater_sinker: 0.0,
            bar: TRACK - height,
            bar_speed: 0.0,
            height,
            progress: 0.3,
            in_bar: true,
        }
    }

    pub fn view(&self) -> Bar {
        Bar {
            fish: self.fish,
            fish_speed: self.fish_speed,
            fish_target: self.fish_target,
            bar: self.bar,
            height: self.height,
            speed: self.bar_speed,
            progress: self.progress,
            difficulty: self.difficulty,
            in_bar: self.in_bar,
            motion: self.motion,
            sink: self.floater_sinker,
            treasure: 0.0,
        }
    }

    fn next(&mut self, a: i64, b: i64) -> f64 {
        self.rng.randint(a, b - 1) as f64
    }

    /// One frame with the button held or not. Some(true): caught, Some(false): lost.
    pub fn frame(&mut self, hold: bool) -> Option<bool> {
        let d = self.difficulty;
        let smooth = self.motion == 2;
        if self.rng.random() < d * if smooth { 20.0 } else { 1.0 } / 4000.0 && (!smooth || self.fish_target == -1.0) {
            let below = 548.0 - self.fish;
            let above = self.fish;
            let percent = (d + self.next(10, 45)).min(99.0) / 100.0;
            let lo = (-above).min(below) as i64;
            let hi = below as i64;
            let jump = if hi > lo { self.next(lo, hi) } else { lo as f64 };
            self.fish_target = self.fish + jump * percent;
        }
        match self.motion {
            4 => self.floater_sinker = (self.floater_sinker - 0.01).max(-1.5),
            3 => self.floater_sinker = (self.floater_sinker + 0.01).min(1.5),
            _ => {}
        }
        if (self.fish - self.fish_target).abs() > 3.0 && self.fish_target != -1.0 {
            self.fish_accel = (self.fish_target - self.fish) / (self.next(10, 30) + (100.0 - d.min(100.0)));
            self.fish_speed += (self.fish_accel - self.fish_speed) / 5.0;
        } else if !smooth && self.rng.random() < d / 2000.0 {
            let step = if self.rng.random() < 0.5 { self.next(-100, -51) } else { self.next(50, 101) };
            self.fish_target = self.fish + step;
        } else {
            self.fish_target = -1.0;
        }
        if self.motion == 1 && self.rng.random() < d / 1000.0 {
            let step = if self.rng.random() < 0.5 { self.next(-100 - d as i64 * 2, -51) } else { self.next(50, 101 + d as i64 * 2) };
            self.fish_target = self.fish + step;
        }
        self.fish_target = self.fish_target.clamp(-1.0, 548.0);
        self.fish = (self.fish + self.fish_speed + self.floater_sinker).clamp(0.0, FISH_MAX);
        self.in_bar = self.fish + 12.0 <= self.bar - 32.0 + self.height && self.fish - 16.0 >= self.bar - 32.0;
        if self.fish >= 548.0 - self.height && self.bar >= TRACK - self.height - 4.0 {
            self.in_bar = true;
        }
        if hold && (self.bar == 0.0 || self.bar == TRACK - self.height) {
            self.bar_speed = 0.0;
        }
        self.bar_speed += gravity(hold, self.in_bar);
        self.bar += self.bar_speed;
        if self.bar + self.height > TRACK {
            self.bar = TRACK - self.height;
            self.bar_speed = -self.bar_speed * 2.0 / 3.0;
        } else if self.bar < 0.0 {
            self.bar = 0.0;
            self.bar_speed = -self.bar_speed * 2.0 / 3.0;
        }
        if self.in_bar {
            self.progress += 0.002;
        } else {
            self.progress -= 0.003;
        }
        if self.progress >= 1.0 {
            Some(true)
        } else if self.progress <= 0.0 {
            Some(false)
        } else {
            None
        }
    }
}

/// Play one minigame with the controller seeing each state `delay` frames late. True if the fish was caught.
#[cfg(test)]
pub fn play(seed: i128, difficulty: f64, motion: i64, level: i64, delay: usize) -> bool {
    let mut sim = Sim::new(seed, difficulty, motion, level);
    let mut controller = Controller::new(delay);
    let mut seen: VecDeque<Bar> = VecDeque::new();
    let mut held = false;
    for _ in 0..60 * 60 {
        seen.push_back(sim.view());
        if seen.len() > delay {
            held = controller.decide(&seen.pop_front().unwrap());
        }
        if let Some(caught) = sim.frame(held) {
            return caught;
        }
    }
    false
}

#[cfg(test)]
mod tests {
    use super::*;

    fn rate(difficulty: f64, motion: i64, level: i64, delay: usize, n: i128) -> f64 {
        (0..n).filter(|s| play(*s, difficulty, motion, level, delay)).count() as f64 / n as f64
    }

    #[test]
    fn the_target_keeps_the_fish_inside() {
        for fish in [100.0, 300.0, 450.0] {
            assert!(inside(fish, target_top(fish, 96.0), 96.0), "fish {fish}");
            assert!(margin(fish, target_top(fish, 96.0), 96.0) > 0.9);
        }
        assert!(!inside(300.0, 0.0, 96.0));
    }

    #[test]
    fn the_fish_is_predicted_towards_its_target() {
        let bar = Bar { fish: 300.0, fish_target: 100.0, difficulty: 50.0, height: 96.0, ..Bar::default() };
        let path = predict_fish(&bar, 30);
        assert!(path[29] < path[0] && path[0] < 300.0);
        let sinker = Bar { fish: 300.0, fish_target: -1.0, motion: 3, sink: 1.0, ..bar };
        assert!(predict_fish(&sinker, 10)[9] > 310.0);
    }

    #[test]
    fn easy_fish_are_always_caught() {
        assert!(rate(15.0, 0, 0, 1, 30) >= 0.97);
        assert!(rate(30.0, 2, 0, 1, 30) >= 0.97);
        assert!(rate(50.0, 0, 2, 2, 30) >= 0.95);
    }

    #[test]
    fn hard_fish_are_mostly_caught() {
        // Catfish 75 mixed, Pufferfish 80 floater, Octopus 95 sinker, a legendary at 110, at the levels the bot meets them
        assert!(rate(75.0, 0, 4, 1, 40) >= 0.85);
        assert!(rate(80.0, 4, 6, 1, 40) >= 0.8);
        assert!(rate(95.0, 3, 8, 1, 40) >= 0.7);
        assert!(rate(110.0, 0, 10, 1, 40) >= 0.75);
    }
}
