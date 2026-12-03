//! Tappers: set on a grown oak, maple or pine, one of each, they give oak resin, maple syrup and pine tar (three things
//! for the shipping collection, and what several recipes are made of). The machines' round collects them.

use serde_json::json;

use crate::nav::{Avoid, Distances};
use crate::tasks::{busy, place, Ctx, GoTo, Step, Task};
use crate::world::map::distance;
use crate::world::{Pos, TreeAt};

/// The tapper's item id.
pub const TAPPER: &str = "(BC)105";
/// Where the bot remembers the tappers it set: a list of tree species.
pub const KEY: &str = "tappers";
/// The game's numbers for oak, maple and pine.
/// (And the mystic tree, 13, grown of the seed the mastery of foraging teaches: its syrup is the bin's, and the
/// treasure totem's.)
pub const SPECIES: [&str; 4] = ["1", "2", "3", "13"];
/// The mystic tree's seed, and how far down the grove's row from its first tree it is set.
pub const MYSTIC_SEED: &str = "MysticTreeSeed";
/// How many tiles down the grove's row from its first tree the mystic seed is set.
pub const MYSTIC_OFF: i64 = 4;

/// Species already tapped, as remembered.
pub fn tapped(mem: &crate::tasks::Memory) -> Vec<String> {
    mem.recall(KEY).as_array().map(|a| a.iter().filter_map(|s| s.as_str().map(str::to_string)).collect()).unwrap_or_default()
}

/// The sap row: mahogany trees along a wall of the farm beside the grove, tapped for sap (five to ten a day each: a
/// felled tree gives one or two, and nothing else gives any) while the statue of blessings waits for its 999.
/// Remembered once laid out.
pub const SAP_ROW: &str = "sap_row";
/// The mahogany's species.
pub const MAHOGANY: &str = "8";
/// The mahogany's seed.
pub const MAHOGANY_SEED: &str = "(O)292";
/// Mahogany trees in the sap row.
pub const SAP_TREES: usize = 3;
/// Where the bot remembers which sap row trees have been fed (and so planted).
pub const SAP_FED: &str = "sap_fed";
/// Where the bot remembers which sap row trees bear a tapper.
pub const SAP_TAPPED: &str = "sap_tapped";

/// The sap row's tiles whose tree is remembered as tapped, read off the farm when it is in view (a tree gone, or its
/// tapper, is forgotten; one tapped before this was remembered is noted).
pub fn sap_tapped(world: &crate::world::World, mem: &mut crate::tasks::Memory) -> Vec<Pos> {
    let done = crate::tasks::plot::from_json(mem.recall(SAP_TAPPED));
    if world.player.location != "Farm" || !world.here.farm {
        return done;
    }
    let seen: Vec<Pos> = sap_row(mem).into_iter().filter(|p| world.here.trees.iter().any(|t| (t.x, t.y) == *p && t.tapped)).collect();
    if seen != done {
        mem.note(SAP_TAPPED, crate::tasks::plot::to_json(&seen));
    }
    seen
}

/// The sap row's tiles, as remembered.
pub fn sap_row(mem: &crate::tasks::Memory) -> Vec<Pos> {
    crate::tasks::plot::from_json(mem.recall(SAP_ROW))
}

/// The tiles whose trees no clearing fells: the grove's and the sap row's.
pub fn kept(mem: &crate::tasks::Memory) -> Vec<Pos> {
    grove(mem).into_iter().chain(sap_row(mem)).collect()
}

/// Forget the tappers whose trees are gone, by the farm in view: a species is tapped only while a tapped tree of it
/// stands. (Remembered as tapped, the felled oak, maple and mystic tree were never set again: with no oak resin the
/// second keg was never made, and every keg and jar after it waited on that one for years.)
pub fn forget_lost(world: &crate::world::World, mem: &mut crate::tasks::Memory) {
    if world.player.location != "Farm" || !world.here.farm {
        return;
    }
    let had = tapped(mem);
    let kept: Vec<String> = had.iter().filter(|s| world.here.trees.iter().any(|t| t.tapped && t.species == **s)).cloned().collect();
    if kept.len() < had.len() {
        crate::log_info!(crate::logging::Logger::new("sdvbot.plan"), "the tappers on {:?} are gone: to be set again", had.iter().filter(|s| !kept.contains(s)).collect::<Vec<_>>());
        mem.note(KEY, json!(kept));
    }
}

