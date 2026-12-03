//! The Mines' soil turned over with the hoe, for what the game buries in it: one tile in fourteen of a floor's dirt
//! gives something (`MineShaft.checkForBuriedItem`), and one such find in sixteen is one of the museum's two strange
//! dolls. The green one's own hiding place in town gave it up once, and it was lost in the grass there: this is the
//! other way to it, some five hundred tiles of soil on average.
//!
//! The elevator to a shallow floor, every tile of its soil within reach hoed, out by the game's own way and down
//! again: a floor is laid out afresh each time it is entered.

use std::collections::HashSet;

use serde_json::json;

use crate::nav::{Avoid, Distances};
use crate::tasks::{busy, use_tool, Ctx, GoTo, Step, Task};
use crate::world::map::{distance, Tile};
use crate::world::{Pos, Tool};

/// The log of the soil errand.
const LOG: crate::logging::Logger = crate::logging::Logger::new("sdvbot.soil");

/// The elevator's stops gone to in turn (not the tens: a reward chest's room has no soil).
const FLOORS: [i64; 4] = [5, 15, 25, 35];
/// Strength (share of the maximum) below which the hoe is put up.
const TIRED: f64 = 0.1;
/// Stacks thrown out of a full pack in one afternoon, and the most such a stack may be worth.
const DROPS: i64 = 8;
/// The most gold a stack thrown out of a full pack may be worth.
const CHEAP: i64 = 600;
/// Blows at one tile before it is left.
const BLOWS: i64 = 2;

/// Hoe the Mines' soil floor after floor for what is buried in it.
pub struct Soil {
    /// the hour (hhmm) the hoeing ends
    until: i64,
    /// the walk in hand
    goto: Option<GoTo>,
    /// tiles hoed (or given up) on the floor stood on, and the floor
    done: HashSet<Pos>,
    /// the floor stood on
    on: String,
    /// the tile being hoed and the blows struck at it
    blows: (Pos, i64),
    /// floors turned over, and tiles hoed in all
    floors: i64,
    /// tiles hoed in all
    pub hoed: i64,
    /// whether the floor is being left
    leaving: bool,
    /// stacks thrown out to make room
    dropped: i64,
}

impl Soil {
    /// The errand until `until` (hhmm).
    pub fn new(until: i64) -> Soil {
        Soil { until, goto: None, done: HashSet::new(), on: String::new(), blows: ((0, 0), 0), floors: 0, hoed: 0, leaving: false, dropped: 0 }
    }
}

impl Task for Soil {
    fn name(&self) -> String {
        "turn over the Mines' soil for the museum".to_string()
    }

    fn place(&self) -> Option<String> {
        Some("Mine".to_string())
    }

    fn deadline(&self) -> Option<i64> {
        Some(self.until)
    }

    fn achieved(&self) -> Option<i64> {
        Some(self.hoed)
    }

    fn stands_by(&self) -> bool {
        true
    }

