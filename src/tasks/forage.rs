//! Gathering: picking up the wild items (forage) of a round of locations, and clearing the farm's debris and trees
//! for wood, stone, fiber and sap.

use std::collections::HashSet;

use crate::nav::{Avoid, Distances};
use crate::tasks::{busy, interact, use_tool, Ctx, GoTo, Step, Task};
use crate::world::map::{distance, Tile};
use crate::world::{Pos, Tool, World};

/// Pick up every forage item in each location of a round.
pub struct Forage {
    /// the locations of the round, in order
    pub round: Vec<String>,
    /// the game time (hhmm) to stop by
    pub until: i64,
    /// the walk to the next item
    goto: Option<GoTo>,
    /// items given up on, with their locations
    skip: HashSet<(String, Pos)>,
    /// items picked up
    pub picked: i64,
    /// the one thing the round is walked for: over once it is carried
    pub seek: Option<String>,
}

impl Forage {
    /// A round of foraging through these locations until a game time.
    pub fn new(round: Vec<String>, until: i64) -> Forage {
        Forage { round, until, goto: None, skip: HashSet::new(), picked: 0, seek: None }
    }

    /// A round walked for one thing: it ends when that is in the pack.
    pub fn seeking(mut self, id: &str) -> Forage {
        self.seek = Some(id.to_string());
        self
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
        if self.seek.as_ref().is_some_and(|id| ctx.world.count(id) > 0) {
            return Step::Done;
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
            // a spot in the ground is dug up (and the island's ginger, which grows wild and comes up only for the
            // hoe); everything else is picked
            let ginger = w.here.dirt.iter().any(|d| (d.x, d.y) == at && d.crop.as_ref().is_some_and(|c| c.harvest == GINGER));
            let spot = w.here.spots.iter().find(|s| (s.x, s.y) == at && s.kind != "panning").map(|s| s.kind.clone());
            // (said in the log: how many spots a place gives is what the museum's last two bones turn on)
            if let Some(kind) = &spot {
                crate::log_info!(crate::logging::Logger::new("sdvbot.forage"), "the hoe into a spot ({kind}) at {location} {at:?}");
            }
            return match w.tool(Tool::Hoe).filter(|_| ginger || spot.is_some()) {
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
    /// the location of the item
    location: String,
    /// the tile of the item
    at: Pos,
    /// the walk to the item
    goto: Option<GoTo>,
    /// the pick-up was tried
    tried: bool,
}

impl Grab {
    /// A grab of the item at this tile.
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

/// The island's ginger.
pub const GINGER: &str = "829";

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
    // (not under the greenhouse's glass: the taro left standing ripe there for Caroline's order was picked "on the
    // way" to the fruit trees, forty plants of it, and shipped a season before the order)
    let wild = w.here.dirt.iter().filter(|d| !w.here.farm && w.player.location != "Greenhouse" && d.crop.as_ref().is_some_and(|c| c.ready && !c.dead)).map(|d| (d.x, d.y));
    let dig = w.here.spots.iter().filter(|s| s.kind != "panning" && w.tool(Tool::Hoe).is_some()).map(|s| (s.x, s.y));
    // (and an oak off the farm with an acorn hanging in it, shaken: the mystic tree's seed is made of five, and none
    // was ever come by but from the farm's own felled oaks)
    // (and a palm with a coconut in it: on the island one shaken down in ten is a golden coconut, and the field office's
    // fossilized skull lies in those alone; the plain ones buy more of them of the island's trader, ten each)
    let palm = |t: &crate::world::TreeAt| t.species == "6" || t.species == "9";
    let oaks = w.here.trees.iter().filter(|t| !w.here.farm && t.kind == "tree" && t.seed && !t.tapped && (t.species == "1" || t.species == "2" || palm(t))).map(|t| (t.x, t.y));
    lying.chain(wild).chain(dig).chain(w.here.bushes.iter().copied()).chain(oaks).collect()
}

/// Clear debris and fell trees on a location (the farm) until the deadline or the stamina reserve.
pub struct Lumber {
    /// the location cleared
    pub location: String,
    /// the game time (hhmm) to stop by
    pub until: i64,
    /// stamina share kept back
    pub reserve: f64,
    /// the wild woods still to cut once `location` has nothing left, last to first
    wild: Vec<String>,
    /// the walk to the next thing to clear
    goto: Option<GoTo>,
    /// the thing being struck and the tool for it
    target: Option<(Pos, Tool)>,
    /// blows struck at it
    hits: i64,
    /// tiles given up on
    skip: HashSet<Pos>,
    /// tool swings made in all
    pub swings: i64,
    /// wood is short and there is stone enough: only trees and twigs
    pub wood_only: bool,
    /// fiber is short: only weeds are cut, here and then in the wild woods
    pub fiber_only: bool,
    /// clearing the farm: debris first (logs and boulders too), trees last, and no wild woods after
    pub clean: bool,
    /// for hardwood: only the big stumps and logs, here alone
    pub hardwood_only: bool,
    /// only grown trees of this one kind are felled (the oaks, for their acorns)
    pub species: Option<&'static str>,
    /// weeds beyond the look round that were walked towards
    far: HashSet<Pos>,
    /// the nearest of the farm's grass and trees, while it is weighed against the debris
    clean_pick: Option<(i64, Pos, Tool)>,
    /// where to stand for the swing at the grass chosen (the blade then takes the tiles beside it too)
    stand: Option<Pos>,
    /// the scythe was tried on a sprout and did nothing: sprouts are left to the axe
    blunt: bool,
}

/// Steps a swing of the scythe counts as dearer for each tile of its row of three that holds no grass.
const BARE_SWING: i64 = 3;

/// Blows one thing is given before it is left alone.
const MOST_HITS: i64 = 30;
/// Steps a half-grown tree (it drops no seed yet) counts as farther off than it is while the farm is cleared.
const YOUNG_LATER: i64 = 30;
/// Steps a tree's seed counts as farther off than it is.
const SEED_LAST: i64 = 60;

/// Game minutes a clearing elsewhere must have left before the walk there is started.
const LATEST_WALK: i64 = 90;

/// Steps a stump counts as nearer than it is.
const STUMP_PULL: i64 = 20;

/// Where wood is cut once the farm has no tree left to fell, in the order visited. A house upgrade needs 450 wood.
pub const WILD_WOODS: [&str; 3] = ["Forest", "Mountain", "Backwoods"];

impl Lumber {
    /// Clearing of a location until a time, keeping this share of stamina back.
    pub fn new(location: &str, until: i64, reserve: f64) -> Lumber {
        // the woods still to cut after this place: the wild ones other than it, last to first
        let wild = WILD_WOODS.iter().rev().filter(|s| **s != location).map(|s| s.to_string()).collect();
        Lumber {
            location: location.to_string(),
            until,
            reserve,
            wild,
            goto: None,
            target: None,
            hits: 0,
            skip: HashSet::new(),
            swings: 0,
            wood_only: false,
            fiber_only: false,
            clean: false,
            hardwood_only: false,
            species: None,
            far: HashSet::new(),
            clean_pick: None,
            stand: None,
            blunt: false,
        }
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

    /// Only the grown oaks of the wild woods, for the acorns they drop as they fall.
    pub fn oaks(location: &str, until: i64, reserve: f64) -> Lumber {
        let mut cut = Lumber::new(location, until, reserve);
        cut.species = Some("1");
        cut
    }

    /// Only the weeds of one place, and no other after it (the island's jungle: fiber, and the mummified frog).
    pub fn weeds(location: &str, until: i64, reserve: f64) -> Lumber {
        let mut cut = Lumber::new(location, until, reserve);
        cut.fiber_only = true;
        cut.wild.clear();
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

    /// (its hour is when the work stops, not a door that shuts: nothing to hurry to from elsewhere)
    fn start_by(&self) -> Option<i64> {
        None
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
        // (tired, the farm's clearing goes on with what costs no strength: the scythe's grass and weeds)
        let tired = w.player.energy() < self.reserve;
        if tired && !self.clean {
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
            let standing =
                matches!(grid.at(at.0, at.1), Tile::Tree | Tile::Weed | Tile::Stone | Tile::Twig | Tile::Clump) || w.here.trees.iter().any(|t| (t.x, t.y) == at) || w.here.grass.contains(&at);
            let free = tool == Tool::Weapon;
            // (a sprout the scythe's second swing leaves standing is not for the scythe)
            let sprout = free && w.here.trees.iter().any(|t| (t.x, t.y) == at);
            if sprout && standing && self.hits >= 2 {
                self.blunt = true;
                crate::log_info!(crate::logging::Logger::new("sdvbot"), "the scythe does not cut the sprout at {at:?}: sprouts are left to the axe");
            }
            if standing && distance(w.player.pos(), at) == 1 && self.hits < if sprout { 2 } else { MOST_HITS } && (free || !tired) {
                if let Some(slot) = tool_slot(w, tool) {
                    self.hits += 1;
                    self.swings += 1;
                    ctx.maps.touch(&self.location);
                    return use_tool(slot, at);
                }
            }
            // (what thirty blows do not break is left alone: a tool too weak for it, or nothing there to hit)
            if standing && self.hits >= MOST_HITS {
                self.skip.insert(at);
            }
            self.target = None;
            self.hits = 0;
        }
        let dist = Distances::new(&grid, w.player.pos(), &Avoid::none());
        // clearing the farm: the grass, and every wild tree whatever its age but the ones kept for the tappers
        if self.clean {
            let spared = crate::tasks::tapper::spared(&w.here.trees, grid.spot("house_door").unwrap_or((grid.w / 2, grid.h / 2)), &crate::tasks::tapper::kept(ctx.mem));
            let scythe = tool_slot(w, Tool::Weapon).is_some();
            let axe = !tired && tool_slot(w, Tool::Axe).is_some();
            // (a seed comes up for the pickaxe or the hoe as well: with the axe away at Clint's the day's new seeds
            // still go; a sprout is tried with the scythe, which costs no strength)
            let digger = [Tool::Axe, Tool::Pickaxe, Tool::Hoe].into_iter().find(|t| !tired && tool_slot(w, *t).is_some());
            let mut best: Option<(i64, Pos, Tool)> = None;
            let mut offer = |cost: i64, at: Pos, tool: Tool| {
                if best.is_none_or(|(c, _, _)| cost < c) {
                    best = Some((cost, at, tool));
                }
            };
            // (the scythe takes the tile struck and the two beside it: the swing is made from where that row holds
            // the most grass, a few steps on if need be. Struck from wherever was nearest, a swing cut 2.3 tiles)
            let grass: HashSet<Pos> = w.here.grass.iter().copied().collect();
            let mut stand: Option<(i64, Pos)> = None;
            // (only grass the map shows: a tuft under a sprinkler or a chest set down on it is in the list too, and no
            // blade reaches it. Thirty swings went on each of two such, of a morning's fifty-eight)
            for &(x, y) in w.here.grass.iter().filter(|at| scythe && !self.skip.contains(at) && grid.at(at.0, at.1) == Tile::Grass) {
                for (dx, dy) in [(0, 1), (0, -1), (1, 0), (-1, 0)] {
                    let from = (x - dx, y - dy);
                    let Some(d) = dist.to(from) else { continue };
                    let row = 1 + [(x + dy, y + dx), (x - dy, y - dx)].iter().filter(|p| grass.contains(p)).count() as i64;
                    let cost = d + (3 - row) * BARE_SWING;
                    if stand.is_none_or(|(c, _)| cost < c) {
                        stand = Some((cost, from));
                        offer(cost, (x, y), Tool::Weapon);
                    }
                }
            }
            self.stand = stand.map(|(_, from)| from);
            // (wild trees only: what the farmer planted, the fruit trees and the grove, is never cleared. Read as "the
            // trees by the house", six fruit trees went down with the weeds, and were not what was meant)
            for t in w.here.trees.iter().filter(|t| t.kind != "fruit" && !t.tapped && !self.skip.contains(&(t.x, t.y)) && !spared.contains(&(t.x, t.y))) {
                let with = match (t.kind.as_str(), t.stage) {
                    ("tree", 0) => digger,
                    ("tree", 1..=2) if scythe && !self.blunt => Some(Tool::Weapon),
                    _ => axe.then_some(Tool::Axe),
                };
                let Some(with) = with else { continue };
                if let Some(d) = dist.next_to((t.x, t.y)) {
                    // (everything in reach goes as the farmer comes to it, trees with the grass about them: a farm
                    // mown bare with every tree left standing was not what was asked for. A stump is finished before
                    // the next tree is begun; a grown tree counts a few steps farther off than a sprout, for its blows)
                    // (a seed is left for last: the grown trees drop a score of them a night, each costs a blow of a
                    // tool, and the ones that sprout fall to the scythe for nothing a few days on)
                    // (and the grown trees before the half-grown: only they drop seed, a score of it a night from two
                    // hundred and forty of them, more than a morning of the copper axe fells. A sprout the scythe takes
                    // costs nothing and goes as it is passed)
                    let rank = if t.kind == "stump" {
                        -2
                    } else if t.stage == 0 {
                        SEED_LAST
                    } else if t.stage >= 5 || with == Tool::Weapon {
                        0
                    } else {
                        YOUNG_LATER
                    };
                    offer(d + rank, (t.x, t.y), with);
                }
            }
            self.clean_pick = best;
        }
        // until the scarecrow is up, weeds (its fiber) come first
        let want_fiber = self.fiber_only || ctx.mem.recall("scarecrow").is_null();
        // (never the grove's or the sap row's trees: a mahogany grown and not yet tapped is felled for its wood)
        let kept = if w.here.farm { crate::tasks::tapper::kept(ctx.mem) } else { Vec::new() };
        let mut best: Option<(i64, Pos, Tool)> = None;
        for y in 0..grid.h {
            for x in 0..grid.w {
                if self.skip.contains(&(x, y)) || kept.contains(&(x, y)) {
                    continue;
                }
                let tool = match grid.at(x, y) {
                    // (clearing the farm, the trees are chosen above)
                    Tile::Tree if !self.clean && w.here.trees.iter().any(|t| t.x == x && t.y == y && t.kind == "tree" && t.stage >= 5 && !t.tapped && self.species.is_none_or(|s| t.species == s)) => {
                        Tool::Axe
                    }
                    _ if self.species.is_some() => continue,
                    Tile::Twig => Tool::Axe,
                    Tile::Stone => Tool::Pickaxe,
                    // weeds are cut on the farm, and in the wild woods only for the scarecrow's fiber
                    Tile::Weed if self.location == "Farm" || want_fiber => Tool::Weapon,
                    _ => continue,
                };
                if self.hardwood_only || (self.wood_only && tool != Tool::Axe) || (self.fiber_only && tool != Tool::Weapon) || tool_slot(w, tool).is_none() || (tired && tool != Tool::Weapon) {
                    continue;
                }
                if let Some(d) = dist.next_to((x, y)) {
                    // trees give the most wood per step walked
                    let favoured = (tool == Tool::Axe && grid.at(x, y) == Tile::Tree) || (tool == Tool::Weapon && want_fiber);
                    // (clearing the farm: the debris first, a tree only once none is in reach)
                    let cost = if self.clean { d } else { d - if favoured { 8 } else { 0 } };
                    if best.is_none_or(|(c, _, _)| cost < c) {
                        best = Some((cost, (x, y), tool));
                    }
                }
            }
        }
        if let Some(pick) = self.clean_pick.take() {
            if best.is_none_or(|(c, _, _)| pick.0 < c) {
                best = Some(pick);
            }
        }
        // the big stumps, once the axe breaks them: hardwood
        if !tired && !self.fiber_only && w.tool(Tool::Axe).is_some_and(|a| a.level >= 1) {
            for c in w.here.clumps.iter().filter(|c| c.kind == "stump") {
                if let Some((d, at)) = clump_side(c, &dist, &self.skip) {
                    if best.is_none_or(|(b, _, _)| d - STUMP_PULL < b) {
                        best = Some((d - STUMP_PULL, at, Tool::Axe));
                    }
                }
            }
        }
        // clearing the farm: the big logs (a steel axe) and boulders (a steel pickaxe) too; for hardwood, the logs
        if (self.clean || self.hardwood_only) && !tired {
            let axe = w.tool(Tool::Axe).is_some_and(|a| a.level >= 2);
            let pick = w.tool(Tool::Pickaxe).is_some_and(|a| a.level >= 2);
            for c in w.here.clumps.iter() {
                let tool = match c.kind.as_str() {
                    "log" if axe => Tool::Axe,
                    "boulder" | "rock" if pick && !self.hardwood_only => Tool::Pickaxe,
                    // (a fallen star gives only to a pickaxe of gold)
                    "meteorite" if !self.hardwood_only && w.tool(Tool::Pickaxe).is_some_and(|a| a.level >= 3) => Tool::Pickaxe,
                    _ => continue,
                };
                if let Some((d, at)) = clump_side(c, &dist, &self.skip) {
                    if best.is_none_or(|(b, _, _)| d - STUMP_PULL < b) {
                        best = Some((d - STUMP_PULL, at, tool));
                    }
                }
            }
        }
        let Some((_, at, tool)) = best else {
            // the farm with nothing left that can be cleared now: what still stands (a boulder waiting for a better
            // pickaxe, the tappers' trees, a corner shut in) is noted, so no block is planned for it
            if self.clean && !tired {
                let left = crate::plan::farm_junk(&grid);
                let level = |t: Tool| w.tool(t).map_or(-1, |i| i.level);
                let rest = crate::plan::FarmRest { left, axe: level(Tool::Axe), pick: level(Tool::Pickaxe), day: ctx.mem.day };
                ctx.mem.note_as(crate::plan::FARM_REST, &rest);
                ctx.mem.save();
                crate::log_info!(crate::logging::Logger::new("sdvbot"), "the farm is clear but for {left} that cannot be cleared now ({} given up)", self.skip.len());
            }
            // (the weeds of one place alone: the look round reaches some twenty tiles, and of the six hundred weeds
            // of the island's west only those by the way in were ever cut. The nearest left anywhere on the map is
            // walked to, once; a weed still not to be reached after that is passed over)
            if self.fiber_only && self.wild.is_empty() && !tired {
                let me = w.player.pos();
                // (only those in the farmer's own part of the map: the jungle's weeds behind its cliffs and streams
                // were walked for one by one, each found out of reach, twenty minutes on one tile)
                let areas = crate::nav::areas::Areas::new(&grid);
                let weed = (0..grid.h)
                    .flat_map(|y| (0..grid.w).map(move |x| (x, y)))
                    .filter(|p| grid.at(p.0, p.1) == Tile::Weed && !self.skip.contains(p) && areas.connects(me, *p))
                    .min_by_key(|p| distance(me, *p));
                if let Some(at) = weed {
                    if self.far.insert(at) {
                        self.goto = Some(GoTo::next_to(&self.location, at));
                    } else {
                        self.skip.insert(at);
                    }
                    return Step::Wait(0.0);
                }
            }
            return self.next_wood();
        };
        self.target = Some((at, tool));
        self.hits = 0;
        // (grass is struck from the tile its row was counted from; anything else from whichever side is nearest)
        match self.stand.take().filter(|_| self.clean && tool == Tool::Weapon && w.here.grass.contains(&at)) {
            Some(from) if from != w.player.pos() => self.goto = Some(GoTo::tile(&self.location, from)),
            Some(_) => {}
            None if distance(w.player.pos(), at) != 1 => self.goto = Some(GoTo::next_to(&self.location, at)),
            None => {}
        }
        Step::Wait(0.0)
    }
}

/// The big log across the way into the Secret Woods (a steel axe breaks it), then a first look inside.
#[derive(Default)]
pub struct OpenWoods {
    /// the walk to the log
    goto: Option<GoTo>,
    /// blows struck at the log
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

/// The tile of a big stump, log or boulder to strike, and the steps to stand beside it: whichever of its tiles is
/// nearest to get next to. (Come at by its top left corner alone, the last five stumps, each with a tree or the
/// farm's edge on that side, were never reached.)
fn clump_side(c: &crate::world::Clump, dist: &Distances, skip: &HashSet<Pos>) -> Option<(i64, Pos)> {
    (0..c.w).flat_map(|dx| (0..c.h).map(move |dy| (c.x + dx, c.y + dy))).filter(|p| !skip.contains(p)).filter_map(|p| dist.next_to(p).map(|d| (d, p))).min()
}

/// The inventory slot of the tool the work uses (the scythe for the weapon), if one is carried.
fn tool_slot(w: &crate::world::World, tool: Tool) -> Option<i64> {
    match tool {
        Tool::Weapon => crate::tasks::farm::scythe(w).map(|s| s.slot),
        other => w.tool(other).map(|t| t.slot),
    }
}

/// Swings at one mossy tree before it is left alone (a swing that reaches it takes the moss at once).
const MOSS_SWINGS: i64 = 3;

/// Take the moss off the grown trees of a round of places with the scythe: a swing of a blade beside a mossy tree
/// takes one or two (the statue of blessings asks for 333 of it, and nothing else gathered any).
pub struct Moss {
    /// the places still to go round, last first
    round: Vec<String>,
    /// the game time (hhmm) to stop by
    until: i64,
    /// the walk under way
    goto: Option<GoTo>,
    /// the tree being scraped, and the swings at it so far
    target: Option<(Pos, i64)>,
    /// trees given up on in this place
    skip: HashSet<Pos>,
    /// swings made in all
    swings: i64,
}

impl Moss {
    /// A round of these places (in this order) until a game time.
    pub fn new(places: &[&str], until: i64) -> Moss {
        Moss { round: places.iter().rev().map(|p| p.to_string()).collect(), until, goto: None, target: None, skip: HashSet::new(), swings: 0 }
    }

    /// This place done: on to the next of the round.
    fn next_place(&mut self) -> Step {
        self.round.pop();
        self.skip.clear();
        self.target = None;
        if self.round.is_empty() {
            Step::Done
        } else {
            Step::Wait(0.0)
        }
    }
}

impl Task for Moss {
    fn name(&self) -> String {
        "scrape the moss off the woods' trees".to_string()
    }

    fn place(&self) -> Option<String> {
        self.round.last().cloned()
    }

    fn deadline(&self) -> Option<i64> {
        Some(self.until)
    }

    /// (its hour is when the work stops, not a door that shuts)
    fn start_by(&self) -> Option<i64> {
        None
    }

    fn achieved(&self) -> Option<i64> {
        Some(self.swings)
    }

    fn step(&mut self, ctx: &mut Ctx) -> Step {
        if let Some(wait) = busy(ctx.world) {
            return wait;
        }
        if ctx.world.clock.time >= self.until {
            return Step::Done;
        }
        if let Some(goto) = self.goto.as_mut() {
            match goto.step(ctx) {
                Step::Done => self.goto = None,
                Step::Fail(_) if self.round.last().is_none_or(|p| *p != ctx.world.player.location) => {
                    self.goto = None;
                    return self.next_place();
                }
                Step::Fail(_) => {
                    self.goto = None;
                    if let Some((at, _)) = self.target.take() {
                        self.skip.insert(at);
                    }
                    return Step::Wait(0.0);
                }
                other => return other,
            }
        }
        let Some(place) = self.round.last().cloned() else { return Step::Done };
        let w = ctx.world;
        let Some(scythe) = tool_slot(w, Tool::Weapon) else { return Step::Fail("no scythe to scrape the moss with".to_string()) };
        if w.player.location != place {
            self.goto = Some(GoTo::location(&place));
            return Step::Wait(0.0);
        }
        // the tree in hand: struck from beside it until its moss is gone
        if let Some((at, n)) = self.target {
            let mossy = w.here.trees.iter().any(|t| (t.x, t.y) == at && t.moss);
            if mossy && n < MOSS_SWINGS && distance(w.player.pos(), at) == 1 {
                self.target = Some((at, n + 1));
                self.swings += 1;
                return use_tool(scythe, at);
            }
            if mossy {
                self.skip.insert(at);
            }
            self.target = None;
        }
        let grid = match ctx.here() {
            Ok(g) => g,
            Err(e) => return Step::Fail(e.0),
        };
        let dist = Distances::new(&grid, w.player.pos(), &Avoid::none());
        let mossy = w.here.trees.iter().filter(|t| t.kind == "tree" && t.moss && t.stage >= 5 && !self.skip.contains(&(t.x, t.y)));
        let Some((tree, _)) = dist.nearest_next_to(mossy, |t| (t.x, t.y)) else { return self.next_place() };
        let at = (tree.x, tree.y);
        self.target = Some((at, 0));
        if distance(w.player.pos(), at) == 1 {
            return Step::Wait(0.0);
        }
        self.goto = Some(GoTo::next_to(&place, at));
        Step::Wait(0.0)
    }
}
