//! Finding the way: A* inside one location's grid ([`path_to`], [`path_next_to`]), breadth-first distances for picking
//! the nearest of many targets ([`Distances`]), routes between locations through warps and doors ([`route`]), and which
//! parts of a location reach which ([`areas`]).

pub mod areas;
pub mod route;
pub mod sim;
pub mod travel;

use std::cmp::Reverse;
use std::collections::{BinaryHeap, HashMap, HashSet, VecDeque};

use crate::world::map::{distance, facing, Grid, Tile};
use crate::world::Pos;

pub use areas::Areas;
pub use route::{Link, WorldGraph};

/// Tiles to keep off besides the grid's own blocked ones (villagers standing in the way, a tile the bot failed to cross).
#[derive(Clone, Debug, Default)]
pub struct Avoid(pub HashSet<Pos>);

impl Avoid {
    /// No tiles to avoid.
    pub fn none() -> Self {
        Avoid::default()
    }

    /// Whether this tile is to be avoided.
    pub fn contains(&self, p: Pos) -> bool {
        self.0.contains(&p)
    }
}

/// Whether a tile may be walked on: passable and not avoided (or the goal, when a warp).
fn walkable(grid: &Grid, avoid: &Avoid, p: Pos, goal: Pos) -> bool {
    // a warp at the map's edge may sit on a tile the grid marks blocked: it can still be the goal
    (p == goal && grid.warp_at(p.0, p.1).is_some()) || (grid.passable(p.0, p.1) && !avoid.contains(p))
}

/// The tiles to walk from `from` to `to` (the start left out, the goal included), by A*. `None` if there is no way.
pub fn path_to(grid: &Grid, from: Pos, to: Pos, avoid: &Avoid) -> Option<Vec<Pos>> {
    if from == to {
        return Some(Vec::new());
    }
    if !grid.inside(to.0, to.1) {
        return None;
    }
    let mut open = BinaryHeap::new();
    let mut came: HashMap<Pos, Pos> = HashMap::new();
    let mut cost: HashMap<Pos, i64> = HashMap::new();
    cost.insert(from, 0);
    open.push(Reverse((distance(from, to), 0i64, from)));
    let limit = (grid.w * grid.h * 2).max(64);
    let mut expanded = 0;
    while let Some(Reverse((_, g, here))) = open.pop() {
        if here == to {
            let mut out = vec![here];
            let mut at = here;
            while let Some(&prev) = came.get(&at) {
                if prev == from {
                    break;
                }
                out.push(prev);
                at = prev;
            }
            out.reverse();
            return Some(out);
        }
        if g > *cost.get(&here).unwrap_or(&i64::MAX) {
            continue;
        }
        expanded += 1;
        if expanded > limit {
            return None;
        }
        for next in grid.neighbours(here) {
            if !walkable(grid, avoid, next, to) {
                continue;
            }
            // a turn costs a little: straight paths walk faster and look less erratic
            let turn = match came.get(&here) {
                Some(&prev) if facing(prev, here) != facing(here, next) => 1,
                _ => 0,
            };
            let ng = g + 10 + turn;
            if ng < *cost.get(&next).unwrap_or(&i64::MAX) {
                cost.insert(next, ng);
                came.insert(next, here);
                open.push(Reverse((ng + 10 * distance(next, to), ng, next)));
            }
        }
    }
    None
}

/// The way off a blocked tile (the game wakes the farmer in the bed, whose tiles are furniture to the map): across
/// furniture to the nearest open ground. `None` from open ground, or with no way off.
pub fn way_out(grid: &Grid, from: Pos, avoid: &Avoid) -> Option<Vec<Pos>> {
    if grid.passable(from.0, from.1) {
        return None;
    }
    let mut came: HashMap<Pos, Pos> = HashMap::new();
    let mut queue = VecDeque::from([from]);
    while let Some(here) = queue.pop_front() {
        for next in grid.neighbours(here) {
            if next == from || came.contains_key(&next) || avoid.contains(next) || grid.at(next.0, next.1) == Tile::Wall {
                continue;
            }
            came.insert(next, here);
            if grid.passable(next.0, next.1) {
                let mut path = vec![next];
                while let Some(&prev) = came.get(path.last()?).filter(|p| **p != from) {
                    path.push(prev);
                }
                path.reverse();
                return Some(path);
            }
            queue.push_back(next);
        }
    }
    None
}

