//! What the bot knows of the game at one moment: `/state` read into types. Everything here is a snapshot; the bot reads
//! a fresh one before every decision. The types derive serde's `Deserialize` leniently (see `base::lenient`): a field
//! the bridge leaves out, or sends in another type, reads as its default.

mod arcade;
pub mod item;
pub mod map;
pub mod npcs;
mod place;
mod storage;
mod time;
pub mod watch;

use serde::{Deserialize, Deserializer, Serialize};
use serde_json::Value;

use crate::base::{lenient, JsonExt};
pub use arcade::{ArcadeSave, Minigame};
pub use item::{Item, ItemKind, Tool};
pub use map::{Grid, Tile};
pub use npcs::Npcs;
pub use place::*;
pub use storage::Storage;
pub use time::*;
pub use watch::Watch;

/// A tile position.
pub type Pos = (i64, i64);

/// Food worth no more than this is a meal rather than a thing to sell.
pub const MEAL_PRICE: i64 = 150;
/// ... and for a farm with this much gold, any dish is: its dives ended on floor 141 "hurt, with nothing to eat",
/// four million in the purse and a pizza worth three hundred too dear to bite into.
pub const RICH_MEALS: i64 = 200_000;
/// What a meal may be worth once the farm has [`RICH_MEALS`] gold.
pub const RICH_MEAL_PRICE: i64 = 1500;

/// What a meal may be worth, by the gold at hand.
pub fn meal_price(money: i64) -> i64 {
    if money >= RICH_MEALS {
        RICH_MEAL_PRICE
    } else {
        MEAL_PRICE
    }
}

/// The farmer's skill levels (0 to 10 each).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct Skills {
    /// farming
    #[serde(deserialize_with = "lenient::int")]
    pub farming: i64,
    /// fishing
    #[serde(deserialize_with = "lenient::int")]
    pub fishing: i64,
    /// foraging
    #[serde(deserialize_with = "lenient::int")]
    pub foraging: i64,
    /// mining
    #[serde(deserialize_with = "lenient::int")]
    pub mining: i64,
    /// combat
    #[serde(deserialize_with = "lenient::int")]
    pub combat: i64,
    /// luck (a skill the game keeps but never raises)
    #[serde(deserialize_with = "lenient::int")]
    pub luck: i64,
}

