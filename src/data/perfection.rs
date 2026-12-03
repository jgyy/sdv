//! The Perfection tracker: `/progress` read into types, scored by the game's own formula (`Utility.percentGameComplete`).
//!
//! | Part | Weight | Complete when |
//! |---|---|---|
//! | Produce & forage shipped | 15 | every item of the shipping collection shipped once |
//! | Obelisks on the farm | 4 | Earth, Water, Desert and Island obelisks built (1 each) |
//! | Golden Clock | 10 | built (10,000,000g) |
//! | Monster Slayer Hero | 10 | every eradication goal met |
//! | Great Friends | 11 | every villager at their maximum hearts |
//! | Farmer level | 5 | level 25 (every skill at 10) |
//! | Stardrops | 10 | all seven found |
//! | Cooking | 10 | every recipe cooked once |
//! | Crafting | 10 | every recipe crafted once |
//! | Fish | 10 | every fish caught |
//! | Golden Walnuts | 5 | all 130 found |

use std::collections::HashMap;

use serde::{Deserialize, Deserializer, Serialize};
use serde_json::Value;

use crate::base::{lenient, JsonExt};

/// The seven stardrops and the mail flag that says each was found.
pub const STARDROPS: [(&str, &str); 7] = [
    ("CF_Fair", "Stardew Valley Fair (2,000 star tokens)"),
    ("CF_Mines", "the chest on floor 100 of the Mines"),
    ("CF_Spouse", "a spouse at 12.5 hearts"),
    ("CF_Sewer", "Krobus's shop (20,000g)"),
    ("museumComplete", "the museum's reward for every donation"),
    ("CF_Fish", "Willy's letter for catching every fish"),
    ("CF_Statue", "the Old Master Cannoli (a Sweet Gem Berry)"),
];

/// The golden walnuts there are to find.
pub const WALNUTS: i64 = 130;

/// Items done and still missing in one collection.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Collection {
    /// the items done (ids, or recipe names)
    #[serde(deserialize_with = "lenient::strings")]
    pub done: Vec<String>,
    /// the items still missing
    #[serde(deserialize_with = "lenient::strings")]
    pub missing: Vec<String>,
}

/// A collection of recipes as the bridge sends it: what is done and missing, and the recipes known.
#[derive(Default, Deserialize)]
#[serde(default)]
struct RecipeBook {
    /// the recipes made once
    #[serde(deserialize_with = "lenient::strings")]
    done: Vec<String>,
    /// the recipes never made
    #[serde(deserialize_with = "lenient::strings")]
    missing: Vec<String>,
    /// the recipes known
    #[serde(deserialize_with = "lenient::strings")]
    known: Vec<String>,
}

impl Collection {
    /// How many items the collection has in all.
    pub fn total(&self) -> i64 {
        (self.done.len() + self.missing.len()) as i64
    }

    /// The share of it done, 0..1.
    pub fn fraction(&self) -> f64 {
        let total = self.total();
        if total == 0 {
            0.0
        } else {
            self.done.len() as f64 / total as f64
        }
    }

    /// Collections are of objects: a big craftable or a ring with the same number is another thing.
    pub fn is_missing(&self, id: &str) -> bool {
        if id.starts_with('(') && !id.starts_with("(O)") {
            return false;
        }
        let b = crate::world::item::bare(id);
        self.missing.iter().any(|m| m == id || crate::world::item::bare(m) == b)
    }
}

/// How the player stands with a villager.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Friend {
    /// the villager's name
    #[serde(deserialize_with = "lenient::text")]
    pub name: String,
    /// friendship points (250 a heart)
    #[serde(deserialize_with = "lenient::int")]
    pub points: i64,
    /// the points that count as maxed for Perfection (2000 for an undated bachelor, 2500 for most, more for a spouse)
    #[serde(default = "lenient::n::<2500>", deserialize_with = "lenient::int")]
    pub max: i64,
    /// gifts given this week
    #[serde(deserialize_with = "lenient::int")]
    pub gifts_week: i64,
    /// given a gift today
    #[serde(deserialize_with = "lenient::flag")]
    pub gifted_today: bool,
    /// talked to today
    #[serde(deserialize_with = "lenient::flag")]
    pub talked_today: bool,
    /// friendly, dating, engaged, married
    #[serde(deserialize_with = "lenient::text")]
    pub status: String,
    /// counts towards Perfection's "Great Friends"
    #[serde(deserialize_with = "lenient::flag")]
    pub perfection: bool,
    /// met already
    #[serde(deserialize_with = "lenient::flag")]
    pub met: bool,
}

