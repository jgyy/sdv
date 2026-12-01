//! What the bot knows of the game at one moment: `/state` read into types. Everything here is a snapshot; the bot reads
//! a fresh one before every decision.

pub mod item;
pub mod map;

use serde_json::Value;

use crate::base::JsonExt;
pub use item::{Item, ItemKind, Tool};
pub use map::{Door, Grid, Tile, Warp};

/// A tile position.
pub type Pos = (i64, i64);

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum Season {
    Spring,
    Summer,
    Fall,
    Winter,
}

impl Season {
    pub const ALL: [Season; 4] = [Season::Spring, Season::Summer, Season::Fall, Season::Winter];

    pub fn parse(s: &str) -> Option<Season> {
        match s.trim().to_ascii_lowercase().as_str() {
            "spring" | "0" => Some(Season::Spring),
            "summer" | "1" => Some(Season::Summer),
            "fall" | "autumn" | "2" => Some(Season::Fall),
            "winter" | "3" => Some(Season::Winter),
            _ => None,
        }
    }

    pub fn name(self) -> &'static str {
        match self {
            Season::Spring => "spring",
            Season::Summer => "summer",
            Season::Fall => "fall",
            Season::Winter => "winter",
        }
    }

    pub fn next(self) -> Season {
        Season::ALL[(self.index() + 1) % 4]
    }

    pub fn index(self) -> usize {
        self as usize
    }
}

impl std::fmt::Display for Season {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(self.name())
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Weather {
    Sun,
    Rain,
    Storm,
    Snow,
    Wind,
    GreenRain,
}

impl Weather {
    pub fn parse(s: &str) -> Weather {
        match s.trim().to_ascii_lowercase().as_str() {
            "rain" | "rainy" => Weather::Rain,
            "storm" | "lightning" => Weather::Storm,
            "snow" => Weather::Snow,
            "wind" | "debris" => Weather::Wind,
            "greenrain" | "green_rain" => Weather::GreenRain,
            _ => Weather::Sun,
        }
    }

    /// Rain waters the crops (and brings out the rain-only fish).
    pub fn wet(self) -> bool {
        matches!(self, Weather::Rain | Weather::Storm | Weather::GreenRain)
    }
}

/// Food worth no more than this is a meal rather than a thing to sell.
pub const MEAL_PRICE: i64 = 150;

/// The in-game date and time.
#[derive(Clone, Debug, PartialEq)]
pub struct Clock {
    /// 600 (6:00 am) to 2600 (2:00 am the next day), in the game's hhmm form
    pub time: i64,
    /// 1..=28
    pub day: i64,
    pub season: Season,
    pub year: i64,
    pub weather: Weather,
    pub tomorrow: Weather,
    /// the fortune teller's luck, about -0.1..0.1
    pub luck: f64,
    /// today's festival, if there is one
    pub festival: Option<String>,
    pub days_played: i64,
}

impl Default for Clock {
    fn default() -> Self {
        Clock { time: 600, day: 1, season: Season::Spring, year: 1, weather: Weather::Sun, tomorrow: Weather::Sun, luck: 0.0, festival: None, days_played: 1 }
    }
}

impl Clock {
    /// Minutes since 6:00 am (the game's time is hhmm, so 1350 is 13:50).
    pub fn minutes(&self) -> i64 {
        minutes_of(self.time)
    }

    /// Minutes left before 2:00 am, when the player passes out.
    pub fn minutes_left(&self) -> i64 {
        minutes_of(2600) - self.minutes()
    }

    /// 1 = Monday .. 7 = Sunday (every season starts on a Monday).
    pub fn weekday(&self) -> i64 {
        (self.day - 1) % 7 + 1
    }

    /// Days left in this season after today.
    pub fn days_left(&self) -> i64 {
        28 - self.day
    }

