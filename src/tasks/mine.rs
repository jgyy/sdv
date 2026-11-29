//! Going down the Mines: the elevator to the deepest floor it knows (every fifth), then floor by floor: fight what comes
//! close, take a ladder as soon as one shows, otherwise break the nearest stones (ore first when ore is wanted) until a
//! ladder appears. Eats when hurt; leaves when out of time, energy or food, ideally on a floor the elevator remembers.

use std::collections::HashSet;

use serde_json::json;

use crate::nav::{Avoid, Distances};
use crate::tasks::{busy, interact, use_tool, Ctx, GoTo, Step, Task};
use crate::world::map::distance;
use crate::world::{Pos, Thing, Tool, World};

/// Health share below which the bot eats (or leaves, with nothing to eat).
pub const HURT: f64 = 0.4;
pub const TIRED: f64 = 0.1;
/// Tiles within which a monster is fought rather than walked past.
pub const FIGHT_RANGE: i64 = 2;

/// Ore and gem nodes, by the words in their names.
const ORE: [&str; 6] = ["Copper", "Iron", "Gold", "Iridium", "Gem", "Mystic"];

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Phase {
    Down,
    Leave,
}

pub struct Mining {
    pub until: i64,
    /// the floor to reach (the bot goes no deeper today)
    pub target: i64,
    /// break ore nodes before plain stones
    pub want_ore: bool,
    phase: Phase,
    goto: Option<GoTo>,
    skip: HashSet<Pos>,
    floor: i64,
    pub floors: i64,
    pub kills: i64,
}

impl Mining {
    pub fn new(until: i64, target: i64, want_ore: bool) -> Mining {
        Mining { until, target, want_ore, phase: Phase::Down, goto: None, skip: HashSet::new(), floor: -1, floors: 0, kills: 0 }
    }

    fn walk(&mut self, ctx: &mut Ctx, target: GoTo) -> Step {
        let goto = self.goto.get_or_insert(target);
        match goto.step(ctx) {
            Step::Done => {
                self.goto = None;
                Step::Wait(0.0)
            }
            Step::Fail(why) => {
                if let Some(p) = match &goto.target {
                    crate::tasks::Target::Next(_, p) | crate::tasks::Target::Tile(_, p) => Some(*p),
                    _ => None,
                } {
                    self.skip.insert(p);
                }
                self.goto = None;
                crate::log_debug!(crate::logging::Logger::new("sdvbot.mine"), "{why}");
                Step::Wait(0.0)
            }
            other => other,
        }
    }
}

/// The highest floor the elevator can take the player to, not past `target`.
pub fn elevator_floor(deepest: i64, target: i64) -> i64 {
    (deepest.min(target.max(1)) / 5) * 5
}

/// The stone to break next: ore first if wanted, then the nearest.
fn next_stone<'a>(w: &'a World, dist: &Distances, want_ore: bool, skip: &HashSet<Pos>) -> Option<&'a Thing> {
    let stones = w.here.objects.iter().filter(|o| o.kind == "stone" && !skip.contains(&(o.x, o.y)));
    let mut best: Option<(i64, &Thing)> = None;
    for s in stones {
        let Some(d) = dist.next_to((s.x, s.y)) else { continue };
        let ore = ORE.iter().any(|w| s.name.contains(w));
        let cost = d - if want_ore && ore { 12 } else { 0 };
        if best.is_none_or(|(c, _)| cost < c) {
            best = Some((cost, s));
        }
    }
    best.map(|(_, s)| s)
}

impl Task for Mining {
    fn name(&self) -> String {
        format!("mine down to floor {}", self.target)
    }

    fn achieved(&self) -> Option<i64> {
        Some(self.floors + self.kills)
    }

