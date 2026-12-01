//! A location's tiles as `/map` sends them: one character per tile, plus its warps, doors and action tiles.
//!
//! | char | tile | passable |
//! |---|---|---|
//! | `#` | wall, cliff, building | no |
//! | `~` | water | no |
//! | `.` | floor | yes |
//! | `,` | soil that can be tilled | yes |
//! | `=` | tilled soil (crops on it are walked over) | yes |
//! | `+` | an object the player walks over (flooring, a passable forage) | yes |
//! | `g` | grass (the scythe cuts it) | yes |
//! | `s` | a wild tree's seed or sprout (an axe takes it out) | yes |
//! | `T` | a crop on a trellis | no |
//! | `W` | weeds (any tool) | no |
//! | `S` | a stone (pickaxe) | no |
//! | `t` | a twig (axe) | no |
//! | `F` | a tree (axe) | no |
//! | `R` | a stump, log or boulder (upgraded tools) | no |
//! | `B` | a bush | no |
//! | `O` | another object: machine, chest, furniture | no |

use serde_json::Value;

use crate::base::JsonExt;
use crate::world::Pos;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Tile {
    Wall,
    Water,
    Floor,
    Soil,
    Tilled,
    Walkable,
    Grass,
    Sprout,
    Trellis,
    Weed,
    Stone,
    Twig,
    Tree,
    Clump,
    Bush,
    Object,
    /// the volcano's lava: no ground until a watering can cools it
    Lava,
}

impl Tile {
    pub fn from_char(c: char) -> Tile {
        match c {
            '~' => Tile::Water,
            '.' => Tile::Floor,
            ',' => Tile::Soil,
            '=' => Tile::Tilled,
            '+' => Tile::Walkable,
            'g' => Tile::Grass,
            's' => Tile::Sprout,
            'T' => Tile::Trellis,
            'W' => Tile::Weed,
            'S' => Tile::Stone,
            't' => Tile::Twig,
            'F' => Tile::Tree,
            'R' => Tile::Clump,
            'B' => Tile::Bush,
            'O' => Tile::Object,
            'L' => Tile::Lava,
            _ => Tile::Wall,
        }
    }

    pub fn to_char(self) -> char {
        match self {
            Tile::Wall => '#',
            Tile::Water => '~',
            Tile::Floor => '.',
            Tile::Soil => ',',
            Tile::Tilled => '=',
            Tile::Walkable => '+',
            Tile::Grass => 'g',
            Tile::Sprout => 's',
            Tile::Trellis => 'T',
            Tile::Weed => 'W',
            Tile::Stone => 'S',
            Tile::Twig => 't',
            Tile::Tree => 'F',
            Tile::Clump => 'R',
            Tile::Bush => 'B',
            Tile::Object => 'O',
            Tile::Lava => 'L',
        }
    }

    pub fn passable(self) -> bool {
        matches!(self, Tile::Floor | Tile::Soil | Tile::Tilled | Tile::Walkable | Tile::Grass | Tile::Sprout)
    }

    /// Bare ground: nothing stands or lies on it but, at most, grass or a tree's seed (which a tool takes off).
    pub fn ground(self) -> bool {
        matches!(self, Tile::Floor | Tile::Soil | Tile::Grass | Tile::Sprout)
    }

    /// Debris a basic tool clears (weeds, stones, twigs).
    pub fn debris(self) -> bool {
        matches!(self, Tile::Weed | Tile::Stone | Tile::Twig)
    }
}

/// A tile the player walks onto to change location.
#[derive(Clone, Debug, PartialEq)]
pub struct Warp {
    pub x: i64,
    pub y: i64,
    pub to: String,
    pub tx: i64,
    pub ty: i64,
}

/// A tile the player uses (the action button) to change location: a house door, a building's door.
#[derive(Clone, Debug, PartialEq)]
pub struct Door {
    pub x: i64,
    pub y: i64,
    pub to: String,
    pub tx: i64,
    pub ty: i64,
    /// opening hours (hhmm); 600..2600 for always
    pub open: i64,
    pub close: i64,
}