/// The points the one dated is courted to (ten hearts).
pub const DATING_POINTS: i64 = 2500;
/// The points a spouse is courted to (fourteen hearts: the stardrop at thirteen, and every heart filled).
pub const SPOUSE_POINTS: i64 = 3500;

impl Friend {
    /// Whole hearts.
    pub fn hearts(&self) -> i64 {
        self.points / 250
    }

    /// At the points Perfection counts as maxed.
    pub fn maxed(&self) -> bool {
        self.points >= self.max
    }

    /// Dated or married, and short of the hearts that stage is courted to: ten hearts when dating (every bachelor and
    /// bachelorette is dated, each to all ten), fourteen as a spouse (the stardrop at thirteen, and every heart
    /// filled). Eight hearts are all Perfection counts for a bachelor, so the one dated dropped out of every round
    /// the day the bouquet was given.
    pub fn courted(&self) -> bool {
        match self.status.as_str() {
            "dating" => self.points < DATING_POINTS,
            "married" => self.points < SPOUSE_POINTS,
            _ => false,
        }
    }

    /// Can still be given a gift this week (two a week, one a day; a birthday gift is always welcome).
    pub fn giftable(&self, birthday: bool) -> bool {
        !self.gifted_today && (self.gifts_week < 2 || birthday)
    }
}

/// How far one of the Adventurer's Guild's eradication goals has got.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct MonsterProgress {
    /// the goal's key (`Slimes`, `DustSpirits` ...)
    #[serde(deserialize_with = "lenient::text")]
    pub key: String,
    /// monsters of it slain
    #[serde(deserialize_with = "lenient::int")]
    pub killed: i64,
    /// monsters to slay for it
    #[serde(deserialize_with = "lenient::int")]
    pub count: i64,
}

impl MonsterProgress {
    /// Monsters still to slay for it.
    pub fn left(&self) -> i64 {
        (self.count - self.killed).max(0)
    }
}

/// The Community Center (or Joja's) progress.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Center {
    /// bundle index -> filled slots
    #[serde(deserialize_with = "bundle_slots")]
    pub bundles: HashMap<i64, Vec<bool>>,
    /// which of the rooms are done
    #[serde(deserialize_with = "lenient::flags")]
    pub areas: Vec<bool>,
    /// which areas show a note now (empty when the bridge does not say)
    #[serde(deserialize_with = "lenient::flags")]
    pub notes: Vec<bool>,
    /// the door is open (after the first visit's cutscene)
    #[serde(deserialize_with = "lenient::flag")]
    pub unlocked: bool,
    /// the Wizard has taught the player to read the Junimos' notes
    #[serde(deserialize_with = "lenient::flag")]
    pub can_read: bool,
    /// the farm went with Joja (a membership bought)
    #[serde(deserialize_with = "lenient::flag")]
    pub joja: bool,
    /// every room restored (or every Joja project done)
    #[serde(deserialize_with = "lenient::flag")]
    pub complete: bool,
}

/// The bundles' slots by the bundle's index, as an object with the indices as names.
fn bundle_slots<'de, D: Deserializer<'de>>(d: D) -> Result<HashMap<i64, Vec<bool>>, D::Error> {
    let v = Value::deserialize(d)?;
    Ok(v.entries().filter_map(|(k, slots)| Some((k.parse().ok()?, slots.list().iter().map(JsonExt::flag).collect()))).collect())
}