    /// A number that grows by one each day: `(year, season, day)` in one.
    pub fn day_number(&self) -> i64 {
        (self.year - 1) * 112 + self.season.index() as i64 * 28 + self.day
    }
}

impl std::fmt::Display for Clock {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "Y{} {} {} {:02}:{:02}", self.year, self.season, self.day, (self.time / 100) % 24, self.time % 100)
    }
}

/// Minutes since 6:00 am of a time in the game's hhmm form.
pub fn minutes_of(time: i64) -> i64 {
    (time / 100) * 60 + time % 100 - 360
}

/// The game's hhmm form of a number of minutes since 6:00 am.
pub fn time_of(minutes: i64) -> i64 {
    let m = minutes + 360;
    (m / 60) * 100 + m % 60
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Skills {
    pub farming: i64,
    pub fishing: i64,
    pub foraging: i64,
    pub mining: i64,
    pub combat: i64,
    pub luck: i64,
}

impl Skills {
    pub const NAMES: [&'static str; 5] = ["farming", "fishing", "foraging", "mining", "combat"];

    pub fn get(&self, name: &str) -> i64 {
        match name {
            "farming" => self.farming,
            "fishing" => self.fishing,
            "foraging" => self.foraging,
            "mining" => self.mining,
            "combat" => self.combat,
            "luck" => self.luck,
            _ => 0,
        }
    }

    /// The game's farmer level: (the five skills + luck) / 2, at most 25.
    pub fn farmer_level(&self) -> i64 {
        ((self.farming + self.fishing + self.foraging + self.mining + self.combat + self.luck) / 2).min(25)
    }
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Player {
    pub name: String,
    pub location: String,
    pub x: i64,
    pub y: i64,
    /// 0 up, 1 right, 2 down, 3 left
    pub facing: i64,
    pub stamina: f64,
    pub max_stamina: f64,
    pub health: i64,
    pub max_health: i64,
    pub money: i64,
    /// the selected inventory slot
    pub slot: i64,
    pub can_move: bool,
    pub using_tool: bool,
    /// a meal under way (a few seconds, with no moving)
    pub eating: bool,
    /// walking a path the bridge was given
    pub walking: bool,
    /// on a horse
    pub riding: bool,
    /// what the boots worn are worth (-1: none on)
    pub worn: i64,
    /// where the horse is: (location, tile, named)
    pub horse: Option<(String, Pos, bool)>,
    /// the buffs on: "food", "drink" ...
    pub buffs: Vec<String>,
    /// the speed the buffs add
    pub buff_speed: f64,
    pub skills: Skills,
    /// 0 the cabin, 1 kitchen, 2 nursery, 3 cellar
    pub house: i64,
    pub backpack: i64,
    pub deepest_mine: i64,
    pub deepest_skull: i64,
    /// the tool Clint has and the days until it is ready
    pub upgrading: Option<(String, i64)>,
    pub house_upgrade_days: i64,
    /// flags the planner asks about: mail received, keys and wallet items (`rusty_key`, `skull_key`, `can_read_junimo`)
    pub flags: Vec<String>,
}

impl Player {
    pub fn pos(&self) -> Pos {
        (self.x, self.y)
    }

    pub fn has(&self, flag: &str) -> bool {
        self.flags.iter().any(|f| f == flag)
    }

    /// Stamina left as a share of the maximum.
    pub fn energy(&self) -> f64 {
        if self.max_stamina <= 0.0 {
            0.0
        } else {
            self.stamina / self.max_stamina
        }
    }
}

/// One answer a question dialogue offers.
#[derive(Clone, Debug, PartialEq)]
pub struct Response {
    pub key: String,
    pub text: String,
}

/// The menu on screen (dialogue, letter, shop, level-up, end-of-day shipping ...).
#[derive(Clone, Debug, PartialEq)]
pub struct Menu {
    /// the menu's class name: DialogueBox, LetterViewerMenu, ShopMenu, LevelUpMenu, ShippingMenu, ItemGrabMenu ...
    pub kind: String,
    pub text: String,
    pub responses: Vec<Response>,
    /// everything the bridge sent about it (per-menu details)
    pub raw: Value,
}

/// A festival under way: its booths and people, and the star tokens held (the Fair's).
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Fest {
    pub id: String,
    pub tokens: i64,
    /// the grange displays have been judged
    pub judged: bool,
    /// things set out in the farmer's display
    pub grange: i64,
    /// booths by kind (wheel, prizes, grange, tokens ...), with their tiles
    pub spots: Vec<(String, Pos)>,
    pub actors: Vec<(String, Pos)>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct EventInfo {
    pub id: String,
    pub skippable: bool,
    /// skipped or finished, and fading out: it goes away by itself (skipping again would start the fade over)
    pub ending: bool,
}

/// The fishing rod and the fishing minigame.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Fishing {
    /// "" (not fishing), timing (charging the cast), casting, waiting, nibble, reeling, minigame, caught, treasure
    pub phase: String,
    pub power: f64,
    pub bar: Option<Bar>,
}

/// The fishing minigame's state, in the game's own units (pixels on a 568-pixel track, 0 at the top).
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Bar {
    /// the fish's position
    pub fish: f64,
    pub fish_speed: f64,
    pub fish_target: f64,
    /// the green bar's top and height, and its speed (positive: falling)
    pub bar: f64,
    pub height: f64,
    pub speed: f64,
    /// 0..1, caught at 1, lost at 0
    pub progress: f64,
    pub difficulty: f64,
    pub in_bar: bool,
    /// 0 mixed, 1 dart, 2 smooth, 3 sinker, 4 floater
    pub motion: i64,
    /// a sinker's or floater's drift (px/frame, added to the fish's speed)
    pub sink: f64,
}

/// Something placed on a tile: a machine, a chest, a stone, a weed, a forage item.
#[derive(Clone, Debug, PartialEq)]
pub struct Thing {
    pub x: i64,
    pub y: i64,
    pub id: String,
    pub name: String,
    /// machine, forage, stone, weed, twig, chest, sprinkler, scarecrow, container (mine barrels), crabpot, other
    pub kind: String,
    /// a machine's product is ready
    pub ready: bool,
    pub minutes: i64,
    /// what a machine holds or has made
    pub held: Option<String>,
    /// a crab pot with bait in it
    pub bait: bool,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Crop {
    pub seed: String,
    pub harvest: String,
    pub phase: i64,
    pub phases: i64,
    pub ready: bool,
    pub dead: bool,
    pub regrow: i64,
    pub scythe: bool,
    pub trellis: bool,
    pub days_left: i64,
}

/// A tilled tile.
#[derive(Clone, Debug, PartialEq)]
pub struct Dirt {
    pub x: i64,
    pub y: i64,
    pub watered: bool,
    pub fertilizer: String,
    pub crop: Option<Crop>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct TreeAt {
    pub x: i64,
    pub y: i64,
    /// tree, fruit, stump (what a felled wild tree leaves)
    pub kind: String,
    pub stage: i64,
    pub fruit: i64,
    pub tapped: bool,
    /// the game's tree type: 1 oak, 2 maple, 3 pine
    pub species: String,
}

/// A large resource: stump, log, boulder, meteorite (2x2).
#[derive(Clone, Debug, PartialEq)]
pub struct Clump {
    pub x: i64,
    pub y: i64,
    pub w: i64,
    pub h: i64,
    pub kind: String,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Being {
    pub name: String,
    pub x: i64,
    pub y: i64,
    pub health: i64,
    /// a villager (the other beings in `npcs` are horses, pets, children)
    pub villager: bool,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Animal {
    pub name: String,
    pub x: i64,
    pub y: i64,
    pub kind: String,
    pub petted: bool,
    pub produce: bool,
}

/// A spot to dig or pan.
#[derive(Clone, Debug, PartialEq)]
pub struct Spot {
    pub x: i64,
    pub y: i64,
    /// artifact, seed, panning
    pub kind: String,
}

/// What is in the player's location right now.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Place {
    pub name: String,
    pub outdoors: bool,
    pub farm: bool,
    /// the Mines' floor (1..120), Skull Cavern from 121; 0 elsewhere
    pub mine_level: i64,
    pub width: i64,
    pub height: i64,
    pub objects: Vec<Thing>,
    pub dirt: Vec<Dirt>,
    pub trees: Vec<TreeAt>,
    /// tiles of grass
    pub grass: Vec<Pos>,
    pub clumps: Vec<Clump>,
    pub npcs: Vec<Being>,
    pub monsters: Vec<Being>,
    pub animals: Vec<Animal>,
    /// items lying on the ground
    pub debris: Vec<(i64, i64, String)>,
    pub ladders: Vec<Pos>,
    pub shafts: Vec<Pos>,
    pub spots: Vec<Spot>,
    /// bushes with berries to shake off
    pub bushes: Vec<Pos>,
    /// the shipping bin's tile, on the farm
    pub bin: Option<Pos>,
}

impl Place {
    pub fn object_at(&self, x: i64, y: i64) -> Option<&Thing> {
        self.objects.iter().find(|o| o.x == x && o.y == y)
    }

    pub fn dirt_at(&self, x: i64, y: i64) -> Option<&Dirt> {
        self.dirt.iter().find(|d| d.x == x && d.y == y)
    }

    pub fn npc(&self, name: &str) -> Option<&Being> {
        self.npcs.iter().find(|n| n.name == name)
    }
}

/// The farm's storage: every chest standing there, their contents taken together.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Storage {
    /// the first chest
    pub at: Pos,
    pub items: Vec<Item>,
    /// the chest each of `items` is in
    pub homes: Vec<Pos>,
    /// every chest
    pub chests: Vec<Pos>,
}

impl Storage {
    pub fn parse(v: &Value) -> Option<Storage> {
        let mut out = Storage::default();
        for chest in v["chests"].list().iter().filter(|c| c["location"].s() == "Farm") {
            let at = (chest["x"].int(), chest["y"].int());
            for item in chest["items"].list().iter().filter_map(Item::parse) {
                out.items.push(item);
                out.homes.push(at);
            }
            out.chests.push(at);
        }
        out.at = *out.chests.first()?;
        Some(out)
    }

    /// Slots taken in the chest at `at`.
    pub fn used(&self, at: Pos) -> usize {
        self.homes.iter().filter(|h| **h == at).count()
    }

    /// The chest with the most room.
    pub fn roomiest(&self) -> Pos {
        self.chests.iter().copied().min_by_key(|c| self.used(*c)).unwrap_or(self.at)
    }

    /// Where each of these backpack slots is best put away: with its own kind (so they stack), else in the chest with
    /// the most room. One entry a chest: (chest, slots).
    pub fn put_away(&self, world: &World, slots: &[i64]) -> Vec<(Pos, Vec<i64>)> {
        let mut out: Vec<(Pos, Vec<i64>)> = Vec::new();
        for &slot in slots {
            let Some(item) = world.items().find(|i| i.slot == slot) else { continue };
            let stacks = self.items.iter().zip(&self.homes).find(|(i, _)| i.id == item.id && i.quality == item.quality).map(|(_, h)| *h);
            let at = stacks.unwrap_or_else(|| self.roomiest());
            match out.iter_mut().find(|(c, _)| *c == at) {
                Some((_, v)) => v.push(slot),
                None => out.push((at, vec![slot])),
            }
        }
        out
    }

    /// The chest holding an item.
    pub fn home_of(&self, id: &str) -> Pos {
        self.items.iter().position(|i| i.id == id).and_then(|i| self.homes.get(i).copied()).unwrap_or(self.at)
    }
}

/// Everything the bot reads before a decision.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct World {
    /// the game's frame counter: stops when the game hangs
    pub tick: i64,
    /// a save is loaded and the player is in the world
    pub ready: bool,
    /// on the title screen
    pub title: bool,
    /// the save's own number: what the bot remembers about one farm is not true of another
    pub game_id: String,
    /// save folders the title screen offers
    pub saves: Vec<String>,
    pub clock: Clock,
    pub player: Player,
    pub inventory: Vec<Option<Item>>,
    pub menu: Option<Menu>,
    pub event: Option<EventInfo>,
    pub festival: Option<Fest>,
    pub fishing: Fishing,
    pub here: Place,
}

fn pos_list(v: &Value) -> Vec<Pos> {
    v.list().iter().filter_map(|p| match p.list() {
        [x, y, ..] => Some((x.int(), y.int())),
        _ => None,
    }).collect()
}

impl World {
    pub fn parse(v: &Value) -> World {
        let t = &v["time"];
        let p = &v["player"];
        let s = &p["skills"];
        let h = &v["here"];
        let menu = (!v["menu"].is_null()).then(|| Menu {
            kind: v["menu"]["type"].text(),
            text: v["menu"]["text"].text(),
            responses: v["menu"]["responses"].list().iter().map(|r| Response { key: r["key"].text(), text: r["text"].text() }).collect(),
            raw: v["menu"].clone(),
        });
        let f = &v["fishing"];
        let bar = &f["bar"];
        World {
            tick: v["tick"].int(),
            ready: v["ready"].flag(),
            title: v["title"].flag(),
            game_id: v["game_id"].text(),
            saves: v["saves"].strings(),
            clock: Clock {
                time: t["time"].int_or(600),
                day: t["day"].int_or(1),
                season: Season::parse(t["season"].s()).unwrap_or(Season::Spring),
                year: t["year"].int_or(1),
                weather: Weather::parse(t["weather"].s()),
                tomorrow: Weather::parse(t["tomorrow"].s()),
                luck: t["luck"].float(),
                festival: t["festival"].as_str().filter(|f| !f.is_empty()).map(str::to_string),
                days_played: t["days_played"].int_or(1),
            },
            player: Player {
                name: p["name"].text(),
                location: p["location"].text(),
                x: p["x"].int(),
                y: p["y"].int(),
                facing: p["facing"].int_or(2),
                stamina: p["stamina"].float(),
                max_stamina: p["max_stamina"].float_or(270.0),
                health: p["health"].int(),
                max_health: p["max_health"].int_or(100),
                money: p["money"].int(),
                slot: p["slot"].int(),
                can_move: p["can_move"].flag(),
                using_tool: p["using_tool"].flag(),
                eating: p["eating"].flag(),
                walking: p["walking"].flag(),
                riding: p["riding"].flag(),
                worn: p["worn"].int_or(i64::MAX),
                horse: p["horse"].is_object().then(|| (p["horse"]["location"].text(), (p["horse"]["x"].int(), p["horse"]["y"].int()), p["horse"]["named"].flag())),
                buffs: p["buffs"].strings(),
                buff_speed: p["buff_speed"].float(),
                skills: Skills {
                    farming: s["farming"].int(),
                    fishing: s["fishing"].int(),
                    foraging: s["foraging"].int(),
                    mining: s["mining"].int(),
                    combat: s["combat"].int(),
                    luck: s["luck"].int(),
                },
                house: p["house"].int(),
                backpack: p["backpack"].int_or(12),
                deepest_mine: p["deepest_mine"].int(),
                deepest_skull: p["deepest_skull"].int(),
                upgrading: p["upgrading"]["tool"].as_str().map(|t| (t.to_string(), p["upgrading"]["days"].int())),
                house_upgrade_days: p["house_upgrade_days"].int(),
                flags: p["flags"].strings(),
            },
            inventory: v["inventory"].list().iter().map(Item::parse).collect(),
            menu,
            event: (!v["event"].is_null()).then(|| {
                let e = &v["event"];
                EventInfo { id: e["id"].text(), skippable: e["skippable"].flag(), ending: e["ending"].flag() }
            }),
            festival: (!v["festival"].is_null()).then(|| {
                let f = &v["festival"];
                let at = |t: &Value| (t["x"].int(), t["y"].int());
                Fest {
                    id: f["id"].text(),
                    tokens: f["tokens"].int(),
                    judged: f["judged"].flag(),
                    grange: f["grange"].int(),
                    // (a counter is told by what its tile says: "action OpenShop ..." rather than a booth's kind)
                    spots: f["spots"].list().iter().map(|t| (if t["action"].is_null() { t["kind"].text() } else { format!("action {}", t["action"].s()) }, at(t))).collect(),
                    actors: f["actors"].list().iter().map(|t| (t["name"].text(), at(t))).collect(),
                }
            }),
            fishing: Fishing {
                phase: f["phase"].text(),
                power: f["power"].float(),
                bar: bar.dict().map(|_| Bar {
                    fish: bar["fish"].float(),
                    fish_speed: bar["fish_speed"].float(),
                    fish_target: bar["fish_target"].float(),
                    bar: bar["bar"].float(),
                    height: bar["height"].float_or(96.0),
                    speed: bar["speed"].float(),
                    progress: bar["progress"].float(),
                    difficulty: bar["difficulty"].float(),
                    in_bar: bar["in_bar"].flag(),
                    motion: bar["motion"].int(),
                    sink: bar["sink"].float(),
                }),
            },
            here: Place {
                name: h["name"].text(),
                outdoors: h["outdoors"].flag(),
                farm: h["farm"].flag(),
                mine_level: h["mine_level"].int(),
                width: h["width"].int(),
                height: h["height"].int(),
                objects: h["objects"]
                    .list()
                    .iter()
                    .map(|o| Thing {
                        x: o["x"].int(),
                        y: o["y"].int(),
                        id: o["id"].text(),
                        name: o["name"].text(),
                        kind: o["kind"].text(),
                        ready: o["ready"].flag(),
                        minutes: o["minutes"].int(),
                        held: o["held"].as_str().map(str::to_string),
                        bait: o["bait"].flag(),
                    })
                    .collect(),
                dirt: h["dirt"]
                    .list()
                    .iter()
                    .map(|d| Dirt {
                        x: d["x"].int(),
                        y: d["y"].int(),
                        watered: d["watered"].flag(),
                        fertilizer: d["fertilizer"].text(),
                        crop: d["crop"].dict().map(|_| {
                            let c = &d["crop"];
                            Crop {
                                seed: c["seed"].text(),
                                harvest: c["harvest"].text(),
                                phase: c["phase"].int(),
                                phases: c["phases"].int(),
                                ready: c["ready"].flag(),
                                dead: c["dead"].flag(),
                                regrow: c["regrow"].int_or(-1),
                                scythe: c["scythe"].flag(),
                                trellis: c["trellis"].flag(),
                                days_left: c["days_left"].int(),
                            }
                        }),
                    })
                    .collect(),
                trees: h["trees"]
                    .list()
                    .iter()
                    .map(|t| TreeAt { x: t["x"].int(), y: t["y"].int(), kind: t["kind"].text(), stage: t["stage"].int(), fruit: t["fruit"].int(), tapped: t["tapped"].flag(), species: t["species"].text() })
                    .collect(),
                grass: pos_list(&h["grass"]),
                clumps: h["clumps"]
                    .list()
                    .iter()
                    .map(|c| Clump { x: c["x"].int(), y: c["y"].int(), w: c["w"].int_or(2), h: c["h"].int_or(2), kind: c["kind"].text() })
                    .collect(),
                npcs: h["npcs"]
                    .list()
                    .iter()
                    .map(|n| Being { name: n["name"].text(), x: n["x"].int(), y: n["y"].int(), health: 0, villager: n["villager"].flag() })
                    .collect(),
                monsters: h["monsters"]
                    .list()
                    .iter()
                    .map(|n| Being { name: n["name"].text(), x: n["x"].int(), y: n["y"].int(), health: n["health"].int(), villager: false })
                    .collect(),
                animals: h["animals"]
                    .list()
                    .iter()
                    .map(|a| Animal { name: a["name"].text(), x: a["x"].int(), y: a["y"].int(), kind: a["type"].text(), petted: a["petted"].flag(), produce: a["produce"].flag() })
                    .collect(),
                debris: h["debris"].list().iter().map(|d| (d["x"].int(), d["y"].int(), d["id"].text())).collect(),
                ladders: pos_list(&h["ladders"]),
                shafts: pos_list(&h["shafts"]),
                spots: h["spots"].list().iter().map(|s| Spot { x: s["x"].int(), y: s["y"].int(), kind: s["kind"].text() }).collect(),
                bushes: h["bushes"].list().iter().map(|b| (b["x"].int(), b["y"].int())).collect(),
                bin: match h["bin"].list() {
                    [x, y, ..] => Some((x.int(), y.int())),
                    _ => None,
                },
            },
        }
    }

    /// This world as it would be with the chest's things in hand too (to see what could be made or given).
    pub fn with_stored(&self, storage: Option<&Storage>) -> World {
        let mut all = self.clone();
        if let Some(s) = storage {
            all.inventory.extend(s.items.iter().cloned().map(Some));
        }
        all
    }

    /// The items carried (empty slots left out).
    pub fn items(&self) -> impl Iterator<Item = &Item> {
        self.inventory.iter().flatten()
    }

    /// How many of this item (qualified or bare id) are carried, at any quality.
    pub fn count(&self, id: &str) -> i64 {
        self.items().filter(|i| i.is(id)).map(|i| i.stack).sum()
    }

    /// How many of this item are carried at this quality or better.
    pub fn count_quality(&self, id: &str, quality: i64) -> i64 {
        self.items().filter(|i| i.is(id) && i.quality >= quality).map(|i| i.stack).sum()
    }

    /// The first slot holding this item.
    pub fn slot_of(&self, id: &str) -> Option<i64> {
        self.items().find(|i| i.is(id)).map(|i| i.slot)
    }

    /// The slot of a tool, by the game's tool class name ("Hoe", "WateringCan", "Pickaxe", "Axe", "FishingRod", "MeleeWeapon").
    pub fn tool(&self, tool: Tool) -> Option<&Item> {
        self.items().filter(|i| i.tool == Some(tool)).max_by_key(|i| i.level)
    }

    pub fn free_slots(&self) -> i64 {
        (self.player.backpack - self.items().count() as i64).max(0)
    }

    /// The best melee weapon carried.
    pub fn weapon(&self) -> Option<&Item> {
        self.items().filter(|i| i.tool == Some(Tool::Weapon) && !i.name.contains("Scythe")).max_by_key(|i| (i.damage, i.level, i.price))
    }

    /// The best food carried that is safe to eat: (slot, energy it gives).
    /// What to eat when hurt: the most filling of the cheap food (a nibble of something worthless heals next to
    /// nothing and takes as long), else whatever there is.
    pub fn food(&self) -> Option<&Item> {
        let edible = || self.items().filter(|i| i.edibility > 0 && i.kind == ItemKind::Object);
        edible().filter(|i| i.price <= MEAL_PRICE).max_by_key(|i| (i.edibility, -i.price)).or_else(|| edible().min_by_key(|i| i.price))
    }

    /// Nothing is in the way of the bot acting: no menu, event or tool swing, and the player can move.
    pub fn free(&self) -> bool {
        self.ready && self.menu.is_none() && self.event.is_none() && self.player.can_move && !self.player.using_tool
    }
}

#[cfg(test)]
mod tests {
    #[test]
    fn two_chests_are_one_store() {
        let v = serde_json::json!({"chests": [
            {"location": "Farm", "x": 1, "y": 1, "items": [{"id": "(O)388", "type": "object", "stack": 5}]},
            {"location": "FarmHouse", "x": 9, "y": 9, "items": [{"id": "(O)1", "type": "object", "stack": 1}]},
            {"location": "Farm", "x": 3, "y": 1, "items": []},
            {"location": "Farm", "x": 5, "y": 1, "items": [{"id": "(O)390", "type": "object", "stack": 2}]}
        ]});
        let s = super::Storage::parse(&v).unwrap();
        assert_eq!((s.items.len(), s.chests.len()), (2, 3));
        assert_eq!(s.home_of("(O)390"), (5, 1));
        assert_eq!(s.roomiest(), (3, 1));
        let w = super::World::parse(&serde_json::json!({"inventory": [
            {"slot": 0, "id": "(O)390", "type": "object", "stack": 1},
            {"slot": 1, "id": "(O)771", "type": "object", "stack": 1}
        ]}));
        assert_eq!(s.put_away(&w, &[0, 1]), vec![((5, 1), vec![0]), ((3, 1), vec![1])], "stone with the stone");
    }

    use super::*;
    use serde_json::json;

    #[test]
    fn hours_and_minutes() {
        assert_eq!(minutes_of(600), 0);
        assert_eq!(minutes_of(1350), 470);
        assert_eq!(minutes_of(2600), 1200);
        assert_eq!(time_of(470), 1350);
        let c = Clock { time: 2400, day: 9, ..Clock::default() };
        assert_eq!(c.minutes_left(), 120);
        assert_eq!(c.weekday(), 2);
        assert_eq!(c.days_left(), 19);
        assert_eq!(c.to_string(), "Y1 spring 9 00:00");
    }

    #[test]
    fn parses_a_state() {
        let w = World::parse(&json!({
            "tick": 5, "ready": true,
            "time": {"time": 630, "day": 3, "season": "summer", "year": 2, "weather": "rain"},
            "player": {"name": "Bot", "location": "Farm", "x": 64, "y": 15, "stamina": 200, "max_stamina": 270, "money": 1234,
                       "can_move": true, "skills": {"farming": 4, "fishing": 2, "luck": 1}, "flags": ["rusty_key"]},
            "inventory": [{"slot": 0, "id": "(T)Hoe", "name": "Hoe", "type": "tool", "tool": "Hoe", "stack": 1},
                          null,
                          {"slot": 2, "id": "(O)472", "name": "Parsnip Seeds", "type": "object", "stack": 15, "category": -74}],
            "here": {"name": "Farm", "farm": true, "outdoors": true, "bin": [71, 14],
                     "dirt": [{"x": 60, "y": 20, "watered": false, "crop": {"seed": "(O)472", "harvest": "24", "ready": true}}],
                     "ladders": [[3, 4]]}
        }));
        assert!(w.ready && w.free());
        assert_eq!(w.clock.season, Season::Summer);
        assert!(w.clock.weather.wet());
        assert_eq!(w.player.pos(), (64, 15));
        assert!(w.player.has("rusty_key"));
        assert_eq!(w.player.skills.farmer_level(), 3);
        assert_eq!(w.count("472"), 15);
        assert_eq!(w.slot_of("(O)472"), Some(2));
        assert_eq!(w.tool(Tool::Hoe).map(|t| t.slot), Some(0));
        assert_eq!(w.here.bin, Some((71, 14)));
        assert!(w.here.dirt_at(60, 20).unwrap().crop.as_ref().unwrap().ready);
        assert_eq!(w.here.ladders, vec![(3, 4)]);
    }
}
