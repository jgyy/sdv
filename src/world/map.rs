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

use serde::{Deserialize, Deserializer, Serialize};
use serde_json::Value;

use crate::base::{lenient, JsonExt};
use crate::world::Pos;

/// What a tile is, as far as walking and clearing go (one character each in `/map`; see the table above).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum Tile {
    /// A wall, cliff or building: never walked on.
    Wall,
    /// Water.
    Water,
    /// Floor.
    Floor,
    /// Soil that can be tilled.
    Soil,
    /// Tilled soil (crops on it are walked over).
    Tilled,
    /// An object the player walks over (flooring, a passable forage).
    Walkable,
    /// Grass (the scythe cuts it).
    Grass,
    /// A wild tree's seed or sprout (an axe takes it out).
    Sprout,
    /// A crop on a trellis.
    Trellis,
    /// Weeds (any tool).
    Weed,
    /// A stone (pickaxe).
    Stone,
    /// A twig (axe).
    Twig,
    /// A tree (axe).
    Tree,
    /// A stump, log or boulder (upgraded tools).
    Clump,
    /// A bush.
    Bush,
    /// Another object: machine, chest, furniture.
    Object,
    /// the volcano's lava: no ground until a watering can cools it
    Lava,
}

impl Tile {
    /// The tile a character of `/map` stands for (a wall for any it does not know).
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

    /// The character `/map` writes it as.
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

    /// Can it be walked on?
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
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Warp {
    /// the tile's column
    #[serde(deserialize_with = "lenient::int")]
    pub x: i64,
    /// the tile's row
    #[serde(deserialize_with = "lenient::int")]
    pub y: i64,
    /// the location it leads to
    #[serde(deserialize_with = "lenient::text")]
    pub to: String,
    /// the column the player arrives at there
    #[serde(deserialize_with = "lenient::int")]
    pub tx: i64,
    /// the row the player arrives at there
    #[serde(deserialize_with = "lenient::int")]
    pub ty: i64,
}

/// A tile the player uses (the action button) to change location: a house door, a building's door.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Door {
    /// the tile's column
    #[serde(deserialize_with = "lenient::int")]
    pub x: i64,
    /// the tile's row
    #[serde(deserialize_with = "lenient::int")]
    pub y: i64,
    /// the location it leads to
    #[serde(deserialize_with = "lenient::text")]
    pub to: String,
    /// the column the player arrives at there
    #[serde(deserialize_with = "lenient::int")]
    pub tx: i64,
    /// the row the player arrives at there
    #[serde(deserialize_with = "lenient::int")]
    pub ty: i64,
    /// opening hours (hhmm); 600..2600 for always
    #[serde(deserialize_with = "lenient::int")]
    pub open: i64,
    /// closing time (hhmm)
    #[serde(default = "lenient::n::<2600>", deserialize_with = "lenient::int")]
    pub close: i64,
}

impl Door {
    /// Is it open at this time (hhmm)?
    pub fn open_at(&self, time: i64) -> bool {
        time >= self.open && time < self.close
    }
}

