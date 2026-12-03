//! A field watered by sprinklers: blocks of soil, each with a sprinkler in its middle. A quality sprinkler waters the
//! eight tiles round it (3x3 blocks side by side); the plain sprinkler, known from farming level 2, waters the four
//! beside it (crosses that fit into each other). The hand-watered plot stays small; the field adds every tile a
//! sprinkler waters, and it is the field that earns the gold: it costs no energy and no morning, so it can grow as
//! far as the bars for it come in (mined, or smelted from Clint's ore).
//!
//! The blocks are planned next to the plot and to each other, and sprinklers are crafted and set in the next ones as
//! the bars (and refined quartz) for them come in, a few a day. A block's tiles join the plot once its sprinkler stands.

use std::collections::HashSet;

use crate::data::perfection::Progress;
use crate::data::GameData;
use crate::plan::keep::Keep;
use crate::plan::milestones::{fetching, from_chest};
use crate::tasks::craft::{Craft, Place};
use crate::tasks::plot;
use crate::tasks::upkeep::Tidy;
use crate::tasks::{Memory, Sequence, Task};
use crate::world::map::{distance, Grid, Tile};
use crate::world::Pos;
use crate::world::{Storage, World};

/// A kind of sprinkler the field is built of.
#[derive(Clone, Copy, Debug)]
pub struct Make {
    /// what the bot remembers the ones standing under (their tiles)
    pub key: &'static str,
    /// ... and one set today, until the next morning gathers it
    pending: &'static str,
    /// the item id of the sprinkler
    pub item: &'static str,
    /// the name of its crafting recipe
    pub recipe: &'static str,
    /// blocks at most
    pub most: usize,
    /// the tiles it waters, from where it stands
    reach: &'static [(i64, i64)],
    /// where the next block's middle fits against one standing
    beside: &'static [(i64, i64)],
}

/// The quality sprinkler (an iron bar, a gold bar and a refined quartz): the eight tiles round it.
pub const QUALITY: Make = Make {
    key: "sprinklers",
    pending: "sprinkler_at_",
    item: "(O)621",
    recipe: "Quality Sprinkler",
    // (as many as the farm's open ground holds: the field is what the whole farm is for)
    most: 320,
    reach: &[(-1, -1), (0, -1), (1, -1), (-1, 0), (1, 0), (-1, 1), (0, 1), (1, 1)],
    beside: &[(3, 0), (-3, 0), (0, 3), (0, -3)],
};
/// The plain sprinkler (a copper bar and an iron bar): the four tiles beside it. Crosses fit a knight's move apart.
pub const BASIC: Make = Make {
    key: "sprinklers_basic",
    pending: "sprinkler_b_at_",
    item: "(O)599",
    recipe: "Sprinkler",
    most: 40,
    reach: &[(0, -1), (1, 0), (0, 1), (-1, 0)],
    beside: &[(2, 1), (-1, 2), (-2, -1), (1, -2)],
};
/// The iridium sprinkler (an iridium bar, a gold bar and a battery pack; Krobus sells one every Friday): the
/// twenty-four tiles round it, blocks of five by five side by side.
pub const IRIDIUM: Make = Make {
    key: "sprinklers_iridium",
    pending: "sprinkler_i_at_",
    item: "(O)645",
    recipe: "Iridium Sprinkler",
    most: 120,
    reach: &[
        (-2, -2),
        (-1, -2),
        (0, -2),
        (1, -2),
        (2, -2),
        (-2, -1),
        (-1, -1),
        (0, -1),
        (1, -1),
        (2, -1),
        (-2, 0),
        (-1, 0),
        (1, 0),
        (2, 0),
        (-2, 1),
        (-1, 1),
        (0, 1),
        (1, 1),
        (2, 1),
        (-2, 2),
        (-1, 2),
        (0, 2),
        (1, 2),
        (2, 2),
    ],
    beside: &[(5, 0), (-5, 0), (0, 5), (0, -5)],
};
/// Every kind, the better first.
pub const MAKES: [Make; 3] = [IRIDIUM, QUALITY, BASIC];