/// What `/progress` reports.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(from = "RawProgress")]
pub struct Progress {
    /// the game's own Perfection number, 0..1
    pub game_percent: f64,
    /// the shipping collection
    pub shipped: Collection,
    /// the fish caught
    pub fish: Collection,
    /// the dishes cooked
    pub cooking: Collection,
    /// the things crafted
    pub crafting: Collection,
    /// the cooking recipes known
    pub known_cooking: Vec<String>,
    /// the crafting recipes known
    pub known_crafting: Vec<String>,
    /// every villager
    pub friends: Vec<Friend>,
    /// the farmer's level (0 to 25)
    pub farmer_level: i64,
    /// the stardrops by the mail flag that says each was found
    pub stardrops: HashMap<String, bool>,
    /// golden walnuts found
    pub walnuts: i64,
    /// obelisks on the farm
    pub obelisks: i64,
    /// the Gold Clock is built
    pub gold_clock: bool,
    /// every building standing on the farm, by its type
    pub built: Vec<String>,
    /// Ginger Island: its walnuts and its parrots
    pub island: Island,
    /// the masteries: (levels earned, levels spent at the cave's pedestals)
    pub mastery: (i64, i64),
    /// which skills have their mastery (farming, fishing, foraging, mining, combat)
    pub mastered: Vec<bool>,
    /// the candles lit at grandpa's shrine (0: not judged yet)
    pub grandpa: i64,
    /// grandpa's statue exists anywhere
    pub statue: bool,
    /// the points grandpa would count today (his candles: 4 from 12 points, 3 from 8, 2 from 4)
    pub grandpa_points: i64,
    /// the Adventurer's Guild's eradication goals
    pub monsters: Vec<MonsterProgress>,
    /// every eradication goal met
    pub monsters_done: bool,
    /// the Community Center (or Joja's)
    pub center: Center,
    /// the museum's donations
    pub museum: Collection,
    /// the gold in hand
    pub money: i64,
    /// the gold earned in all
    pub earned: i64,
    /// the player's mail and event flags
    pub flags: Vec<String>,
    /// the farm's animal buildings
    pub housing: Vec<Housing>,
    /// the kind of every animal on the farm
    pub animals: Vec<String>,
    /// villagers the farmer could not get to lately (shut in a room): not visited for a few days
    pub unreachable: Vec<String>,
    /// the journal
    pub quests: crate::data::quests::QuestLog,
    /// the stable: days of building left (0: standing), if there is one
    pub stable: Option<i64>,
    /// hay in the farm's silos
    pub silo_hay: i64,
    /// the Junimo huts: (x, y of the top-left tile, things in the hut)
    pub junimo_huts: Vec<(i64, i64, i64)>,
    /// the fish ponds
    pub fish_ponds: Vec<FishPond>,
    /// the hay the silos hold
    pub hay_room: i64,
    /// every achievement, earned or not (the game's own, and the ones only the platform shows)
    pub achievements: Vec<Achievement>,
    /// Mr. Qi's gems in hand
    pub qi_gems: i64,
    /// the farmhouse's size (0 as built, 1 with a kitchen, 2 with a nursery, 3 with a cellar)
    pub house: i64,
    /// the children in it
    pub children: i64,
    /// the farmer is a man (None: the bridge did not say), which decides who may be married
    pub male: Option<bool>,
    /// how many of each crop "Polyculture" counts have been shipped (fifteen of each earns it)
    pub crops_shipped: HashMap<String, i64>,
    /// beyond Perfection, as the bridge reports it (Joja, the raccoons, the secret notes, the Lost and Found, the
    /// powers, the pets and children): read by `plan::life`
    pub extra: crate::data::extra::Extra,
}

/// Ginger Island as a day's planning sees it.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Island {
    /// golden walnuts found in all (of 130)
    #[serde(deserialize_with = "lenient::int")]
    pub found: i64,
    /// the walnuts in hand to pay the parrots with
    #[serde(deserialize_with = "lenient::int")]
    pub walnuts: i64,
    /// the golden parrot is paid: every walnut still missing comes in overnight
    #[serde(deserialize_with = "lenient::flag")]
    pub golden_parrot: bool,
    /// the island has been visited
    #[serde(deserialize_with = "lenient::flag")]
    pub visited: bool,
    /// the parrots' perches
    #[serde(deserialize_with = "lenient::list")]
    pub perches: Vec<Perch>,
}

/// A parrot's perch: what it builds, where, for how many walnuts, and how it stands.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(from = "RawPerch")]
pub struct Perch {
    /// what it builds
    pub name: String,
    /// the location it is in
    pub place: String,
    /// its tile
    pub at: (i64, i64),
    /// the walnuts it asks for
    pub nuts: i64,
    /// not built and not being built
    pub idle: bool,
    /// what it waits on is done
    pub available: bool,
}