/// A location's map: its tiles row by row, and its ways out, action tiles and named spots.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(from = "RawGrid")]
pub struct Grid {
    /// the location's name
    pub name: String,
    /// its width in tiles
    pub w: i64,
    /// its height in tiles
    pub h: i64,
    /// every tile, row by row (`w` a row)
    pub tiles: Vec<Tile>,
    /// tiles the hoe can dig (artifact spots, tilling), as `tiles`
    pub diggable: Vec<bool>,
    /// the tiles walked onto to change location
    pub warps: Vec<Warp>,
    /// the tiles used to change location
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
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Volcano {
    /// the floor's number
    #[serde(deserialize_with = "lenient::int")]
    pub level: i64,
    /// its gates: (tile, open)
    #[serde(deserialize_with = "pressed")]
    pub gates: Vec<(Pos, bool)>,
    /// the switches that open them: (tile, pressed)
    #[serde(deserialize_with = "pressed")]
    pub switches: Vec<(Pos, bool)>,
}

/// Tiles with a flag each, as `[[x, y, flag], ...]`.
fn pressed<'de, D: Deserializer<'de>>(d: D) -> Result<Vec<(Pos, bool)>, D::Error> {
    Ok(Value::deserialize(d)?.list().iter().map(|g| ((g[0].int(), g[1].int()), g[2].flag())).collect())
}

/// A location's map as `/map` sends it: its rows of tile characters and of diggable bits.
#[derive(Default, Deserialize)]
#[serde(default)]
struct RawGrid {
    /// the location's name
    #[serde(deserialize_with = "lenient::text")]
    name: String,
    /// its width (when not sent: the first row's)
    #[serde(deserialize_with = "lenient::int_opt")]
    w: Option<i64>,
    /// its rows, a character a tile
    #[serde(deserialize_with = "lenient::strings")]
    tiles: Vec<String>,
    /// its rows of diggable bits, `1` for a tile the hoe digs
    #[serde(deserialize_with = "lenient::strings")]
    dig: Vec<String>,
    /// the warps
    #[serde(deserialize_with = "lenient::list")]
    warps: Vec<Warp>,
    /// the doors
    #[serde(deserialize_with = "lenient::list")]
    doors: Vec<Door>,
    /// the action tiles
    #[serde(deserialize_with = "lenient::list")]
    actions: Vec<ActionTile>,
    /// the named spots
    #[serde(deserialize_with = "lenient::entries")]
    spots: Vec<(String, At)>,
    /// tiles the watering can fills at
    #[serde(deserialize_with = "lenient::tiles")]
    refill: Vec<Pos>,
    /// tiles that take a crab pot
    #[serde(deserialize_with = "lenient::tiles")]
    pots: Vec<Pos>,
    /// a volcano floor's gates and switches
    #[serde(deserialize_with = "lenient::opt")]
    volcano: Option<Volcano>,
}

/// A tile with an action, as `/map` sends it.
#[derive(Default, Deserialize)]
#[serde(default)]
struct ActionTile {
    /// the tile's column
    #[serde(deserialize_with = "lenient::int")]
    x: i64,
    /// the tile's row
    #[serde(deserialize_with = "lenient::int")]
    y: i64,
    /// the action's text
    #[serde(deserialize_with = "lenient::text")]
    action: String,
}

/// A named spot's tile, as `/map` sends it.
#[derive(Default, Deserialize)]
#[serde(default)]
struct At {
    /// the tile's column
    #[serde(deserialize_with = "lenient::int")]
    x: i64,
    /// the tile's row
    #[serde(deserialize_with = "lenient::int")]
    y: i64,
}

impl From<RawGrid> for Grid {
    fn from(v: RawGrid) -> Grid {
        let rows = v.tiles;
        let h = rows.len() as i64;
        let w = v.w.unwrap_or(rows.first().map_or(0, |r| r.chars().count() as i64));
        let mut tiles = Vec::with_capacity((w * h) as usize);
        for row in &rows {
            let mut n = 0;
            for c in row.chars().take(w as usize) {
                tiles.push(Tile::from_char(c));
                n += 1;
            }
            tiles.extend(std::iter::repeat_n(Tile::Wall, (w - n).max(0) as usize));
        }
        let mut diggable = vec![false; (w * h).max(0) as usize];
        for (y, row) in v.dig.iter().enumerate().take(h as usize) {
            for (x, c) in row.chars().enumerate().take(w.max(0) as usize) {
                diggable[y * w as usize + x] = c == '1';
            }
        }
        Grid {
            name: v.name,
            w,
            h,
            tiles,
            diggable,
            warps: v.warps,
            doors: v.doors,
            actions: v.actions.into_iter().map(|a| (a.x, a.y, a.action)).collect(),
            spots: v.spots.into_iter().map(|(k, at)| (k, at.x, at.y)).collect(),
            refill: v.refill,
            pots: v.pots,
            volcano: v.volcano,
        }
    }
}

impl Grid {
    /// A location's map as `/map` sends it.
    pub fn parse(v: &Value) -> Grid {
        lenient::model::<RawGrid>(v).into()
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

    /// Is the tile on the map?
    pub fn inside(&self, x: i64, y: i64) -> bool {
        x >= 0 && y >= 0 && x < self.w && y < self.h
    }

    /// The tile at (x, y); a wall off the map.
    pub fn at(&self, x: i64, y: i64) -> Tile {
        if self.inside(x, y) {
            self.tiles[(y * self.w + x) as usize]
        } else {
            Tile::Wall
        }
    }

    /// Change a tile (off the map: nothing).
    pub fn set(&mut self, x: i64, y: i64, tile: Tile) {
        if self.inside(x, y) {
            let i = (y * self.w + x) as usize;
            self.tiles[i] = tile;
        }
    }

    /// Can the tile be walked on?
    pub fn passable(&self, x: i64, y: i64) -> bool {
        self.at(x, y).passable()
    }

    /// Is the tile water?
    pub fn water(&self, x: i64, y: i64) -> bool {
        self.at(x, y) == Tile::Water
    }

    /// Can the hoe dig the tile?
    pub fn diggable(&self, x: i64, y: i64) -> bool {
        self.inside(x, y) && self.diggable[(y * self.w + x) as usize]
    }

    /// The warp on a tile, if any.
    pub fn warp_at(&self, x: i64, y: i64) -> Option<&Warp> {
        self.warps.iter().find(|w| w.x == x && w.y == y)
    }

    /// The door on a tile, if any.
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
