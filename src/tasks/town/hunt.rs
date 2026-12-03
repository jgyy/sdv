//! A hunt through one place that is not the Mines: the mutant bug lair under the sewers, for the bug meat an order
//! off the board asks for by the hundred. (The Mines' floors of bugs gave a dozen pieces in four days; the lair holds
//! dozens of bugs and grubs every morning.) The nearest monster that can be walked up to is gone for and struck
//! until none is left, or the hour is up.

use std::collections::HashSet;

use crate::nav::{Avoid, Distances};
use crate::tasks::{busy, use_tool, Ctx, GoTo, Step, Task};
use crate::world::Pos;

/// The log of the hunt errands.
const LOG: crate::logging::Logger = crate::logging::Logger::new("sdvbot.hunt");

/// Looks with no monster in reach before the hunt is called off.
const IDLE: i64 = 15;
/// Health (share of the maximum) below which the hunt is left.
const HURT: f64 = 0.3;
/// Blows at one tile in the way before it is taken for unbreakable.
const TRIES: i64 = 6;
/// Pieces of food the quarry mine is not gone into, or stayed in, without.
const FOOD: i64 = 3;

/// A hunt through one place: the nearest monster that can be reached is struck until none is left or the hour is up.
pub struct Lair {
    /// the place hunted through
    place: String,
    /// the hour (hhmm) the hunt ends
    until: i64,
    /// the walk to the next monster
    goto: Option<GoTo>,
    /// monsters' tiles that could not be walked up to
    skip: HashSet<Pos>,
    /// looks with no monster in reach so far
    idle: i64,
    /// blows struck so far
    pub blows: i64,
    /// the one kind gone after (any, when none is named)
    only: Option<&'static str>,
    /// tiles in the way that would not break, the one being struck and how often, and how many blows went on them
    hard: HashSet<Pos>,
    /// the tile being struck and the blows struck at it
    trying: Option<(Pos, i64)>,
    /// stones in the way broken so far
    broken: i64,
}

impl Lair {
    /// A hunt through `place` until `until` (hhmm).
    pub fn new(place: &str, until: i64) -> Lair {
        Lair { place: place.to_string(), until, goto: None, skip: HashSet::new(), idle: 0, blows: 0, only: None, hard: HashSet::new(), trying: None, broken: 0 }
    }

    /// Go only after monsters of this kind.
    pub fn only(mut self, kind: &'static str) -> Lair {
        self.only = Some(kind);
        self
    }
}

impl Task for Lair {
    fn name(&self) -> String {
        format!("hunt through {}", self.place)
    }

    fn place(&self) -> Option<String> {
        Some(self.place.clone())
    }

    fn deadline(&self) -> Option<i64> {
        Some(self.until)
    }

    fn achieved(&self) -> Option<i64> {
        Some(self.blows)
    }

    fn stands_by(&self) -> bool {
        true
    }