/// What walking through a tile of debris costs, in steps: go round unless there is no way round.
const CLEARING: i64 = 40;

/// A way from `from` to `to` (or next to it) clearing weeds, stones and twigs that stand in it: the walk up to the first
/// piece of debris, and that piece's tile. `None` when even clearing opens no way, or there is nothing to clear.
pub fn clear_towards(grid: &Grid, from: Pos, to: Pos, beside: bool) -> Option<(Vec<Pos>, Pos)> {
    clear_at_cost(grid, from, to, beside, &Avoid::none(), CLEARING, &|_| false).map(|(walk, debris, _)| (walk, debris))
}

/// A tree felled on the way costs this many times a piece of debris (several swings, and the stump).
pub const TREE_TIMES: i64 = 4;

/// A shortcut through debris: the way to `to` (or next to it) when each weed, stone or twig cut costs `clearing` steps,
/// if that way cuts something and is shorter than the clean way by more than `margin` steps (or there is no clean way):
/// the walk up to the first piece, its tile, and the way's cost.
/// `fell(tile)`: a tree there may be cut down on the way.
pub fn shortcut(grid: &Grid, from: Pos, to: Pos, beside: bool, avoid: &Avoid, clearing: i64, margin: i64, fell: &dyn Fn(Pos) -> bool) -> Option<(Vec<Pos>, Pos, i64)> {
    let (walk, debris, cost) = clear_at_cost(grid, from, to, beside, avoid, clearing, fell)?;
    let clean = if beside { path_next_to(grid, from, to, avoid).map(|(p, _, _)| p.len() as i64) } else { path_to(grid, from, to, avoid).map(|p| p.len() as i64) };
    clean.is_none_or(|c| cost + margin < c).then_some((walk, debris, cost))
}

/// The cheapest way to `to` (or next to it) that cuts debris, when each piece costs `clearing` steps: the walk up to the first piece, its tile and the cost.
fn clear_at_cost(grid: &Grid, from: Pos, to: Pos, beside: bool, avoid: &Avoid, clearing: i64, fell: &dyn Fn(Pos) -> bool) -> Option<(Vec<Pos>, Pos, i64)> {
    let cuttable = |p: Pos| grid.at(p.0, p.1).debris() || (grid.at(p.0, p.1) == Tile::Tree && fell(p));
    let mut open = BinaryHeap::from([Reverse((0i64, from))]);
    let mut cost: HashMap<Pos, i64> = HashMap::from([(from, 0)]);
    let mut came: HashMap<Pos, Pos> = HashMap::new();
    while let Some(Reverse((g, here))) = open.pop() {
        if here == to || (beside && distance(here, to) == 1) {
            let mut path = vec![here];
            while let Some(&prev) = came.get(path.last()?) {
                path.push(prev);
            }
            path.reverse();
            // the walk ends before the first debris (the start is where the player stands)
            let first = path.iter().skip(1).position(|p| cuttable(*p))? + 1;
            return Some((path[1..first].to_vec(), path[first], g));
        }
        if g > cost[&here] {
            continue;
        }
        for next in grid.neighbours(here) {
            let tile = grid.at(next.0, next.1);
            if avoid.contains(next) {
                continue;
            }
            let step = if tile.passable() {
                1
            } else if tile.debris() && next != to {
                clearing
            } else if tile == Tile::Tree && next != to && fell(next) {
                clearing * TREE_TIMES
            } else {
                continue;
            };
            if cost.get(&next).is_none_or(|c| g + step < *c) {
                cost.insert(next, g + step);
                came.insert(next, here);
                open.push(Reverse((g + step, next)));
            }
        }
    }
    None
}