impl Skills {
    /// The five skills that are raised, by the game's names.
    pub const NAMES: [&'static str; 5] = ["farming", "fishing", "foraging", "mining", "combat"];

    /// A skill's level by its name (0 for a name it does not know).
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

/// The farmer: where they stand, how they are, what they wear and what they have earned.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Player {
    /// the farmer's name
    #[serde(deserialize_with = "lenient::text")]
    pub name: String,
    /// the location the farmer is in, by the game's name for it (`Farm`, `Town`, `UndergroundMine77` ...)
    #[serde(deserialize_with = "lenient::text")]
    pub location: String,
    /// the column of the tile the farmer stands on
    #[serde(deserialize_with = "lenient::int")]
    pub x: i64,
    /// the row of the tile the farmer stands on
    #[serde(deserialize_with = "lenient::int")]
    pub y: i64,
    /// 0 up, 1 right, 2 down, 3 left
    #[serde(default = "lenient::n::<2>", deserialize_with = "lenient::int")]
    pub facing: i64,
    /// the energy left
    #[serde(deserialize_with = "lenient::float")]
    pub stamina: f64,
    /// the energy when rested
    #[serde(default = "lenient::f::<270>", deserialize_with = "lenient::float")]
    pub max_stamina: f64,
    /// the health left
    #[serde(deserialize_with = "lenient::int")]
    pub health: i64,
    /// the health when whole
    #[serde(default = "lenient::n::<100>", deserialize_with = "lenient::int")]
    pub max_health: i64,
    /// the gold that may be spent: `purse`, less what is held back for a purpose
    #[serde(deserialize_with = "lenient::int")]
    pub money: i64,
    /// all the gold carried (as `money` is read from the bridge; holding some back lowers only `money`)
    #[serde(skip_deserializing)]
    pub purse: i64,
    /// the selected inventory slot
    #[serde(deserialize_with = "lenient::int")]
    pub slot: i64,
    /// the farmer may walk (no menu, event or animation holds them)
    #[serde(deserialize_with = "lenient::flag")]
    pub can_move: bool,
    /// a tool is being swung
    #[serde(deserialize_with = "lenient::flag")]
    pub using_tool: bool,
    /// a meal under way (a few seconds, with no moving)
    #[serde(deserialize_with = "lenient::flag")]
    pub eating: bool,
    /// walking a path the bridge was given
    #[serde(deserialize_with = "lenient::flag")]
    pub walking: bool,
    /// on a horse
    #[serde(deserialize_with = "lenient::flag")]
    pub riding: bool,
    /// what the boots worn are worth (-1: none on; the most there is when the bridge does not say)
    #[serde(default = "unworn", deserialize_with = "lenient::int")]
    pub worn: i64,
    /// the rings on the left and right hand (qualified ids, "" for none)
    #[serde(deserialize_with = "lenient::strings")]
    pub rings: Vec<String>,
    /// the hat worn (a qualified id, "" for none)
    #[serde(deserialize_with = "lenient::text")]
    pub hat: String,
    /// the trinket worn (a qualified id, "" for none)
    #[serde(deserialize_with = "lenient::text")]
    pub trinket: String,
    /// a trinket can be worn at all (combat mastery's slot)
    #[serde(deserialize_with = "lenient::flag")]
    pub trinket_slot: bool,
    /// where the horse is: (location, tile, named)
    #[serde(deserialize_with = "horse")]
    pub horse: Option<(String, Pos, bool)>,
    /// the buffs on: "food", "drink" ...
    #[serde(deserialize_with = "lenient::strings")]
    pub buffs: Vec<String>,
    /// the speed the buffs add
    #[serde(deserialize_with = "lenient::float")]
    pub buff_speed: f64,
    /// the skills' levels
    #[serde(deserialize_with = "lenient::nested")]
    pub skills: Skills,
    /// 0 the cabin, 1 kitchen, 2 nursery, 3 cellar
    #[serde(deserialize_with = "lenient::int")]
    pub house: i64,
    /// the slots of the backpack (12, 24 or 36)
    #[serde(default = "lenient::n::<12>", deserialize_with = "lenient::int")]
    pub backpack: i64,
    /// the deepest floor of the Mines reached
    #[serde(deserialize_with = "lenient::int")]
    pub deepest_mine: i64,
    /// the deepest floor of the Skull Cavern reached
    #[serde(deserialize_with = "lenient::int")]
    pub deepest_skull: i64,
    /// the tool Clint has and the days until it is ready
    #[serde(deserialize_with = "upgrading")]
    pub upgrading: Option<(String, i64)>,
    /// days until Robin's work on the farmhouse is done (0: none under way)
    #[serde(deserialize_with = "lenient::int")]
    pub house_upgrade_days: i64,
    /// flags the planner asks about: mail received, keys and wallet items (`rusty_key`, `skull_key`, `can_read_junimo`)
    #[serde(deserialize_with = "lenient::strings")]
    pub flags: Vec<String>,
}

/// What boots are worth when the bridge does not say (as if the best were worn: none are bought for nothing).
fn unworn() -> i64 {
    i64::MAX
}

/// Where the horse stands, as the bridge sends it.
#[derive(Default, Deserialize)]
#[serde(default)]
struct Horse {
    /// the location it is in
    #[serde(deserialize_with = "lenient::text")]
    location: String,
    /// its tile's column
    #[serde(deserialize_with = "lenient::int")]
    x: i64,
    /// its tile's row
    #[serde(deserialize_with = "lenient::int")]
    y: i64,
    /// it has been given a name (a horse not named yet asks for one when mounted)
    #[serde(deserialize_with = "lenient::flag")]
    named: bool,
}

/// The horse, if there is one: (location, tile, named).
fn horse<'de, D: Deserializer<'de>>(d: D) -> Result<Option<(String, Pos, bool)>, D::Error> {
    Ok(lenient::opt::<D, Horse>(d)?.map(|h| (h.location, (h.x, h.y), h.named)))
}

/// A tool at Clint's, as the bridge sends it.
#[derive(Default, Deserialize)]
#[serde(default)]
struct Upgrade {
    /// the tool's name (none: no tool is there)
    #[serde(deserialize_with = "lenient::string_opt")]
    tool: Option<String>,
    /// days until it is ready
    #[serde(deserialize_with = "lenient::int")]
    days: i64,
}

/// The tool Clint is upgrading and the days until it is ready, if any.
fn upgrading<'de, D: Deserializer<'de>>(d: D) -> Result<Option<(String, i64)>, D::Error> {
    Ok(lenient::opt::<D, Upgrade>(d)?.and_then(|u| u.tool.map(|t| (t, u.days))))
}

impl Player {
    /// The tile the farmer stands on.
    pub fn pos(&self) -> Pos {
        (self.x, self.y)
    }