impl Door {
    pub fn open_at(&self, time: i64) -> bool {
        time >= self.open && time < self.close
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct Grid {
    pub name: String,
    pub w: i64,
    pub h: i64,
    pub tiles: Vec<Tile>,
    pub diggable: Vec<bool>,
    pub warps: Vec<Warp>,
    pub doors: Vec<Door>,
    /// tiles with an action: (x, y, the action's text: "OpenShop SeedShop", "Blacksmith", "Mailbox" ...)
    pub actions: Vec<(i64, i64, String)>,
    /// the farmhouse bed, the shipping bin, the TV, the kitchen ...: named spots the bridge points out
    pub spots: Vec<(String, i64, i64)>,
    /// tiles the watering can fills at
    pub refill: Vec<(i64, i64)>,
    /// tiles the game takes a crab pot on
    pub pots: Vec<(i64, i64)>,
    /// a floor of the island's volcano: its number, its gates (tile, open) and their switches (tile, pressed)
    pub volcano: Option<Volcano>,
}

/// What a floor of the volcano has besides its tiles.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Volcano {
    pub level: i64,
    pub gates: Vec<(Pos, bool)>,
    pub switches: Vec<(Pos, bool)>,
}

impl Grid {
    pub fn parse(v: &Value) -> Grid {
        let rows: Vec<String> = v["tiles"].strings();
        let h = rows.len() as i64;
        let w = v["w"].int_or(rows.first().map_or(0, |r| r.chars().count() as i64));
        let mut tiles = Vec::with_capacity((w * h) as usize);
        for row in &rows {
            let mut n = 0;
            for c in row.chars().take(w as usize) {
                tiles.push(Tile::from_char(c));
                n += 1;
            }
            tiles.extend(std::iter::repeat_n(Tile::Wall, (w - n).max(0) as usize));
        }
        let dig_rows = v["dig"].strings();
        let mut diggable = vec![false; (w * h) as usize];
        for (y, row) in dig_rows.iter().enumerate().take(h as usize) {
            for (x, c) in row.chars().enumerate().take(w as usize) {
                diggable[y * w as usize + x] = c == '1';
            }
        }
        let spot = |o: &Value| (o["x"].int(), o["y"].int());
        Grid {
            name: v["name"].text(),
            w,
            h,
            tiles,
            diggable,
            warps: v["warps"].list().iter().map(|o| Warp { x: spot(o).0, y: spot(o).1, to: o["to"].text(), tx: o["tx"].int(), ty: o["ty"].int() }).collect(),
            doors: v["doors"]
                .list()
                .iter()
                .map(|o| Door { x: spot(o).0, y: spot(o).1, to: o["to"].text(), tx: o["tx"].int(), ty: o["ty"].int(), open: o["open"].int_or(0), close: o["close"].int_or(2600) })
                .collect(),
            actions: v["actions"].list().iter().map(|o| (o["x"].int(), o["y"].int(), o["action"].text())).collect(),
            spots: v["spots"].entries().map(|(k, o)| (k.clone(), o["x"].int(), o["y"].int())).collect(),
            refill: v["refill"].list().iter().map(|p| (p[0].int(), p[1].int())).collect(),
            pots: v["pots"].list().iter().map(|p| (p[0].int(), p[1].int())).collect(),
            volcano: v.get("volcano").filter(|o| o.is_object()).map(|o| Volcano {
                level: o["level"].int(),
                gates: o["gates"].list().iter().map(|g| ((g[0].int(), g[1].int()), g[2].flag())).collect(),
                switches: o["switches"].list().iter().map(|s| ((s[0].int(), s[1].int()), s[2].flag())).collect(),
            }),
        }
    }

    /// A grid drawn as text, one row per line (tests and the planner's own scratch maps).
    pub fn from_rows(name: &str, rows: &[&str]) -> Grid {
        let v = serde_json::json!({"name": name, "tiles": rows});
        let mut g = Grid::parse(&v);
        for (i, t) in g.tiles.iter().enumerate() {
            g.diggable[i] = matches!(t, Tile::Soil | Tile::Tilled | Tile::Weed | Tile::Stone | Tile::Twig);
        }
        g
    }

    pub fn inside(&self, x: i64, y: i64) -> bool {
        x >= 0 && y >= 0 && x < self.w && y < self.h
    }

    pub fn at(&self, x: i64, y: i64) -> Tile {
        if self.inside(x, y) {
            self.tiles[(y * self.w + x) as usize]
        } else {
            Tile::Wall
        }
    }

    pub fn set(&mut self, x: i64, y: i64, tile: Tile) {
        if self.inside(x, y) {
            let i = (y * self.w + x) as usize;
            self.tiles[i] = tile;
        }
    }

    pub fn passable(&self, x: i64, y: i64) -> bool {
        self.at(x, y).passable()
    }

    pub fn water(&self, x: i64, y: i64) -> bool {
        self.at(x, y) == Tile::Water
    }