/// The grove: three tiles of bare soil against a wall of the farm, away from the field, where the tappers' trees
/// stand (remembered once laid out). Everywhere else on the farm a wild tree is felled whatever its age, tapped or
/// not: a grown tree drops seed all round it every night, and the three that bore the tappers stood in the middle of
/// the crops, which is where their seedlings kept coming up.
pub const GROVE: &str = "grove";
/// The day the grove was last planted, and the days a fed seed takes before it bears a tapper.
pub const GROVE_SOWN: &str = "grove_sown";
/// Days a fed seed takes before it bears a tree a tapper can be set on.
pub const GROVE_DAYS: i64 = 6;
/// Noted once no tapped tree stands off the grove.
pub const GROVE_MOVED: &str = "grove_moved";
/// Each kind's seed (oak, maple, pine), and the feed that has a seed grown in five days.
pub const SEEDS: [(&str, &str); 3] = [("1", "(O)309"), ("2", "(O)310"), ("3", "(O)311")];
/// The tree feed's item id, which has a seed grown in five days.
pub const TREE_FEED: &str = "(O)805";
/// Where the bot remembers which grove trees have been fed.
const GROVE_FED: &str = "grove_fed";

/// The grove's tiles, as remembered.
pub fn grove(mem: &crate::tasks::Memory) -> Vec<Pos> {
    crate::tasks::plot::from_json(mem.recall(GROVE))
}

/// Lay the grove out, once: three tiles of bare soil with a wall on their west side and open ground on their east,
/// three apart, the nearest such to `near` that are off `taken` (the field and what stands on the farm).
pub fn lay_grove(mem: &mut crate::tasks::Memory, farm: &crate::world::Grid, near: Pos, taken: &std::collections::HashSet<Pos>) -> Vec<Pos> {
    let had = grove(mem);
    if had.len() >= SPECIES.len() {
        return had;
    }
    let chosen = lay_row(farm, near, taken, SPECIES.len());
    if !chosen.is_empty() {
        mem.note(GROVE, crate::tasks::plot::to_json(&chosen));
        crate::log_info!(crate::logging::Logger::new("sdvbot.plan"), "the tappers' grove is laid out at {chosen:?}: the trees among the crops go, and every other tree on the farm as it comes up");
    }
    chosen
}

/// Lay the sap row out, once, as the grove was: off `taken` and two tiles clear of the grove's trees and the mystic
/// tree (a tree beside another grows no further than a bush).
pub fn lay_sap_row(mem: &mut crate::tasks::Memory, farm: &crate::world::Grid, near: Pos, taken: &std::collections::HashSet<Pos>) -> Vec<Pos> {
    let had = sap_row(mem);
    if had.len() >= SAP_TREES {
        return had;
    }
    let mut off = taken.clone();
    for p in grove(mem).into_iter().chain(mem.recall_tile("mystic_at")) {
        for dx in -2..=2 {
            for dy in -2..=2 {
                off.insert((p.0 + dx, p.1 + dy));
            }
        }
    }
    let chosen = lay_row(farm, near, &off, SAP_TREES);
    if !chosen.is_empty() {
        mem.note(SAP_ROW, crate::tasks::plot::to_json(&chosen));
        crate::log_info!(crate::logging::Logger::new("sdvbot.plan"), "the sap row (mahogany, for the statue of blessings) is laid out at {chosen:?}");
    }
    chosen
}

/// `n` tiles of bare soil with a wall on their west side and open ground on their east, three apart and within twelve
/// of each other, the farthest such from `near` that are off `taken` (none when there are not `n`).
fn lay_row(farm: &crate::world::Grid, near: Pos, taken: &std::collections::HashSet<Pos>, n: usize) -> Vec<Pos> {
    use crate::world::map::Tile;
    let soil = |x: i64, y: i64| farm.diggable(x, y) && farm.at(x, y) == Tile::Soil && !taken.contains(&(x, y));
    let mut found: Vec<Pos> = Vec::new();
    for y in 2..farm.h - 2 {
        for x in 2..farm.w - 2 {
            if soil(x, y) && farm.at(x - 1, y) == Tile::Wall && soil(x + 1, y) && soil(x, y - 1) && soil(x, y + 1) {
                found.push((x, y));
            }
        }
    }
    // (far from the field, so that what they seed comes up where nothing is sown: the farthest first)
    found.sort_by_key(|p| (-distance(*p, near), p.1, p.0));
    let mut chosen: Vec<Pos> = Vec::new();
    for p in found {
        if chosen.iter().all(|c| (c.0 - p.0).abs().max((c.1 - p.1).abs()) >= 3 && distance(*c, p) <= 12) || chosen.is_empty() {
            chosen.push(p);
        }
        if chosen.len() == n {
            return chosen;
        }
    }
    Vec::new()
}

