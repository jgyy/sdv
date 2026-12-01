//! Gathering: picking up the wild items (forage) of a round of locations, and clearing the farm's debris and trees
//! for wood, stone, fiber and sap.

use std::collections::HashSet;

use crate::nav::{Avoid, Distances};
use crate::tasks::{busy, interact, use_tool, Ctx, GoTo, Step, Task};
use crate::world::map::{distance, Tile};
use crate::world::{Pos, Tool, World};

/// Pick up every forage item in each location of a round.
pub struct Forage {
    pub round: Vec<String>,
    pub until: i64,
    goto: Option<GoTo>,
    skip: HashSet<(String, Pos)>,
    pub picked: i64,
}

impl Forage {
    pub fn new(round: Vec<String>, until: i64) -> Forage {
        Forage { round, until, goto: None, skip: HashSet::new(), picked: 0 }
    }
}

impl Task for Forage {
    fn name(&self) -> String {
        format!("forage in {}", self.round.join(", "))
    }

    fn deadline(&self) -> Option<i64> {
        Some(self.until)
    }

    fn achieved(&self) -> Option<i64> {
        Some(self.picked)
    }

    fn step(&mut self, ctx: &mut Ctx) -> Step {
        if let Some(wait) = busy(ctx.world) {
            return wait;
        }
        if let Some(goto) = self.goto.as_mut() {
            match goto.step(ctx) {
                Step::Done => self.goto = None,
                Step::Fail(_) => {
                    if let crate::tasks::Target::Next(l, p) = &goto.target {
                        self.skip.insert((l.clone(), *p));
                    } else if !self.round.is_empty() {
                        self.round.remove(0);
                    }
                    self.goto = None;
                    return Step::Wait(0.0);
                }
                other => return other,
            }
        }
        let w = ctx.world;
        // the nearest place of the round comes next: a round begun at the Mines starts on the Mountain, not with an
        // hour's walk home to the place the list happens to begin with
        let here = w.player.location.clone();
        if self.round.first().is_some_and(|l| *l != here) {
            let nearest = if self.round.contains(&here) {
                Some(here)
            } else {
                self.round.iter().filter_map(|l| ctx.way_to(&crate::nav::travel::Goal::location(l)).ok().flatten().map(|way| (way.steps, l.clone()))).min().map(|(_, l)| l)
            };
            if let Some(l) = nearest {
                self.round.retain(|r| *r != l);
                self.round.insert(0, l);
            }
        }
        let Some(location) = self.round.first().cloned() else { return Step::Done };
        if w.free_slots() == 0 {
            return Step::Done;
        }
        if w.player.location != location {
            self.goto = Some(GoTo::location(&location));
            return Step::Wait(0.0);
        }
        let grid = match ctx.here() {
            Ok(g) => g,
            Err(e) => return Step::Fail(e.0),
        };
        let dist = Distances::new(&grid, w.player.pos(), &Avoid::none());
        let items: Vec<Pos> = finds(w).into_iter().filter(|p| !self.skip.contains(&(location.clone(), *p))).collect();
        let Some((&at, _)) = dist.nearest_next_to(&items, |p| *p) else {
            self.round.remove(0);
            return Step::Wait(0.0);
        };
        if distance(w.player.pos(), at) == 1 {
            self.picked += 1;
            self.skip.insert((location.clone(), at));
            ctx.maps.touch(&location);
            // a spot in the ground is dug up; everything else is picked
            return match w.tool(Tool::Hoe).filter(|_| w.here.spots.iter().any(|s| (s.x, s.y) == at && s.kind != "panning")) {
                Some(hoe) => use_tool(hoe.slot, at),
                None => interact(at, None),
            };
        }
        self.goto = Some(GoTo::next_to(&location, at));
        Step::Wait(0.0)
    }
}

/// One thing lying near the way (a leek by the path): walked up to and taken, in passing.
pub struct Grab {
    location: String,
    at: Pos,
    goto: Option<GoTo>,
    tried: bool,
}

impl Grab {
    pub fn new(location: &str, at: Pos) -> Grab {
        Grab { location: location.to_string(), at, goto: None, tried: false }
    }
}

impl Task for Grab {
    fn name(&self) -> String {
        "pick up what lies by the way".to_string()
    }