    pub fn diggable(&self, x: i64, y: i64) -> bool {
        self.inside(x, y) && self.diggable[(y * self.w + x) as usize]
    }

    pub fn warp_at(&self, x: i64, y: i64) -> Option<&Warp> {
        self.warps.iter().find(|w| w.x == x && w.y == y)
    }

    pub fn door_at(&self, x: i64, y: i64) -> Option<&Door> {
        self.doors.iter().find(|d| d.x == x && d.y == y)
    }

    /// A named spot the bridge pointed out ("bed", "bin", "tv", "fridge", "stove").
    pub fn spot(&self, name: &str) -> Option<Pos> {
        self.spots.iter().find(|(n, _, _)| n == name).map(|(_, x, y)| (*x, *y))
    }

    /// Action tiles whose action starts with `prefix` ("OpenShop SeedShop", "Blacksmith").
    pub fn actions_like<'a>(&'a self, prefix: &'a str) -> impl Iterator<Item = (i64, i64)> + 'a {
        self.actions.iter().filter(move |(_, _, a)| a.starts_with(prefix)).map(|(x, y, _)| (*x, *y))
    }

    /// The four neighbours of a tile, inside the grid.
    pub fn neighbours(&self, (x, y): Pos) -> impl Iterator<Item = Pos> + '_ {
        [(x, y - 1), (x + 1, y), (x, y + 1), (x - 1, y)].into_iter().filter(|&(a, b)| self.inside(a, b))
    }

    /// The grid as rows of text.
    pub fn rows(&self) -> Vec<String> {
        (0..self.h).map(|y| (0..self.w).map(|x| self.at(x, y).to_char()).collect()).collect()
    }
}

/// The direction (0 up, 1 right, 2 down, 3 left) from one tile to a neighbouring one.
pub fn facing(from: Pos, to: Pos) -> i64 {
    let (dx, dy) = (to.0 - from.0, to.1 - from.1);
    if dy.abs() >= dx.abs() {
        if dy < 0 {
            0
        } else {
            2
        }
    } else if dx > 0 {
        1
    } else {
        3
    }
}

/// The tile one step in a direction.
pub fn step((x, y): Pos, dir: i64) -> Pos {
    match dir.rem_euclid(4) {
        0 => (x, y - 1),
        1 => (x + 1, y),
        2 => (x, y + 1),
        _ => (x - 1, y),
    }
}

/// Manhattan distance.
pub fn distance(a: Pos, b: Pos) -> i64 {
    (a.0 - b.0).abs() + (a.1 - b.1).abs()
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn reads_a_map() {
        let g = Grid::parse(&json!({
            "name": "Farm", "w": 5,
            "tiles": ["#####", "#.,=#", "#~SW#", "####"],
            "dig": ["00000", "00110", "00010"],
            "warps": [{"x": 1, "y": 1, "to": "BusStop", "tx": 10, "ty": 20}],
            "doors": [{"x": 3, "y": 1, "to": "FarmHouse", "tx": 3, "ty": 11, "open": 600, "close": 2600}],
            "actions": [{"x": 2, "y": 1, "action": "OpenShop SeedShop"}],
            "spots": {"bin": {"x": 3, "y": 2}}
        }));
        assert_eq!((g.w, g.h), (5, 4));
        assert_eq!(g.at(1, 1), Tile::Floor);
        assert_eq!(g.at(2, 1), Tile::Soil);
        assert_eq!(g.at(1, 2), Tile::Water);
        assert_eq!(g.at(4, 3), Tile::Wall);
        assert!(g.passable(3, 1) && !g.passable(2, 2));
        assert!(g.diggable(2, 1) && !g.diggable(1, 1));
        assert_eq!(g.warp_at(1, 1).unwrap().to, "BusStop");
        assert!(g.door_at(3, 1).unwrap().open_at(900));
        assert_eq!(g.actions_like("OpenShop").collect::<Vec<_>>(), vec![(2, 1)]);
        assert_eq!(g.spot("bin"), Some((3, 2)));
        assert_eq!(g.rows()[2], "#~SW#");
    }

    #[test]
    fn directions() {
        assert_eq!(facing((5, 5), (5, 4)), 0);
        assert_eq!(facing((5, 5), (6, 5)), 1);
        assert_eq!(facing((5, 5), (5, 6)), 2);
        assert_eq!(facing((5, 5), (4, 5)), 3);
        assert_eq!(step((5, 5), 3), (4, 5));
        assert_eq!(distance((0, 0), (3, -4)), 7);
    }
}
