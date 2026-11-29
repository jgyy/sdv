//! Fishing in one location until a set time: walk to a tile facing deep water, cast at full power, hook the bite, play
//! the minigame frame by frame ([`fishing_bar::Controller`]) and dismiss the catch. Treasure chests open as a menu that
//! the menu handling empties.

use serde_json::json;

use crate::nav::{Avoid, Distances};
use crate::tasks::fishing_bar::Controller;
use crate::tasks::{busy, Ctx, GoTo, Step, Task};
use crate::world::item::category;
use crate::world::map::{distance, step as step_dir, Grid};
use crate::world::{Pos, Tool};

/// Stamina share below which no new cast is made.
pub const TIRED: f64 = 0.08;
/// Casts at one spot with nothing hooked before another is tried.
pub const CASTS_A_SPOT: i64 = 6;

/// How many tiles out a full-power cast lands, at a fishing level.
pub fn reach(level: i64) -> i64 {
    4 + match level {
        15.. => 4,
        8.. => 3,
        4.. => 2,
        1.. => 1,
        _ => 0,
    }
}

/// A place to fish from.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Spot {
    pub stand: Pos,
    pub dir: i64,
    /// how hard to cast so the bobber lands on the water chosen
    pub power: f64,
    /// water on the landing tile's four sides (4: open water, the better fish)
    pub depth: i64,
}

/// Every tile to fish from. The bobber flies over the shore (cliff edges are walls to walk into, not to cast over), so
/// what counts is where it lands: the farthest water within reach.
pub fn spots(grid: &Grid, level: i64) -> Vec<Spot> {
    let mut out = Vec::new();
    for y in 0..grid.h {
        for x in 0..grid.w {
            if !grid.passable(x, y) {
                continue;
            }
            for dir in 0..4 {
                // casts up and down fall a tile short of casts to the sides
                let max = reach(level) - if dir % 2 == 0 { 1 } else { 0 };
                let mut landing = None;
                let mut at = (x, y);
                for k in 1..=max {
                    at = step_dir(at, dir);
                    if k >= 2 && grid.water(at.0, at.1) {
                        landing = Some((k, at));
                    }
                }
                let Some((k, at)) = landing else { continue };
                let depth = grid.neighbours(at).filter(|n| grid.water(n.0, n.1)).count() as i64;
                if depth >= 1 {
                    out.push(Spot { stand: (x, y), dir, power: (k as f64 / max as f64).min(1.0), depth });
                }
            }
        }
    }
    out
}

/// The spot reached soonest among those over open water (any, when there is no such spot).
pub fn best_spot(grid: &Grid, from: Pos, level: i64, taken: &[Pos]) -> Option<Spot> {
    let all = spots(grid, level);
    let dist = Distances::new(grid, from, &Avoid::none());
    all.iter()
        .filter(|s| !taken.iter().any(|t| distance(*t, s.stand) <= 1))
        .filter_map(|s| dist.to(s.stand).map(|d| ((4 - s.depth) * 12 + d, -((s.power * 100.0) as i64), s)))
        .min_by_key(|(cost, far, _)| (*cost, *far))
        .map(|(_, _, s)| *s)
}

pub struct Fishing {
    pub location: String,
    pub until: i64,
    spot: Option<Spot>,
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

    fn fishes(&self) -> bool {
        true
    }

    /// The minigame is a menu to the game: it is played, not closed.
    fn on_menu(&mut self, ctx: &mut Ctx) -> Option<Step> {
        let bar = ctx.world.menu.as_ref().is_some_and(|m| m.kind == "BobberBar");
        bar.then(|| self.step(ctx))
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
                self.casts_here = 0;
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
        // a full backpack does not stop the fishing: the same fish stack, and every new kind counts once caught
        if w.clock.time >= self.until || w.player.energy() < TIRED {
            return Step::Done;
        }
        let Some(rod) = w.tool(Tool::FishingRod) else { return Step::Fail("no fishing rod".to_string()) };
        // bait about halves the wait for a bite
        if rod.bait == Some(0) {
            if let Some(bait) = w.items().find(|i| i.category == category::BAIT) {
                return Step::act("attach", json!({"rod": rod.slot, "slot": bait.slot}));
            }
        }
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
        // a spot that gave nothing for a few casts: try another
        if self.casts_here >= CASTS_A_SPOT {
            if let Some(spot) = self.spot.take() {
                self.tried.push(spot.stand);
            }
            self.casts_here = 0;
        }
        if self.spot.is_none() {
            self.spot = best_spot(&grid, w.player.pos(), w.player.skills.fishing, &self.tried);
        }
        let Some(spot) = self.spot else { return Step::Fail(format!("no water to fish in {}", self.location)) };
        if w.player.pos() != spot.stand {
            let goto = self.goto.get_or_insert_with(|| GoTo::tile(&self.location, spot.stand));
            return match goto.step(ctx) {
                Step::Done => {
                    self.goto = None;
                    Step::Wait(0.0)
                }
                Step::Fail(_) => {
                    self.goto = None;
                    self.tried.push(spot.stand);
                    self.spot = None;
                    Step::Wait(0.0)
                }
                other => other,
            };
        }
        self.casts += 1;
        self.casts_here += 1;
        Step::act("cast", json!({"slot": rod.slot, "dir": spot.dir, "power": spot.power}))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn spots_cast_over_the_shore() {
        // the shore is a wall to walk into; the water starts a tile past it
        let g = Grid::from_rows("Mountain", &[
            "##########",
            "#........#",
            "##########",
            "#~~~~~~~~#",
            "#~~~~~~~~#",
            "#~~~~~~~~#",
            "#~~~~~~~~#",
            "##########",
        ]);
        let best = best_spot(&g, (4, 1), 0, &[]).unwrap();
        assert_eq!((best.stand, best.dir), ((4, 1), 2), "casting down over the shore");
        assert!(best.depth >= 3 && best.power > 0.9, "{best:?}");
        let other = best_spot(&g, (4, 1), 0, &[(4, 1)]).unwrap();
        assert!(distance(other.stand, (4, 1)) > 1);
        assert_eq!(reach(0), 4);
        assert_eq!(reach(9), 7);
    }

    #[test]
    fn no_water_no_spot() {
        let g = Grid::from_rows("Town", &["#####", "#...#", "#####"]);
        assert!(best_spot(&g, (1, 1), 0, &[]).is_none());
    }
}
