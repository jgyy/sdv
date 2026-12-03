//! Which walkable tiles of a location reach which. A location can fall apart into areas with no way between them: the
//! Backwoods' northern woods (the Mountain and Farm exits) and its strip along the bottom (the Bus Stop and Tunnel
//! exits). An exit seen from one area is out of reach from the other, though both are in the same location, so a route
//! between locations must only leave by exits in the area the player stands in.

use crate::world::map::Grid;
use crate::world::Pos;

/// Ground that can be got across: walkable, or debris the walker clears on the way (a green rain can wall the farmer
/// in with weeds, and a route must still be offered).
fn crossable(grid: &Grid, x: i64, y: i64) -> bool {
    grid.passable(x, y) || grid.at(x, y).debris()
}

/// The walkable tiles of a grid, numbered by connected area (0: not walkable).
#[derive(Clone, Debug)]
pub struct Areas {
    /// width of the grid in tiles
    w: i64,
    /// height of the grid in tiles
    h: i64,
    /// the area number of each tile, row by row
    id: Vec<u32>,
}

impl Areas {
    /// The areas of a grid.
    pub fn new(grid: &Grid) -> Areas {
        let (w, h) = (grid.w, grid.h);
        let mut id = vec![0u32; (w * h).max(0) as usize];
        let mut next = 0;
        for y in 0..h {
            for x in 0..w {
                if id[(y * w + x) as usize] != 0 || !crossable(grid, x, y) {
                    continue;
                }
                next += 1;
                id[(y * w + x) as usize] = next;
                let mut stack = vec![(x, y)];
                while let Some(here) = stack.pop() {
                    for (a, b) in grid.neighbours(here) {
                        let i = (b * w + a) as usize;
                        if id[i] == 0 && crossable(grid, a, b) {
                            id[i] = next;
                            stack.push((a, b));
                        }
                    }
                }
            }
        }
        Areas { w, h, id }
    }

    /// The area number of a tile (0: not walkable, or outside the grid).
    fn at(&self, (x, y): Pos) -> u32 {
        if x >= 0 && y >= 0 && x < self.w && y < self.h {
            self.id[(y * self.w + x) as usize]
        } else {
            0
        }
    }

    /// The areas a tile is in or beside: its own when walkable, else its walkable neighbours' (a door in a wall, a
    /// warp past the map's edge, a player standing on a warp tile).
    fn around(&self, p: Pos) -> Vec<u32> {
        let own = self.at(p);
        if own != 0 {
            return vec![own];
        }
        let (x, y) = p;
        let mut out: Vec<u32> = [(x, y - 1), (x + 1, y), (x, y + 1), (x - 1, y)].into_iter().map(|n| self.at(n)).filter(|&a| a != 0).collect();
        out.dedup();
        out
    }

    /// Can a player at `from` walk to the exit at `exit`? An exit with no walkable tile on or beside it never can (the
    /// game keeps old warps inside walls: the Bus Stop's at its outer edges, beside the ones in use). A player on a
    /// tile with nothing walkable around it cannot be judged, and counts as yes.
    pub fn connects(&self, from: Pos, exit: Pos) -> bool {
        let (a, b) = (self.around(from), self.around(exit));
        !b.is_empty() && (a.is_empty() || a.iter().any(|x| b.contains(x)))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn debris_does_not_cut_a_location_in_two() {
        let grid = Grid::from_rows("Farm", &["#######", "#..W..#", "#######"]);
        assert!(Areas::new(&grid).connects((1, 1), (5, 1)));
    }

    #[test]
    fn exits_in_another_area_are_out_of_reach() {
        // the Backwoods in small: woods above (exits to the Mountain, right, and the Farm, below the corridor) and a
        // strip below, walled off, with the exit to the Bus Stop past the right edge
        let grid = Grid::from_rows(
            "Backwoods",
            &[
                "##########", //
                "#........#", //
                "#........#", //
                "#.########", //
                "#.##......", //
                "#.########", //
            ],
        );
        let areas = Areas::new(&grid);
        let woods = (8, 1);
        assert!(areas.connects(woods, (9, 1)), "an exit on the woods' wall, beside a walkable tile");
        assert!(areas.connects(woods, (1, 6)), "the Farm exit past the bottom edge, at the corridor's end");
        assert!(!areas.connects(woods, (10, 4)), "the Bus Stop exit, past the edge of the walled-off strip");
        assert!(areas.connects((9, 4), (10, 4)), "but from the strip itself, it is");
        assert!(areas.connects((0, 0), (10, 4)), "a player with nothing walkable around cannot be judged");
        assert!(!areas.connects(woods, (5, 4)), "an exit inside a wall cannot be walked to");
    }
}