/// A perch as the bridge sends it.
#[derive(Default, Deserialize)]
#[serde(default)]
struct RawPerch {
    /// what it builds
    #[serde(deserialize_with = "lenient::text")]
    name: String,
    /// the location it is in
    #[serde(deserialize_with = "lenient::text")]
    place: String,
    /// its tile's column
    #[serde(deserialize_with = "lenient::int")]
    x: i64,
    /// its tile's row
    #[serde(deserialize_with = "lenient::int")]
    y: i64,
    /// the walnuts it asks for
    #[serde(deserialize_with = "lenient::int")]
    nuts: i64,
    /// Idle, StartBuilding, Building, Built
    #[serde(deserialize_with = "lenient::string")]
    state: String,
    /// what it waits on is done
    #[serde(deserialize_with = "lenient::flag")]
    available: bool,
}

impl From<RawPerch> for Perch {
    fn from(p: RawPerch) -> Perch {
        Perch { name: p.name, place: p.place, at: (p.x, p.y), nuts: p.nuts, idle: p.state == "Idle", available: p.available }
    }
}

impl Island {
    /// The island as the bridge sends it.
    pub fn parse(v: &Value) -> Island {
        lenient::model(v)
    }
}

/// One achievement as the game states it.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Achievement {
    /// the game's number for it (-1: one only the platform shows)
    #[serde(default = "lenient::n::<-1>", deserialize_with = "lenient::int")]
    pub id: i64,
    /// its name
    #[serde(deserialize_with = "lenient::text")]
    pub name: String,
    /// what earns it
    #[serde(deserialize_with = "lenient::text")]
    pub what: String,
    /// earned (on this farm; one only the platform shows, also by the Steam account)
    #[serde(deserialize_with = "lenient::flag")]
    pub earned: bool,
}

/// A coop or barn on the farm.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Housing {
    /// its type (`Coop`, `Big Barn` ...)
    #[serde(rename = "type", deserialize_with = "lenient::text")]
    pub kind: String,
    /// the name of its inside
    #[serde(deserialize_with = "lenient::text")]
    pub location: String,
    /// days of building still to go
    #[serde(deserialize_with = "lenient::int")]
    pub days_left: i64,
    /// the animals living in it
    #[serde(deserialize_with = "lenient::int")]
    pub animals: i64,
    /// how many animals it takes
    #[serde(deserialize_with = "lenient::int")]
    pub capacity: i64,
    /// another building stands on its doorstep
    #[serde(deserialize_with = "lenient::flag")]
    pub blocked: bool,
}

