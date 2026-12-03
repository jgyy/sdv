//! The mine's finders: the ore nodes and what each gives, and the nearest node, monster, boulder, obstacle and
//! stone worth walking to.

use std::collections::HashSet;

use crate::nav::Distances;
use crate::world::{Pos, Thing, World};

/// Stones that hold more than stone, by their ids: (node, what it gives). The game names every one of them "Stone":
/// a list of names ("Copper", "Iron" ...) matched none of them, "ore first" never happened, and iron stayed scarce.
pub(super) const NODES: [(&str, &str); 27] = [
    ("751", "378"),
    ("849", "378"),
    ("290", "380"),
    ("850", "380"),
    ("764", "384"),
    ("VolcanoGoldNode", "384"),
    ("765", "386"),
    ("95", "909"),
    ("BasicCoalNode0", "382"),
    ("BasicCoalNode1", "382"),
    ("VolcanoCoalNode0", "382"),
    ("VolcanoCoalNode1", "382"),
    ("2", "72"),
    ("4", "64"),
    ("6", "70"),
    ("8", "66"),
    ("10", "68"),
    ("12", "60"),
    ("14", "62"),
    ("44", "gem"),
    ("46", "mystic"),
    ("75", "535"),
    ("76", "536"),
    ("77", "537"),
    ("819", "749"),
    ("843", "848"),
    ("844", "848"),
];
/// Stone itself (the board asks for it too: every rock gives it).
pub(super) const STONE: &str = "390";
/// Steps out of the way a node is gone to before a ladder in sight is taken, when ore is wanted.
pub(super) const ORE_REACH: i64 = 15;
/// The same for the ore a quest asks for: wherever on the floor it lies.
pub(super) const GATHER_REACH: i64 = 80;

/// What a stone gives beside stone, when it is a node.
pub(super) fn node(stone: &Thing) -> Option<&'static str> {
    let id = stone.id.trim_start_matches("(O)");
    NODES.iter().find(|(n, _)| *n == id).map(|(_, gives)| *gives)
}

/// The nearest node worth leaving the way for: of the ore `asked` for wherever it is, any other when near.
pub(super) fn next_node<'a>(w: &'a World, dist: &Distances, skip: &HashSet<Pos>, asked: Option<&str>) -> Option<&'a Thing> {
    let nodes = w.here.objects.iter().filter(|o| o.kind == "stone" && !skip.contains(&(o.x, o.y)));
    nodes
        .filter_map(|o| {
            let gives = node(o)?;
            let d = dist.next_to((o.x, o.y))?;
            (d <= if asked == Some(gives) { GATHER_REACH } else { ORE_REACH }).then_some((d, o))
        })
        .min_by_key(|(d, _)| *d)
        .map(|(_, o)| o)
}

/// The monster nearest by the steps to it (or to beside it), of those not given up on: (steps, where it is).
/// (`bounty`: the monster a quest asks for is hunted however tough.)
pub(super) fn prey(w: &World, dist: &Distances, inert: &HashSet<Pos>, tough: i64, bounty: Option<&str>) -> Option<(i64, Pos)> {
    w.here
        .monsters
        .iter()
        .filter(|m| m.health > 0 && (m.health <= tough || bounty.is_some_and(|b| m.name.contains(b))) && !inert.contains(&(m.x, m.y)))
        .filter_map(|m| dist.next_to((m.x, m.y)).or(dist.to((m.x, m.y))).map(|d| (d, (m.x, m.y))))
        .min()
}

/// A boulder's tile that can be stood beside, the nearest.
pub(super) fn next_clump(grid: &crate::world::Grid, dist: &Distances, skip: &HashSet<Pos>) -> Option<Pos> {
    let tiles = (0..grid.h).flat_map(|y| (0..grid.w).map(move |x| (x, y)));
    tiles.filter(|p| grid.at(p.0, p.1) == crate::world::Tile::Clump && !skip.contains(p)).filter_map(|p| dist.next_to(p).map(|d| (d, p))).min().map(|(_, p)| p)
}

/// What bars the way when no stone can be got to: the nearest weed, barrel or crate beside where the farmer can walk
/// (the pickaxe breaks all three). A floor's way in is often one tile wide, and one of these in it shut the whole floor.
pub(super) fn next_obstacle<'a>(w: &'a World, dist: &Distances, skip: &HashSet<Pos>) -> Option<&'a Thing> {
    let in_the_way = w.here.objects.iter().filter(|o| matches!(o.kind.as_str(), "weed" | "container") && !skip.contains(&(o.x, o.y)));
    in_the_way.filter_map(|o| dist.next_to((o.x, o.y)).map(|d| (d, o))).min_by_key(|(d, _)| *d).map(|(_, o)| o)
}

/// The stone to break next: ore first if wanted, then the nearest.
pub(super) fn next_stone<'a>(w: &'a World, dist: &Distances, want_ore: bool, skip: &HashSet<Pos>) -> Option<&'a Thing> {
    let stones = w.here.objects.iter().filter(|o| o.kind == "stone" && !skip.contains(&(o.x, o.y)));
    let mut best: Option<(i64, &Thing)> = None;
    for s in stones {
        let Some(d) = dist.next_to((s.x, s.y)) else { continue };
        let cost = d - if want_ore && node(s).is_some() { 12 } else { 0 };
        if best.is_none_or(|(c, _)| cost < c) {
            best = Some((cost, s));
        }
    }
    best.map(|(_, s)| s)
}