/// How far from the plot a block may be (the farm is eighty tiles across: all of it).
const SEARCH: i64 = 80;
/// Sprinklers set in one morning at most.
pub const PER_DAY: usize = 8;
/// Gold kept back when ore is bought for sprinklers, and what the ore and coal for one costs at Clint's in the first
/// year (twice that from the second).
const ORE_CUSHION: i64 = 3000;
/// What the ore and coal for a quality sprinkler cost at Clint's in the first year, in gold.
const QUALITY_COST: i64 = 3100;
/// What the ore and coal for a basic sprinkler cost at Clint's in the first year, in gold.
const BASIC_COST: i64 = 1450;
/// The same with the copper bar at hand: the iron ore and a lump of coal.
const IRON_COST: i64 = 800;
/// Gold kept back while short of it: a sprinkler saves eight points of energy every morning (a sixth of what a
/// Saloon salad gives), and watering seventy tiles by hand took more than half the day's strength.
const POOR_CUSHION: i64 = 1000;

impl Make {
    /// The tiles a sprinkler at `c` waters.
    pub fn watered(&self, c: Pos) -> Vec<Pos> {
        self.reach.iter().map(|(dx, dy)| (c.0 + dx, c.1 + dy)).collect()
    }

    /// The sprinklers standing, as remembered.
    pub fn placed(&self, mem: &Memory) -> Vec<Pos> {
        plot::from_json(mem.recall(self.key))
    }

    /// The name a sprinkler set at `c` is remembered under until the next morning gathers it.
    pub fn memory_key(&self, c: Pos) -> String {
        format!("{}{}_{}", self.pending, c.0, c.1)
    }

    /// Is the recipe of this sprinkler known?
    fn known(&self, progress: &Progress) -> bool {
        progress.known_crafting.iter().any(|r| r == self.recipe)
    }
}

/// The eight tiles a quality sprinkler at `c` waters.
#[cfg(test)]
pub fn watered(c: Pos) -> Vec<Pos> {
    QUALITY.watered(c)
}

/// Tiles a block may cover: soil that can be dug, bare or tilled, or with weeds, stones or twigs to clear.
fn usable(grid: &Grid, p: Pos) -> bool {
    grid.diggable(p.0, p.1) && matches!(grid.at(p.0, p.1), Tile::Soil | Tile::Tilled | Tile::Weed | Tile::Stone | Tile::Twig | Tile::Floor | Tile::Grass | Tile::Sprout)
}

/// The middle of the next block: all its tiles free soil, off `taken` (the plot, other blocks, whatever is set down)
/// and the paths, nearest the plot and best fitted against a block already watered.
pub fn next_block(farm: &Grid, near: Pos, taken: &HashSet<Pos>, blocks: &[Pos], make: &Make) -> Option<Pos> {
    let clear = plot::keep_clear(farm);
    let mut best: Option<(i64, Pos)> = None;
    for cy in (near.1 - SEARCH).max(1)..(near.1 + SEARCH).min(farm.h - 1) {
        for cx in (near.0 - SEARCH).max(1)..(near.0 + SEARCH).min(farm.w - 1) {
            let c = (cx, cy);
            let tiles: Vec<Pos> = make.watered(c).into_iter().chain([c]).collect();
            // (the centre must be clear ground to set the sprinkler on: no crop or tilled soil in its way)
            if !tiles.iter().all(|p| usable(farm, *p) && !taken.contains(p) && !clear.contains(p)) || farm.at(cx, cy) == Tile::Tilled {
                continue;
            }
            let beside = blocks.iter().any(|b| make.beside.contains(&(cx - b.0, cy - b.1)));
            let cost = distance(c, near) * 2 - if beside { 20 } else { 0 } + tiles.iter().filter(|p| farm.at(p.0, p.1).debris()).count() as i64 * 3;
            if best.is_none_or(|(b, _)| cost < b) {
                best = Some((cost, c));
            }
        }
    }
    best.map(|(_, c)| c)
}