/// May a tapper be set yet? (With a grove planted, not before its seeds have had the days to grow.)
pub fn ready(mem: &crate::tasks::Memory, day: i64) -> bool {
    grove(mem).is_empty() || mem.recall(GROVE_SOWN).as_i64().is_some_and(|sown| day - sown >= GROVE_DAYS)
}

/// Plant the grove: a seed of each kind not yet standing there, set in a free grove tile, and a dose of tree feed on
/// every one not yet grown.
#[derive(Default)]
pub struct PlantGrove {
    /// the walk to the grove, while it lasts
    goto: Option<GoTo>,
    /// tries at each grove tile
    tries: std::collections::HashMap<Pos, i64>,
    /// seeds set so far
    planted: i64,
}

impl Task for PlantGrove {
    fn name(&self) -> String {
        "plant the tappers' grove".to_string()
    }

    fn place(&self) -> Option<String> {
        Some("Farm".to_string())
    }

    fn step(&mut self, ctx: &mut Ctx) -> Step {
        if let Some(wait) = busy(ctx.world) {
            return wait;
        }
        if let Some(goto) = self.goto.as_mut() {
            match goto.step(ctx) {
                Step::Done => self.goto = None,
                Step::Fail(_) => self.goto = None,
                other => return other,
            }
        }
        let w = ctx.world;
        if w.player.location != "Farm" {
            self.goto = Some(GoTo::location("Farm"));
            return Step::Wait(0.0);
        }
        let tiles = grove(ctx.mem);
        let tree_at = |p: &Pos| w.here.trees.iter().find(|t| (t.x, t.y) == *p && t.kind != "fruit");
        // a seed of each kind that has no tree in the grove yet, into the first free tile
        // (a stump is no tree of its kind: the felled pine's stump stood for the pine for years, and no seed of it was
        // set again)
        for (species, seed) in SEEDS {
            if tiles.iter().filter_map(tree_at).any(|t| t.species == species && t.kind == "tree") {
                continue;
            }
            let Some(slot) = w.slot_of(seed) else { continue };
            let Some(at) = tiles.iter().copied().find(|p| tree_at(p).is_none() && self.tries.get(p).copied().unwrap_or(0) < 3) else { break };
            if distance(w.player.pos(), at) != 1 {
                self.goto = Some(GoTo::next_to("Farm", at));
                return Step::Wait(0.0);
            }
            *self.tries.entry(at).or_insert(0) += 1;
            self.planted += 1;
            ctx.maps.touch("Farm");
            return place(slot, at);
        }
        // feed for every grove tree not yet grown, once each
        let mut fed = crate::tasks::plot::from_json(ctx.mem.recall(GROVE_FED));
        fed.retain(|p| tree_at(p).is_some());
        if let Some(slot) = w.slot_of(TREE_FEED) {
            if let Some(at) = tiles.iter().copied().find(|p| tree_at(p).is_some_and(|t| t.stage < 5) && !fed.contains(p)) {
                if distance(w.player.pos(), at) != 1 {
                    self.goto = Some(GoTo::next_to("Farm", at));
                    return Step::Wait(0.0);
                }
                fed.push(at);
                ctx.mem.note(GROVE_FED, crate::tasks::plot::to_json(&fed));
                return place(slot, at);
            }
        }
        let standing = tiles.iter().filter(|p| tree_at(p).is_some()).count();
        crate::log_info!(crate::logging::Logger::new("sdvbot.plan"), "the tappers' grove: {standing} of {} trees stand, {} seeds set today", tiles.len(), self.planted);
        if standing > 0 {
            ctx.mem.note(GROVE_SOWN, json!(w.clock.days_played));
            ctx.mem.save();
        }
        Step::Done
    }
}

/// Fell the tapped trees that stand off the grove (among the crops): the axe's first blow knocks the tapper off, the
/// rest bring the tree and its stump down. The tappers are kept for the grove's trees.
#[derive(Default)]
pub struct FellTapped {
    /// the walk to the tree, while it lasts
    goto: Option<GoTo>,
    /// the tree being felled
    target: Option<Pos>,
    /// blows given to the tree in hand
    blows: i64,
    /// trees felled so far
    felled: i64,
    /// the tree in hand has had its tapper emptied
    emptied: bool,
}