    fn step(&mut self, ctx: &mut Ctx) -> Step {
        if let Some(wait) = busy(ctx.world) {
            return wait;
        }
        let w = ctx.world;
        // (walked on into another place, taken already, or gone: back to what was being done)
        let there = wayside(w).iter().any(|(at, _)| *at == self.at);
        if w.player.location != self.location || !there || self.tried || w.free_slots() == 0 {
            return Step::Done;
        }
        if distance(w.player.pos(), self.at) == 1 {
            self.tried = true;
            ctx.maps.touch(&self.location);
            return interact(self.at, None);
        }
        match self.goto.get_or_insert_with(|| GoTo::next_to(&self.location, self.at)).step(ctx) {
            Step::Done => {
                self.goto = None;
                Step::Wait(0.0)
            }
            Step::Fail(_) => Step::Done,
            other => other,
        }
    }
}

/// What may be picked up in passing here: wild things lying about, and what grows wild and ripe (the spring onions
/// south of the forest): (where, what).
pub fn wayside(w: &World) -> Vec<(Pos, String)> {
    let lying = w.here.objects.iter().filter(|o| o.kind == "forage").map(|o| ((o.x, o.y), o.name.clone()));
    let wild = w.here.dirt.iter().filter(|d| !w.here.farm && d.crop.as_ref().is_some_and(|c| c.ready && !c.dead)).map(|d| ((d.x, d.y), "wild crop".to_string()));
    lying.chain(wild).collect()
}

/// What there is to gather here: wild items lying about, spring onions and the like grown wild, dig spots, and bushes
/// with berries.
fn finds(w: &World) -> Vec<Pos> {
    let lying = w.here.objects.iter().filter(|o| o.kind == "forage").map(|o| (o.x, o.y));
    let wild = w.here.dirt.iter().filter(|d| !w.here.farm && d.crop.as_ref().is_some_and(|c| c.ready && !c.dead)).map(|d| (d.x, d.y));
    let dig = w.here.spots.iter().filter(|s| s.kind != "panning" && w.tool(Tool::Hoe).is_some()).map(|s| (s.x, s.y));
    lying.chain(wild).chain(dig).chain(w.here.bushes.iter().copied()).collect()
}

/// Clear debris and fell trees on a location (the farm) until the deadline or the stamina reserve.
pub struct Lumber {
    pub location: String,
    pub until: i64,
    /// stamina share kept back
    pub reserve: f64,
    /// the wild woods still to cut once `location` has nothing left, last to first
    wild: Vec<String>,
    goto: Option<GoTo>,
    target: Option<(Pos, Tool)>,
    hits: i64,
    skip: HashSet<Pos>,
    pub swings: i64,
    /// wood is short and there is stone enough: only trees and twigs
    pub wood_only: bool,
    /// fiber is short: only weeds are cut, here and then in the wild woods
    pub fiber_only: bool,
    /// clearing the farm: debris first (logs and boulders too), trees last, and no wild woods after
    pub clean: bool,
    /// for hardwood: only the big stumps and logs, here alone
    pub hardwood_only: bool,
}

/// Game minutes a clearing elsewhere must have left before the walk there is started.
const LATEST_WALK: i64 = 90;

/// Steps a stump counts as nearer than it is.
const STUMP_PULL: i64 = 20;

/// Where wood is cut once the farm has no tree left to fell, in the order visited. A house upgrade needs 450 wood.
pub const WILD_WOODS: [&str; 3] = ["Forest", "Mountain", "Backwoods"];

impl Lumber {
    pub fn new(location: &str, until: i64, reserve: f64) -> Lumber {
        // the woods still to cut after this place: the wild ones other than it, last to first
        let wild = WILD_WOODS.iter().rev().filter(|s| **s != location).map(|s| s.to_string()).collect();
        Lumber { location: location.to_string(), until, reserve, wild, goto: None, target: None, hits: 0, skip: HashSet::new(), swings: 0, wood_only: false, fiber_only: false, clean: false, hardwood_only: false }
    }

    /// Only the big stumps and logs of one place (the Secret Woods' grow back every day), for their hardwood.
    pub fn hardwood(location: &str, until: i64, reserve: f64) -> Lumber {
        let mut cut = Lumber::new(location, until, reserve);
        cut.hardwood_only = true;
        cut.wild.clear();
        cut
    }

    /// Clear the farm's debris: weeds, stones, twigs, stumps, logs and boulders, nearest first, before any tree.
    pub fn clean(location: &str, until: i64, reserve: f64) -> Lumber {
        let mut cut = Lumber::new(location, until, reserve);
        cut.clean = true;
        cut.wild.clear();
        cut
    }