/// Forget sprinklers no longer standing (a crash took the day they were set), and add the tiles of the standing ones
/// to the front of the plot (they are never given up when the plot shrinks). Returns how many tiles they water.
pub fn reconcile(mem: &mut Memory, farm: &Grid) -> usize {
    let mut fed: Vec<Pos> = Vec::new();
    let mut standing_all: Vec<Pos> = Vec::new();
    for make in MAKES {
        // (each one set is remembered under its own name by the task that set it: gathered into the list here)
        let set: Vec<String> = mem.keep.keys().filter(|k| k.starts_with(make.pending)).cloned().collect();
        let mut all = make.placed(mem);
        for key in set {
            if let Some(p) = mem.recall_tile(&key).as_ref() {
                if !all.contains(p) {
                    all.push(*p);
                }
            }
            mem.forget(&key);
        }
        let standing: Vec<Pos> = all.into_iter().filter(|c| farm.at(c.0, c.1) == Tile::Object).collect();
        mem.note(make.key, plot::to_json(&standing));
        for c in &standing {
            for p in make.watered(*c) {
                if !fed.contains(&p) {
                    fed.push(p);
                }
            }
        }
        standing_all.extend(standing);
    }
    fed.retain(|p| !standing_all.contains(p));
    let mut plot_tiles = plot::from_json(mem.recall("plot"));
    plot_tiles.retain(|p| !fed.contains(p) && !standing_all.contains(p));
    let mut tiles = fed.clone();
    tiles.extend(plot_tiles);
    mem.note("plot", plot::to_json(&tiles));
    fed.len()
}

/// Bars to have smelted for the field's next sprinklers, beyond what is at hand: (copper, iron, gold), for as many
/// sprinklers of the best kind known as the gold pays ore for (a few a day).
pub fn bars_wanted(all: &World, progress: &Progress, mem: &Memory) -> (i64, i64, i64) {
    let year = if all.clock.year >= 2 { 2 } else { 1 };
    // (of the kinds made of ore that Clint sells: the iridium one waits for the cavern's iridium, or for Krobus)
    let Some(make) = MAKES.iter().filter(|m| m.item != IRIDIUM.item).find(|m| m.known(progress) && m.placed(mem).len() < m.most) else { return (0, 0, 0) };
    let room = (make.most - make.placed(mem).len()) as i64 - all.count(make.item);
    // (copper bars lying by: only the iron is bought)
    let coppers = all.count("334") + all.count("378") / 5;
    let cost = if make.recipe == QUALITY.recipe {
        QUALITY_COST
    } else if coppers > 0 {
        IRON_COST
    } else {
        BASIC_COST
    } * year;
    let cushion = if crate::plan::activities::poor(all) { POOR_CUSHION } else { ORE_CUSHION };
    let n = ((all.player.money - cushion) / cost).clamp(0, PER_DAY as i64).min(room.max(0));
    let n = if make.recipe != QUALITY.recipe && coppers > 0 { n.min(coppers) } else { n };
    if make.recipe == QUALITY.recipe {
        (0, n, n)
    } else {
        (n, n, 0)
    }
}

