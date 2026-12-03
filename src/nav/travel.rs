//! What walking really costs: steps along each location's tiles, chained through the world graph's exits.
//!
//! The route planner in [`route`](super::route) prices the way between two exits of a location by straight-line
//! distance, so an exit across a river or behind a cliff looks near, and a walk sets off for it only to find a dead end.
//! Here every exit of a location gets a step field (breadth first over the tiles, from the exit outwards), so the cost
//! of reaching it from anywhere is a lookup, and an exit that cannot be reached at all is never chosen. Fields are
//! cached by exit and redone when the location's tiles are read again.
//!
//! The same costs order a day's stops: [`tour`] finds a short open path through several places (nearest first,
//! improved by 2-opt and by moving single stops), the way the visits and errands are ordered.

use std::cmp::Reverse;
use std::collections::{BinaryHeap, HashMap};
use std::rc::Rc;

use crate::nav::route::{leads_on, Link, WorldGraph};
use crate::world::map::{distance, Grid, Tile};
use crate::world::Pos;

/// Steps a warp or a door costs on top of the walk to it (the screen fades out and in, a door is opened).
pub const HOP: i64 = 6;
/// Steps a weed, stone or twig in the way costs (it is cut on the way, when there is no way round).
pub const DEBRIS: i64 = 12;
/// Steps a wild tree in the way costs (felled on the way, stump and all).
pub const TREE: i64 = 30;
/// Steps the farmer walks in ten game minutes, about (measured live: see `sdvbot route`).
pub const STEPS_PER_10_MIN: f64 = 36.0;

/// Game minutes a walk of `steps` takes.
pub fn minutes(steps: i64) -> i64 {
    (steps as f64 * 10.0 / STEPS_PER_10_MIN).round() as i64
}

/// Steps from every tile of a location to one place in it (`u32::MAX`: no way).
#[derive(Clone, Debug)]
pub struct Field {
    /// width of the location in tiles
    w: i64,
    /// height of the location in tiles
    h: i64,
    /// the steps from each tile, row by row
    steps: Vec<u32>,
}

impl Field {
    /// Steps to the nearest of `seeds` (each with the steps it starts at), through passable tiles and, dearly, debris.
    pub fn new(grid: &Grid, seeds: &[(Pos, u32)]) -> Field {
        let (w, h) = (grid.w, grid.h);
        let mut steps = vec![u32::MAX; (w * h).max(0) as usize];
        let mut heap = BinaryHeap::new();
        for &(p, s) in seeds {
            if grid.inside(p.0, p.1) && s < steps[(p.1 * w + p.0) as usize] {
                steps[(p.1 * w + p.0) as usize] = s;
                heap.push(Reverse((s, p)));
            }
        }
        while let Some(Reverse((s, here))) = heap.pop() {
            if s > steps[(here.1 * w + here.0) as usize] {
                continue;
            }
            for next in grid.neighbours(here) {
                let tile = grid.at(next.0, next.1);
                // (a wild tree too: the bridge marks fruit trees and tapped ones as objects)
                let step = if tile.passable() {
                    1
                } else if tile.debris() {
                    DEBRIS as u32
                } else if tile == Tile::Tree {
                    TREE as u32
                } else {
                    continue;
                };
                let i = (next.1 * w + next.0) as usize;
                if s + step < steps[i] {
                    steps[i] = s + step;
                    heap.push(Reverse((s + step, next)));
                }
            }
        }
        Field { w, h, steps }
    }

    /// The field of a place to stand on (`beside`: to stand next to). A tile that cannot be stood on (a warp at the
    /// map's edge, a door, a counter) is reached from beside it either way.
    pub fn to(grid: &Grid, at: Pos, beside: bool) -> Field {
        let mut seeds: Vec<(Pos, u32)> = Vec::new();
        if !beside && grid.passable(at.0, at.1) {
            seeds.push((at, 0));
        }
        let extra = if beside { 0 } else { 1 };
        // (a door with a tree grown up before it, or weeds: reached by felling or cutting them)
        let cost = |n: Pos| match grid.at(n.0, n.1) {
            t if t.passable() => Some(0),
            t if t.debris() => Some(DEBRIS as u32),
            Tile::Tree => Some(TREE as u32),
            _ => None,
        };
        seeds.extend(grid.neighbours(at).filter_map(|n| cost(n).map(|c| (n, extra + c))));
        Field::new(grid, &seeds)
    }

