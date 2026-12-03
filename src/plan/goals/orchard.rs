//! The orchard: the farmer's fruit trees in one tidy row, three tiles apart, so that what was planted is told at a
//! glance from what grows wild. (Planted one at a time wherever the nearest free corner was, six trees stood in six
//! places, and nobody watching could say which trees were the farm's own.)

use std::collections::HashSet;

use crate::tasks::{busy, use_tool, Ctx, GoTo, Memory, Step, Task};
use crate::world::map::{distance, Grid, Tile};
use crate::world::Pos;

/// Where the row's tiles are remembered, how many trees it holds, and how far apart they stand.
pub const ROW: &str = "orchard_row";
/// Fruit trees held in the orchard's row.
pub const TREES: i64 = 6;
/// Tiles between two trees of the row.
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
        .filter_map(|(k, v)| crate::base::lenient::tile(v).ok().flatten().as_ref().map(|p| (k.clone(), *p)))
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
        (-1..=1).all(|dx| {
            (-1..=1).all(|dy| {
                let q = (p.0 + dx, p.1 + dy);
                farm.diggable(q.0, q.1) && matches!(farm.at(q.0, q.1), Tile::Soil | Tile::Grass | Tile::Weed) && !taken.contains(&q) && !clear.contains(&q)
            })
        })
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

/// The row's tiles and the eight round each: nothing is set down there (a tree does not grow, nor is a sapling taken,
/// with a machine beside it: a seed maker set next to the sixth tile had the peach sapling refused every morning).
pub fn grounds(mem: &Memory) -> HashSet<Pos> {
    row(mem).into_iter().flat_map(|p| (-1..=1).flat_map(move |dx| (-1..=1).map(move |dy| (p.0 + dx, p.1 + dy)))).collect()
}

/// The row's next tile with no tree on it, when something has been set down beside it since (or the game refused a
/// sapling there): moved to the nearest open tile in line with the row, one step of three past either end, else to
/// any open corner. The tile moved to.
pub fn move_shut(mem: &mut Memory, farm: &Grid, taken: &HashSet<Pos>) -> Option<Pos> {
    let from = next_spot(mem)?;
    let bad: HashSet<Pos> = crate::tasks::plot::from_json(mem.recall(crate::tasks::craft::BAD_SPOTS)).into_iter().collect();
    let shut = bad.contains(&from) || (-1..=1).any(|dx| (-1..=1).any(|dy| (dx, dy) != (0, 0) && farm.at(from.0 + dx, from.1 + dy) == Tile::Object));
    if !shut {
        return None;
    }
    let mut tiles = row(mem);
    let clear = crate::tasks::plot::keep_clear(farm);
    let mut avoid = taken.clone();
    avoid.extend(bad);
    let open = |p: Pos| {
        !tiles.contains(&p)
            && (-1..=1).all(|dx| {
                (-1..=1).all(|dy| {
                    let q = (p.0 + dx, p.1 + dy);
                    farm.diggable(q.0, q.1) && matches!(farm.at(q.0, q.1), Tile::Soil | Tile::Grass | Tile::Weed) && !avoid.contains(&q) && !clear.contains(&q)
                })
            })
    };
    let first = tiles.iter().map(|p| p.0).min()?;
    let last = tiles.iter().map(|p| p.0).max()?;
    let to = (1..=TREES)
        .flat_map(|k| [(first - APART * k, from.1), (last + APART * k, from.1)])
        .find(|p| p.0 >= 2 && p.0 < farm.w - 2 && open(*p))
        .or_else(|| orchard_spot(farm, from, &avoid).filter(|p| !tiles.contains(p)))?;
    tiles.retain(|p| *p != from);
    tiles.push(to);
    tiles.sort();
    mem.note(ROW, crate::tasks::plot::to_json(&tiles));
    crate::log_info!(crate::logging::Logger::new("sdvbot.plan"), "the orchard's tile {from:?} is shut in (something set down beside it): moved to {to:?}");
    Some(to)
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
    /// the memory key of the sapling
    key: String,
    /// the tile it stands on
    at: Pos,
    /// the walk to it, once begun
    goto: Option<GoTo>,
    /// axe blows struck so far
    blows: i64,
}