/// A way to stand next to `target` (to use a tool on it, talk to it, open it): the path, the tile to stand on and the
/// direction to face. Standing on the target is not allowed. Prefers the side reached soonest.
pub fn path_next_to(grid: &Grid, from: Pos, target: Pos, avoid: &Avoid) -> Option<(Vec<Pos>, Pos, i64)> {
    let mut best: Option<(Vec<Pos>, Pos, i64)> = None;
    for dir in [2, 0, 1, 3] {
        // stand on the target's far side from `dir`, facing `dir`
        let stand_tile = crate::world::map::step(target, (dir + 2) % 4);
        if stand_tile != from && (!grid.passable(stand_tile.0, stand_tile.1) || avoid.contains(stand_tile)) {
            continue;
        }
        if let Some(path) = path_to(grid, from, stand_tile, avoid) {
            if best.as_ref().is_none_or(|(p, _, _)| path.len() < p.len()) {
                best = Some((path, stand_tile, dir));
            }
        }
    }
    best
}

/// Walking distances from one tile to every tile it can reach (breadth first).
#[derive(Clone, Debug)]
pub struct Distances {
    /// steps to each reachable tile
    steps: HashMap<Pos, i64>,
}

impl Distances {
    /// Walking distances from `from` to every tile it can reach, keeping off the tiles to avoid.
    pub fn new(grid: &Grid, from: Pos, avoid: &Avoid) -> Distances {
        let mut steps = HashMap::new();
        steps.insert(from, 0);
        let mut queue = VecDeque::from([from]);
        while let Some(here) = queue.pop_front() {
            let d = steps[&here];
            for next in grid.neighbours(here) {
                if steps.contains_key(&next) || !grid.passable(next.0, next.1) || avoid.contains(next) {
                    continue;
                }
                steps.insert(next, d + 1);
                queue.push_back(next);
            }
        }
        Distances { steps }
    }

    /// Steps to a tile, if it can be reached.
    pub fn to(&self, p: Pos) -> Option<i64> {
        self.steps.get(&p).copied()
    }

    /// Steps to the nearest tile next to `target` (to act on it).
    pub fn next_to(&self, target: Pos) -> Option<i64> {
        let (x, y) = target;
        [(x, y + 1), (x, y - 1), (x - 1, y), (x + 1, y)].iter().filter_map(|p| self.to(*p)).min()
    }

    /// The target reached soonest (to stand next to), with its distance.
    pub fn nearest_next_to<'a, T>(&self, targets: impl IntoIterator<Item = &'a T>, pos: impl Fn(&T) -> Pos) -> Option<(&'a T, i64)>
    where
        T: 'a,
    {
        targets.into_iter().filter_map(|t| self.next_to(pos(t)).map(|d| (t, d))).min_by_key(|(_, d)| *d)
    }

    /// Every reachable tile with its steps.
    pub fn reachable(&self) -> impl Iterator<Item = (&Pos, &i64)> {
        self.steps.iter()
    }
}

