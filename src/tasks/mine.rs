//! Going down the Mines: the elevator to the deepest floor it knows (every fifth), then floor by floor: fight what comes
//! close, take a ladder as soon as one shows, otherwise break the nearest stones (ore first when ore is wanted) until a
//! ladder appears. Eats when hurt; leaves when out of time, energy or food, ideally on a floor the elevator remembers.

use std::collections::HashSet;

use serde_json::json;

use crate::nav::{Avoid, Distances};
use crate::tasks::{busy, interact, use_tool, Ctx, GoTo, Step, Task};
use crate::world::map::distance;
use crate::world::{Pos, Thing, Tool, World};

/// How far out of the way something lying on a floor is fetched from.
const FIND_REACH: i64 = 14;
/// Health share below which the bot eats (or leaves, with nothing to eat).
pub const HURT: f64 = 0.5;
pub const TIRED: f64 = 0.1;
/// A meal takes seconds and a blow during it leaves the farmer stuck: eaten only with no monster this close (tiles).
pub const MEAL_ROOM: i64 = 4;
/// Tiles within which a monster is fought rather than walked past.
pub const FIGHT_RANGE: i64 = 2;
/// Blows that take nothing off a monster before the sword is given up on it (a crab in its shell takes none), blows of
/// the pickaxe tried on a crab's shell then, and looks spent waiting for one that never comes.
const SHRUGGED: i64 = 4;
const SHELL_BLOWS: i64 = 4;
const WAITED: i64 = 20;

/// Ore and gem nodes, by the words in their names.
const ORE: [&str; 6] = ["Copper", "Iron", "Gold", "Iridium", "Gem", "Mystic"];

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Phase {
    Down,
    Leave,
}

/// Waits for monsters to come within reach, a floor at most.
const FLOOR_WAITS: i64 = 30;
/// A trip given back its walk ends by this (hhmm) at the latest.
const TRIP_LATEST: i64 = 2200;

/// A staircase, and the game minutes on a Skull Cavern floor before one is used.
pub const STAIRCASE: &str = "(BC)71";
pub const STAIRCASE_AFTER: i64 = 20;

pub struct Mining {
    pub until: i64,
    /// the floor to reach (the bot goes no deeper today)
    pub target: i64,
    /// break ore nodes before plain stones
    pub want_ore: bool,
    /// the lift is ridden no deeper than this (what lies on the floors above the target is wanted too)
    pub lift_to: Option<i64>,
    /// the Skull Cavern: in by the door in the cave behind the desert's skull (floor 121 on), staircases when no ladder
    pub skull: bool,
    phase: Phase,
    goto: Option<GoTo>,
    skip: HashSet<Pos>,
    /// monsters left alone on this floor (by where they sit)
    inert: HashSet<Pos>,
    /// the monster being hit: where, its health, blows since that changed
    struck: Option<(Pos, i64, i64)>,
    /// the monster being waited for: where, looks so far
    awaited: Option<(Pos, i64)>,
    floor: i64,
    pub floors: i64,
    pub kills: i64,
    /// when the trip set off (game minutes), and whether its time was put back for the walk there
    began: Option<i64>,
    extended: bool,
    /// on the floor now: when it was reached (game minutes), stones struck, failed walks, waits for monsters
    since: i64,
    struck_stones: i64,
    lost_walks: i64,
    waits: i64,
}

impl Mining {
    pub fn new(until: i64, target: i64, want_ore: bool) -> Mining {
        Mining { until, target, want_ore, lift_to: None, skull: false, phase: Phase::Down, goto: None, skip: HashSet::new(), inert: HashSet::new(), struck: None, awaited: None, floor: -1, floors: 0, kills: 0, began: None, extended: false, since: 0, struck_stones: 0, lost_walks: 0, waits: 0 }
    }

    /// A staircase set down beside the farmer (it is a ladder down the moment it lands), if one is carried.
    fn staircase(&mut self, w: &World) -> Option<Step> {
        let item = w.items().find(|i| i.id == STAIRCASE)?;
        let pos = w.player.pos();
        let open: Vec<Pos> = [(0, 1), (1, 0), (0, -1), (-1, 0)].iter().map(|(dx, dy)| (pos.0 + dx, pos.1 + dy)).filter(|p| !self.skip.contains(p)).collect();
        let at = *open.first()?;
        // (a tile that will not take it is not tried again on this floor)
        self.skip.insert(at);
        crate::log_info!(crate::logging::Logger::new("sdvbot.mine"), "a staircase down from floor {} at {at:?}", w.here.mine_level);
        Some(crate::tasks::place(item.slot, at))
    }

    /// Game minutes spent on this floor so far.
    fn floor_minutes(&self, w: &World) -> i64 {
        crate::world::minutes_of(w.clock.time) - self.since
    }

    /// Turn back, saying why (once).
    fn turn_back(&mut self, why: &str, w: &World) {
        if self.phase != Phase::Leave {
            self.phase = Phase::Leave;
            crate::log_info!(crate::logging::Logger::new("sdvbot.mine"), "leaving the Mines from floor {}: {why}", w.here.mine_level);
        }
    }