    /// Steps from `p` (or from beside it, when it is a tile not stood on: a bed, a warp).
    pub fn from(&self, p: Pos) -> Option<i64> {
        let at = |x: i64, y: i64| (x >= 0 && y >= 0 && x < self.w && y < self.h).then(|| self.steps[(y * self.w + x) as usize]).filter(|s| *s != u32::MAX);
        if let Some(s) = at(p.0, p.1) {
            return Some(s as i64);
        }
        [(0, -1), (1, 0), (0, 1), (-1, 0)].iter().filter_map(|(dx, dy)| at(p.0 + dx, p.1 + dy)).min().map(|s| s as i64 + 1)
    }
}

/// Fields kept at most.
const MAX_FIELDS: usize = 4000;

/// Fields worked out so far, by location and place, with the grid they were worked out on.
#[derive(Default)]
pub struct Fields {
    /// the fields by location, place and whether the walk ends beside it, with the grid each was worked out on
    cache: HashMap<(String, Pos, bool), (*const Grid, Rc<Field>)>,
}

impl Fields {
    /// The field of steps to a place, from the cache when it was worked out on the same grid.
    pub fn get(&mut self, grid: &Rc<Grid>, at: Pos, beside: bool) -> Rc<Field> {
        let key = (grid.name.clone(), at, beside);
        let ptr = Rc::as_ptr(grid);
        if let Some((p, f)) = self.cache.get(&key) {
            if *p == ptr {
                return f.clone();
            }
        }
        let f = Rc::new(Field::to(grid, at, beside));
        // (villagers' tiles change all day: the cache is not let grow without end)
        if self.cache.len() >= MAX_FIELDS {
            self.cache.clear();
        }
        self.cache.insert(key, (ptr, f.clone()));
        f
    }
}

/// Where a walk is going: a location, or a tile in it (to stand on, or next to).
#[derive(Clone, Debug, PartialEq)]
pub struct Goal {
    /// the location to reach
    pub location: String,
    /// the tile to reach, and whether standing beside it will do
    pub tile: Option<(Pos, bool)>,
}

impl Goal {
    /// Any way in to a location.
    pub fn location(name: &str) -> Goal {
        Goal { location: name.to_string(), tile: None }
    }

    /// A tile of a location, or the tile beside it.
    pub fn tile(name: &str, at: Pos, beside: bool) -> Goal {
        Goal { location: name.to_string(), tile: Some((at, beside)) }
    }
}

/// The way and the steps to a goal.
#[derive(Clone, Debug, PartialEq)]
pub struct Way {
    /// the exits taken one after another
    pub links: Vec<Link>,
    /// the steps the walk takes in all
    pub steps: i64,
}

/// Finds ways with true step costs. `grids` gives a location's tiles (`None`: unknown, priced by straight lines);
/// `allowed(location, exit)` says whether an exit may be taken now (shut doors, festival ground ...).
pub struct Travel<'a> {
    /// the exits and doors between locations
    pub graph: &'a WorldGraph,
    /// gives a location's tiles
    pub grids: &'a mut dyn FnMut(&str) -> Option<Rc<Grid>>,
    /// the fields worked out so far
    pub fields: &'a mut Fields,
    /// whether an exit may be taken now
    pub allowed: &'a dyn Fn(&Link) -> bool,
}