/// Blows one tree and its stump are given at most.
const FELL_BLOWS: i64 = 40;

impl Task for FellTapped {
    fn name(&self) -> String {
        "fell the trees among the crops".to_string()
    }

    fn place(&self) -> Option<String> {
        Some("Farm".to_string())
    }

    fn step(&mut self, ctx: &mut Ctx) -> Step {
        if let Some(wait) = busy(ctx.world) {
            return wait;
        }
        if let Some(goto) = self.goto.as_mut() {
            match goto.step(ctx) {
                Step::Done => self.goto = None,
                Step::Fail(_) => {
                    self.goto = None;
                    self.target = None;
                }
                other => return other,
            }
        }
        let w = ctx.world;
        if w.player.location != "Farm" {
            self.goto = Some(GoTo::location("Farm"));
            return Step::Wait(0.0);
        }
        let tiles = kept(ctx.mem);
        let Some(axe) = w.tool(crate::world::Tool::Axe).map(|t| t.slot) else { return Step::Fail("no axe carried".to_string()) };
        // the tree in hand while anything of it stands; else the nearest tapped one off the grove
        if self.target.is_some_and(|at| !w.here.trees.iter().any(|t| (t.x, t.y) == at)) {
            self.felled += 1;
            self.target = None;
            self.blows = 0;
        }
        if self.target.is_none() {
            let me = w.player.pos();
            self.target = w.here.trees.iter().filter(|t| t.kind == "tree" && t.tapped && !tiles.contains(&(t.x, t.y))).map(|t| (t.x, t.y)).min_by_key(|p| distance(me, *p));
        }
        let Some(at) = self.target else {
            // none left: the tappers that came off wait for the grove, and the species count begins again
            let still: Vec<String> = w.here.trees.iter().filter(|t| t.tapped).map(|t| t.species.clone()).collect();
            ctx.mem.note(KEY, json!(still));
            ctx.mem.note(GROVE_MOVED, json!(w.clock.days_played));
            ctx.mem.save();
            crate::log_info!(crate::logging::Logger::new("sdvbot.plan"), "{} tapped trees felled among the crops; {} tappers carried", self.felled, w.count(TAPPER));
            return Step::Done;
        };
        if distance(w.player.pos(), at) != 1 {
            self.goto = Some(GoTo::next_to("Farm", at));
            return Step::Wait(0.0);
        }
        // (what the tree has to give is taken first: a tapper knocked off with its syrup ready loses the syrup)
        if self.blows == 0 && !self.emptied && w.here.objects.iter().any(|o| (o.x, o.y) == at && o.ready) {
            self.emptied = true;
            return crate::tasks::interact(at, None);
        }
        self.emptied = false;
        self.blows += 1;
        if self.blows > FELL_BLOWS || w.player.energy() < 0.05 {
            return Step::Fail(format!("the tree at {at:?} still stands after {} blows", self.blows - 1));
        }
        ctx.maps.touch("Farm");
        crate::tasks::use_tool(axe, at)
    }
}

/// The grown trees of a species that has no tapper yet.
pub fn candidates(trees: &[TreeAt]) -> Vec<&TreeAt> {
    let done: Vec<&str> = trees.iter().filter(|t| t.tapped).map(|t| t.species.as_str()).collect();
    trees.iter().filter(|t| t.kind == "tree" && t.stage >= 5 && !t.tapped && SPECIES.contains(&t.species.as_str()) && !done.contains(&t.species.as_str())).collect()
}

/// The trees kept standing when the farm is cleared: for each species with no tapper yet, the most grown one, nearest
/// to `near` (the house).
pub fn spared(trees: &[TreeAt], near: Pos, grove: &[Pos]) -> Vec<Pos> {
    // (with a grove laid out, its trees and no others)
    // (and a mystic tree wherever it stands: its seed is made, of twenty other seeds, and the one set between the
    // grove's trees was felled as a sapling with the farm's wild ones)
    if !grove.is_empty() {
        return trees.iter().filter(|t| grove.contains(&(t.x, t.y)) || t.species == "13").map(|t| (t.x, t.y)).collect();
    }
    let done: Vec<&str> = trees.iter().filter(|t| t.tapped).map(|t| t.species.as_str()).collect();
    SPECIES
        .iter()
        .filter(|s| !done.contains(*s))
        .filter_map(|s| trees.iter().filter(|t| t.kind == "tree" && !t.tapped && t.species == *s).max_by_key(|t| (t.stage.min(5), -distance((t.x, t.y), near))))
        .map(|t| (t.x, t.y))
        .collect()
}