    fn walk(&mut self, ctx: &mut Ctx, target: GoTo) -> Step {
        let goto = self.goto.get_or_insert(target);
        match goto.step(ctx) {
            Step::Done => {
                self.goto = None;
                Step::Wait(0.0)
            }
            Step::Fail(why) => {
                match &goto.target {
                    crate::tasks::Target::Next(_, p) | crate::tasks::Target::Tile(_, p) => {
                        self.skip.insert(*p);
                    }
                    // the Mines themselves cannot be reached
                    _ => return Step::Fail(why),
                }
                self.goto = None;
                self.lost_walks += 1;
                crate::log_debug!(crate::logging::Logger::new("sdvbot.mine"), "{why}");
                Step::Wait(0.0)
            }
            other => other,
        }
    }
}

impl Mining {
    /// The blow (or the turn towards it) for the nearest monster within reach.
    fn fight(&mut self, w: &World) -> Option<Step> {
        let weapon = w.weapon()?;
        let m = w.here.monsters.iter().filter(|m| m.health > 0 && !self.inert.contains(&(m.x, m.y))).min_by_key(|m| distance(w.player.pos(), (m.x, m.y)))?;
        let (at, d) = ((m.x, m.y), distance(w.player.pos(), (m.x, m.y)));
        if d <= 1 && !w.player.using_tool && w.player.can_move {
            let blows = match self.struck {
                Some((p, health, n)) if p == at && health == m.health => n,
                _ => 0,
            };
            self.struck = Some((at, m.health, blows + 1));
            if blows < SHRUGGED {
                self.kills += 1;
                return Some(use_tool(weapon.slot, at));
            }
            // nothing comes off: the pickaxe breaks a crab's shell, anything else is left to itself
            if blows < SHRUGGED + SHELL_BLOWS && m.name.contains("Crab") {
                if let Some(pick) = w.tool(Tool::Pickaxe) {
                    return Some(use_tool(pick.slot, at));
                }
            }
            self.inert.insert(at);
            self.struck = None;
            return None;
        }
        // (waited for by where it stands, a monster that shuffles about is never given up on: so many waits a floor)
        if d <= FIGHT_RANGE && self.waits < FLOOR_WAITS && self.goto.is_none() && !w.player.walking && w.player.can_move && !w.player.using_tool {
            let looks = match self.awaited {
                Some((p, n)) if p == at => n,
                _ => 0,
            };
            if looks >= WAITED {
                self.inert.insert(at);
                return None;
            }
            self.awaited = Some((at, looks + 1));
            self.waits += 1;
            // let it come; turn to face it
            return Some(Step::act("face", json!({"x": m.x, "y": m.y})));
        }
        None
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
        if self.skull {
            return format!("dive in the Skull Cavern to floor {}", self.target - 120);
        }
        format!("mine down to floor {}", self.target)
    }

    fn achieved(&self) -> Option<i64> {
        Some(self.floors + self.kills)
    }

