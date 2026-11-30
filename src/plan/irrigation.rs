//! A field watered by quality sprinklers: 3x3 blocks of soil, each with a sprinkler in its middle watering the eight
//! tiles round it. The hand-watered plot stays as small as before; the field adds every tile a sprinkler waters, so
//! a few of every crop a dish, a bundle or the shipping collection waits for fit without costing a morning.
//!
//! The blocks are planned next to the plot and to each other, and a sprinkler is crafted and set in the next one as
//! the bars and refined quartz for it come in. A block's eight tiles join the plot once its sprinkler stands.

use std::collections::HashSet;

use serde_json::json;

use crate::data::perfection::Progress;
use crate::data::GameData;
use crate::plan::keep::Keep;
use crate::plan::milestones::{fetching, from_chest};
use crate::tasks::craft::{Craft, Place};
use crate::tasks::plot;
use crate::tasks::upkeep::Tidy;
use crate::tasks::{Memory, Sequence, Task};
use crate::world::{Storage, World};
use crate::world::map::{distance, Grid, Tile};
use crate::world::Pos;

/// What the bot remembers: the sprinklers set (their tiles).
pub const KEY: &str = "sprinklers";
/// The quality sprinkler and its recipe's name.
pub const SPRINKLER: &str = "(O)621";
pub const RECIPE: &str = "Quality Sprinkler";
/// How far from the plot a block may be.
const SEARCH: i64 = 20;
/// Blocks at most (each takes an iron bar, a gold bar and a refined quartz).
pub const MOST: usize = 16;

/// The sprinklers standing, as remembered.
pub fn placed(mem: &Memory) -> Vec<Pos> {
    plot::from_json(mem.recall(KEY))
}

/// The eight tiles a quality sprinkler at `c` waters.
pub fn watered(c: Pos) -> Vec<Pos> {
    (-1..=1).flat_map(|dy| (-1..=1).map(move |dx| (c.0 + dx, c.1 + dy))).filter(|p| *p != c).collect()
}

/// Tiles a block may cover: soil that can be dug, bare or tilled, or with weeds, stones or twigs to clear.
fn usable(grid: &Grid, p: Pos) -> bool {
    grid.diggable(p.0, p.1) && matches!(grid.at(p.0, p.1), Tile::Soil | Tile::Tilled | Tile::Weed | Tile::Stone | Tile::Twig | Tile::Floor)
}