impl Travel<'_> {
    /// Steps from `from` to `to` inside one location: `None` when there is no way (or the grid says so).
    fn within(&mut self, location: &str, from: Pos, to: Pos, beside: bool) -> Option<i64> {
        match (self.grids)(location) {
            Some(grid) => self.fields.get(&grid, to, beside).from(from),
            None => Some(distance(from, to)),
        }
    }

    /// The cheapest way from `start` (standing at `pos`) to `goal` at `time` (hhmm; doors keep their hours).
    pub fn way(&mut self, start: &str, pos: Pos, goal: &Goal, time: i64) -> Option<Way> {
        let finish = |me: &mut Self, location: &str, at: Pos| -> Option<i64> {
            match goal.tile {
                Some((tile, beside)) => me.within(location, at, tile, beside),
                None => Some(0),
            }
        };
        if start == goal.location {
            if let Some(s) = finish(self, start, pos) {
                return Some(Way { links: Vec::new(), steps: s });
            }
        }
        // Dijkstra over (location, tile arrived at); the goal is a node of its own, reached from any arrival in it
        let mut best: HashMap<(String, Pos), i64> = HashMap::new();
        let mut back: HashMap<(String, Pos), ((String, Pos), Link)> = HashMap::new();
        let mut heap: BinaryHeap<Reverse<(i64, String, Pos, bool)>> = BinaryHeap::new();
        best.insert((start.to_string(), pos), 0);
        heap.push(Reverse((0, start.to_string(), pos, false)));
        let mut done: Option<(i64, (String, Pos))> = None;
        while let Some(Reverse((cost, here, at, finished))) = heap.pop() {
            if finished {
                done = Some((cost, (here, at)));
                break;
            }
            if cost > *best.get(&(here.clone(), at)).unwrap_or(&i64::MAX) {
                continue;
            }
            if here == goal.location && (here != start || at != pos) {
                if let Some(s) = finish(self, &here, at) {
                    heap.push(Reverse((cost + s, here.clone(), at, true)));
                }
                // (a way in that cannot reach the goal tile walks on through the location to another way in)
            }
            let links: Vec<Link> = self.graph.links.get(&here).cloned().unwrap_or_default();
            for link in links {
                if link.to != goal.location && !leads_on(&goal.location, &here, &link.to) {
                    continue;
                }
                if link.door && !link.open_at(time) || !(self.allowed)(&link) {
                    continue;
                }
                // a door is opened from beside it; a warp is walked onto (or up to, at the map's edge)
                let Some(walk) = self.within(&here, at, link.exit(), link.door) else { continue };
                let next = cost + walk + HOP;
                let key = (link.to.clone(), link.arrival());
                if next < *best.get(&key).unwrap_or(&i64::MAX) {
                    best.insert(key.clone(), next);
                    back.insert(key.clone(), ((here.clone(), at), link.clone()));
                    heap.push(Reverse((next, link.to.clone(), link.arrival(), false)));
                }
            }
        }
        let (steps, mut key) = done?;
        let mut links = Vec::new();
        while let Some((prev, link)) = back.get(&key) {
            links.push(link.clone());
            key = prev.clone();
        }
        links.reverse();
        Some(Way { links, steps })
    }

    /// Steps from one place to another (`None`: no way).
    #[cfg(test)]
    pub fn steps(&mut self, start: &str, pos: Pos, goal: &Goal, time: i64) -> Option<i64> {
        self.way(start, pos, goal, time).map(|w| w.steps)
    }
}

/// What a leg with no way counts as in a tour (such stops go last).
pub const NO_WAY: i64 = 1_000_000;

/// A short open path through `n` stops starting from a fixed start (index `n` in `cost`): `cost(a, b)` is the steps
/// from stop `a` (or the start, `n`) to stop `b`. Nearest first, then 2-opt and single moves while they shorten it.
/// Unreachable legs should cost a lot, not be left out.
pub fn tour(n: usize, cost: &dyn Fn(usize, usize) -> i64) -> Vec<usize> {
    if n <= 1 {
        return (0..n).collect();
    }
    let mut order: Vec<usize> = Vec::with_capacity(n);
    let mut left: Vec<usize> = (0..n).collect();
    let mut at = n;
    while let Some((i, _)) = left.iter().enumerate().min_by_key(|(_, s)| cost(at, **s)) {
        at = left.swap_remove(i);
        order.push(at);
    }
    improve(&mut order, n, cost);
    order
}

/// Game minutes spent at each stop of a round of visits (the talk, the gift).
pub const AT_STOP_MIN: i64 = 4;

