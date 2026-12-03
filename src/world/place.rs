//! The location the farmer is in and what is in it (`/state`'s `here`): things placed, tilled ground, trees, beings
//! and animals. Its two long lists are kept between looks and left out of answers while they stay the same.

use serde::{Deserialize, Serialize};

use super::Pos;
use crate::base::lenient;

/// Something placed on a tile: a machine, a chest, a stone, a weed, a forage item.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Thing {
    /// its tile's column
    #[serde(deserialize_with = "lenient::int")]
    pub x: i64,
    /// its tile's row
    #[serde(deserialize_with = "lenient::int")]
    pub y: i64,
    /// its qualified id
    #[serde(deserialize_with = "lenient::text")]
    pub id: String,
    /// its name
    #[serde(deserialize_with = "lenient::text")]
    pub name: String,
    /// machine, forage, stone, weed, twig, chest, sprinkler, scarecrow, container (mine barrels), crabpot, other
    #[serde(deserialize_with = "lenient::text")]
    pub kind: String,
    /// a machine's product is ready
    #[serde(deserialize_with = "lenient::flag")]
    pub ready: bool,
    /// game minutes until a machine's product is ready
    #[serde(deserialize_with = "lenient::int")]
    pub minutes: i64,
    /// what a machine holds or has made
    #[serde(deserialize_with = "lenient::string_opt")]
    pub held: Option<String>,
    /// a crab pot with bait in it
    #[serde(deserialize_with = "lenient::flag")]
    pub bait: bool,
}

/// A crop growing in tilled ground.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Crop {
    /// the seed it grew from (a bare id)
    #[serde(deserialize_with = "lenient::text")]
    pub seed: String,
    /// what it yields (a bare id)
    #[serde(deserialize_with = "lenient::text")]
    pub harvest: String,
    /// the growth phase it is in
    #[serde(deserialize_with = "lenient::int")]
    pub phase: i64,
    /// how many growth phases it has
    #[serde(deserialize_with = "lenient::int")]
    pub phases: i64,
    /// ready to harvest
    #[serde(deserialize_with = "lenient::flag")]
    pub ready: bool,
    /// withered (out of season)
    #[serde(deserialize_with = "lenient::flag")]
    pub dead: bool,
    /// days between harvests once grown (-1: harvested once)
    #[serde(default = "lenient::n::<-1>", deserialize_with = "lenient::int")]
    pub regrow: i64,
    /// harvested with the scythe
    #[serde(deserialize_with = "lenient::flag")]
    pub scythe: bool,
    /// grows on a trellis (it cannot be walked through)
    #[serde(deserialize_with = "lenient::flag")]
    pub trellis: bool,
    /// days until it is ready
    #[serde(deserialize_with = "lenient::int")]
    pub days_left: i64,
}

/// A tilled tile.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Dirt {
    /// its column
    #[serde(deserialize_with = "lenient::int")]
    pub x: i64,
    /// its row
    #[serde(deserialize_with = "lenient::int")]
    pub y: i64,
    /// watered today
    #[serde(deserialize_with = "lenient::flag")]
    pub watered: bool,
    /// the fertilizer in it (a qualified id, "" for none)
    #[serde(deserialize_with = "lenient::text")]
    pub fertilizer: String,
    /// the crop growing in it
    #[serde(deserialize_with = "lenient::opt")]
    pub crop: Option<Crop>,
}

/// A tree.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct TreeAt {
    /// its tile's column
    #[serde(deserialize_with = "lenient::int")]
    pub x: i64,
    /// its tile's row
    #[serde(deserialize_with = "lenient::int")]
    pub y: i64,
    /// tree, fruit, stump (what a felled wild tree leaves)
    #[serde(deserialize_with = "lenient::text")]
    pub kind: String,
    /// its growth stage (5 and up: grown)
    #[serde(deserialize_with = "lenient::int")]
    pub stage: i64,
    /// a fruit tree's fruit on it
    #[serde(deserialize_with = "lenient::int")]
    pub fruit: i64,
    /// a tapper is on it
    #[serde(deserialize_with = "lenient::flag")]
    pub tapped: bool,
    /// the game's tree type: 1 oak, 2 maple, 3 pine
    #[serde(deserialize_with = "lenient::text")]
    pub species: String,
    /// a seed hangs in it, to be shaken down
    #[serde(deserialize_with = "lenient::flag")]
    pub seed: bool,
    /// moss grows on it (a blade swung beside it takes it)
    #[serde(deserialize_with = "lenient::flag")]
    pub moss: bool,
}

