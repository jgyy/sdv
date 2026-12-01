//! The orchard: the farmer's fruit trees in one tidy row, three tiles apart, so that what was planted is told at a
//! glance from what grows wild. (Planted one at a time wherever the nearest free corner was, six trees stood in six
//! places, and nobody watching could say which trees were the farm's own.)

use std::collections::HashSet;

use crate::tasks::{busy, use_tool, Ctx, GoTo, Memory, Step, Task};
use crate::world::map::{distance, Grid, Tile};
use crate::world::Pos;

/// Where the row's tiles are remembered, how many trees it holds, and how far apart they stand.
pub const ROW: &str = "orchard_row";
pub const TREES: i64 = 6;
const APART: i64 = 3;
/// What every tree planted is remembered under, followed by its sapling's id.
const PLANTED: &str = "orchard_";
/// A fruit tree at this stage is grown: it stays where it stands.
const GROWN: i64 = 4;
/// Blows a sapling is given at most.
const BLOWS: i64 = 20;

/// The row's tiles, as remembered.
pub fn row(mem: &Memory) -> Vec<Pos> {
    crate::tasks::plot::from_json(mem.recall(ROW))
}

/// The trees planted so far, by what they are remembered under: (key, tile).
fn planted(mem: &Memory) -> Vec<(String, Pos)> {
    mem.keep
        .iter()
        .filter(|(k, _)| k.starts_with(PLANTED) && k[PLANTED.len()..].chars().all(|c| c.is_ascii_digit()) && k.len() > PLANTED.len())
        .filter_map(|(k, v)| crate::tasks::plot::from_json(&serde_json::json!([v])).first().map(|p| (k.clone(), *p)))
        .collect()
}

/// Lay the row out, once: six tiles in a line from west to east, three apart, each with open soil all round it, off
/// `taken` (the field, the sprinklers' blocks, the grove) and the paths; the line nearest to `near`.
pub fn lay_row(mem: &mut Memory, farm: &Grid, near: Pos, taken: &HashSet<Pos>) -> Vec<Pos> {
    let had = row(mem);
    if had.len() as i64 >= TREES {
        return had;
    }
    let clear = crate::tasks::plot::keep_clear(farm);
    let open = |p: Pos| {
        (-1..=1).all(|dx| (-1..=1).all(|dy| {
            let q = (p.0 + dx, p.1 + dy);
            farm.diggable(q.0, q.1) && matches!(farm.at(q.0, q.1), Tile::Soil | Tile::Grass | Tile::Weed) && !taken.contains(&q) && !clear.contains(&q)
        }))
    };
    let mut best: Option<(i64, Vec<Pos>)> = None;
    for y in 2..farm.h - 2 {
        for x in 2..farm.w - 2 - APART * (TREES - 1) {
            let tiles: Vec<Pos> = (0..TREES).map(|k| (x + APART * k, y)).collect();
            if !tiles.iter().all(|p| open(*p)) {
                continue;
            }
            let cost = distance(tiles[tiles.len() / 2], near);
            if best.as_ref().is_none_or(|(c, _)| cost < *c) {
                best = Some((cost, tiles));
            }
        }
    }
    let Some((_, tiles)) = best else { return Vec::new() };
    mem.note(ROW, crate::tasks::plot::to_json(&tiles));
    crate::log_info!(crate::logging::Logger::new("sdvbot.plan"), "the orchard's row is laid out at {tiles:?}: every fruit tree goes there, and a sapling set elsewhere is moved");
    tiles
}

/// The row's next free tile (no tree remembered on it).
pub fn next_spot(mem: &Memory) -> Option<Pos> {
    let used: Vec<Pos> = planted(mem).into_iter().map(|(_, p)| p).collect();
    row(mem).into_iter().find(|p| !used.contains(p))
}

/// The trees remembered off the row (with a row laid out): (what each is remembered under, its tile).
pub fn strays(mem: &Memory) -> Vec<(String, Pos)> {
    let tiles = row(mem);
    if tiles.is_empty() {
        return Vec::new();
    }
    planted(mem).into_iter().filter(|(_, p)| !tiles.contains(p)).collect()
}

/// A sapling set down off the row, taken up again (the axe) so that its kind can be planted in the row. One that has
/// grown stays where it is: the farmer's own trees are not felled.
pub struct Uproot {
    key: String,
    at: Pos,
    goto: Option<GoTo>,
    blows: i64,
}

impl Uproot {
    pub fn new(key: &str, at: Pos) -> Uproot {
        Uproot { key: key.to_string(), at, goto: None, blows: 0 }
    }
}

impl Task for Uproot {
    fn name(&self) -> String {
        "move a stray sapling into the orchard's row".to_string()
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
                Step::Fail(why) => return Step::Fail(why),
                other => return other,
            }
        }
        let w = ctx.world;
        if w.player.location != "Farm" {
            self.goto = Some(GoTo::location("Farm"));
            return Step::Wait(0.0);
        }
        let log = crate::logging::Logger::new("sdvbot.plan");
        let Some(tree) = w.here.trees.iter().find(|t| (t.x, t.y) == self.at) else {
            // (gone: its kind is planted again, in the row)
            ctx.mem.forget(&self.key);
            ctx.mem.save();
            return Step::Done;
        };
        if tree.kind != "fruit" || tree.stage >= GROWN {
            crate::log_info!(log, "the tree at {:?} ({}, stage {}) stays where it stands", self.at, tree.kind, tree.stage);
            // (remembered as part of the orchard all the same: nothing is planted for it again)
            return Step::Done;
        }
        let Some(axe) = w.tool(crate::world::Tool::Axe).map(|t| t.slot) else { return Step::Fail("no axe carried".to_string()) };
        if distance(w.player.pos(), self.at) != 1 {
            self.goto = Some(GoTo::next_to("Farm", self.at));
            return Step::Wait(0.0);
        }
        self.blows += 1;
        if self.blows > BLOWS {
            return Step::Fail(format!("the sapling at {:?} would not come up", self.at));
        }
        ctx.maps.touch("Farm");
        use_tool(axe, self.at)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn the_row_is_a_line_and_fills_from_one_end() {
        let rows: Vec<String> = (0..12).map(|y| if y == 0 || y == 11 { "#".repeat(30) } else { format!("#{}#", ",".repeat(28)) }).collect();
        let refs: Vec<&str> = rows.iter().map(String::as_str).collect();
        let farm = Grid::from_rows("Farm", &refs);
        let mut mem = Memory::default();
        let taken: HashSet<Pos> = (1..29).map(|x| (x, 2)).collect();
        let tiles = lay_row(&mut mem, &farm, (27, 9), &taken);
        assert_eq!(tiles.len(), 6);
        assert!(tiles.windows(2).all(|p| p[1].0 - p[0].0 == 3 && p[1].1 == p[0].1), "{tiles:?}");
        assert!(tiles.iter().all(|p| p.1 >= 4), "clear of what is taken, with a tile to spare: {tiles:?}");
        assert_eq!(lay_row(&mut mem, &farm, (2, 2), &taken), tiles, "laid out once");
        // a tree remembered on the row's first tile: the next is planted beside it; one remembered elsewhere is a stray
        assert_eq!(next_spot(&mem), Some(tiles[0]));
        mem.note("orchard_628", json!([tiles[0].0, tiles[0].1]));
        mem.note("orchard_629", json!([20, 9]));
        mem.note("orchard_again", json!(true));
        assert_eq!(next_spot(&mem), Some(tiles[1]));
        assert_eq!(strays(&mem), vec![("orchard_629".to_string(), (20, 9))]);
    }
}