    /// Does the farmer have this flag (mail, a key, a wallet item)?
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
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Response {
    /// what the game calls the answer (sent back to choose it)
    #[serde(deserialize_with = "lenient::text")]
    pub key: String,
    /// the answer's words on screen
    #[serde(deserialize_with = "lenient::text")]
    pub text: String,
}

/// The menu on screen (dialogue, letter, shop, level-up, end-of-day shipping ...), with what the bridge tells of the
/// kinds of menu the bot works (a shop's stock, a chest's items, a level-up's professions ...).
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(from = "Value")]
pub struct Menu {
    /// the menu's class name: DialogueBox, LetterViewerMenu, ShopMenu, LevelUpMenu, ShippingMenu, ItemGrabMenu ...
    pub kind: String,
    /// the words on it (a dialogue's, a letter's)
    pub text: String,
    /// the answers a question offers
    pub responses: Vec<Response>,
    /// the question a question dialogue asks
    pub question: String,
    /// a dialogue box still opening (its words not all shown yet)
    pub opening: bool,
    /// a shop's stock
    pub stock: Vec<StockEntry>,
    /// a chest's or a catch's items, slot by slot (`None`: an empty slot)
    pub items: Vec<Option<Item>>,
    /// the professions a level-up offers, by the game's numbers
    pub professions: Vec<i64>,
    /// the museum's donation menu or the prize machine is busy (an animation under way)
    pub busy: bool,
    /// the museum's donation menu: how many of a thing are held on the cursor
    pub held: i64,
    /// the prize machine's tickets left
    pub tickets: i64,
    /// everything the bridge sent about it (for the log)
    pub raw: Value,
}

/// A menu as the bridge sends it (the fields a kind of menu does not have are left out).
#[derive(Default, Deserialize)]
#[serde(default)]
struct RawMenu {
    /// the menu's class name
    #[serde(rename = "type", deserialize_with = "lenient::text")]
    kind: String,
    /// the words on it
    #[serde(deserialize_with = "lenient::text")]
    text: String,
    /// the answers a question offers
    #[serde(deserialize_with = "lenient::list")]
    responses: Vec<Response>,
    /// the question asked
    #[serde(deserialize_with = "lenient::string")]
    question: String,
    /// still opening
    #[serde(deserialize_with = "lenient::flag")]
    opening: bool,
    /// a shop's stock
    #[serde(deserialize_with = "lenient::list")]
    stock: Vec<StockEntry>,
    /// a chest's items
    #[serde(deserialize_with = "item::slots")]
    items: Vec<Option<Item>>,
    /// the professions offered
    #[serde(deserialize_with = "professions")]
    professions: Vec<i64>,
    /// busy with an animation
    #[serde(deserialize_with = "lenient::flag")]
    busy: bool,
    /// held on the cursor
    #[serde(deserialize_with = "lenient::int")]
    held: i64,
    /// the prize machine's tickets
    #[serde(deserialize_with = "lenient::int")]
    tickets: i64,
}

/// The numbers of a list, as [`JsonExt::int`] reads each.
fn professions<'de, D: Deserializer<'de>>(d: D) -> Result<Vec<i64>, D::Error> {
    Ok(Value::deserialize(d)?.list().iter().map(JsonExt::int).collect())
}

impl From<Value> for Menu {
    fn from(raw: Value) -> Menu {
        let m: RawMenu = lenient::model(&raw);
        Menu {
            kind: m.kind,
            text: m.text,
            responses: m.responses,
            question: m.question,
            opening: m.opening,
            stock: m.stock,
            items: m.items,
            professions: m.professions,
            busy: m.busy,
            held: m.held,
            tickets: m.tickets,
            raw,
        }
    }
}

/// One thing a shop sells.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct StockEntry {
    /// its qualified id
    #[serde(deserialize_with = "lenient::text")]
    pub id: String,
    /// its internal name
    #[serde(deserialize_with = "lenient::string")]
    pub name: String,
    /// the name shown (a recipe's: "... Recipe")
    #[serde(deserialize_with = "lenient::string")]
    pub display: String,
    /// its price in gold
    #[serde(deserialize_with = "lenient::int")]
    pub price: i64,
    /// how many the shop has (the most there is when it does not say: no limit)
    #[serde(default = "unlimited", deserialize_with = "lenient::int")]
    pub stock: i64,
    /// it is a recipe (the thing's recipe, not the thing)
    #[serde(deserialize_with = "lenient::flag")]
    pub recipe: bool,
    /// a recipe the farmer knows already
    #[serde(deserialize_with = "lenient::flag")]
    pub known: bool,
    /// what it is paid for with besides gold, a qualified id ("" for gold alone)
    #[serde(deserialize_with = "lenient::string")]
    pub trade: String,
    /// how many of `trade` it costs
    #[serde(deserialize_with = "lenient::int")]
    pub trade_count: i64,
}