/// A large resource: stump, log, boulder, meteorite (2x2).
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Clump {
    /// its top-left tile's column
    #[serde(deserialize_with = "lenient::int")]
    pub x: i64,
    /// its top-left tile's row
    #[serde(deserialize_with = "lenient::int")]
    pub y: i64,
    /// its width in tiles
    #[serde(deserialize_with = "lenient::int")]
    pub w: i64,
    /// its height in tiles
    #[serde(deserialize_with = "lenient::int")]
    pub h: i64,
    /// stump, log, boulder, meteorite ...
    #[serde(deserialize_with = "lenient::text")]
    pub kind: String,
}

impl Default for Clump {
    fn default() -> Self {
        Clump { x: 0, y: 0, w: 2, h: 2, kind: String::new() }
    }
}

/// Someone or something that moves about: a villager, a monster, a horse, a pet, a child.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Being {
    /// the name
    pub name: String,
    /// the tile's column
    pub x: i64,
    /// the tile's row
    pub y: i64,
    /// a monster's health (0 for one that cannot be hurt now, and for everyone else)
    pub health: i64,
    /// a villager (the other beings in `npcs` are horses, pets, children)
    pub villager: bool,
    /// a monster struck down that only a blast ends: a mummy lying crumbled (its health reads nought meanwhile, and
    /// in ten seconds it stands again, whole)
    pub downed: bool,
}

/// A villager or a monster as the bridge sends them.
#[derive(Default, Deserialize)]
#[serde(default)]
struct RawBeing {
    /// the name
    #[serde(deserialize_with = "lenient::text")]
    name: String,
    /// the tile's column
    #[serde(deserialize_with = "lenient::int")]
    x: i64,
    /// the tile's row
    #[serde(deserialize_with = "lenient::int")]
    y: i64,
    /// a monster's health
    #[serde(deserialize_with = "lenient::int")]
    health: i64,
    /// a villager
    #[serde(deserialize_with = "lenient::flag")]
    villager: bool,
    /// a monster struck down that only a blast ends
    #[serde(deserialize_with = "lenient::flag")]
    downed: bool,
    /// a monster that cannot be hurt now (a mummy's wrapping, an armoured bug)
    #[serde(deserialize_with = "lenient::flag")]
    immune: bool,
}

/// The Night Market's submarine as it is now: under water (its door shut from the moment it dives), on its way up,
/// and lying on the bottom with the curtain drawn back from its pool (only then can a line be cast, or the lever ask
/// to rise).
#[derive(Clone, Copy, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Boat {
    /// it has dived (its door is shut)
    #[serde(deserialize_with = "lenient::flag")]
    pub submerged: bool,
    /// it is on its way up
    #[serde(deserialize_with = "lenient::flag")]
    pub ascending: bool,
    /// it lies on the bottom with its pool open: a line can be cast
    #[serde(deserialize_with = "lenient::flag")]
    pub fishable: bool,
}

/// A farm animal.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Animal {
    /// its name
    #[serde(deserialize_with = "lenient::text")]
    pub name: String,
    /// its tile's column
    #[serde(deserialize_with = "lenient::int")]
    pub x: i64,
    /// its tile's row
    #[serde(deserialize_with = "lenient::int")]
    pub y: i64,
    /// its kind (`White Chicken`, `Cow` ...)
    #[serde(rename = "type", deserialize_with = "lenient::text")]
    pub kind: String,
    /// petted today
    #[serde(deserialize_with = "lenient::flag")]
    pub petted: bool,
    /// it has produce to collect (milk, wool)
    #[serde(deserialize_with = "lenient::flag")]
    pub produce: bool,
}

/// A spot to dig or pan.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Spot {
    /// its tile's column
    #[serde(deserialize_with = "lenient::int")]
    pub x: i64,
    /// its tile's row
    #[serde(deserialize_with = "lenient::int")]
    pub y: i64,
    /// artifact, seed, panning
    #[serde(deserialize_with = "lenient::text")]
    pub kind: String,
}

/// What is in the player's location right now.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(from = "RawPlace")]
pub struct Place {
    /// the location's name
    pub name: String,
    /// it is outdoors
    pub outdoors: bool,
    /// it is the farm
    pub farm: bool,
    /// the Mines' floor (1..120), Skull Cavern from 121; 0 elsewhere
    pub mine_level: i64,
    /// the Night Market's submarine, when the farmer stands in it
    pub boat: Boat,
    /// its width in tiles
    pub width: i64,
    /// its height in tiles
    pub height: i64,
    /// the things placed in it
    pub objects: Vec<Thing>,
    /// its tilled ground
    pub dirt: Vec<Dirt>,
    /// its trees
    pub trees: Vec<TreeAt>,
    /// tiles of grass
    pub grass: Vec<Pos>,
    /// its stumps, logs and boulders
    pub clumps: Vec<Clump>,
    /// the villagers, horses, pets and children in it
    pub npcs: Vec<Being>,
    /// the monsters in it
    pub monsters: Vec<Being>,
    /// the farm animals in it
    pub animals: Vec<Animal>,
    /// items lying on the ground
    pub debris: Vec<(i64, i64, String)>,
    /// the Mines' ladders down
    pub ladders: Vec<Pos>,
    /// the Skull Cavern's shafts down (a fall of several floors)
    pub shafts: Vec<Pos>,
    /// spots to dig or pan
    pub spots: Vec<Spot>,
    /// bushes with berries to shake off
    pub bushes: Vec<Pos>,
    /// the shipping bin's tile, on the farm
    pub bin: Option<Pos>,
}