    fn step(&mut self, ctx: &mut Ctx) -> Step {
        if let Some(wait) = busy(ctx.world) {
            return wait;
        }
        if let Some(goto) = self.goto.as_mut() {
            match goto.step(ctx) {
                Step::Done => self.goto = None,
                Step::Fail(_) => {
                    if let crate::tasks::Target::Next(_, p) = &goto.target {
                        self.done.insert(*p);
                    }
                    self.goto = None;
                    return Step::Wait(0.0);
                }
                other => return other,
            }
        }
        let w = ctx.world;
        let here = w.player.location.clone();
        let below = here.starts_with("UndergroundMine");
        // (tired with the bought dish in the pack: eaten, and the hoe goes on. Seventy tiles were an afternoon's
        // strength, and the doll is one tile in five hundred)
        let tired = w.player.energy() < TIRED;
        if tired && !self.leaving && w.player.can_move && !w.player.using_tool {
            if let Some(dish) = w.items().find(|i| i.bare_id() == crate::plan::keep::RICH_DISH) {
                return Step::act("eat", json!({ "slot": dish.slot }));
            }
        }
        // (a pack filled by what the soil gives, clay and stone and ore: the cheapest stack carried makes way, a few
        // times over. Never a thing the museum lacks, a tool, a seed (the tub o' flowers' jazz seeds went this way
        // once), or what is worth more than a handful of gold)
        if w.free_slots() == 0 && !self.leaving && self.dropped < DROPS && w.player.can_move && !w.player.using_tool {
            let lacking = |i: &crate::world::Item| ctx.progress.museum.is_missing(&i.id);
            if let Some(cheap) = w
                .items()
                .filter(|i| i.kind == crate::world::ItemKind::Object && i.tool.is_none() && i.price > 0 && i.price * i.stack <= CHEAP && !lacking(i) && !i.is_seed())
                .min_by_key(|i| i.price * i.stack)
            {
                self.dropped += 1;
                crate::log_info!(LOG, "the pack is full: the {} x{} makes way", cheap.name, cheap.stack);
                return Step::act("trash", json!({"slots": [cheap.slot]}));
            }
        }
        let spent = w.clock.time >= self.until || tired || w.free_slots() == 0;
        if spent && !self.leaving {
            self.leaving = true;
            let why = if w.clock.time >= self.until {
                "the hour"
            } else if tired {
                "tired, with nothing to eat"
            } else {
                "the pack is full"
            };
            crate::log_info!(LOG, "the hoe is put up at {} ({why}): {} tiles of soil turned over on {} floors", w.clock.time, self.hoed, self.floors);
        }
        if !below {
            if self.leaving {
                return Step::Done;
            }
            if here != "Mine" {
                self.goto = Some(GoTo::location("Mine"));
                return Step::Wait(0.0);
            }
            let grid = match ctx.here() {
                Ok(g) => g,
                Err(e) => return Step::Fail(e.0),
            };
            let Some(lift) = grid.spot("elevator") else { return Step::Fail("the Mines show no elevator".to_string()) };
            if distance(w.player.pos(), lift) > 1 {
                self.goto = Some(GoTo::next_to("Mine", lift));
                return Step::Wait(0.0);
            }
            let stops: Vec<i64> = FLOORS.iter().copied().filter(|f| *f <= w.player.deepest_mine).collect();
            let Some(floor) = stops.get(self.floors as usize % stops.len().max(1)).copied() else { return Step::Fail("the elevator goes nowhere yet".to_string()) };
            return Step::act("elevator", json!({ "level": floor }));
        }
        // a new floor
        if self.on != here {
            self.on = here.clone();
            self.done.clear();
            self.floors += 1;
            ctx.maps.touch(&here);
        }
        // what comes at the farmer is struck (the upper floors' bugs and slimes fall to a blow)
        let me = w.player.pos();
        if let (Some(m), Some(blade)) = (w.here.monsters.iter().filter(|m| m.health > 0).find(|m| (m.x - me.0).abs().max((m.y - me.1).abs()) <= 1), w.weapon()) {
            let at = if (m.x, m.y) == me { (me.0, me.1 + 1) } else { (m.x, m.y) };
            return use_tool(blade.slot, at);
        }
        if self.leaving {
            return Step::act("leave_mine", json!({}));
        }
        let Some(hoe) = w.tool(Tool::Hoe).map(|t| t.slot) else { return Step::Fail("no hoe carried".to_string()) };
        let grid = match ctx.here() {
            Ok(g) => g,
            Err(e) => return Step::Fail(e.0),
        };
        // the floor's soil not yet turned: bare ground the hoe bites, with nothing on it
        let taken: HashSet<Pos> = w.here.objects.iter().map(|o| (o.x, o.y)).collect();
        let soil: Vec<Pos> = (0..grid.h)
            .flat_map(|y| (0..grid.w).map(move |x| (x, y)))
            .filter(|p| {
                grid.diggable(p.0, p.1) && matches!(grid.at(p.0, p.1), Tile::Soil | Tile::Floor | Tile::Walkable) && w.here.dirt_at(p.0, p.1).is_none() && !taken.contains(p) && !self.done.contains(p)
            })
            .collect();
        let dist = Distances::new(&grid, me, &Avoid::none());
        let Some((&at, _)) = dist.nearest_next_to(&soil, |p| *p) else {
            // nothing left to turn here: out, and down again to a floor laid out anew
            return Step::act("leave_mine", json!({}));
        };
        if distance(me, at) != 1 {
            self.goto = Some(GoTo::next_to(&here, at));
            return Step::Wait(0.0);
        }
        let blows = if self.blows.0 == at { self.blows.1 + 1 } else { 1 };
        self.blows = (at, blows);
        if blows >= BLOWS {
            self.done.insert(at);
        }
        self.hoed += i64::from(blows == 1);
        ctx.maps.touch(&here);
        use_tool(hoe, at)
    }
}