impl Default for StockEntry {
    fn default() -> Self {
        StockEntry { id: String::new(), name: String::new(), display: String::new(), price: 0, stock: unlimited(), recipe: false, known: false, trade: String::new(), trade_count: 0 }
    }
}

/// A stock the shop does not count: no limit.
fn unlimited() -> i64 {
    i64::MAX
}

/// A festival under way: its booths and people, and the star tokens held (the Fair's).
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Fest {
    /// the festival's id (`festival_fall16` ...)
    #[serde(deserialize_with = "lenient::text")]
    pub id: String,
    /// the Fair's star tokens held
    #[serde(deserialize_with = "lenient::int")]
    pub tokens: i64,
    /// the grange displays have been judged
    #[serde(deserialize_with = "lenient::flag")]
    pub judged: bool,
    /// things set out in the farmer's display
    #[serde(deserialize_with = "lenient::int")]
    pub grange: i64,
    /// booths by kind (wheel, prizes, grange, tokens ...), with their tiles; a counter by what its tile says
    /// ("action OpenShop ...")
    #[serde(deserialize_with = "fest_spots")]
    pub spots: Vec<(String, Pos)>,
    /// the people at the festival, with their tiles
    #[serde(deserialize_with = "fest_actors")]
    pub actors: Vec<(String, Pos)>,
}

/// A booth or a counter at a festival, as the bridge sends it.
#[derive(Default, Deserialize)]
#[serde(default)]
struct FestSpot {
    /// the action its tile has, if any (a counter's `OpenShop ...`)
    action: Value,
    /// the booth's kind
    #[serde(deserialize_with = "lenient::text")]
    kind: String,
    /// its tile's column
    #[serde(deserialize_with = "lenient::int")]
    x: i64,
    /// its tile's row
    #[serde(deserialize_with = "lenient::int")]
    y: i64,
}

/// The festival's booths by kind (a counter told by what its tile says: "action OpenShop ..." rather than a booth's
/// kind).
fn fest_spots<'de, D: Deserializer<'de>>(d: D) -> Result<Vec<(String, Pos)>, D::Error> {
    let spots = lenient::list::<D, FestSpot>(d)?;
    Ok(spots.into_iter().map(|t| (if t.action.is_null() { t.kind } else { format!("action {}", t.action.s()) }, (t.x, t.y))).collect())
}

/// Someone at a festival, as the bridge sends them.
#[derive(Default, Deserialize)]
#[serde(default)]
struct Actor {
    /// their name
    #[serde(deserialize_with = "lenient::text")]
    name: String,
    /// their tile's column
    #[serde(deserialize_with = "lenient::int")]
    x: i64,
    /// their tile's row
    #[serde(deserialize_with = "lenient::int")]
    y: i64,
}

/// The people at the festival, with their tiles.
fn fest_actors<'de, D: Deserializer<'de>>(d: D) -> Result<Vec<(String, Pos)>, D::Error> {
    Ok(lenient::list::<D, Actor>(d)?.into_iter().map(|a| (a.name, (a.x, a.y))).collect())
}

/// A cutscene playing.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct EventInfo {
    /// the event's id
    #[serde(deserialize_with = "lenient::text")]
    pub id: String,
    /// it can be skipped
    #[serde(deserialize_with = "lenient::flag")]
    pub skippable: bool,
    /// skipped or finished, and fading out: it goes away by itself (skipping again would start the fade over)
    #[serde(deserialize_with = "lenient::flag")]
    pub ending: bool,
}

/// The fishing rod and the fishing minigame.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(from = "RawFishing")]
pub struct Fishing {
    /// "" (not fishing), timing (charging the cast), casting, waiting, nibble, reeling, minigame, caught, treasure
    pub phase: String,
    /// how far the cast being charged would go, 0..1
    pub power: f64,
    /// the minigame, while it is on
    pub bar: Option<Bar>,
    /// the fish on the line in the minigame (its bare id; empty when the bridge does not say)
    pub fish: String,
}