/// The middle of the next block: all nine tiles free soil, off `taken` (the plot, other blocks, whatever is set down)
/// and the paths, nearest the plot and best beside a block already watered.
pub fn next_block(farm: &Grid, near: Pos, taken: &HashSet<Pos>, blocks: &[Pos]) -> Option<Pos> {
    let clear = plot::keep_clear(farm);
    let mut best: Option<(i64, Pos)> = None;
    for cy in (near.1 - SEARCH).max(1)..(near.1 + SEARCH).min(farm.h - 1) {
        for cx in (near.0 - SEARCH).max(1)..(near.0 + SEARCH).min(farm.w - 1) {
            let c = (cx, cy);
            let nine: Vec<Pos> = watered(c).into_iter().chain([c]).collect();
            // (the centre must be clear ground to set the sprinkler on: no crop or tilled soil in its way)
            if !nine.iter().all(|p| usable(farm, *p) && !taken.contains(p) && !clear.contains(p)) || farm.at(cx, cy) == Tile::Tilled {
                continue;
            }
            let beside = blocks.iter().any(|b| (b.0 - cx).abs() + (b.1 - cy).abs() == 3 && (b.0 == cx || b.1 == cy));
            let cost = distance(c, near) * 2 - if beside { 20 } else { 0 } + nine.iter().filter(|p| farm.at(p.0, p.1).debris()).count() as i64 * 3;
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
    // (each one set is remembered under its own name by the task that set it: gathered into the list here)
    let set: Vec<String> = mem.keep.keys().filter(|k| k.starts_with("sprinkler_at_")).cloned().collect();
    let mut all = placed(mem);
    for key in set {
        if let Some(p) = plot::from_json(&json!([mem.recall(&key)])).first() {
            if !all.contains(p) {
                all.push(*p);
            }
        }
        mem.forget(&key);
    }
    let standing: Vec<Pos> = all.into_iter().filter(|c| farm.at(c.0, c.1) == Tile::Object).collect();
    mem.note(KEY, plot::to_json(&standing));
    let mut plot_tiles = plot::from_json(mem.recall("plot"));
    let fed: Vec<Pos> = standing.iter().flat_map(|c| watered(*c)).collect();
    plot_tiles.retain(|p| !fed.contains(p) && !standing.contains(p));
    let mut tiles = fed.clone();
    tiles.extend(plot_tiles);
    mem.note("plot", plot::to_json(&tiles));
    fed.len()
}

/// The name a sprinkler set at `c` is remembered under until the next morning gathers it.
pub fn memory_key(c: Pos) -> String {
    format!("sprinkler_at_{}_{}", c.0, c.1)
}

/// One more block of the sprinkled field: the sprinkler crafted (or carried) and set in its middle.
pub fn errand(world: &World, data: &GameData, progress: &Progress, storage: Option<&Storage>, mem: &Memory, farm: &Grid, out: &mut Vec<Box<dyn Task>>) {
    let blocks = placed(mem);
    if blocks.len() >= MOST || !progress.known_crafting.iter().any(|r| r == RECIPE) {
        return;
    }
    let have = world.count(SPRINKLER) > 0;
    let needs = data.recipes.get(RECIPE, false).filter(|r| from_chest(world, storage, &r.ingredients).is_some()).map(|r| r.ingredients.clone());
    if !have && needs.is_none() {
        return;
    }
    // (off the plot, the other blocks and whatever stands on the farm)
    let plot_tiles = plot::from_json(mem.recall("plot"));
    let mut taken: HashSet<Pos> = plot_tiles.iter().copied().collect();
    taken.extend(plot::from_json(mem.recall(crate::tasks::craft::BAD_SPOTS)));
    for b in &blocks {
        taken.extend(watered(*b));
        taken.insert(*b);
    }
    let near = if plot_tiles.is_empty() {
        farm.spot("bin").unwrap_or((farm.w / 2, farm.h / 2))
    } else {
        let (sx, sy) = plot_tiles.iter().fold((0, 0), |a, p| (a.0 + p.0, a.1 + p.1));
        (sx / plot_tiles.len() as i64, sy / plot_tiles.len() as i64)
    };
    let Some(at) = next_block(farm, near, &taken, &blocks) else { return };
    let mut steps: Vec<Box<dyn Task>> = vec![Box::new(Tidy::new(Keep::build(world, data, progress, storage.is_some()), false))];
    if !have {
        steps.push(fetching(needs.unwrap_or_default(), Box::new(Craft::new(RECIPE, false, 1))));
    }
    let mut set = Place::new(SPRINKLER, "Farm", at);
    set.remember = Some(memory_key(at));
    steps.push(Box::new(set));
    out.push(Box::new(Sequence { label: "set a quality sprinkler".to_string(), tasks: steps }));
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn blocks_of_free_soil_beside_each_other() {
        let rows: Vec<String> = (0..12).map(|y| if y == 0 || y == 11 { "#".repeat(14) } else { format!("#{}#", ",".repeat(12)) }).collect();
        let refs: Vec<&str> = rows.iter().map(String::as_str).collect();
        let g = Grid::from_rows("Farm", &refs);
        let first = next_block(&g, (2, 2), &HashSet::new(), &[]).unwrap();
        assert!(watered(first).iter().all(|p| g.at(p.0, p.1) == Tile::Soil));
        let taken: HashSet<Pos> = watered(first).into_iter().chain([first]).collect();
        let second = next_block(&g, (2, 2), &taken, &[first]).unwrap();
        assert_eq!((second.0 - first.0).abs() + (second.1 - first.1).abs(), 3, "the next block shares a side: {first:?} {second:?}");
        assert_eq!(watered((5, 5)).len(), 8);
    }
}