    fn step(&mut self, ctx: &mut Ctx) -> Step {
        if let Some(wait) = busy(ctx.world) {
            return wait;
        }
        let w = ctx.world;
        let health = w.player.health as f64 / w.player.max_health.max(1) as f64;
        if w.clock.time >= self.until || health < HURT || w.free_slots() == 0 {
            crate::log_info!(LOG, "the hunt through {} is over at {}: {} blows struck (health {:.0}%)", self.place, w.clock.time, self.blows, health * 100.0);
            return Step::Done;
        }
        if w.player.location != self.place {
            let place = self.place.clone();
            return match self.goto.get_or_insert_with(|| GoTo::location(&place)).step(ctx) {
                Step::Done => {
                    self.goto = None;
                    Step::Wait(0.0)
                }
                other => other,
            };
        }
        let Some(blade) = w.weapon().map(|b| b.slot) else { return Step::Fail("no blade carried".to_string()) };
        let me = w.player.pos();
        let every: Vec<(Pos, bool)> = w.here.monsters.iter().filter(|m| m.health > 0 && !m.downed).map(|m| ((m.x, m.y), self.only.is_none_or(|n| m.name == n))).collect();
        // (the kind asked for is gone after; any kind at arm's length is struck)
        let alive: Vec<Pos> = every.iter().filter(|(p, wanted)| *wanted || (p.0 - me.0).abs().max((p.1 - me.1).abs()) <= 1).map(|(p, _)| *p).collect();
        // one within a blade's reach is struck where it stands
        if let Some(&at) = alive.iter().find(|p| (p.0 - me.0).abs().max((p.1 - me.1).abs()) <= 1) {
            self.goto = None;
            self.idle = 0;
            self.blows += 1;
            let toward = if at == me { (me.0, me.1 + 1) } else { at };
            return use_tool(blade, toward);
        }
        // a walk towards one, looked at again as it goes: they do not stand still
        if let Some(goto) = self.goto.as_mut() {
            match goto.step(ctx) {
                Step::Done => self.goto = None,
                Step::Fail(_) => {
                    if let crate::tasks::Target::Next(_, p) = &goto.target {
                        self.skip.insert(*p);
                    }
                    self.goto = None;
                }
                other => return other,
            }
        }
        let grid = match ctx.here() {
            Ok(g) => g,
            Err(e) => return Step::Fail(e.0),
        };
        let dist = Distances::new(&grid, me, &Avoid::none());
        let open: Vec<Pos> = alive.into_iter().filter(|p| !self.skip.contains(p)).collect();
        let near = dist.nearest_next_to(&open, |p| *p).map(|(&at, _)| at);
        // none can be walked up to: the stones between here and the nearest are broken, one at a time (the quarry
        // mine's skulls hang over a cave shut off from its ladder by a wall of stones)
        if near.is_none() {
            let mut far = open.clone();
            far.sort_by_key(|p| (p.0 - me.0).abs() + (p.1 - me.1).abs());
            for at in far.into_iter().take(3) {
                match crate::tasks::isle::volcano::way_through(&grid, me, at, &self.hard, false) {
                    Some(crate::tasks::isle::volcano::Way::Blocked(tile, stand, kind)) => {
                        if me != stand {
                            self.goto = Some(GoTo::tile(&self.place, stand));
                            return Step::Wait(0.0);
                        }
                        let tries = self.trying.filter(|(p, _)| *p == tile).map_or(0, |(_, n)| n);
                        let tool = match kind {
                            crate::world::map::Tile::Stone | crate::world::map::Tile::Clump => ctx.world.tool(crate::world::Tool::Pickaxe).map(|t| t.slot),
                            _ => Some(blade),
                        };
                        let most = if kind == crate::world::map::Tile::Clump { TRIES * 3 } else { TRIES };
                        let Some(tool) = tool.filter(|_| tries < most) else {
                            self.hard.insert(tile);
                            self.trying = None;
                            return Step::Wait(0.0);
                        };
                        self.trying = Some((tile, tries + 1));
                        self.idle = 0;
                        self.broken += 1;
                        ctx.maps.touch(&self.place);
                        return use_tool(tool, tile);
                    }
                    // (open all the way, and only too far for the look round: walked to)
                    Some(crate::tasks::isle::volcano::Way::Clear) => {
                        self.idle = 0;
                        self.goto = Some(GoTo::next_to(&self.place, at));
                        return Step::Wait(0.0);
                    }
                    None => {
                        self.skip.insert(at);
                    }
                }
            }
        }
        match near {
            Some(at) => {
                self.idle = 0;
                self.goto = Some(GoTo::next_to(&self.place, at));
                Step::Wait(0.0)
            }
            None => {
                self.idle += 1;
                self.skip.clear();
                // (none alive: over at once; some alive and out of reach: the flying ones come of themselves)
                let foes: Vec<String> = ctx.world.here.monsters.iter().filter(|m| m.health > 0 && self.only.is_none_or(|n| m.name == n)).map(|m| format!("{} {:?}", m.name, (m.x, m.y))).collect();
                if foes.is_empty() && self.idle > 2 || self.idle > IDLE {
                    crate::log_info!(
                        LOG,
                        "nothing left to hunt in {} from {:?}: {} blows struck, {} stones broken, {} tiles in reach, out of reach {:?}",
                        self.place,
                        me,
                        self.blows,
                        self.broken,
                        dist.reachable().count(),
                        foes
                    );
                    return Step::Done;
                }
                Step::Wait(0.2)
            }
        }
    }
}

/// The quarry's own mine (one floor, behind the quarry on the mountain): its haunted skulls drop, one kill in a
/// hundred or two, the prehistoric skull and the skeletal hand, the museum's last two things (`Bat.getExtraDropItems`:
/// a skull in seven rolls an extra drop, one such in eleven is a bone, a third of those the skull). The floor is
/// laid out and filled anew each time it is entered: in by the ladder in the Mines' east room, everything in it
/// hunted down, out by the way up, and in again, until the hour.
pub struct Quarry {
    /// the hour (hhmm) the hunt ends
    until: i64,
    /// the hunt on the floor in hand
    inner: Option<Lair>,
    /// the walk to the ladder
    goto: Option<GoTo>,
    /// whether the floor is being left
    leaving: bool,
    /// times the floor has been entered
    pub entries: i64,
    /// presses of the ladder so far
    presses: i64,
    /// visits in a row that found the floor empty
    empty: i64,
    /// blows struck on all the floors
    kills_at: i64,
}