/// The rod and the minigame as the bridge sends them (the fish on the line is named inside the minigame's state).
#[derive(Default, Deserialize)]
#[serde(default)]
struct RawFishing {
    /// the rod's phase
    #[serde(deserialize_with = "lenient::text")]
    phase: String,
    /// the cast's power
    #[serde(deserialize_with = "lenient::float")]
    power: f64,
    /// the minigame, while it is on
    #[serde(deserialize_with = "lenient::opt")]
    bar: Option<RawBar>,
}

/// The minigame as the bridge sends it: its state, and the fish's qualified id.
#[derive(Deserialize)]
struct RawBar {
    /// the minigame's state
    #[serde(flatten)]
    bar: Bar,
    /// the fish on the line (a qualified id)
    #[serde(default, deserialize_with = "lenient::text")]
    fish_id: String,
}

impl From<RawFishing> for Fishing {
    fn from(raw: RawFishing) -> Fishing {
        let fish = raw.bar.as_ref().map(|b| item::bare(&b.fish_id).to_string()).unwrap_or_default();
        Fishing { phase: raw.phase, power: raw.power, bar: raw.bar.map(|b| b.bar), fish }
    }
}

/// The fishing minigame's state, in the game's own units (pixels on a 568-pixel track, 0 at the top).
#[derive(Clone, Copy, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Bar {
    /// the fish's position
    #[serde(deserialize_with = "lenient::float")]
    pub fish: f64,
    /// the fish's speed (positive: going down)
    #[serde(deserialize_with = "lenient::float")]
    pub fish_speed: f64,
    /// where the fish is heading
    #[serde(deserialize_with = "lenient::float")]
    pub fish_target: f64,
    /// the green bar's top
    #[serde(deserialize_with = "lenient::float")]
    pub bar: f64,
    /// the green bar's height
    #[serde(default = "lenient::f::<96>", deserialize_with = "lenient::float")]
    pub height: f64,
    /// the green bar's speed (positive: falling)
    #[serde(deserialize_with = "lenient::float")]
    pub speed: f64,
    /// 0..1, caught at 1, lost at 0
    #[serde(deserialize_with = "lenient::float")]
    pub progress: f64,
    /// the fish's difficulty (0..110)
    #[serde(deserialize_with = "lenient::float")]
    pub difficulty: f64,
    /// the fish is inside the green bar
    #[serde(deserialize_with = "lenient::flag")]
    pub in_bar: bool,
    /// 0 mixed, 1 dart, 2 smooth, 3 sinker, 4 floater
    #[serde(deserialize_with = "lenient::int")]
    pub motion: i64,
    /// a sinker's or floater's drift (px/frame, added to the fish's speed)
    #[serde(deserialize_with = "lenient::float")]
    pub sink: f64,
    /// a treasure chest shown on the track and not yet caught: where (0 or less: none)
    #[serde(deserialize_with = "lenient::float")]
    pub treasure: f64,
}

/// Everything the bot reads before a decision.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct World {
    /// the game's frame counter: stops when the game hangs
    #[serde(deserialize_with = "lenient::int")]
    pub tick: i64,
    /// a save is loaded and the player is in the world
    #[serde(deserialize_with = "lenient::flag")]
    pub ready: bool,
    /// on the title screen
    #[serde(deserialize_with = "lenient::flag")]
    pub title: bool,
    /// the save's own number: what the bot remembers about one farm is not true of another
    #[serde(deserialize_with = "lenient::text")]
    pub game_id: String,
    /// save folders the title screen offers
    #[serde(deserialize_with = "lenient::strings")]
    pub saves: Vec<String>,
    /// the date and time
    #[serde(rename = "time", deserialize_with = "lenient::nested")]
    pub clock: Clock,
    /// the farmer
    #[serde(deserialize_with = "lenient::nested")]
    pub player: Player,
    /// the backpack's slots, in order (`None`: an empty slot)
    #[serde(deserialize_with = "item::slots")]
    pub inventory: Vec<Option<Item>>,
    /// the menu on screen
    #[serde(deserialize_with = "lenient::opt")]
    pub menu: Option<Menu>,
    /// the bridge's two short lists, numbered: the game's red messages, and the clock's slow ten-minute steps
    #[serde(deserialize_with = "lenient::nested")]
    pub watch: Watch,
    /// the cutscene playing
    #[serde(deserialize_with = "lenient::opt")]
    pub event: Option<EventInfo>,
    /// the festival under way, with the farmer in it
    #[serde(deserialize_with = "lenient::opt")]
    pub festival: Option<Fest>,
    /// the rod and the fishing minigame
    #[serde(deserialize_with = "lenient::nested")]
    pub fishing: Fishing,
    /// the location the farmer is in, and what is in it
    #[serde(deserialize_with = "lenient::nested")]
    pub here: Place,
    /// an arcade game being played (the Prairie King: world, wave, lives, deaths, game over ...), as the bridge
    /// reports it; none when none is
    #[serde(deserialize_with = "lenient::opt")]
    pub minigame: Option<Minigame>,
    /// the arcade cabinet's saved game, if there is one
    #[serde(deserialize_with = "lenient::opt")]
    pub arcade_save: Option<ArcadeSave>,
}