/// Put the tapper carried on a farm tree.
#[derive(Default)]
pub struct SetTapper {
    /// the walk to the tree, while it lasts
    goto: Option<GoTo>,
    /// the tree the tapper is set on: its tile and species
    target: Option<(Pos, String)>,
    /// tries at setting the tapper
    tries: i64,
    /// on a grown mahogany of the sap row (any number of them), not on one tree of each of the grove's kinds
    sap: bool,
}

impl SetTapper {
    /// Put the tapper carried on the nearest tree that qualifies.
    pub fn new() -> SetTapper {
        SetTapper::default()
    }

    /// Put the tapper carried on a grown, untapped mahogany of the sap row.
    pub fn sap() -> SetTapper {
        SetTapper { sap: true, ..SetTapper::default() }
    }
}

/// The sap row's grown mahoganies that have no tapper yet.
pub fn sap_candidates<'a>(trees: &'a [TreeAt], row: &[Pos]) -> Vec<&'a TreeAt> {
    trees.iter().filter(|t| t.kind == "tree" && t.stage >= 5 && !t.tapped && t.species == MAHOGANY && row.contains(&(t.x, t.y))).collect()
}

impl Task for SetTapper {
    fn name(&self) -> String {
        "set a tapper on a tree".to_string()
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
        if w.player.location != "Farm" {
            self.goto = Some(GoTo::location("Farm"));
            return Step::Wait(0.0);
        }
        // the tree asked for shows its tapper
        if let Some((at, species)) = &self.target {
            if self.sap && w.here.trees.iter().any(|t| (t.x, t.y) == *at && t.tapped) {
                crate::log_info!(crate::logging::Logger::new("sdvbot.plan"), "a tapper set on the sap row's mahogany at {at:?}");
                let mut done = crate::tasks::plot::from_json(ctx.mem.recall(SAP_TAPPED));
                if !done.contains(at) {
                    done.push(*at);
                }
                ctx.mem.note(SAP_TAPPED, crate::tasks::plot::to_json(&done));
                ctx.mem.save();
                return Step::Done;
            }
            if w.here.trees.iter().any(|t| (t.x, t.y) == *at && t.tapped) {
                let mut done = tapped(ctx.mem);
                done.push(species.clone());
                ctx.mem.note(KEY, json!(done));
                ctx.mem.save();
                return Step::Done;
            }
        }
        let Some(slot) = w.slot_of(TAPPER) else { return Step::Fail("no tapper carried".to_string()) };
        if self.target.is_none() {
            let grid = match ctx.here() {
                Ok(g) => g,
                Err(e) => return Step::Fail(e.0),
            };
            let dist = Distances::new(&grid, w.player.pos(), &Avoid::none());
            let row = sap_row(ctx.mem);
            let trees = if self.sap { sap_candidates(&w.here.trees, &row) } else { candidates(&w.here.trees) };
            self.target = dist.nearest_next_to(trees, |t| (t.x, t.y)).map(|(t, _)| ((t.x, t.y), t.species.clone()));
        }
        let Some((at, _)) = self.target.clone() else { return Step::Done };
        if distance(w.player.pos(), at) != 1 {
            self.goto = Some(GoTo::next_to("Farm", at));
            return Step::Wait(0.0);
        }
        self.tries += 1;
        if self.tries > 3 {
            return Step::Fail(format!("the tapper would not go on the tree at {at:?}"));
        }
        ctx.maps.touch("Farm");
        place(slot, at)
    }
}

/// Plant the sap row: a mahogany seed in each of its tiles that has no tree, and a dose of tree feed on each one not
/// yet grown (a fed mahogany grows a stage on six days in ten, an unfed one on fewer than two).
#[derive(Default)]
pub struct PlantSapRow {
    /// the walk to the row, while it lasts
    goto: Option<GoTo>,
    /// tries at each tile
    tries: std::collections::HashMap<Pos, i64>,
}

impl Task for PlantSapRow {
    fn name(&self) -> String {
        "plant the sap row's mahoganies".to_string()
    }

