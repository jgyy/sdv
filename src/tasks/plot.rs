//! Where on the farm to grow crops: compact rectangles of soil near the house, clear of the paths the bot walks every
//! day. The chosen tiles are kept in memory so the plot stays put from day to day and grows by new rectangles.

use std::collections::HashSet;

use serde_json::{json, Value};

use crate::base::JsonExt;
use crate::world::map::{distance, Grid, Tile};
use crate::world::Pos;

/// How far from the anchor a plot may be.
pub const SEARCH: i64 = 30;
/// Widest a plot rectangle grows (wider plots mean longer walks along each row).
pub const MAX_WIDTH: i64 = 10;

/// Tiles a plot may cover: soil, tilled soil, or debris on soil.
fn usable(grid: &Grid, x: i64, y: i64) -> bool {
    grid.diggable(x, y) && matches!(grid.at(x, y), Tile::Soil | Tile::Tilled | Tile::Weed | Tile::Stone | Tile::Twig)
}

/// The best rectangle of at least `size` usable tiles near `anchor`, keeping off `taken` and `keep_clear`.
/// Debris costs (it has to be cleared), distance from the anchor costs (it has to be walked every day).
pub fn choose(grid: &Grid, anchor: Pos, size: usize, taken: &HashSet<Pos>, keep_clear: &HashSet<Pos>) -> Vec<Pos> {
    if size == 0 {
        return Vec::new();
    }
    let w = ((size as f64).sqrt().ceil() as i64).clamp(1, MAX_WIDTH);
    let h = (size as i64 + w - 1) / w;
    let mut best: Option<(i64, Vec<Pos>)> = None;
    for top in (anchor.1 - SEARCH).max(0)..=(anchor.1 + SEARCH).min(grid.h - h) {
        'left: for left in (anchor.0 - SEARCH).max(0)..=(anchor.0 + SEARCH).min(grid.w - w) {
            let mut tiles = Vec::with_capacity((w * h) as usize);
            let mut debris = 0;
            for y in top..top + h {
                for x in left..left + w {
                    if !usable(grid, x, y) || taken.contains(&(x, y)) || keep_clear.contains(&(x, y)) {
                        continue 'left;
                    }
                    if grid.at(x, y).debris() {
                        debris += 1;
                    }
                    tiles.push((x, y));
                }
            }
            let centre = (left + w / 2, top + h / 2);
            // next to an existing plot is better than a separate field
            let joins = taken.iter().any(|t| tiles.iter().any(|p| distance(*t, *p) == 1));
            let cost = debris * 3 + distance(anchor, centre) * 2 - if joins { 10 } else { 0 };
            if best.as_ref().is_none_or(|(c, _)| cost < *c) {
                best = Some((cost, tiles));
            }
        }
    }
    let mut tiles = best.map(|(_, t)| t).unwrap_or_default();
    tiles.truncate(size);
    tiles
}

/// Tiles to keep free on the farm: around the house door, the shipping bin and the farm's exits.
pub fn keep_clear(grid: &Grid) -> HashSet<Pos> {
    let mut out = HashSet::new();
    let mut points: Vec<Pos> = grid.warps.iter().map(|w| (w.x, w.y)).collect();
    points.extend(grid.doors.iter().map(|d| (d.x, d.y)));
    points.extend(grid.spots.iter().map(|(_, x, y)| (*x, *y)));
    for (px, py) in points {
        for dy in -2..=3 {
            for dx in -2..=2 {
                out.insert((px + dx, py + dy));
            }
        }
    }
    out
}

pub fn to_json(tiles: &[Pos]) -> Value {
    json!(tiles.iter().map(|(x, y)| [x, y]).collect::<Vec<_>>())
}

pub fn from_json(v: &Value) -> Vec<Pos> {
    v.list().iter().filter_map(|p| match p.list() {
        [x, y, ..] => Some((x.int(), y.int())),
        _ => None,
    }).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn picks_clear_soil_near_the_anchor() {
        let g = Grid::from_rows("Farm", &[
            "################",
            "#,,,,,,,,,,,,,,#",
            "#,,,,,,SSS,,,,,#",
            "#,,,,,,SSS,,,,,#",
            "#,,,,,,,,,,,,,,#",
            "#......FF......#",
            "################",
        ]);
        let tiles = choose(&g, (3, 3), 9, &HashSet::new(), &HashSet::new());
        assert_eq!(tiles.len(), 9);
        assert!(tiles.iter().all(|&(x, y)| g.at(x, y) == Tile::Soil), "no stones when clean soil is as near: {tiles:?}");
        assert!(tiles.iter().all(|p| distance(*p, (3, 3)) <= 4));
        // a second field joins the first
        let taken: HashSet<Pos> = tiles.iter().copied().collect();
        let more = choose(&g, (3, 3), 6, &taken, &HashSet::new());
        assert_eq!(more.len(), 6);
        assert!(more.iter().all(|p| !taken.contains(p)));
        assert!(more.iter().any(|m| taken.iter().any(|t| distance(*m, *t) == 1)));
    }

    #[test]
    fn nothing_fits() {
        let g = Grid::from_rows("Farm", &["#####", "#...#", "#####"]);
        assert!(choose(&g, (2, 1), 4, &HashSet::new(), &HashSet::new()).is_empty());
        assert_eq!(from_json(&to_json(&[(1, 2), (3, 4)])), vec![(1, 2), (3, 4)]);
    }
}