    fn step(&mut self, ctx: &mut Ctx) -> Step {
        let w = ctx.world;
        let level = w.here.mine_level;
        // the hours of the trip start in the Mines: the walk there (across the valley, round a sleeping pet) is given back
        let now = crate::world::minutes_of(w.clock.time);
        let began = *self.began.get_or_insert(now);
        if level > 0 && !self.extended {
            self.extended = true;
            let back = (now - began).max(0);
            self.until = crate::world::time_of((crate::world::minutes_of(self.until) + back).min(crate::world::minutes_of(TRIP_LATEST)));
        }
        // fighting comes before waiting out a swing: monsters do not wait
        if level > 0 {
            if let Some(step) = self.fight(w) {
                return step;
            }
        }
        if let Some(wait) = busy(w) {
            return wait;
        }
        let health = w.player.health as f64 / w.player.max_health.max(1) as f64;
        let crowded = w.here.monsters.iter().any(|m| m.health > 0 && !self.inert.contains(&(m.x, m.y)) && distance(w.player.pos(), (m.x, m.y)) <= MEAL_ROOM);
        if health < HURT && !(crowded && health >= HURT / 2.0) {
            match w.food() {
                Some(food) => return Step::act("eat", json!({"slot": food.slot})),
                None => self.turn_back("hurt, with nothing to eat", w),
            }
        }
        // (a full backpack is no reason to turn back: what stacks is still picked up, and the way down is the point)
        if w.clock.time >= self.until {
            self.turn_back("out of time", w);
        } else if w.player.energy() < TIRED {
            self.turn_back("too tired", w);
        }
        if level != self.floor {
            // how the floor left went, for the log: where a hunt's hours go
            let now = crate::world::minutes_of(w.clock.time);
            if self.floor > 0 {
                crate::log_info!(crate::logging::Logger::new("sdvbot.mine"), "floor {}: {} min, {} stones, {} blows, {} lost walks, {} waits; on to {level}", self.floor, now - self.since, self.struck_stones, self.kills, self.lost_walks, self.waits);
            }
            self.since = now;
            self.struck_stones = 0;
            self.lost_walks = 0;
            self.waits = 0;
            self.floor = level;
            self.skip.clear();
            self.inert.clear();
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
            // the Skull Cavern: its door (the key unlocked it) leads to its first floor
            if self.skull {
                let (cave, door) = crate::tasks::quest::SKULL_DOOR;
                if w.player.location != cave {
                    return self.walk(ctx, GoTo::location(cave));
                }
                if distance(w.player.pos(), door) <= 1 {
                    return interact(door, w.items().find(|i| i.tool.is_some()).map(|i| i.slot));
                }
                return self.walk(ctx, GoTo::next_to(cave, door));
            }
            if w.player.location != "Mine" {
                return self.walk(ctx, GoTo::location("Mine"));
            }
            let grid = match ctx.here() {
                Ok(g) => g,
                Err(e) => return Step::Fail(e.0),
            };
            let floor = elevator_floor(w.player.deepest_mine, self.lift_to.unwrap_or(self.target));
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
        // a reward chest on floors 10, 20 ... (and the stardrop on 100): opened before anything else, the ladder and the
        // way out included
        if let Some(chest) = w.here.objects.iter().find(|o| o.kind == "chest" && !self.skip.contains(&(o.x, o.y))) {
            let at = (chest.x, chest.y);
            if distance(w.player.pos(), at) <= 1 {
                self.skip.insert(at);
                return interact(at, None);
            }
            return self.walk(ctx, GoTo::next_to(&here, at));
        }
        // quartz, crystals and mushrooms lying on the floor are picked up in passing
        if w.free_slots() > 0 {
            if let Some(find) = w.here.objects.iter().find(|o| o.kind == "forage" && !self.skip.contains(&(o.x, o.y)) && distance(w.player.pos(), (o.x, o.y)) <= FIND_REACH) {
                let at = (find.x, find.y);
                if distance(w.player.pos(), at) <= 1 {
                    self.skip.insert(at);
                    return interact(at, None);
                }
                return self.walk(ctx, GoTo::next_to(&here, at));
            }
        }
        let at_goal = level >= self.target && level % 5 == 0;
        // (the goal reached ends the trip: back at the entrance it is over, not begun again by the elevator)
        if at_goal {
            self.turn_back(&format!("reached floor {level}"), w);
        }
        let leaving = self.phase == Phase::Leave;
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
        let grid = match ctx.here() {
            Ok(g) => g,
            Err(e) => return Step::Fail(e.0),
        };
        let dist = Distances::new(&grid, w.player.pos(), &Avoid::none());
        let Some(pick) = w.tool(Tool::Pickaxe) else { return Step::Fail("no pickaxe".to_string()) };
        // the Skull Cavern's floors are wide and its ladders scarce: a staircase carried goes down at once
        if self.skull && self.floor_minutes(w) >= STAIRCASE_AFTER {
            if let Some(step) = self.staircase(w) {
                return step;
            }
        }
        if let Some(stone) = next_stone(w, &dist, self.want_ore, &self.skip) {
            let at = (stone.x, stone.y);
            if distance(w.player.pos(), at) == 1 {
                ctx.maps.touch(&here);
                self.struck_stones += 1;
                return use_tool(pick.slot, at);
            }
            return self.walk(ctx, GoTo::next_to(&here, at));
        }
        // nothing left to break and no ladder: a staircase in the Skull Cavern, a shaft if there is one, else leave
        if let Some(step) = self.staircase(w) {
            return step;
        }
        if let Some(shaft) = w.here.shafts.first().copied().filter(|_| health > 0.6) {
            if distance(w.player.pos(), shaft) <= 1 {
                return interact(shaft, None);
            }
            return self.walk(ctx, GoTo::next_to(&here, shaft));
        }
        self.turn_back("nothing to break and no way down", w);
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
    fn a_crab_in_its_shell_is_cracked_or_left() {
        let w = World::parse(&json!({"player": {"x": 5, "y": 5, "can_move": true}, "here": {"mine_level": 6, "monsters": [{"name": "Rock Crab", "x": 5, "y": 4, "health": 30}]},
            "inventory": [{"slot": 0, "id": "(W)0", "name": "Rusty Sword", "type": "weapon", "tool": "MeleeWeapon"}, {"slot": 1, "id": "(T)Pickaxe", "type": "tool", "tool": "Pickaxe"}]}));
        let mut task = Mining::new(2200, 10, false);
        let slots: Vec<Option<i64>> = (0..9).map(|_| task.fight(&w).map(|s| match s {
            Step::Act(a) => a.params["slot"].as_i64().unwrap(),
            _ => -1,
        })).collect();
        assert_eq!(slots, vec![Some(0), Some(0), Some(0), Some(0), Some(1), Some(1), Some(1), Some(1), None]);
        assert!(task.fight(&w).is_none(), "left alone from then on");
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