/// A tour of stops that move about (villagers on their schedules): ordered by where each stands now, then again by
/// where each will be when the tour reaches it, twice. `spot(stop, minutes from now)` is where a stop will be then;
/// `way(from, to)` the steps between two places (`None`: no way). Returns the order and its steps.
pub fn moving_tour(
    n: usize,
    start: &(String, Pos),
    spot: &mut dyn FnMut(usize, i64) -> Option<(String, Pos)>,
    way: &mut dyn FnMut(&(String, Pos), &(String, Pos)) -> Option<i64>,
) -> (Vec<usize>, i64) {
    let mut at: Vec<Option<(String, Pos)>> = (0..n).map(|i| spot(i, 0)).collect();
    let mut order: Vec<usize> = Vec::new();
    let mut steps = 0;
    for pass in 0..3 {
        let mut legs = vec![vec![NO_WAY; n]; n + 1];
        for b in 0..n {
            let Some(to) = at[b].clone() else { continue };
            legs[n][b] = way(start, &to).unwrap_or(NO_WAY);
            for a in (0..n).filter(|a| *a != b) {
                if let Some(from) = at[a].clone() {
                    legs[a][b] = way(&from, &to).unwrap_or(NO_WAY);
                }
            }
        }
        order = tour(n, &|a, b| legs[a][b]);
        // (the legs that can be walked: stops with no way go last and are not counted)
        steps = length(&order, n, &|a, b| if legs[a][b] >= NO_WAY { 0 } else { legs[a][b] });
        if pass == 2 {
            break;
        }
        // when each stop is reached on this order, and where it will be by then
        let mut clock = 0;
        let mut prev = n;
        for &s in &order {
            if legs[prev][s] >= NO_WAY {
                break;
            }
            clock += minutes(legs[prev][s]) + AT_STOP_MIN;
            if let Some(then) = spot(s, clock) {
                at[s] = Some(then);
            }
            prev = s;
        }
    }
    (order, steps)
}

/// Where a villager will be `ahead` minutes after `now` (hhmm) by their day's schedule ([time, location, x, y] stops):
/// the place of the last stop begun by then. `None` when no stop has begun (they stay where they are).
pub fn scheduled_at(stops: &[(i64, String, Pos)], now: i64, ahead: i64) -> Option<(String, Pos)> {
    let then = crate::world::time_of(crate::world::minutes_of(now) + ahead);
    stops.iter().rfind(|s| s.0 <= then && !s.1.is_empty()).map(|s| (s.1.clone(), s.2))
}

/// The steps of an open path from the start through `order`.
pub fn length(order: &[usize], start: usize, cost: &dyn Fn(usize, usize) -> i64) -> i64 {
    let mut at = start;
    let mut sum = 0;
    for &s in order {
        sum += cost(at, s);
        at = s;
    }
    sum
}

