//! Fishing in one location until a set time: walk to a tile facing deep water, cast at full power, hook the bite, play
//! the minigame frame by frame ([`fishing_bar::Controller`]) and dismiss the catch. Treasure chests open as a menu that
//! the menu handling empties.

use serde_json::json;

use crate::nav::{Avoid, Distances};
use crate::tasks::fishing_bar::Controller;
use crate::tasks::{busy, Ctx, GoTo, Step, Task};
use crate::world::map::{step as step_dir, Grid};
use crate::world::{Pos, Tool};

/// Water tiles in a straight line from the shore: a full-power cast lands about five tiles out, and deeper water
/// holds better fish.
pub const MIN_WATER: i64 = 3;
pub const LOOK_OUT: i64 = 6;
/// Stamina share below which no new cast is made.
pub const TIRED: f64 = 0.08;

/// Tiles to fish from: (stand, direction to face, water tiles in a line), deepest first.
pub fn spots(grid: &Grid) -> Vec<(Pos, i64, i64)> {
    let mut out = Vec::new();
    for y in 0..grid.h {
        for x in 0..grid.w {
            if !grid.passable(x, y) {
                continue;
            }
            for dir in 0..4 {
                let mut n = 0;
                let mut at = (x, y);
                for _ in 0..LOOK_OUT {
                    at = step_dir(at, dir);
                    if !grid.water(at.0, at.1) {
                        break;
                    }
                    n += 1;
                }
                if n >= MIN_WATER {
                    out.push(((x, y), dir, n));
                }
            }
        }
    }
    out.sort_by_key(|s| -s.2);
    out
}

/// The spot reached soonest among the deepest ones.
pub fn best_spot(grid: &Grid, from: Pos, taken: &[Pos]) -> Option<(Pos, i64)> {
    let all = spots(grid);
    let deepest = all.first()?.2;
    let dist = Distances::new(grid, from, &Avoid::none());
    all.iter()
        .filter(|s| s.2 >= deepest.min(LOOK_OUT - 1) || s.2 >= 5)
        .filter(|s| !taken.contains(&s.0))
        .filter_map(|s| dist.to(s.0).map(|d| (d, s)))
        .min_by_key(|(d, _)| *d)
        .or_else(|| all.iter().filter_map(|s| dist.to(s.0).map(|d| (d, s))).min_by_key(|(d, _)| *d))
        .map(|(_, s)| (s.0, s.1))
}

pub struct Fishing {
    pub location: String,
    pub until: i64,
    spot: Option<(Pos, i64)>,
    goto: Option<GoTo>,
    controller: Controller,
    /// spots given up on (nothing bites, or they could not be reached)
    tried: Vec<Pos>,
    casts_here: i64,
    pub casts: i64,
    pub minigames: i64,
}

impl Fishing {
    pub fn new(location: &str, until: i64) -> Fishing {
        Fishing { location: location.to_string(), until, spot: None, goto: None, controller: Controller::new(0), tried: Vec::new(), casts_here: 0, casts: 0, minigames: 0 }
    }
}

impl Task for Fishing {
    fn name(&self) -> String {
        format!("fish at {} until {}", self.location, crate::world::Clock { time: self.until, ..Default::default() }.to_string().split(' ').next_back().unwrap_or(""))
    }

    fn deadline(&self) -> Option<i64> {
        // a fish on the line is finished first: the bot checks the phase before the deadline (see `step`)
        None
    }

    fn achieved(&self) -> Option<i64> {
        Some(self.casts)
    }

    fn step(&mut self, ctx: &mut Ctx) -> Step {
        let w = ctx.world;
        match w.fishing.phase.as_str() {
            "minigame" => {
                return match &w.fishing.bar {
                    Some(bar) => {
                        let hold = self.controller.decide(bar);
                        Step::act("fish_hold", json!({ "hold": hold }))
                    }
                    None => Step::Wait(0.0),
                };
            }
            "nibble" => {
                self.minigames += 1;
                self.controller = Controller::new(0);
                return Step::act("hook", json!({}));
            }
            "caught" => return Step::act("fish_ok", json!({})),
            "timing" | "casting" | "waiting" | "reeling" | "treasure" => {
                if w.clock.time >= self.until && w.fishing.phase == "waiting" {
                    // nothing on the line yet: reel in and stop
                    return Step::act("fish_stop", json!({}));
                }
                return Step::Wait(0.05);
            }
            _ => {}
        }
        if let Some(wait) = busy(w) {
            return wait;
        }
        if w.clock.time >= self.until || w.player.energy() < TIRED || w.free_slots() == 0 {
            return Step::Done;
        }
        let Some(rod) = w.tool(Tool::FishingRod) else { return Step::Fail("no fishing rod".to_string()) };
        if w.player.location != self.location {
            let goto = self.goto.get_or_insert_with(|| GoTo::location(&self.location));
            return match goto.step(ctx) {
                Step::Done => {
                    self.goto = None;
                    Step::Wait(0.0)
                }
                other => other,
            };
        }
        let grid = match ctx.here() {
            Ok(g) => g,
            Err(e) => return Step::Fail(e.0),
        };
        // a spot that gave nothing for a dozen casts: try another
        if self.casts_here >= 12 {
            if let Some((p, _)) = self.spot.take() {
                self.tried.push(p);
            }
            self.casts_here = 0;
        }
        if self.spot.is_none() {
            self.spot = best_spot(&grid, w.player.pos(), &self.tried);
            if self.spot.is_none() {
                return Step::Fail(format!("no water to fish in {}", self.location));
            }
        }
        let (stand, dir) = self.spot.unwrap();
        if w.player.pos() != stand {
            let goto = self.goto.get_or_insert_with(|| GoTo::tile(&self.location, stand));
            return match goto.step(ctx) {
                Step::Done => {
                    self.goto = None;
                    Step::Wait(0.0)
                }
                Step::Fail(_) => {
                    self.goto = None;
                    self.tried.push(stand);
                    self.spot = None;
                    Step::Wait(0.0)
                }
                other => other,
            };
        }
        self.casts += 1;
        self.casts_here += 1;
        Step::act("cast", json!({"slot": rod.slot, "dir": dir, "power": 1.0}))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn spots_face_deep_water() {
        let g = Grid::from_rows("Beach", &[
            "##########",
            "#........#",
            "#........#",
            "#~~~~~~~~#",
            "#~~~~~~~~#",
            "#~~~~~~~~#",
            "#~~~~~~~~#",
            "##########",
        ]);
        let s = spots(&g);
        assert!(!s.is_empty());
        assert!(s.iter().all(|(p, d, n)| p.1 == 2 && *d == 2 && *n == 4));
        let (stand, dir) = best_spot(&g, (8, 1), &[]).unwrap();
        assert_eq!((stand, dir), ((8, 2), 2));
        let (other, _) = best_spot(&g, (8, 1), &[(8, 2)]).unwrap();
        assert_ne!(other, (8, 2));
    }

    #[test]
    fn no_water_no_spot() {
        let g = Grid::from_rows("Town", &["#####", "#...#", "#####"]);
        assert!(best_spot(&g, (1, 1), &[]).is_none());
    }
}