impl World {
    /// The world as `/state` sends it (a part left out or of another shape reads as its default).
    pub fn parse(v: &Value) -> World {
        let mut world: World = lenient::model(v);
        world.player.purse = world.player.money;
        world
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

    /// The most of this item there is of any one quality (a machine that takes five takes them of one quality: four
    /// iridium purple mushrooms and a plain one are no five for a dehydrator).
    pub fn count_one_quality(&self, id: &str) -> i64 {
        (0..=4).map(|q| self.items().filter(|i| i.is(id) && i.quality == q).map(|i| i.stack).sum::<i64>()).max().unwrap_or(0)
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

    /// Empty slots in the backpack.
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

/// Is this place the farm or one of its own buildings (the bin and the chests a few steps off)? (A coop or a barn
/// counted as "away": room made there before a day in the desert was one slot, as if in town, and the stone for the
/// cavern's staircases found no room in the pack; the day's dive was skipped.)
pub fn at_home(location: &str) -> bool {
    matches!(location, "Farm" | "FarmHouse" | "Greenhouse" | "Cellar") || ["Coop", "Barn", "Shed", "Big Shed", "Slime Hutch"].iter().any(|b| location.starts_with(b))
}

#[cfg(test)]
mod tests {
    #[test]
    fn the_tilled_ground_comes_as_its_changes() {
        World::parse(&json!({"here": {"dirt_v": 20, "dirt": [{"x": 3, "y": 4}, {"x": 5, "y": 6}]}}));
        // one tile watered, one no longer tilled, one new: against the stamp held
        let patched = World::parse(&json!({"here": {"dirt_v": 21, "dirt_base": 20, "dirt_delta": [{"x": 3, "y": 4, "watered": true}, {"x": 7, "y": 8}], "dirt_gone": [[5, 6]]}}));
        let tiles: Vec<(i64, i64, bool)> = patched.here.dirt.iter().map(|d| (d.x, d.y, d.watered)).collect();
        assert_eq!(tiles, vec![(3, 4, true), (7, 8, false)]);
        assert_eq!(held().1, 21);
        // changes against another stamp are not applied: the list held stands
        let stale = World::parse(&json!({"here": {"dirt_v": 30, "dirt_base": 99, "dirt_delta": [{"x": 9, "y": 9}], "dirt_gone": []}}));
        assert_eq!(stale.here.dirt.len(), 2);
    }

    #[test]
    fn a_list_left_out_is_the_one_held() {
        let full = World::parse(&json!({"here": {"objects_v": 7, "objects": [{"x": 1, "y": 2, "name": "Chest", "kind": "chest"}], "dirt_v": 9, "dirt": [{"x": 3, "y": 4, "watered": true}]}}));
        assert_eq!(held(), (7, 9));
        // the bridge leaves out the lists whose stamps it was told: they are the ones held
        let lean = World::parse(&json!({"here": {"objects_v": 7, "dirt_v": 9}}));
        assert_eq!((lean.here.objects.len(), lean.here.dirt.len()), (1, 1));
        assert_eq!((&lean.here.objects, &lean.here.dirt), (&full.here.objects, &full.here.dirt));
        // a list that changed comes whole under a new stamp, and is the one held from then on
        let moved = World::parse(&json!({"here": {"objects_v": 8, "objects": [], "dirt_v": 9}}));
        assert!(moved.here.objects.is_empty() && moved.here.dirt.len() == 1);
        assert_eq!(held(), (8, 9));
        // a state with no stamps (an older bridge's, a test's) is read as it stands and replaces nothing held
        let plain = World::parse(&json!({"here": {}}));
        assert!(plain.here.objects.is_empty() && plain.here.dirt.is_empty());
        assert_eq!(held(), (8, 9));
    }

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