/// Order targets for a walk that visits them all, greedily nearest-first from `start`.
#[cfg(test)]
pub fn tour(start: Pos, mut targets: Vec<Pos>) -> Vec<Pos> {
    let mut out = Vec::with_capacity(targets.len());
    let mut at = start;
    while !targets.is_empty() {
        let (i, _) = targets.iter().enumerate().min_by_key(|(_, p)| distance(at, **p)).unwrap();
        at = targets.swap_remove(i);
        out.push(at);
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn grid() -> Grid {
        Grid::from_rows("Test", &["##########", "#........#", "#.######.#", "#.#....#.#", "#.#.SS.#.#", "#...SS...#", "##########"])
    }

    #[test]
    fn out_of_the_bed() {
        let g = Grid::from_rows("FarmHouse", &["#######", "#..OO##", "#..OO##", "#######"]);
        assert_eq!(way_out(&g, (4, 1), &Avoid::none()), Some(vec![(3, 1), (2, 1)]));
        assert_eq!(way_out(&g, (1, 1), &Avoid::none()), None, "on open ground already");
        assert_eq!(way_out(&g, (4, 1), &Avoid(HashSet::from([(3, 1)]))), Some(vec![(4, 2), (3, 2), (2, 2)]));
    }

    #[test]
    fn finds_the_short_way_round() {
        let g = grid();
        let p = path_to(&g, (1, 1), (8, 5), &Avoid::none()).unwrap();
        assert_eq!(p.last(), Some(&(8, 5)));
        assert_eq!(p.len(), 11);
        for w in p.windows(2) {
            assert_eq!(distance(w[0], w[1]), 1);
        }
        assert!(p.iter().all(|t| g.passable(t.0, t.1)));
    }

    #[test]
    fn no_way_through_walls_or_avoided_tiles() {
        let g = grid();
        assert!(path_to(&g, (1, 1), (4, 4), &Avoid::none()).is_none());
        let mut avoid = Avoid::none();
        avoid.0.insert((1, 3));
        avoid.0.insert((8, 3));
        assert!(path_to(&g, (1, 1), (6, 5), &avoid).is_none());
        assert_eq!(path_to(&g, (3, 3), (3, 3), &avoid), Some(vec![]));
    }

    #[test]
    fn stands_next_to_a_target() {
        let g = grid();
        let (path, stand, dir) = path_next_to(&g, (1, 5), (4, 5), &Avoid::none()).unwrap();
        assert_eq!(stand, (3, 5));
        assert_eq!(dir, 1);
        assert_eq!(path, vec![(2, 5), (3, 5)]);
        // already there: an empty path
        let (path, stand, _) = path_next_to(&g, (3, 5), (4, 5), &Avoid::none()).unwrap();
        assert!(path.is_empty() && stand == (3, 5));
    }

    #[test]
    fn clears_a_way_through_debris() {
        let g = Grid::from_rows("Farm", &["#######", "#..S..#", "#..W..#", "#######"]);
        assert!(path_to(&g, (1, 1), (5, 1), &Avoid::none()).is_none());
        let (walk, debris) = clear_towards(&g, (1, 1), (5, 1), false).unwrap();
        assert_eq!(walk, vec![(2, 1)]);
        assert_eq!(debris, (3, 1));
        let (walk, debris) = clear_towards(&g, (2, 1), (5, 1), true).unwrap();
        assert!(walk.is_empty() && debris == (3, 1));
        assert!(clear_towards(&Grid::from_rows("Farm", &["#####", "#.#.#", "#####"]), (1, 1), (3, 1), false).is_none());
    }

    #[test]
    fn a_weed_cut_saves_a_detour() {
        // the clean way goes all round the bottom (ten steps); a weed cut makes it seven
        let g = Grid::from_rows("Farm", &["#######", "#..W..#", "#.###.#", "#.###.#", "#.....#", "#######"]);
        let (walk, debris, cost) = shortcut(&g, (1, 1), (5, 1), false, &Avoid::none(), 4, 2, &|_| false).unwrap();
        assert_eq!((walk, debris, cost), (vec![(2, 1)], (3, 1), 7));
        // a short way round is walked instead
        let near = Grid::from_rows("Farm", &["#######", "#..W..#", "#.....#", "#######"]);
        assert!(shortcut(&near, (1, 1), (5, 1), false, &Avoid::none(), 6, 2, &|_| false).is_none());
        // a tree in a doorway is felled when it may be, and never when it may not (a fruit tree)
        let gate = Grid::from_rows("Farm", &["#######", "#..F..#", "#.###.#", "#.###.#", "#.###.#", "#.###.#", "#.....#", "#######"]);
        assert!(shortcut(&gate, (1, 1), (5, 1), false, &Avoid::none(), 2, 2, &|_| false).is_none());
        assert_eq!(shortcut(&gate, (1, 1), (5, 1), false, &Avoid::none(), 2, 2, &|_| true).map(|s| s.1), Some((3, 1)));
    }

    #[test]
    fn distances_and_tours() {
        let g = grid();
        let d = Distances::new(&g, (1, 1), &Avoid::none());
        assert_eq!(d.to((8, 1)), Some(7));
        assert_eq!(d.to((4, 4)), None);
        assert_eq!(d.next_to((4, 5)), Some(6));
        let targets = vec![(4, 5), (5, 4)];
        let (t, _) = d.nearest_next_to(&targets, |p| *p).unwrap();
        assert_eq!(*t, (4, 5));
        assert_eq!(tour((0, 0), vec![(5, 5), (1, 0), (2, 2)]), vec![(1, 0), (2, 2), (5, 5)]);
    }
}