/// `/progress` as the bridge sends it (several of its parts are nested otherwise than [`Progress`] holds them).
#[derive(Default, Deserialize)]
#[serde(default)]
struct RawProgress {
    /// the game's own Perfection number, 0..1
    #[serde(deserialize_with = "lenient::float")]
    percent: f64,
    /// the shipping collection
    #[serde(deserialize_with = "lenient::nested")]
    shipped: Collection,
    /// the fish caught
    #[serde(deserialize_with = "lenient::nested")]
    fish: Collection,
    /// the dishes cooked, and the recipes known
    #[serde(deserialize_with = "lenient::nested")]
    cooking: RecipeBook,
    /// the things crafted, and the recipes known
    #[serde(deserialize_with = "lenient::nested")]
    crafting: RecipeBook,
    /// every villager
    #[serde(deserialize_with = "lenient::list")]
    friends: Vec<Friend>,
    /// the farmer's level
    #[serde(deserialize_with = "lenient::int")]
    farmer_level: i64,
    /// the stardrops by flag
    #[serde(deserialize_with = "lenient::flag_map")]
    stardrops: HashMap<String, bool>,
    /// golden walnuts found
    #[serde(deserialize_with = "lenient::int")]
    walnuts: i64,
    /// obelisks on the farm
    #[serde(deserialize_with = "lenient::int")]
    obelisks: i64,
    /// the Gold Clock is built
    #[serde(deserialize_with = "lenient::flag")]
    gold_clock: bool,
    /// every building on the farm
    #[serde(deserialize_with = "lenient::strings")]
    built: Vec<String>,
    /// Ginger Island
    #[serde(deserialize_with = "lenient::nested")]
    island: Island,
    /// the masteries
    #[serde(deserialize_with = "lenient::nested")]
    mastery: Mastery,
    /// grandpa's evaluation
    #[serde(deserialize_with = "lenient::nested")]
    grandpa: Grandpa,
    /// the eradication goals
    #[serde(deserialize_with = "lenient::list")]
    monsters: Vec<MonsterProgress>,
    /// every eradication goal met
    #[serde(deserialize_with = "lenient::flag")]
    monsters_done: bool,
    /// the Community Center
    #[serde(deserialize_with = "lenient::nested")]
    cc: Center,
    /// the museum's donations
    #[serde(deserialize_with = "lenient::nested")]
    museum: Collection,
    /// the gold in hand
    #[serde(deserialize_with = "lenient::int")]
    money: i64,
    /// the gold earned in all
    #[serde(deserialize_with = "lenient::int")]
    earned: i64,
    /// the mail and event flags
    #[serde(deserialize_with = "lenient::strings")]
    flags: Vec<String>,
    /// the animals and their buildings
    #[serde(deserialize_with = "lenient::nested")]
    livestock: Livestock,
    /// the journal
    #[serde(deserialize_with = "lenient::nested")]
    quests: crate::data::quests::QuestLog,
    /// Mr. Qi's gems in hand
    #[serde(deserialize_with = "lenient::int")]
    qi_gems: i64,
    /// every achievement
    #[serde(deserialize_with = "lenient::list")]
    achievements: Vec<Achievement>,
    /// the farmhouse's size
    #[serde(deserialize_with = "lenient::int")]
    house: i64,
    /// the children
    #[serde(deserialize_with = "lenient::int")]
    children: i64,
    /// the farmer is a man
    #[serde(deserialize_with = "lenient::flag_opt")]
    male: Option<bool>,
    /// each crop's shipped count
    #[serde(deserialize_with = "lenient::ints")]
    crops_shipped: HashMap<String, i64>,
    /// beyond Perfection
    #[serde(deserialize_with = "lenient::nested")]
    extra: crate::data::extra::Extra,
}

/// The masteries as the bridge sends them.
#[derive(Default, Deserialize)]
#[serde(default)]
struct Mastery {
    /// mastery levels earned
    #[serde(deserialize_with = "lenient::int")]
    level: i64,
    /// mastery levels spent at the pedestals
    #[serde(deserialize_with = "lenient::int")]
    spent: i64,
    /// which skills have theirs
    #[serde(deserialize_with = "lenient::flags")]
    claimed: Vec<bool>,
}

/// Grandpa's evaluation as the bridge sends it.
#[derive(Default, Deserialize)]
#[serde(default)]
struct Grandpa {
    /// the candles lit (0: not judged yet)
    #[serde(deserialize_with = "lenient::int")]
    score: i64,
    /// his statue exists anywhere
    #[serde(deserialize_with = "lenient::flag")]
    statue: bool,
    /// the points he would count today
    #[serde(deserialize_with = "lenient::int")]
    points: i64,
}

/// The farm's animals and their buildings, as the bridge sends them.
#[derive(Default, Deserialize)]
#[serde(default)]
struct Livestock {
    /// the coops and barns
    #[serde(deserialize_with = "lenient::list")]
    buildings: Vec<Housing>,
    /// every animal (only its kind is read)
    #[serde(deserialize_with = "lenient::list")]
    animals: Vec<Kind>,
    /// the stable's days of building left, if there is one
    #[serde(deserialize_with = "lenient::int_opt")]
    stable: Option<i64>,
    /// the hay in the silos
    #[serde(deserialize_with = "lenient::int")]
    hay: i64,
    /// the Junimo huts
    #[serde(deserialize_with = "lenient::list")]
    huts: Vec<Hut>,
    /// the fish ponds
    #[serde(deserialize_with = "lenient::list")]
    ponds: Vec<FishPond>,
    /// the hay the silos hold
    #[serde(deserialize_with = "lenient::int")]
    hay_room: i64,
}

/// An animal's kind.
#[derive(Default, Deserialize)]
#[serde(default)]
struct Kind {
    /// the kind (`White Chicken`, `Cow` ...)
    #[serde(rename = "type", deserialize_with = "lenient::text")]
    kind: String,
}

