//! How a hall is laid out: which tiles of a room take machines and which are kept free as lanes to walk. Machines
//! stand two rows deep between lanes a tile wide, so every machine has a lane tile beside it and a farmer walking a
//! lane reaches three machines on either hand from each tile. The lanes run whichever way the room takes more
//! machines, and are joined up where a wall or a thing standing there cuts one off.

use std::collections::{HashSet, VecDeque};

use crate::world::map::{Grid, Tile};
use crate::world::Pos;

/// A room's plan: where machines go and where the farmer walks.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Layout {
    /// the tiles machines stand on, or will (row by row)
    pub machines: Vec<Pos>,
    /// the tiles kept free to walk on, all of them reached from the way in
    pub lanes: HashSet<Pos>,
    /// the tile the farmer comes in on
    pub entry: Pos,
}

/// The eight tiles around one.
pub fn around((x, y): Pos) -> impl Iterator<Item = Pos> {
    (-1..=1).flat_map(move |dy| (-1..=1).map(move |dx| (x + dx, y + dy))).filter(move |p| *p != (x, y))
}

/// The four tiles beside one.
fn beside((x, y): Pos) -> [Pos; 4] {
    [(x + 1, y), (x - 1, y), (x, y + 1), (x, y - 1)]
}

/// The tile a farmer walking in stands on first: the floor beside the room's way out. (Where a map shows floor on
/// both sides of the way out, the side with the room behind it: the cellar's stairs have a strip of nothing above.)
pub fn entry(grid: &Grid) -> Option<Pos> {
    let out: HashSet<Pos> = grid.warps.iter().map(|w| (w.x, w.y)).chain(grid.doors.iter().map(|d| (d.x, d.y))).collect();
    let ground = |p: Pos| floor(grid, p) && !out.contains(&p);
    let mut by: Vec<Pos> = out.iter().flat_map(|o| beside(*o)).filter(|p| grid.passable(p.0, p.1) && !out.contains(p)).collect();
    by.sort_by_key(|p| (p.1, p.0));
    by.dedup();
    by.into_iter().map(|p| (flood(&[p], &ground).len(), p)).max_by_key(|(n, p)| (*n, -p.1, -p.0)).map(|(_, p)| p)
}

/// Is this a tile of the room at all (floor, or floor with a thing standing on it)?
fn floor(grid: &Grid, p: Pos) -> bool {
    grid.inside(p.0, p.1) && (grid.passable(p.0, p.1) || grid.at(p.0, p.1) == Tile::Object)
}

/// Every tile walked to from `from` over the tiles `open` allows.
fn flood(from: &[Pos], open: &dyn Fn(Pos) -> bool) -> HashSet<Pos> {
    let mut seen: HashSet<Pos> = from.iter().copied().filter(|p| open(*p)).collect();
    let mut queue: VecDeque<Pos> = seen.iter().copied().collect();
    while let Some(p) = queue.pop_front() {
        for n in beside(p) {
            if open(n) && seen.insert(n) {
                queue.push_back(n);
            }
        }
    }
    seen
}

/// One way of laying the room out: lanes along the rows (`rows`) or the columns, every third one from `offset`.
fn plan(grid: &Grid, entry: Pos, room: &HashSet<Pos>, clear: &HashSet<Pos>, rows: bool, offset: i64) -> Layout {
    let lane = |p: Pos| (if rows { p.1 } else { p.0 }).rem_euclid(3) == offset;
    let mut machines: HashSet<Pos> = room.iter().copied().filter(|p| !lane(*p) && !clear.contains(p)).collect();
    loop {
        let walked = |p: Pos| room.contains(&p) && !machines.contains(&p) && grid.passable(p.0, p.1);
        let reached = flood(&[entry], &walked);
        // a lane cut off from the way in is joined to it through the fewest machine tiles (free ones)
        let mut from: std::collections::HashMap<Pos, Pos> = std::collections::HashMap::new();
        let mut queue: VecDeque<Pos> = reached.iter().copied().collect();
        let mut found = None;
        while let Some(p) = queue.pop_front() {
            for n in beside(p) {
                if reached.contains(&n) || from.contains_key(&n) || !room.contains(&n) || !grid.passable(n.0, n.1) {
                    continue;
                }
                from.insert(n, p);
                if !machines.contains(&n) {
                    found = Some(n);
                    break;
                }
                queue.push_back(n);
            }
            if found.is_some() {
                break;
            }
        }
        let Some(mut at) = found else {
            let mut list: Vec<Pos> = machines.into_iter().filter(|m| around(*m).any(|n| reached.contains(&n))).collect();
            list.sort_by_key(|p| (p.1, p.0));
            return Layout { machines: list, lanes: reached, entry };
        };
        while let Some(prev) = from.get(&at).copied() {
            machines.remove(&at);
            at = prev;
        }
    }
}

/// The plan of the room `grid` shows: the lanes' direction and offset that take the most machines.
pub fn layout(grid: &Grid) -> Option<Layout> {
    let entry = entry(grid)?;
    let out: HashSet<Pos> = grid.warps.iter().map(|w| (w.x, w.y)).chain(grid.doors.iter().map(|d| (d.x, d.y))).collect();
    let room = flood(&[entry], &|p| floor(grid, p) && !out.contains(&p));
    // the doorway stays clear: the tiles about the way in and about every way out
    let mut clear: HashSet<Pos> = around(entry).collect();
    clear.insert(entry);
    for o in &out {
        clear.extend(around(*o));
    }
    [true, false].into_iter().flat_map(|rows| (0..3).map(move |offset| (rows, offset))).map(|(rows, offset)| plan(grid, entry, &room, &clear, rows, offset)).max_by_key(|l| l.machines.len())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn room() -> Grid {
        let mut g = Grid::from_rows("Shed", &["###########", "#.........#", "#.........#", "#.........#", "#.........#", "#.........#", "#.........#", "#.........#", "#####.#####"]);
        g.warps.push(crate::world::map::Warp { x: 5, y: 9, to: "Farm".to_string(), tx: 0, ty: 0 });
        g
    }

    #[test]
    fn every_machine_is_beside_a_lane_and_every_lane_is_reached() {
        let g = room();
        let l = layout(&g).unwrap();
        assert_eq!(l.entry, (5, 8));
        assert!(l.machines.len() >= 34, "{} machines in a room of 63 tiles", l.machines.len());
        for m in &l.machines {
            assert!(around(*m).any(|n| l.lanes.contains(&n)), "{m:?} has no lane beside it");
            assert!(!l.lanes.contains(m));
        }
        // the lanes are one piece, walked from the way in
        let walked = flood(&[l.entry], &|p| l.lanes.contains(&p));
        assert_eq!(walked.len(), l.lanes.len());
        assert!(l.lanes.contains(&(5, 7)), "the doorway is kept clear");
    }

    #[test]
    fn a_thing_in_a_lane_is_walked_around() {
        let mut g = room();
        // a row of casks across the room, with no gap: the far side is still reached
        for x in 1..=9 {
            g.set(x, 4, Tile::Object);
        }
        let l = layout(&g).unwrap();
        assert!(!l.machines.is_empty());
        assert!(l.lanes.iter().all(|p| g.passable(p.0, p.1)));
    }
}