/// Improve the order of stops by trying reversed stretches and moved stops, until none shortens the path.
fn improve(order: &mut Vec<usize>, start: usize, cost: &dyn Fn(usize, usize) -> i64) {
    let mut best = length(order, start, cost);
    // (costs are not symmetric across doors with hours, so every candidate is priced in full)
    for _ in 0..50 {
        let mut better = false;
        // 2-opt: reverse a stretch
        for i in 0..order.len() {
            for j in i + 1..order.len() {
                order[i..=j].reverse();
                let l = length(order, start, cost);
                if l < best {
                    best = l;
                    better = true;
                } else {
                    order[i..=j].reverse();
                }
            }
        }
        // move one stop elsewhere
        for i in 0..order.len() {
            for j in 0..order.len() {
                if i == j {
                    continue;
                }
                let s = order.remove(i);
                order.insert(j, s);
                let l = length(order, start, cost);
                if l < best {
                    best = l;
                    better = true;
                } else {
                    let s = order.remove(j);
                    order.insert(i, s);
                }
            }
        }
        if !better {
            break;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    /// Two rooms joined by a corridor: the exit to the east is near in a straight line but behind a wall.
    fn world() -> (WorldGraph, HashMap<String, Rc<Grid>>) {
        let graph = WorldGraph::parse(&json!({"locations": {
            "A": [{"x": 9, "y": 1, "to": "B", "tx": 0, "ty": 1}, {"x": 1, "y": 5, "to": "C", "tx": 1, "ty": 0}],
            "B": [{"x": 0, "y": 1, "to": "A", "tx": 8, "ty": 1}],
            "C": [{"x": 1, "y": 0, "to": "A", "tx": 1, "ty": 4}, {"x": 9, "y": 2, "to": "B", "tx": 0, "ty": 2}]
        }}));
        let mut grids = HashMap::new();
        grids.insert("A".to_string(), Rc::new(Grid::from_rows("A", &["##########", "#....#....", "#....#...#", "#....#...#", "#........#", "#.########"])));
        grids.insert("B".to_string(), Rc::new(Grid::from_rows("B", &[".....", ".....", "....."])));
        grids.insert("C".to_string(), Rc::new(Grid::from_rows("C", &["#.########", "#.........", "##########"])));
        (graph, grids)
    }

    #[test]
    fn fields_go_round_walls() {
        let g = Grid::from_rows("A", &["#####", "#.#.#", "#.#.#", "#...#", "#####"]);
        let f = Field::to(&g, (3, 1), false);
        assert_eq!(f.from((1, 1)), Some(6));
        assert_eq!(f.from((3, 1)), Some(0));
        let f = Field::to(&g, (3, 1), true);
        assert_eq!(f.from((1, 1)), Some(5), "beside it is one step short");
        let walled = Grid::from_rows("A", &["#####", "#.#.#", "#####"]);
        assert_eq!(Field::to(&walled, (3, 1), false).from((1, 1)), None);
        let blocked_door = Grid::from_rows("A", &["#####", "##O##", "#.F.#", "#####"]);
        assert_eq!(Field::to(&blocked_door, (2, 1), true).from((1, 2)), Some(TREE + 1), "the tree before the door is felled");
        let weedy = Grid::from_rows("A", &["#####", "#.W.#", "#####"]);
        assert_eq!(Field::to(&weedy, (3, 1), false).from((1, 1)), Some(DEBRIS + 1));
    }

    #[test]
    fn ways_follow_the_tiles() {
        let (graph, grids) = world();
        let mut fields = Fields::default();
        let mut get = |l: &str| grids.get(l).cloned();
        let mut t = Travel { graph: &graph, grids: &mut get, fields: &mut fields, allowed: &|_| true };
        // from the west room, the east exit is through the corridor at the bottom
        let w = t.way("A", (1, 1), &Goal::location("B"), 1000).unwrap();
        let hops: Vec<&str> = w.links.iter().map(|l| l.to.as_str()).collect();
        assert_eq!(hops, vec!["B"]);
        assert_eq!(w.steps, 14 + HOP, "down, along and up: not the 8 a straight line says");
        // a goal tile in the location
        let s = t.steps("A", (1, 1), &Goal::tile("B", (4, 2), false), 1000).unwrap();
        assert_eq!(s, 14 + HOP + 1 + 4);
        assert_eq!(t.steps("A", (1, 1), &Goal::tile("A", (3, 3), true), 1000), Some(3));
    }

    #[test]
    fn exits_not_allowed_are_gone_round() {
        let (graph, grids) = world();
        let mut fields = Fields::default();
        let mut get = |l: &str| grids.get(l).cloned();
        let no_east = |l: &Link| !(l.from == "A" && l.to == "B");
        let mut t = Travel { graph: &graph, grids: &mut get, fields: &mut fields, allowed: &no_east };
        let w = t.way("A", (1, 1), &Goal::location("B"), 1000).unwrap();
        let hops: Vec<&str> = w.links.iter().map(|l| l.to.as_str()).collect();
        assert_eq!(hops, vec!["C", "B"]);
    }

    #[test]
    fn tours_are_short() {
        // stops on a line, given out of order: the tour walks them in order
        let at = [5i64, 1, 9, 3, 7];
        let cost = |a: usize, b: usize| {
            let from = if a == at.len() { 0 } else { at[a] };
            (from - at[b]).abs()
        };
        let order = tour(at.len(), &cost);
        let walked: Vec<i64> = order.iter().map(|i| at[*i]).collect();
        assert_eq!(walked, vec![1, 3, 5, 7, 9]);
        assert_eq!(length(&order, at.len(), &cost), 9);
        assert!(tour(0, &cost).is_empty());
    }

    #[test]
    fn villagers_are_met_where_they_will_be() {
        let stops = vec![(900, "Town".to_string(), (10, 10)), (1300, "Saloon".to_string(), (5, 5))];
        assert_eq!(scheduled_at(&stops, 1000, 0), Some(("Town".to_string(), (10, 10))));
        assert_eq!(scheduled_at(&stops, 1200, 90), Some(("Saloon".to_string(), (5, 5))));
        assert_eq!(scheduled_at(&stops, 800, 30), None);
        // two villagers on a line: one walks away from the start, the other towards it
        let start = ("L".to_string(), (0, 0));
        let mut spot = |i: usize, ahead: i64| Some(("L".to_string(), if i == 0 { (100 + ahead, 0) } else { (100 - ahead.min(90), 0) }));
        let mut way = |a: &(String, Pos), b: &(String, Pos)| Some((a.1 .0 - b.1 .0).abs());
        let (order, _) = moving_tour(2, &start, &mut spot, &mut way);
        assert_eq!(order, vec![1, 0], "the one coming nearer first");
    }

    #[test]
    fn minutes_of_steps() {
        assert_eq!(minutes(0), 0);
        assert_eq!(minutes(STEPS_PER_10_MIN as i64 * 6), 60);
    }
}