/// A fish pond on the farm, as the bridge sends it.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct FishPond {
    /// its top-left tile's column
    #[serde(deserialize_with = "lenient::int")]
    pub x: i64,
    /// its top-left tile's row
    #[serde(deserialize_with = "lenient::int")]
    pub y: i64,
    /// days of building left (0: standing)
    #[serde(deserialize_with = "lenient::int")]
    pub days_left: i64,
    /// the fish in it (a qualified id), or empty
    #[serde(deserialize_with = "lenient::text")]
    pub fish: String,
    /// how many fish
    #[serde(deserialize_with = "lenient::int")]
    pub population: i64,
    /// how many it may hold for now
    #[serde(deserialize_with = "lenient::int")]
    pub room: i64,
    /// what is ready to be taken out of it (a qualified id), or empty
    #[serde(deserialize_with = "lenient::text")]
    pub output: String,
}

/// A Junimo hut as the bridge sends it.
#[derive(Default, Deserialize)]
#[serde(default)]
struct Hut {
    /// its top-left tile's column
    #[serde(deserialize_with = "lenient::int")]
    x: i64,
    /// its top-left tile's row
    #[serde(deserialize_with = "lenient::int")]
    y: i64,
    /// the things in it
    #[serde(deserialize_with = "lenient::int")]
    items: i64,
}

impl From<RawProgress> for Progress {
    fn from(v: RawProgress) -> Progress {
        // (the greenhouse stands on every farm from the first day, a ruin until the Pantry is done or Joja mends
        // it: counted as built only then. Before, the strawberry bed was walked to daily: "no route to Greenhouse")
        let mut built = v.built;
        if !v.flags.iter().any(|f| f == "ccPantry") {
            built.retain(|x| x != "Greenhouse");
        }
        // (what only the platform shows counts as earned once the Steam account has it: a new farm does not play the
        // arcade's hours again. The game's own achievements are the farm's: its collections page shows each one
        // only once this farm has earned it, so the Fair's ribbon, the Luau's soup and the movie are chased again)
        let account = crate::host::achievements::unlocked();
        let achievements = v.achievements.into_iter().map(|a| Achievement { earned: a.earned || a.id < 0 && account.contains(&crate::host::achievements::key(&a.name)), ..a }).collect();
        Progress {
            game_percent: v.percent,
            shipped: v.shipped,
            fish: v.fish,
            cooking: Collection { done: v.cooking.done, missing: v.cooking.missing },
            crafting: Collection { done: v.crafting.done, missing: v.crafting.missing },
            known_cooking: v.cooking.known,
            known_crafting: v.crafting.known,
            friends: v.friends,
            farmer_level: v.farmer_level,
            stardrops: v.stardrops,
            walnuts: v.walnuts,
            obelisks: v.obelisks,
            gold_clock: v.gold_clock,
            built,
            island: v.island,
            mastery: (v.mastery.level, v.mastery.spent),
            mastered: v.mastery.claimed,
            grandpa: v.grandpa.score,
            statue: v.grandpa.statue,
            grandpa_points: v.grandpa.points,
            monsters: v.monsters,
            monsters_done: v.monsters_done,
            center: v.cc,
            museum: v.museum,
            money: v.money,
            earned: v.earned,
            flags: v.flags,
            housing: v.livestock.buildings,
            animals: v.livestock.animals.into_iter().map(|a| a.kind).collect(),
            unreachable: Vec::new(),
            quests: v.quests,
            stable: v.livestock.stable,
            silo_hay: v.livestock.hay,
            junimo_huts: v.livestock.huts.into_iter().map(|h| (h.x, h.y, h.items)).collect(),
            fish_ponds: v.livestock.ponds,
            hay_room: v.livestock.hay_room,
            qi_gems: v.qi_gems,
            achievements,
            house: v.house,
            children: v.children,
            male: v.male,
            crops_shipped: v.crops_shipped,
            extra: v.extra,
        }
    }
}

impl Progress {
    /// What `/progress` sends.
    pub fn parse(v: &Value) -> Progress {
        lenient::model(v)
    }

    /// Does the player have this mail or event flag?
    pub fn has(&self, flag: &str) -> bool {
        self.flags.iter().any(|f| f == flag)
    }