/// More blocks of the sprinkled field: sprinklers at hand (or crafted from the bars at hand) set in their middles.
/// `spoken`: what the morning's other errands will use up already; what is planned here is added to it.
pub fn errand(world: &World, data: &GameData, progress: &Progress, storage: Option<&Storage>, mem: &Memory, farm: &Grid, spoken: &mut Vec<(String, i64)>, out: &mut Vec<Box<dyn Task>>) {
    let all = world.with_stored(storage);
    // (off the plot, the other blocks and whatever stands on the farm)
    let plot_tiles = plot::from_json(mem.recall("plot"));
    let mut taken: HashSet<Pos> = plot_tiles.iter().copied().collect();
    taken.extend(plot::from_json(mem.recall(crate::tasks::craft::BAD_SPOTS)));
    // (nor on a Junimo hut, standing or planned, nor on the row below it, where its bag is pressed from: two quality
    // sprinklers set there had both huts cut off, their harvests left in them)
    let huts: Vec<Pos> = progress.junimo_huts.iter().map(|h| (h.0, h.1)).chain(crate::plan::life::junimo::sites(mem)).collect();
    for (hx, hy) in huts {
        taken.extend((hy..=hy + 2).flat_map(|y| (hx..=hx + 2).map(move |x| (x, y))));
    }
    for make in MAKES {
        for b in make.placed(mem) {
            taken.extend(make.watered(b));
            taken.insert(b);
        }
    }
    let near = if plot_tiles.is_empty() {
        farm.spot("bin").unwrap_or((farm.w / 2, farm.h / 2))
    } else {
        let (sx, sy) = plot_tiles.iter().fold((0, 0), |a, p| (a.0 + p.0, a.1 + p.1));
        (sx / plot_tiles.len() as i64, sy / plot_tiles.len() as i64)
    };
    // (a bar a bundle of the Community Center waits for is not made into a sprinkler: every iron bar smelted went
    // into the field, and the walk to the Boiler Room found "nothing to put in these bundles")
    let states = crate::data::bundles::states(&data.bundles, &progress.center.bundles);
    let boards = crate::data::bundles::wanted_items(&states);
    // (nor is the refined quartz of a recipe known and never made: every one smelted went into a quality sprinkler
    // the same morning, and the farm computer waited for its ten for years)
    // (held back from the sprinklers only: put into the shared ledger it was "spoken for" against the very recipe it
    // was kept for, and the farm computer went unmade beside fourteen refined quartz)
    let mut reserved: Vec<(String, i64)> = Vec::new();
    // (and the boat's five battery packs while it is not mended: eighteen iridium sprinklers took every pack the
    // lightning rods made, and the boat to the island, a tenth of Perfection, waited on them)
    if !progress.has("willyBoatFixed") && !progress.has("willyBoatTicketMachine") {
        reserved = crate::plan::milestones::with_spoken(&[("787".to_string(), 5)], &reserved);
    }
    for name in progress.crafting.missing.iter().filter(|n| progress.known_crafting.contains(n)) {
        let held: Vec<(String, i64)> = data.recipes.get(name, false).map(|r| r.ingredients.iter().filter(|(id, _)| id == "338").cloned().collect()).unwrap_or_default();
        if !held.is_empty() {
            reserved = crate::plan::milestones::with_spoken(&held, &reserved);
        }
    }
    let mut planned = 0;
    for make in MAKES {
        if !make.known(progress) {
            continue;
        }
        let mut blocks = make.placed(mem);
        let recipe = data.recipes.get(make.recipe, false);
        // those carried or stored are set first, then as many as the materials at hand make
        let mut spare = all.count(make.item);
        while blocks.len() < make.most && planned < PER_DAY {
            // (one more of it on top of all that is spoken for: the quality sprinkler's iron bar was counted again
            // for the plain one and for a magnet, and both crafts failed "0 of the 1")
            // (no iridium bar goes into a sprinkler while the anchor of Willy's boat waits for five of them)
            // (nor while the Wizard's obelisks do: thirty-five more)
            let obelisks = progress.has("hasPickedUpMagicInk") && crate::plan::goals::story::OBELISKS.iter().take(3).any(|(name, _, _)| !progress.built.iter().any(|b| b == name));
            let anchor = make.item == IRIDIUM.item && (obelisks || progress.has("willyBackRoomInvitation") && !progress.has("willyBoatAnchor") && !progress.has("willyBoatFixed"));
            let needs = recipe.filter(|_| spare == 0 && !anchor).filter(|r| {
                let kept = |id: &str| boards.get(crate::world::item::bare(id)).map_or(0, |(n, _, _)| *n);
                let times: Vec<(String, i64)> = r.ingredients.iter().map(|(id, n)| (id.clone(), n + kept(id))).collect();
                from_chest(world, storage, &crate::plan::milestones::claimed(&crate::plan::milestones::claimed(&times, &reserved), spoken)).is_some()
            });
            if spare == 0 && needs.is_none() {
                break;
            }
            let Some(at) = next_block(farm, near, &taken, &blocks, &make) else { break };
            let mut steps: Vec<Box<dyn Task>> = vec![Box::new(Tidy::new(Keep::build(world, data, progress, storage.is_some()), false))];
            let mut set = Place::new(make.item, "Farm", at);
            set.remember = Some(make.memory_key(at));
            match needs {
                Some(r) => {
                    *spoken = crate::plan::milestones::with_spoken(&r.ingredients, spoken);
                    steps.push(fetching(r.ingredients.clone(), Box::new(Craft::new(make.recipe, false, 1))));
                    steps.push(Box::new(set));
                }
                None => {
                    spare -= 1;
                    steps.push(fetching(vec![(crate::world::item::bare(make.item).to_string(), 1)], Box::new(set)));
                }
            }
            taken.extend(make.watered(at));
            taken.insert(at);
            blocks.push(at);
            planned += 1;
            out.push(Box::new(Sequence { label: format!("set up a {}", make.recipe), tasks: steps }));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn field_of_soil() -> Grid {
        let rows: Vec<String> = (0..12).map(|y| if y == 0 || y == 11 { "#".repeat(14) } else { format!("#{}#", ",".repeat(12)) }).collect();
        let refs: Vec<&str> = rows.iter().map(String::as_str).collect();
        Grid::from_rows("Farm", &refs)
    }

    #[test]
    fn blocks_of_free_soil_beside_each_other() {
        let g = field_of_soil();
        let first = next_block(&g, (2, 2), &HashSet::new(), &[], &QUALITY).unwrap();
        assert!(watered(first).iter().all(|p| g.at(p.0, p.1) == Tile::Soil));
        let taken: HashSet<Pos> = watered(first).into_iter().chain([first]).collect();
        let second = next_block(&g, (2, 2), &taken, &[first], &QUALITY).unwrap();
        assert_eq!((second.0 - first.0).abs() + (second.1 - first.1).abs(), 3, "the next block shares a side: {first:?} {second:?}");
        assert_eq!(watered((5, 5)).len(), 8);
    }

    #[test]
    fn crosses_fit_into_each_other() {
        let g = field_of_soil();
        let first = next_block(&g, (5, 5), &HashSet::new(), &[], &BASIC).unwrap();
        assert_eq!(BASIC.watered(first).len(), 4);
        let taken: HashSet<Pos> = BASIC.watered(first).into_iter().chain([first]).collect();
        let second = next_block(&g, (5, 5), &taken, &[first], &BASIC).unwrap();
        assert!(BASIC.beside.contains(&(second.0 - first.0, second.1 - first.1)), "a knight's move apart: {first:?} {second:?}");
        assert!(BASIC.watered(second).iter().all(|p| !taken.contains(p)));
    }

    #[test]
    fn both_kinds_feed_the_plot() {
        let mut g = field_of_soil();
        g.set(3, 3, Tile::Object);
        g.set(8, 8, Tile::Object);
        let mut mem = Memory::load(None);
        mem.note(&QUALITY.memory_key((3, 3)), json!([3, 3]));
        mem.note(&BASIC.memory_key((8, 8)), json!([8, 8]));
        mem.note(&BASIC.memory_key((9, 2)), json!([9, 2]));
        mem.note("plot", json!([[2, 2], [10, 10]]));
        assert_eq!(reconcile(&mut mem, &g), 12, "eight and four; the one not standing is forgotten");
        assert_eq!(QUALITY.placed(&mem), vec![(3, 3)]);
        assert_eq!(BASIC.placed(&mem), vec![(8, 8)]);
        let plot_tiles = plot::from_json(mem.recall("plot"));
        assert_eq!(plot_tiles.len(), 13, "the watered tiles and the hand-watered one that is not among them");
        assert_eq!(plot_tiles.last(), Some(&(10, 10)));
    }

    #[test]
    fn ore_for_as_many_as_the_gold_pays() {
        let w = |money: i64| World::parse(&json!({"time": {"year": 1}, "player": {"money": money}}));
        let knows = |recipes: &[&str]| Progress::parse(&json!({"crafting": {"known": recipes}}));
        let mem = Memory::load(None);
        assert_eq!(bars_wanted(&w(50_000), &knows(&[]), &mem), (0, 0, 0), "no recipe yet");
        assert_eq!(bars_wanted(&w(50_000), &knows(&["Sprinkler"]), &mem), (8, 8, 0), "a day's worth at most");
        assert_eq!(bars_wanted(&w(12_000), &knows(&["Sprinkler"]), &mem), (7, 7, 0));
        assert_eq!(bars_wanted(&w(6_000), &knows(&["Sprinkler"]), &mem), (3, 3, 0), "short of gold, less of it is kept back");
        let coppers = World::parse(&json!({"time": {"year": 1}, "player": {"money": 2_700}, "inventory": [{"slot": 0, "id": "(O)334", "name": "Copper Bar", "stack": 9}]}));
        assert_eq!(bars_wanted(&coppers, &knows(&["Sprinkler"]), &mem), (2, 2, 0), "with the copper at hand only the iron is paid for");
        assert_eq!(bars_wanted(&w(50_000), &knows(&["Sprinkler", "Quality Sprinkler"]), &mem), (0, 8, 8));
        assert_eq!(bars_wanted(&w(2_000), &knows(&["Sprinkler"]), &mem), (0, 0, 0));
    }
}