/// The floor, and the ladder down to it in the Mines' east room (the game's own action tile).
pub const QUARRY_MINE: &str = "UndergroundMine77377";
/// The ladder down to the quarry mine, in the Mines' east room.
const QUARRY_LADDER: Pos = (67, 9);

impl Quarry {
    /// A quarry hunt until `until` (hhmm).
    pub fn new(until: i64) -> Quarry {
        Quarry { until, inner: None, goto: None, leaving: false, entries: 0, presses: 0, empty: 0, kills_at: 0 }
    }
}

impl Task for Quarry {
    fn name(&self) -> String {
        "hunt the quarry mine's skulls for the museum".to_string()
    }

    fn place(&self) -> Option<String> {
        Some("Mountain".to_string())
    }

    fn deadline(&self) -> Option<i64> {
        // (the way out and the count of the day's blows come after the hour)
        Some(self.until + 40)
    }

    fn achieved(&self) -> Option<i64> {
        Some(self.entries)
    }

    fn stands_by(&self) -> bool {
        true
    }

    fn step(&mut self, ctx: &mut Ctx) -> Step {
        if let Some(wait) = busy(ctx.world) {
            return wait;
        }
        let w = ctx.world;
        let inside = w.player.location == QUARRY_MINE;
        let health = w.player.health as f64 / w.player.max_health.max(1) as f64;
        let food = w.items().filter(|i| i.edibility > 30).map(|i| i.stack).sum::<i64>();
        let over = w.clock.time >= self.until || health < HURT || w.free_slots() == 0 || food < FOOD;
        if inside {
            // the hunt on this floor, to its end
            if over && !self.leaving {
                self.kills_at += self.inner.take().map_or(0, |l| l.blows);
                self.leaving = true;
                self.goto = None;
            }
            if !self.leaving {
                let until = self.until;
                match self.inner.get_or_insert_with(|| Lair::new(QUARRY_MINE, until).only("Haunted Skull")).step(ctx) {
                    Step::Done | Step::Fail(_) => {
                        // (a floor found empty twice running is the same floor still: it is laid out anew only
                        // once it has stood empty a while)
                        let blows = self.inner.as_ref().map_or(0, |l| l.blows);
                        self.empty = if blows == 0 { self.empty + 1 } else { 0 };
                        self.kills_at += blows;
                        self.inner = None;
                        self.leaving = true;
                        self.goto = None;
                    }
                    other => return other,
                }
            }
            // out at once (the way back to the ladder is the whole cave long, under the skulls that are left: the
            // farmer was struck down on it with the food gone)
            self.goto = None;
            return Step::act("leave_mine", serde_json::json!({}));
        }
        if self.leaving {
            self.goto = None;
        }
        self.leaving = false;
        self.inner = None;
        if over || self.empty >= 2 {
            crate::log_info!(
                LOG,
                "the quarry mine is left at {}: {} times in, {} blows struck (health {:.0}%, {} food, {} slots free, {} empty visits)",
                w.clock.time,
                self.entries,
                self.kills_at,
                health * 100.0,
                food,
                w.free_slots(),
                self.empty
            );
            return Step::Done;
        }
        if let Some(goto) = self.goto.as_mut() {
            match goto.step(ctx) {
                Step::Done => self.goto = None,
                Step::Fail(why) => return Step::Fail(why),
                other => return other,
            }
        }
        let me = w.player.pos();
        if w.player.location != "Mine" || (me.0 - QUARRY_LADDER.0).abs() + (me.1 - QUARRY_LADDER.1).abs() > 1 {
            self.goto = Some(GoTo::next_to("Mine", QUARRY_LADDER));
            return Step::Wait(0.0);
        }
        self.presses += 1;
        if self.presses > self.entries * 3 + 6 {
            return Step::Fail("the ladder into the quarry mine would not take the farmer down".to_string());
        }
        self.entries += i64::from(self.presses % 3 == 1);
        crate::tasks::interact(QUARRY_LADDER, None)
    }
}