    /// How the player stands with a villager, by name.
    pub fn friend(&self, name: &str) -> Option<&Friend> {
        self.friends.iter().find(|f| f.name == name)
    }

    /// Has the stardrop this mail flag stands for been found?
    pub fn stardrop(&self, flag: &str) -> bool {
        self.stardrops.get(flag).copied().unwrap_or(false)
    }

    /// How many of the seven stardrops have been found.
    pub fn stardrops_found(&self) -> i64 {
        STARDROPS.iter().filter(|(f, _)| self.stardrop(f)).count() as i64
    }

    /// Villagers that count for Perfection and are not yet at their maximum; and the one courted, whose hearts go
    /// on past what Perfection counts (ten for the pendant, then a spouse's thirteen for the stardrop).
    pub fn friends_to_max(&self) -> impl Iterator<Item = &Friend> {
        self.friends.iter().filter(|f| f.perfection && !f.maxed() || f.courted())
    }

    /// The eradication goals not met yet.
    pub fn monsters_left(&self) -> impl Iterator<Item = &MonsterProgress> {
        self.monsters.iter().filter(|m| m.left() > 0)
    }

    /// The Perfection score, part by part.
    pub fn breakdown(&self) -> Breakdown {
        let counted: Vec<&Friend> = self.friends.iter().filter(|f| f.perfection).collect();
        let maxed = counted.iter().filter(|f| f.maxed()).count() as i64;
        let monster_goals = self.monsters.len() as i64;
        let monsters_met = self.monsters.iter().filter(|m| m.left() == 0).count() as i64;
        let parts = vec![
            Part::new("shipped", 15.0, self.shipped.done.len() as i64, self.shipped.total(), false),
            Part::new("obelisks", 4.0, self.obelisks.min(4), 4, false),
            Part::new("gold_clock", 10.0, self.gold_clock as i64, 1, true),
            Part::new("monsters", 10.0, if self.monsters_done { monster_goals.max(1) } else { monsters_met }, monster_goals.max(1), true),
            Part::new("friends", 11.0, maxed, counted.len() as i64, false),
            Part::new("farmer_level", 5.0, self.farmer_level.min(25), 25, false),
            Part::new("stardrops", 10.0, self.stardrops_found(), STARDROPS.len() as i64, true),
            Part::new("cooking", 10.0, self.cooking.done.len() as i64, self.cooking.total(), false),
            Part::new("crafting", 10.0, self.crafting.done.len() as i64, self.crafting.total(), false),
            Part::new("fish", 10.0, self.fish.done.len() as i64, self.fish.total(), false),
            Part::new("walnuts", 5.0, self.walnuts.min(WALNUTS), WALNUTS, false),
        ];
        Breakdown { parts }
    }
}

/// One part of the Perfection score.
#[derive(Clone, Debug, PartialEq)]
pub struct Part {
    /// its name, as `sdvbot status` shows it
    pub name: &'static str,
    /// the Perfection points it is worth in all
    pub weight: f64,
    /// the units of it done
    pub have: i64,
    /// the units of it there are
    pub total: i64,
    /// all or nothing (the clock, the monsters, the stardrops)
    pub all_or_nothing: bool,
}

impl Part {
    /// A part with its weight and how far it has got.
    fn new(name: &'static str, weight: f64, have: i64, total: i64, all_or_nothing: bool) -> Part {
        Part { name, weight, have, total, all_or_nothing }
    }

    /// The share of it done, 0..1.
    pub fn fraction(&self) -> f64 {
        if self.total <= 0 {
            0.0
        } else {
            (self.have as f64 / self.total as f64).min(1.0)
        }
    }

    /// The Perfection points it gives now (an all-or-nothing part only once complete).
    pub fn score(&self) -> f64 {
        if self.all_or_nothing {
            if self.have >= self.total && self.total > 0 {
                self.weight
            } else {
                0.0
            }
        } else {
            self.weight * self.fraction()
        }
    }

    /// Perfection points one more unit is worth (an all-or-nothing part spreads its weight over its units).
    pub fn per_unit(&self) -> f64 {
        if self.total <= 0 || self.have >= self.total {
            0.0
        } else {
            self.weight / self.total as f64
        }
    }

    /// The units of it still to do.
    pub fn left(&self) -> i64 {
        (self.total - self.have).max(0)
    }
}

