//! Tappers: set on a grown oak, maple or pine, one of each, they give oak resin, maple syrup and pine tar (three things
//! for the shipping collection, and what several recipes are made of). The machines' round collects them.

use serde_json::json;

use crate::nav::{Avoid, Distances};
use crate::tasks::{busy, place, Ctx, GoTo, Step, Task};
use crate::world::map::distance;
use crate::world::{Pos, TreeAt};

pub const TAPPER: &str = "(BC)105";
/// Where the bot remembers the tappers it set: a list of tree species.
pub const KEY: &str = "tappers";
/// The game's numbers for oak, maple and pine.
pub const SPECIES: [&str; 3] = ["1", "2", "3"];

/// Species already tapped, as remembered.
pub fn tapped(mem: &crate::tasks::Memory) -> Vec<String> {
    mem.recall(KEY).as_array().map(|a| a.iter().filter_map(|s| s.as_str().map(str::to_string)).collect()).unwrap_or_default()
}

/// The grown trees of a species that has no tapper yet.
pub fn candidates(trees: &[TreeAt]) -> Vec<&TreeAt> {
    let done: Vec<&str> = trees.iter().filter(|t| t.tapped).map(|t| t.species.as_str()).collect();
    trees.iter().filter(|t| t.kind == "tree" && t.stage >= 5 && !t.tapped && SPECIES.contains(&t.species.as_str()) && !done.contains(&t.species.as_str())).collect()
}

/// The trees kept standing when the farm is cleared: for each species with no tapper yet, the most grown one, nearest
/// to `near` (the house).
pub fn spared(trees: &[TreeAt], near: Pos) -> Vec<Pos> {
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
    goto: Option<GoTo>,
    target: Option<(Pos, String)>,
    tries: i64,
}

impl SetTapper {
    pub fn new() -> SetTapper {
        SetTapper::default()
    }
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
            let trees = candidates(&w.here.trees);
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn one_tapper_a_species() {
        let tree = |x: i64, species: &str, stage: i64, tapped: bool| TreeAt { x, y: 1, kind: "tree".to_string(), stage, fruit: 0, tapped, species: species.to_string() };
        let trees = vec![tree(1, "1", 5, true), tree(2, "1", 5, false), tree(3, "2", 3, false), tree(4, "3", 5, false)];
        let c: Vec<i64> = candidates(&trees).iter().map(|t| t.x).collect();
        assert_eq!(c, vec![4], "oak is tapped, the maple not grown");
        // cleared, the farm keeps a tree for each tapper still to come: the grown one, nearest the house
        let more = vec![tree(1, "1", 5, true), tree(2, "1", 5, false), tree(3, "2", 3, false), tree(9, "2", 5, false), tree(4, "3", 5, false), tree(6, "3", 5, false)];
        assert_eq!(spared(&more, (7, 1)), vec![(9, 1), (6, 1)]);
    }
}