    fn step(&mut self, ctx: &mut Ctx) -> Step {
        let w = ctx.world;
        let level = w.here.mine_level;
        // fighting comes before waiting out a swing: monsters do not wait
        if level > 0 {
            if let (Some(weapon), Some(m)) = (w.weapon(), w.here.monsters.iter().filter(|m| m.health > 0).min_by_key(|m| distance(w.player.pos(), (m.x, m.y)))) {
                let d = distance(w.player.pos(), (m.x, m.y));
                if d <= 1 && !w.player.using_tool {
                    self.kills += 1;
                    return use_tool(weapon.slot, (m.x, m.y));
                }
                if d <= FIGHT_RANGE && self.goto.is_none() && !w.player.walking {
                    // let it come; turn to face it
                    return Step::act("face", json!({"x": m.x, "y": m.y}));
                }
            }
        }
        if let Some(wait) = busy(w) {
            return wait;
        }
        let health = w.player.health as f64 / w.player.max_health.max(1) as f64;
        if health < HURT {
            match w.food() {
                Some(food) => return Step::act("eat", json!({"slot": food.slot})),
                None => self.phase = Phase::Leave,
            }
        }
        if w.clock.time >= self.until || w.player.energy() < TIRED || w.free_slots() == 0 {
            self.phase = Phase::Leave;
        }
        if level != self.floor {
            self.floor = level;
            self.skip.clear();
            self.goto = None;
            if level > 0 {
                self.floors += 1;
            }
        }
        // outside the Mines
        if level == 0 {
            if self.phase == Phase::Leave {
                return Step::Done;
            }
            if w.player.location != "Mine" {
                return self.walk(ctx, GoTo::location("Mine"));
            }
            let grid = match ctx.here() {
                Ok(g) => g,
                Err(e) => return Step::Fail(e.0),
            };
            let floor = elevator_floor(w.player.deepest_mine, self.target);
            if floor >= 5 {
                if let Some(lift) = grid.spot("elevator") {
                    if distance(w.player.pos(), lift) <= 1 {
                        return Step::act("elevator", json!({ "level": floor }));
                    }
                    return self.walk(ctx, GoTo::next_to("Mine", lift));
                }
            }
            let Some(ladder) = grid.spot("ladder").or_else(|| w.here.ladders.first().copied()) else {
                // the entrance's ladder goes to floor 1; the bridge takes that request as using it
                return Step::act("elevator", json!({ "level": 1 }));
            };
            if distance(w.player.pos(), ladder) <= 1 {
                return interact(ladder, None);
            }
            return self.walk(ctx, GoTo::next_to("Mine", ladder));
        }
        let here = w.player.location.clone();
        let at_goal = level >= self.target && level % 5 == 0;
        let leaving = self.phase == Phase::Leave || at_goal;
        // leaving from a floor the elevator does not remember: one more ladder if it is in sight and it is safe
        let one_more = leaving
            && !at_goal
            && level % 5 != 0
            && health > HURT
            && w.player.energy() > TIRED / 2.0
            && w.clock.time < self.until + 100
            && !w.here.ladders.is_empty();
        if leaving && !one_more {
            let grid = match ctx.here() {
                Ok(g) => g,
                Err(e) => return Step::Fail(e.0),
            };
            let Some(up) = grid.spot("ladder_up") else { return Step::act("leave_mine", json!({})) };
            if distance(w.player.pos(), up) <= 1 {
                return interact(up, None);
            }
            return self.walk(ctx, GoTo::next_to(&here, up));
        }
        // a ladder (or, when healthy, a shaft) down
        let ladder = w.here.ladders.iter().copied().filter(|p| !self.skip.contains(p)).min_by_key(|p| distance(w.player.pos(), *p));
        if let Some(ladder) = ladder {
            if distance(w.player.pos(), ladder) <= 1 {
                return interact(ladder, None);
            }
            return self.walk(ctx, GoTo::next_to(&here, ladder));
        }
        // a reward chest on floors 10, 20 ... (and the stardrop on 100)
        if let Some(chest) = w.here.objects.iter().find(|o| o.kind == "chest" && !self.skip.contains(&(o.x, o.y))) {
            let at = (chest.x, chest.y);
            if distance(w.player.pos(), at) <= 1 {
                self.skip.insert(at);
                return interact(at, None);
            }
            return self.walk(ctx, GoTo::next_to(&here, at));
        }
        let grid = match ctx.here() {
            Ok(g) => g,
            Err(e) => return Step::Fail(e.0),
        };
        let dist = Distances::new(&grid, w.player.pos(), &Avoid::none());
        let Some(pick) = w.tool(Tool::Pickaxe) else { return Step::Fail("no pickaxe".to_string()) };
        if let Some(stone) = next_stone(w, &dist, self.want_ore, &self.skip) {
            let at = (stone.x, stone.y);
            if distance(w.player.pos(), at) == 1 {
                ctx.maps.touch(&here);
                return use_tool(pick.slot, at);
            }
            return self.walk(ctx, GoTo::next_to(&here, at));
        }
        // nothing left to break and no ladder: a shaft if there is one, else leave
        if let Some(shaft) = w.here.shafts.first().copied().filter(|_| health > 0.6) {
            if distance(w.player.pos(), shaft) <= 1 {
                return interact(shaft, None);
            }
            return self.walk(ctx, GoTo::next_to(&here, shaft));
        }
        self.phase = Phase::Leave;
        Step::Wait(0.0)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::world::Grid;
    use serde_json::json;

    #[test]
    fn the_elevator_stops_every_fifth_floor() {
        assert_eq!(elevator_floor(0, 40), 0);
        assert_eq!(elevator_floor(23, 40), 20);
        assert_eq!(elevator_floor(80, 40), 40);
        assert_eq!(elevator_floor(80, 43), 40);
    }

    #[test]
    fn ore_before_stone_when_wanted() {
        let w = World::parse(&json!({"here": {"objects": [
            {"x": 3, "y": 1, "name": "Stone", "kind": "stone"},
            {"x": 6, "y": 1, "name": "Copper Stone", "kind": "stone"}
        ]}}));
        let g = Grid::from_rows("UndergroundMine1", &["#########", "#..O..O.#", "#.......#", "#########"]);
        let d = Distances::new(&g, (1, 2), &Avoid::none());
        assert_eq!(next_stone(&w, &d, false, &HashSet::new()).unwrap().x, 3);
        assert_eq!(next_stone(&w, &d, true, &HashSet::new()).unwrap().x, 6);
        assert_eq!(next_stone(&w, &d, true, &HashSet::from([(6, 1)])).unwrap().x, 3);
    }
}