/// The Perfection score, part by part.
#[derive(Clone, Debug, PartialEq)]
pub struct Breakdown {
    /// the parts, in the game's order
    pub parts: Vec<Part>,
}

impl Breakdown {
    /// 0..100
    pub fn percent(&self) -> f64 {
        self.parts.iter().map(Part::score).sum()
    }

    /// A part by its name.
    pub fn part(&self, name: &str) -> Option<&Part> {
        self.parts.iter().find(|p| p.name == name)
    }

    /// One line for the log: `42.0% (shipped 80/145, fish 30/72, ...)`.
    pub fn summary(&self) -> String {
        let parts: Vec<String> = self.parts.iter().map(|p| format!("{} {}/{}", p.name, p.have, p.total)).collect();
        format!("{:.1}% ({})", self.percent(), parts.join(", "))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn fish_ponds_are_read() {
        let p = Progress::parse(&json!({"livestock": {"ponds": [{"x": 10, "y": 20, "days_left": 0, "fish": "(O)151", "population": 2, "room": 3, "output": "(O)814"}, {"x": 3}]}}));
        assert_eq!(p.fish_ponds.len(), 2);
        assert_eq!((p.fish_ponds[0].fish.as_str(), p.fish_ponds[0].output.as_str(), p.fish_ponds[0].population), ("(O)151", "(O)814", 2));
        assert!(p.fish_ponds[1].fish.is_empty() && p.fish_ponds[1].output.is_empty(), "missing fields read as empty");
        let wanted = Progress::parse(&json!({"shipped": {"done": [], "missing": ["814", "447"]}}));
        assert_eq!(crate::plan::herd::ponds_wanted(&wanted), (true, true));
    }

    #[test]
    fn scores_like_the_game() {
        let p = Progress::parse(&json!({
            "shipped": {"done": ["24", "188"], "missing": ["190", "192"]},
            "fish": {"done": [], "missing": ["128"]},
            "cooking": {"done": ["Fried Egg"], "missing": [], "known": ["Fried Egg"]},
            "crafting": {"done": [], "missing": ["Chest"]},
            "friends": [{"name": "Abigail", "points": 2000, "max": 2000, "perfection": true},
                        {"name": "Lewis", "points": 100, "max": 2500, "perfection": true},
                        {"name": "Dwarf", "points": 2500, "max": 2500, "perfection": false}],
            "farmer_level": 5,
            "stardrops": {"CF_Mines": true},
            "walnuts": 13, "obelisks": 1,
            "monsters": [{"key": "Slimes", "killed": 1000, "count": 1000}, {"key": "Bats", "killed": 3, "count": 200}],
            "cc": {"bundles": {"0": [true, false]}, "unlocked": true}
        }));
        let b = p.breakdown();
        assert_eq!(b.part("shipped").unwrap().score(), 7.5);
        assert_eq!(b.part("cooking").unwrap().score(), 10.0);
        assert_eq!(b.part("friends").unwrap().score(), 5.5);
        assert_eq!(b.part("farmer_level").unwrap().score(), 1.0);
        assert_eq!(b.part("monsters").unwrap().score(), 0.0, "all or nothing");
        assert_eq!(b.part("stardrops").unwrap().have, 1);
        assert_eq!(b.part("walnuts").unwrap().score(), 0.5);
        assert!((b.percent() - (7.5 + 1.0 + 5.5 + 1.0 + 10.0 + 0.5)).abs() < 1e-9);
        assert_eq!(p.friends_to_max().map(|f| f.name.as_str()).collect::<Vec<_>>(), vec!["Lewis"]);
        assert_eq!(p.monsters_left().count(), 1);
        assert!(p.shipped.is_missing("(O)190"));
        assert!(!p.shipped.is_missing("(BC)190"), "a big craftable of the same number");
        assert_eq!(p.center.bundles[&0], vec![true, false]);
        assert!(b.summary().starts_with("25.5% (shipped 2/4"));
    }

    #[test]
    fn gifts() {
        let f = Friend { gifts_week: 2, ..Friend::default() };
        assert!(!f.giftable(false));
        assert!(f.giftable(true));
        assert!(!Friend { gifted_today: true, ..Friend::default() }.giftable(true));
    }
}