/// The place as the bridge sends it: its two long lists may be left out when they are the ones held (and the tilled
/// ground sent as its changes only), and its villagers and monsters come in one shape.
#[derive(Default, Deserialize)]
#[serde(default)]
struct RawPlace {
    /// the location's name
    #[serde(deserialize_with = "lenient::text")]
    name: String,
    /// it is outdoors
    #[serde(deserialize_with = "lenient::flag")]
    outdoors: bool,
    /// it is the farm
    #[serde(deserialize_with = "lenient::flag")]
    farm: bool,
    /// the floor of the Mines or the Skull Cavern
    #[serde(deserialize_with = "lenient::int")]
    mine_level: i64,
    /// the Night Market's submarine
    #[serde(rename = "submarine", deserialize_with = "lenient::nested")]
    boat: Boat,
    /// its width in tiles
    #[serde(deserialize_with = "lenient::int")]
    width: i64,
    /// its height in tiles
    #[serde(deserialize_with = "lenient::int")]
    height: i64,
    /// the things placed in it (none: left out, the list held is the same)
    #[serde(deserialize_with = "lenient::sent")]
    objects: Option<Vec<Thing>>,
    /// the things' stamp
    #[serde(deserialize_with = "lenient::int_opt")]
    objects_v: Option<i64>,
    /// the tilled ground (none: left out, as above)
    #[serde(deserialize_with = "lenient::sent")]
    dirt: Option<Vec<Dirt>>,
    /// the tilled ground's stamp
    #[serde(deserialize_with = "lenient::int_opt")]
    dirt_v: Option<i64>,
    /// the stamp the tilled ground's changes are against
    #[serde(deserialize_with = "lenient::int_opt")]
    dirt_base: Option<i64>,
    /// tiles tilled anew or changed since `dirt_base`
    #[serde(deserialize_with = "lenient::sent")]
    dirt_delta: Option<Vec<Dirt>>,
    /// tiles no longer tilled since `dirt_base`
    #[serde(deserialize_with = "lenient::tiles")]
    dirt_gone: Vec<Pos>,
    /// its trees
    #[serde(deserialize_with = "lenient::list")]
    trees: Vec<TreeAt>,
    /// tiles of grass
    #[serde(deserialize_with = "lenient::tiles")]
    grass: Vec<Pos>,
    /// its stumps, logs and boulders
    #[serde(deserialize_with = "lenient::list")]
    clumps: Vec<Clump>,
    /// the villagers and other beings
    #[serde(deserialize_with = "lenient::list")]
    npcs: Vec<RawBeing>,
    /// the monsters
    #[serde(deserialize_with = "lenient::list")]
    monsters: Vec<RawBeing>,
    /// the farm animals
    #[serde(deserialize_with = "lenient::list")]
    animals: Vec<Animal>,
    /// items lying on the ground
    #[serde(deserialize_with = "lenient::list")]
    debris: Vec<Lying>,
    /// the ladders down
    #[serde(deserialize_with = "lenient::tiles")]
    ladders: Vec<Pos>,
    /// the shafts down
    #[serde(deserialize_with = "lenient::tiles")]
    shafts: Vec<Pos>,
    /// spots to dig or pan
    #[serde(deserialize_with = "lenient::list")]
    spots: Vec<Spot>,
    /// bushes with berries
    #[serde(deserialize_with = "lenient::list")]
    bushes: Vec<Lying>,
    /// the shipping bin's tile
    #[serde(deserialize_with = "lenient::tile")]
    bin: Option<Pos>,
}

/// An item lying on a tile (or a bush standing there), as the bridge sends it.
#[derive(Default, Deserialize)]
#[serde(default)]
struct Lying {
    /// the tile's column
    #[serde(deserialize_with = "lenient::int")]
    x: i64,
    /// the tile's row
    #[serde(deserialize_with = "lenient::int")]
    y: i64,
    /// the item's qualified id
    #[serde(deserialize_with = "lenient::text")]
    id: String,
}