    /// Only weeds, for their fiber: the farm's, then the town's (weeds grow along its paths), then the wild woods'.
    pub fn fiber(location: &str, until: i64, reserve: f64) -> Lumber {
        let mut cut = Lumber::new(location, until, reserve);
        cut.fiber_only = true;
        if location != "Town" {
            cut.wild.push("Town".to_string());
        }
        cut
    }

    /// Nothing left to cut here: the next wild wood, if any.
    fn next_wood(&mut self) -> Step {
        match self.wild.pop() {
            Some(place) => {
                self.location = place;
                self.skip.clear();
                Step::Wait(0.0)
            }
            None => Step::Done,
        }
    }
}

impl Task for Lumber {
    fn place(&self) -> Option<String> {
        Some(self.location.clone())
    }

    fn name(&self) -> String {
        if self.clean {
            return format!("clear the debris off the {}", self.location);
        }
        if self.hardwood_only {
            return format!("cut hardwood in the {}", self.location);
        }
        format!("clear the {} for wood and stone", self.location)
    }

    fn deadline(&self) -> Option<i64> {
        Some(self.until)
    }

    fn achieved(&self) -> Option<i64> {
        Some(self.swings)
    }

    fn step(&mut self, ctx: &mut Ctx) -> Step {
        if let Some(wait) = busy(ctx.world) {
            return wait;
        }
        if let Some(goto) = self.goto.as_mut() {
            match goto.step(ctx) {
                Step::Done => self.goto = None,
                Step::Fail(why) => {
                    // a wood that cannot be got to is passed over for the next
                    if ctx.world.player.location != self.location {
                        self.goto = None;
                        return match self.next_wood() {
                            Step::Done => Step::Fail(why),
                            other => other,
                        };
                    }
                    if let Some((p, _)) = self.target.take() {
                        self.skip.insert(p);
                    }
                    self.goto = None;
                    return Step::Wait(0.0);
                }
                other => return other,
            }
        }
        let w = ctx.world;
        // (wood and stone stack: a full backpack still takes more of them)
        if w.player.energy() < self.reserve {
            return Step::Done;
        }
        if w.player.location != self.location {
            // too late to be worth the walk there: the time would all go on getting there
            let left = crate::world::minutes_of(self.until) - crate::world::minutes_of(w.clock.time);
            // (the farm is on the way home whatever happens: never too far to clear)
            if left < LATEST_WALK && self.swings == 0 && self.location != "Farm" {
                crate::log_info!(crate::logging::Logger::new("sdvbot"), "{}: only {left} minutes left, not worth the walk", self.location);
                return Step::Done;
            }
            self.goto = Some(GoTo::location(&self.location));
            return Step::Wait(0.0);
        }
        let grid = match ctx.here() {
            Ok(g) => g,
            Err(e) => return Step::Fail(e.0),
        };
        // the target in hand: keep hitting it while it stands
        if let Some((at, tool)) = self.target {
            let standing = matches!(grid.at(at.0, at.1), Tile::Tree | Tile::Weed | Tile::Stone | Tile::Twig | Tile::Clump) || w.here.trees.iter().any(|t| (t.x, t.y) == at);
            if standing && distance(w.player.pos(), at) == 1 && self.hits < 30 {
                if let Some(slot) = tool_slot(w, tool) {
                    self.hits += 1;
                    self.swings += 1;
                    ctx.maps.touch(&self.location);
                    return use_tool(slot, at);
                }
            }
            self.target = None;
            self.hits = 0;
        }
        let dist = Distances::new(&grid, w.player.pos(), &Avoid::none());
        // until the scarecrow is up, weeds (its fiber) come first
        let want_fiber = self.fiber_only || ctx.mem.recall("scarecrow").is_null();
        let mut best: Option<(i64, Pos, Tool)> = None;
        for y in 0..grid.h {
            for x in 0..grid.w {
                if self.skip.contains(&(x, y)) {
                    continue;
                }
                let tool = match grid.at(x, y) {
                    Tile::Tree if w.here.trees.iter().any(|t| t.x == x && t.y == y && t.kind == "tree" && t.stage >= 5 && !t.tapped) => Tool::Axe,
                    Tile::Twig => Tool::Axe,
                    Tile::Stone => Tool::Pickaxe,
                    // weeds are cut on the farm, and in the wild woods only for the scarecrow's fiber
                    Tile::Weed if self.location == "Farm" || want_fiber => Tool::Weapon,
                    _ => continue,
                };
                if self.hardwood_only || (self.wood_only && tool != Tool::Axe) || (self.fiber_only && tool != Tool::Weapon) || tool_slot(w, tool).is_none() {
                    continue;
                }
                if let Some(d) = dist.next_to((x, y)) {
                    // trees give the most wood per step walked
                    let favoured = (tool == Tool::Axe && grid.at(x, y) == Tile::Tree) || (tool == Tool::Weapon && want_fiber);
                    // (clearing the farm: the debris first, a tree only once none is in reach)
                    let cost = if self.clean { d + if grid.at(x, y) == Tile::Tree { 1000 } else { 0 } } else { d - if favoured { 8 } else { 0 } };
                    if best.is_none_or(|(c, _, _)| cost < c) {
                        best = Some((cost, (x, y), tool));
                    }
                }
            }
        }
        // the big stumps, once the axe breaks them: hardwood
        if !self.fiber_only && w.tool(Tool::Axe).is_some_and(|a| a.level >= 1) {
            for c in w.here.clumps.iter().filter(|c| c.kind == "stump" && !self.skip.contains(&(c.x, c.y))) {
                if let Some(d) = dist.next_to((c.x, c.y)) {
                    if best.is_none_or(|(b, _, _)| d - STUMP_PULL < b) {
                        best = Some((d - STUMP_PULL, (c.x, c.y), Tool::Axe));
                    }
                }
            }
        }
        // clearing the farm: the big logs (a steel axe) and boulders (a steel pickaxe) too; for hardwood, the logs
        if self.clean || self.hardwood_only {
            let axe = w.tool(Tool::Axe).is_some_and(|a| a.level >= 2);
            let pick = w.tool(Tool::Pickaxe).is_some_and(|a| a.level >= 2);
            for c in w.here.clumps.iter().filter(|c| !self.skip.contains(&(c.x, c.y))) {
                let tool = match c.kind.as_str() {
                    "log" if axe => Tool::Axe,
                    "boulder" | "rock" if pick && !self.hardwood_only => Tool::Pickaxe,
                    _ => continue,
                };
                if let Some(d) = dist.next_to((c.x, c.y)) {
                    if best.is_none_or(|(b, _, _)| d - STUMP_PULL < b) {
                        best = Some((d - STUMP_PULL, (c.x, c.y), tool));
                    }
                }
            }
        }
        let Some((_, at, tool)) = best else { return self.next_wood() };
        self.target = Some((at, tool));
        self.hits = 0;
        if distance(w.player.pos(), at) != 1 {
            self.goto = Some(GoTo::next_to(&self.location, at));
        }
        Step::Wait(0.0)
    }
}