    fn place(&self) -> Option<String> {
        Some("Farm".to_string())
    }

    fn step(&mut self, ctx: &mut Ctx) -> Step {
        if let Some(wait) = busy(ctx.world) {
            return wait;
        }
        if let Some(goto) = self.goto.as_mut() {
            match goto.step(ctx) {
                Step::Done => self.goto = None,
                Step::Fail(_) => self.goto = None,
                other => return other,
            }
        }
        let w = ctx.world;
        if w.player.location != "Farm" {
            self.goto = Some(GoTo::location("Farm"));
            return Step::Wait(0.0);
        }
        let tiles = sap_row(ctx.mem);
        let tree_at = |p: &Pos| w.here.trees.iter().find(|t| (t.x, t.y) == *p && t.kind != "fruit");
        let mut fed = crate::tasks::plot::from_json(ctx.mem.recall(SAP_FED));
        fed.retain(|p| tree_at(p).is_some());
        let tried = |p: &Pos, tries: &std::collections::HashMap<Pos, i64>| tries.get(p).copied().unwrap_or(0) >= 3;
        // a seed into each free tile, then feed for each tree not yet grown
        let seed = w.slot_of(MAHOGANY_SEED);
        let feed = w.slot_of(TREE_FEED);
        let job = tiles.iter().copied().find_map(|p| match tree_at(&p) {
            None if seed.is_some() && !tried(&p, &self.tries) => Some((p, seed)),
            Some(t) if t.stage < 5 && feed.is_some() && !fed.contains(&p) && !tried(&p, &self.tries) => Some((p, feed)),
            _ => None,
        });
        let Some((at, Some(slot))) = job else {
            let standing = tiles.iter().filter(|p| tree_at(p).is_some()).count();
            crate::log_info!(crate::logging::Logger::new("sdvbot.plan"), "the sap row: {standing} of {} mahoganies stand", tiles.len());
            return Step::Done;
        };
        if distance(w.player.pos(), at) != 1 {
            self.goto = Some(GoTo::next_to("Farm", at));
            return Step::Wait(0.0);
        }
        *self.tries.entry(at).or_insert(0) += 1;
        if tree_at(&at).is_some() {
            fed.push(at);
            ctx.mem.note(SAP_FED, crate::tasks::plot::to_json(&fed));
        }
        ctx.maps.touch("Farm");
        place(slot, at)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn one_tapper_a_species() {
        let tree = |x: i64, species: &str, stage: i64, tapped: bool| TreeAt { x, y: 1, kind: "tree".to_string(), stage, fruit: 0, tapped, species: species.to_string(), seed: false, moss: false };
        let trees = vec![tree(1, "1", 5, true), tree(2, "1", 5, false), tree(3, "2", 3, false), tree(4, "3", 5, false)];
        let c: Vec<i64> = candidates(&trees).iter().map(|t| t.x).collect();
        assert_eq!(c, vec![4], "oak is tapped, the maple not grown");
        // cleared, the farm keeps a tree for each tapper still to come: the grown one, nearest the house
        let more = vec![tree(1, "1", 5, true), tree(2, "1", 5, false), tree(3, "2", 3, false), tree(9, "2", 5, false), tree(4, "3", 5, false), tree(6, "3", 5, false)];
        assert_eq!(spared(&more, (7, 1), &[]), vec![(9, 1), (6, 1)]);
        // with a grove laid out, only what stands in it is spared
        assert_eq!(spared(&more, (7, 1), &[(4, 1), (20, 1)]), vec![(4, 1)]);
    }

    #[test]
    fn the_sap_row_taps_every_grown_mahogany_in_it() {
        let tree = |x: i64, species: &str, stage: i64, tapped: bool| TreeAt { x, y: 1, kind: "tree".to_string(), stage, fruit: 0, tapped, species: species.to_string(), seed: false, moss: false };
        let trees = vec![tree(1, MAHOGANY, 5, true), tree(4, MAHOGANY, 5, false), tree(7, MAHOGANY, 5, false), tree(10, MAHOGANY, 3, false), tree(13, "1", 5, false), tree(20, MAHOGANY, 5, false)];
        let row = [(1, 1), (4, 1), (7, 1), (10, 1), (13, 1)];
        let c: Vec<i64> = sap_candidates(&trees, &row).iter().map(|t| t.x).collect();
        assert_eq!(c, vec![4, 7], "tapped, growing, an oak, and one off the row are passed over");
    }
}