impl From<RawPlace> for Place {
    fn from(h: RawPlace) -> Place {
        let objects = kept(h.objects, h.objects_v, |k| (&mut k.0, &mut k.1));
        let dirt = dirt_list(h.dirt, h.dirt_v, h.dirt_base, h.dirt_delta, &h.dirt_gone);
        Place {
            name: h.name,
            outdoors: h.outdoors,
            farm: h.farm,
            mine_level: h.mine_level,
            boat: h.boat,
            width: h.width,
            height: h.height,
            objects,
            dirt,
            trees: h.trees,
            grass: h.grass,
            clumps: h.clumps,
            npcs: h.npcs.into_iter().map(|n| Being { name: n.name, x: n.x, y: n.y, health: 0, villager: n.villager, downed: false }).collect(),
            monsters: h.monsters.into_iter().map(|n| Being { name: n.name, x: n.x, y: n.y, health: if n.downed || n.immune { 0 } else { n.health }, villager: false, downed: n.downed }).collect(),
            animals: h.animals,
            debris: h.debris.into_iter().map(|d| (d.x, d.y, d.id)).collect(),
            ladders: h.ladders,
            shafts: h.shafts,
            spots: h.spots,
            bushes: h.bushes.into_iter().map(|b| (b.x, b.y)).collect(),
            bin: h.bin,
        }
    }
}

impl Place {
    /// The thing placed on a tile, if any.
    pub fn object_at(&self, x: i64, y: i64) -> Option<&Thing> {
        self.objects.iter().find(|o| o.x == x && o.y == y)
    }

    /// The tilled ground on a tile, if it is tilled.
    pub fn dirt_at(&self, x: i64, y: i64) -> Option<&Dirt> {
        self.dirt.iter().find(|d| d.x == x && d.y == y)
    }

    /// A villager or other being here, by name.
    pub fn npc(&self, name: &str) -> Option<&Being> {
        self.npcs.iter().find(|n| n.name == name)
    }
}

/// The place's two long lists as last read whole, each with the bridge's stamp on it: (the things' stamp, the things,
/// the tilled ground's stamp, the ground).
type Kept = (i64, Vec<Thing>, i64, Vec<Dirt>);

thread_local! {
    /// A farm in crop is a hundred and fifty thousand characters of things and tilled ground at every look, and
    /// hardly any of it changes from one look to the next. The bridge stamps each list anew when it changes, the bot
    /// says which stamps it holds ([`held`]), and a list held already is left out of the answer and filled in from
    /// here.
    static KEPT: std::cell::RefCell<Kept> = const { std::cell::RefCell::new((0, Vec::new(), 0, Vec::new())) };
}

/// The stamps of the lists held, for the next look's asking: (things, tilled ground).
pub fn held() -> (i64, i64) {
    KEPT.with(|k| {
        let k = k.borrow();
        (k.0, k.2)
    })
}

/// One of the place's long lists: the one sent (and kept, when it bears a stamp), or, left out of an answer that bears
/// the stamp of the list held, that list again.
fn kept<T: Clone>(list: Option<Vec<T>>, stamp: Option<i64>, slot: impl Fn(&mut Kept) -> (&mut i64, &mut Vec<T>)) -> Vec<T> {
    KEPT.with(|k| {
        let mut k = k.borrow_mut();
        let (held, items) = slot(&mut k);
        if list.is_none() && stamp.is_some() {
            // (left out: the bridge does so only for the stamp it was told, which is the one held)
            if stamp != Some(*held) {
                crate::log_warning!(crate::logging::Logger::new("sdvbot.world"), "a list left out of the state bears stamp {stamp:?}, and the one held is {held}: read as it was");
            }
            return items.clone();
        }
        let read = list.unwrap_or_default();
        if let Some(v) = stamp {
            *held = v;
            *items = read.clone();
        }
        read
    })
}

/// The place's tilled ground: the whole list, or only what changed since the list held (`delta`: tiles new or
/// changed, `gone`: tiles no longer tilled, both against `base`, the stamp held). (A watering stroke had the bridge
/// send all 941 tiles of the farm at every look.)
fn dirt_list(dirt: Option<Vec<Dirt>>, stamp: Option<i64>, base: Option<i64>, delta: Option<Vec<Dirt>>, gone: &[Pos]) -> Vec<Dirt> {
    if let (None, Some(delta)) = (&dirt, delta) {
        let patched = KEPT.with(|k| {
            let mut k = k.borrow_mut();
            if base != Some(k.2) {
                return None;
            }
            k.3.retain(|d| !gone.contains(&(d.x, d.y)));
            for d in delta {
                match k.3.iter_mut().find(|e| (e.x, e.y) == (d.x, d.y)) {
                    Some(e) => *e = d,
                    None => k.3.push(d),
                }
            }
            if let Some(v) = stamp {
                k.2 = v;
            }
            Some(k.3.clone())
        });
        if let Some(list) = patched {
            return list;
        }
        crate::log_warning!(crate::logging::Logger::new("sdvbot.world"), "the tilled ground's changes are against stamp {base:?}, not the one held: read as it was");
    }
    kept(dirt, stamp, |k| (&mut k.2, &mut k.3))
}