/// The big log across the way into the Secret Woods (a steel axe breaks it), then a first look inside.
#[derive(Default)]
pub struct OpenWoods {
    goto: Option<GoTo>,
    hits: i64,
}

impl Task for OpenWoods {
    fn place(&self) -> Option<String> {
        Some("Forest".to_string())
    }

    fn name(&self) -> String {
        "open the Secret Woods".to_string()
    }

    fn step(&mut self, ctx: &mut Ctx) -> Step {
        if let Some(wait) = busy(ctx.world) {
            return wait;
        }
        if let Some(goto) = self.goto.as_mut() {
            match goto.step(ctx) {
                Step::Done => self.goto = None,
                other => return other,
            }
        }
        let w = ctx.world;
        if w.player.location == "Woods" {
            return Step::Done;
        }
        if w.player.location != "Forest" {
            self.goto = Some(GoTo::location("Forest"));
            return Step::Wait(0.0);
        }
        // the log stands at the western edge
        let Some(log) = w.here.clumps.iter().find(|c| c.kind == "log" && c.x < 8) else {
            self.goto = Some(GoTo::location("Woods"));
            return Step::Wait(0.0);
        };
        let at = (log.x + log.w - 1, log.y);
        if distance(w.player.pos(), at) != 1 {
            self.goto = Some(GoTo::next_to("Forest", at));
            return Step::Wait(0.0);
        }
        self.hits += 1;
        let Some(axe) = w.tool(Tool::Axe).filter(|a| a.level >= 2).map(|a| a.slot) else { return Step::Fail("no steel axe".to_string()) };
        if self.hits > 40 {
            return Step::Fail("the log does not give".to_string());
        }
        ctx.maps.touch("Forest");
        use_tool(axe, at)
    }
}

fn tool_slot(w: &crate::world::World, tool: Tool) -> Option<i64> {
    match tool {
        Tool::Weapon => crate::tasks::farm::scythe(w).map(|s| s.slot),
        other => w.tool(other).map(|t| t.slot),
    }
}