impl Uproot {
    /// Take up the sapling remembered under `key` at `at`.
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

/// The island's saplings (a banana tree, a mango tree) and the fruit of each. On the farm they bear in summer only,
/// a year after a planting in summer; under the greenhouse's glass a tree bears every day of the year four weeks
/// after it is set, so there they go: the island's obelisk alone asks for ten bananas.
pub const TROPICAL: [(&str, &str); 2] = [("69", "91"), ("835", "834")];
/// Where under the glass: the paved border beside the beds, each tile with nothing on the eight around it.
const GLASS: [Pos; 6] = [(2, 11), (2, 14), (2, 17), (17, 11), (17, 14), (17, 17)];
/// What a tree set there is remembered under, followed by its sapling's id.
const UNDER_GLASS: &str = "glass_";

/// The trees under the glass, shaken for their fruit (nothing else ever walks in there: a banana tree bore for
/// three seasons with its three bananas hanging, and the obelisk waiting for ten).
pub fn pick_under_glass(mem: &Memory) -> Vec<Box<dyn Task>> {
    let trees: Vec<Pos> = mem.keep.iter().filter(|(k, _)| k.starts_with(UNDER_GLASS)).filter_map(|(_, v)| crate::base::lenient::tile(v).ok().flatten().as_ref().copied()).collect();
    trees.into_iter().map(|at| Box::new(crate::tasks::town::HoeAt::new("pick the fruit under the glass", "Greenhouse", at).by_hand()) as Box<dyn Task>).collect()
}

/// A sapling of the island's lying by and not yet set: fetched and planted in the greenhouse.
pub fn tropical(all: &crate::world::World, mem: &Memory, built: bool) -> Option<Box<dyn Task>> {
    if !built {
        return None;
    }
    let taken: Vec<Pos> = mem.keep.iter().filter(|(k, _)| k.starts_with(UNDER_GLASS)).filter_map(|(_, v)| crate::base::lenient::tile(v).ok().flatten().as_ref().copied()).collect();
    let at = GLASS.iter().copied().find(|p| !taken.contains(p))?;
    // (a second of a kind lying by goes in beside the first: two banana trees fill the obelisk's ten twice as fast)
    let key = |sapling: &str| [format!("{UNDER_GLASS}{sapling}"), format!("{UNDER_GLASS}{sapling}b")].into_iter().find(|k| mem.recall(k).is_null());
    let (sapling, key) = TROPICAL.iter().filter(|(sapling, _)| all.count(sapling) > 0).find_map(|(sapling, _)| key(sapling).map(|k| (sapling, k)))?;
    let mut plant = crate::tasks::craft::Place::new(&format!("(O){sapling}"), "Greenhouse", at);
    plant.sapling = true;
    plant.remember = Some(key);
    Some(crate::plan::milestones::fetching(vec![(sapling.to_string(), 1)], Box::new(plant)))
}

/// The fruit trees' saplings sold at Pierre's and the fruit of each: cherry, apricot, orange, peach, pomegranate, apple.
pub const FRUIT_TREES: [(&str, &str); 6] = [("628", "638"), ("629", "634"), ("630", "635"), ("631", "636"), ("632", "637"), ("633", "613")];
/// Gold a sapling for the glass may cost at most.
const SAPLING_BUDGET: i64 = 6_000;

/// A fruit tree under the glass for a dish known and never cooked: the orchard's trees bear in one season, and the fruit
/// salad's apricot, lost one spring, was a year from the next. Bought at Pierre's and set in a free spot, it bears
/// every day of the year four weeks later.
pub fn for_dishes(all: &crate::world::World, data: &crate::data::GameData, progress: &crate::data::perfection::Progress, mem: &Memory, built: bool) -> Option<Box<dyn Task>> {
    if !built {
        return None;
    }
    let taken: Vec<Pos> = mem.keep.iter().filter(|(k, _)| k.starts_with(UNDER_GLASS)).filter_map(|(_, v)| crate::base::lenient::tile(v).ok().flatten().as_ref().copied()).collect();
    let at = GLASS.iter().copied().find(|p| !taken.contains(p))?;
    let (sapling, _) = FRUIT_TREES
        .iter()
        .find(|(sapling, fruit)| crate::plan::goals::kitchen::unmade_takes(data, progress, fruit) && all.count(fruit) == 0 && mem.recall(&format!("{UNDER_GLASS}{sapling}")).is_null())?;
    let mut plant = crate::tasks::craft::Place::new(&format!("(O){sapling}"), "Greenhouse", at);
    plant.sapling = true;
    plant.remember = Some(format!("{UNDER_GLASS}{sapling}"));
    let plant = crate::plan::milestones::fetching(vec![(sapling.to_string(), 1)], Box::new(plant));
    if all.count(sapling) > 0 {
        return Some(plant);
    }
    let shop = crate::tasks::shop::Shopping::new("SeedShop", vec![crate::tasks::shop::Want::id(&format!("(O){sapling}"), 1, SAPLING_BUDGET)])?;
    Some(Box::new(crate::tasks::Sequence { label: format!("set a {sapling} sapling under the glass"), tasks: vec![Box::new(shop), plant] }))
}

/// A tile for a fruit tree: open ground off the plot and the paths, nothing growing or standing within two tiles.
pub fn orchard_spot(farm: &Grid, near: Pos, avoid: &HashSet<Pos>) -> Option<Pos> {
    let clear = crate::tasks::plot::keep_clear(farm);
    // (the tree and the eight around it on ground that can be dug; grass on it is cut before planting)
    let open = |p: Pos| {
        (-2..=2).all(|dx| (-2..=2).all(|dy| farm.passable(p.0 + dx, p.1 + dy) && !avoid.contains(&(p.0 + dx, p.1 + dy))))
            && (-1..=1).all(|dx| (-1..=1).all(|dy| matches!(farm.at(p.0 + dx, p.1 + dy), Tile::Soil | Tile::Floor | Tile::Grass) && farm.diggable(p.0 + dx, p.1 + dy)))
    };
    let mut spots: Vec<Pos> = (0..farm.h)
        .flat_map(|y| (0..farm.w).map(move |x| (x, y)))
        // (the game plants a tree only in ground that can be dug)
        .filter(|p| !clear.contains(p) && open(*p))
        .collect();
    spots.sort_by_key(|p| distance(*p, near));
    spots.first().copied()
}

/// One fruit tree a day while there is money: each bears something the shipping collection lacks.
pub fn plant_one(world: &crate::world::World, progress: &crate::data::perfection::Progress, mem: &Memory, farm: &Grid, keep: crate::plan::keep::Keep, fund: i64, out: &mut Vec<Box<dyn Task>>) {
    // (a tree bears four weeks after planting: those of the season after this one first, then the one after that)
    let order: [usize; 6] = match world.clock.season {
        crate::world::Season::Spring => [2, 3, 5, 4, 1, 0],
        crate::world::Season::Summer => [5, 4, 1, 0, 2, 3],
        _ => [1, 0, 2, 3, 5, 4],
    };
    // (a tree is planted for a fruit the collection lacks, or again where the orchard was cut down: `ORCHARD_AGAIN`)
    let again = !mem.recall(crate::plan::milestones::ORCHARD_AGAIN).is_null();
    let next =
        order.iter().map(|i| &crate::plan::milestones::ORCHARD[*i]).find(|(sapling, fruit, _)| (again || progress.shipped.is_missing(fruit)) && mem.recall(&format!("orchard_{sapling}")).is_null());
    let Some(&(sapling, _, price)) = next else { return };
    let id = format!("(O){sapling}");
    let held = world.count(&id) > 0;
    // (not out of what is saved once that is nearly together: a sapling a morning kept the purse just under the
    // Vault's twenty-five thousand for a week)
    let saved = if world.player.money * 10 >= fund * 7 { fund } else { 0 };
    if !held && world.player.money < price + crate::plan::milestones::ORCHARD_SPARE + saved {
        return;
    }
    let mut taken: HashSet<Pos> = crate::tasks::plot::from_json(mem.recall("plot")).into_iter().collect();
    taken.extend(crate::tasks::plot::from_json(mem.recall(crate::tasks::craft::BAD_SPOTS)));
    let home = farm.spot("bin").unwrap_or((farm.w / 2, farm.h / 2));
    // (in the orchard's row when one is laid out, and not before the strays have come out of the ground)
    if !crate::plan::goals::orchard::row(mem).is_empty() && !crate::plan::goals::orchard::strays(mem).is_empty() {
        return;
    }
    let Some(at) = crate::plan::goals::orchard::next_spot(mem).or_else(|| orchard_spot(farm, home, &taken)) else { return };
    let mut plant = crate::tasks::craft::Place::new(&id, "Farm", at);
    plant.sapling = true;
    plant.remember = Some(format!("orchard_{sapling}"));
    let mut tasks: Vec<Box<dyn Task>> = Vec::new();
    if !held {
        let Some(shop) = crate::tasks::shop::Shopping::new("SeedShop", vec![crate::tasks::shop::Want::id(&id, 1, price)]) else { return };
        // (the sapling wants a slot)
        tasks.push(Box::new(crate::tasks::upkeep::Tidy::new(keep, false)));
        tasks.push(Box::new(shop));
    }
    tasks.push(Box::new(plant));
    out.push(Box::new(crate::tasks::Sequence { label: "plant a fruit tree".to_string(), tasks }));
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
