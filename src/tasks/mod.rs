//! Tasks: one thing the bot is doing (walk somewhere, do the farm chores, fish until noon, give gifts). The bot reads
//! the game, asks the current task for its next step, carries it out, and repeats. A task never blocks: each `step` sees
//! a fresh snapshot of the game and answers with one [`Step`].

pub mod errands;
pub mod farm;
pub mod fest;
pub mod fish;
pub mod fishing_bar;
pub mod forage;
pub mod goto;
pub mod home;
pub mod isle;
pub mod menus;
pub mod mine;
pub mod plot;
pub mod quest;
pub mod town;
pub mod works;

pub use errands::{bus, crabpot, craft, donate, livestock, shop, social, tapper, upkeep};

use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::rc::Rc;

use serde_json::{json, Value};

use crate::base;
use crate::client::{Action, Game, GameUnavailable};
use crate::data::perfection::Progress;
use crate::data::GameData;
use crate::learn::Knobs;
use crate::nav::travel::{Fields, Goal, Travel, Way};
use crate::nav::{Areas, Link, WorldGraph};
use crate::world::{Grid, Pos, World};

pub use goto::{GoTo, Target};

/// What a task wants done next.
#[derive(Clone, Debug, PartialEq)]
pub enum Step {
    /// Send this action, then look again.
    Act(Action),
    /// Nothing to send now; look again after this many seconds.
    Wait(f64),
    /// The task is finished.
    Done,
    /// The task cannot be finished (now); the reason goes to the log.
    Fail(String),
}

impl Step {
    /// An action to send: its name and parameters.
    pub fn act(name: &str, params: Value) -> Step {
        Step::Act(Action::new(name, params))
    }
}

/// One thing the bot is doing.
pub trait Task {
    /// For the log: "farm chores", "fish at Beach until 17:00".
    fn name(&self) -> String;
    /// The next step, given what the bot sees now.
    fn step(&mut self, ctx: &mut Ctx) -> Step;
    /// The game time (hhmm) to give up by, done or not.
    fn deadline(&self) -> Option<i64> {
        None
    }
    /// Never possible on this day (the shop it needs does not open): not worth planning.
    fn shut_today(&self, _clock: &crate::world::Clock) -> bool {
        false
    }
    /// The game time (hhmm) it cannot start before (a shop's opening); the bot does something else until then.
    fn not_before(&self) -> Option<i64> {
        None
    }
    /// For an activity block: how much it got done (items picked, stones broken, casts, floors, visits). A block
    /// that got nothing done is not tried again that day.
    fn achieved(&self) -> Option<i64> {
        None
    }

    /// Drop what was taken up on the way (a word with a passer-by, a thing picked up), keeping the errand itself:
    /// whether there was such a thing to drop.
    fn drop_aside(&mut self) -> bool {
        false
    }

    /// Give up the one thing in hand of several (a round of visits: the villager behind a locked door) and go on
    /// with the rest: whether there was such a thing.
    fn skip_one(&mut self) -> bool {
        false
    }
    /// Is this task the one working the fishing rod?
    fn fishes(&self) -> bool {
        false
    }
    /// Does this task stand in one place on purpose (a line in the water, a bus waited for, a door about to open)?
    /// One that does not, and has the farmer on one tile for more than a second with nothing done, is stuck.
    fn stands_by(&self) -> bool {
        false
    }
    /// The location the task is mainly done in (a shop, the farm), for ordering errands by the walking between them;
    /// `None`: anywhere.
    fn place(&self) -> Option<String> {
        None
    }
    /// The tile in [`place`](Self::place) it is done at, when that is one spot out of doors (a notice board): two
    /// errands in the same town are then priced by the walk between them, not as next to each other.
    fn spot(&self) -> Option<Pos> {
        None
    }
    /// The game time (hhmm) it should be started by, to be done in time: errands near it go first. (The deadline, unless
    /// the task says otherwise: a day out starts early but is never cut off.)
    fn start_by(&self) -> Option<i64> {
        self.deadline()
    }
    /// Does it depend on the errands queued before it (a dish waiting for the trip that buys its flour)? Then it is
    /// not moved ahead of them.
    fn keeps_order(&self) -> bool {
        false
    }
    /// The day's one great errand: before all else, the farm's own round included.
    fn foremost(&self) -> bool {
        false
    }
    /// A chance to handle a menu the task opened (a shop, a bundle note); `None` leaves it to the usual handling.
    /// One of the journal's errands: these go ahead of the day's other errands.
    fn for_quest(&self) -> bool {
        false
    }

    /// What to do about the menu on screen (`None`: the bot's usual handling of it).
    fn on_menu(&mut self, _ctx: &mut Ctx) -> Option<Step> {
        None
    }

    /// Has it turned out to have nothing to do (seeds to buy for a plot the chores found full)? Then it no longer
    /// holds the day's blocks to its shop's hours.
    fn pointless(&self, _ctx: &mut Ctx) -> bool {
        false
    }

    /// What it will fetch from the chest on its way (bare id or negative category, how many): a farmer standing by
    /// the chest with errands waiting takes it all along at once.
    fn wants(&self) -> Vec<(String, i64)> {
        Vec::new()
    }
}

/// Grids and the world graph, fetched when first needed and again after the bot changes a location.
#[derive(Default)]
pub struct Maps {
    /// each location's grid, by name, as last fetched
    grids: HashMap<String, Rc<Grid>>,
    /// locations whose grid is to be fetched again (the bot changed something there)
    stale: HashSet<String>,
    /// each grid's connected areas, worked out when first needed
    areas: HashMap<String, Rc<Areas>>,
    /// the world graph, once fetched
    graph: Option<Rc<WorldGraph>>,
    /// doors that would not open today: (location, tile)
    shut: HashMap<(String, Pos), i64>,
    /// places a villager could not be got to today (a bedroom kept from strangers)
    barred: HashSet<String>,
    /// tiles a walk keeps out of today: a door into a private room the farmer is turned away from (its notice comes
    /// back at every step onto it)
    avoid: HashSet<(String, Pos)>,
    /// where each villager is: (when it was asked, the answer)
    npcs: Option<(f64, Rc<crate::world::Npcs>)>,
    /// step fields of the places walks go to, for true walking costs
    fields: Fields,
    /// locations whose tiles the game would not give today (walks through them are priced by straight lines)
    no_map: HashSet<String>,
    /// friendship points by villager: a private room's door ("Door Sebastian") opens to a friend of two hearts
    friends: HashMap<String, i64>,
    /// a walk may go onto a festival's ground (the errand in hand is the festival itself)
    pub to_festival: bool,
    /// the stop a minecart just clicked is to be asked for, and when it was clicked
    pub cart: Option<(String, f64)>,
}

/// Seconds a minecart's question is waited for after the click on the cart.
const CART_SECONDS: f64 = 8.0;

/// Game minutes a door that stayed shut is left out of routes.
pub const SHUT_MINUTES: i64 = 60;

/// Friendship points from which a villager's room door lets the farmer in (two hearts).
pub const ROOM_FRIENDS: i64 = 500;

impl Maps {
    /// The answer to a minecart's "where to?", when the walk in hand has just clicked one: the stop it is going to.
    pub fn cart_answer(&mut self, world: &World) -> Option<Step> {
        let (stop, at) = self.cart.clone()?;
        if base::clock() - at > CART_SECONDS {
            self.cart = None;
            return None;
        }
        let menu = world.menu.as_ref().filter(|m| m.kind == "DialogueBox")?;
        let Some(key) = menu.responses.iter().find(|r| r.key == stop).map(|r| r.key.clone()) else {
            // (said, to be fixed: the Mines' cart asked "Choose destination:" three times over)
            if !menu.responses.is_empty() {
                crate::log_warning!(
                    crate::logging::Logger::new("sdvbot.goto"),
                    "the cart's question has no answer {stop:?} among {:?}",
                    menu.responses.iter().map(|r| r.key.as_str()).collect::<Vec<_>>()
                );
            }
            return None;
        };
        self.cart = None;
        Some(Step::act("answer", json!({ "key": key })))
    }

    /// A location's grid: the one held, or fetched from the game when there is none or it is stale.
    pub fn grid(&mut self, game: &mut dyn Game, name: &str) -> Result<Rc<Grid>, GameUnavailable> {
        if self.stale.remove(name) || !self.grids.contains_key(name) {
            let v = game.map(name)?;
            if crate::client::failed(&v) {
                return Err(GameUnavailable(format!("no map of {name}: {}", crate::client::refusal(&v))));
            }
            let mut grid = Grid::parse(&v);
            // a private room's door is walked through by a friend of its owners, a plain door by anyone
            let doors: Vec<(i64, i64)> = grid
                .actions
                .iter()
                // (a plain "Door", no names on it, opens for anyone: the hallway behind Pierre's shop)
                .filter(|(_, _, a)| a == "Door" || a.strip_prefix("Door ").is_some_and(|names| names.split_whitespace().any(|n| self.friends.get(n).is_some_and(|p| *p >= ROOM_FRIENDS))))
                .map(|(x, y, _)| (*x, *y))
                .collect();
            for (x, y) in doors {
                grid.set(x, y, crate::world::map::Tile::Walkable);
            }
            self.grids.insert(name.to_string(), Rc::new(grid));
            self.areas.remove(name);
        }
        Ok(self.grids[name].clone())
    }

    /// The connected areas of every location whose grid has been read (the rest are not known yet).
    pub fn known_areas(&mut self) -> HashMap<String, Rc<Areas>> {
        for (name, grid) in &self.grids {
            if !self.areas.contains_key(name) {
                self.areas.insert(name.clone(), Rc::new(Areas::new(grid)));
            }
        }
        self.areas.clone()
    }

    /// The location changed (a tool was used, something was placed): read its tiles again when next asked.
    pub fn touch(&mut self, name: &str) {
        self.stale.insert(name.to_string());
    }

    /// The cheapest way, in the steps the tiles really take, from `start` (at `pos`) to `goal` at `time`, by exits
    /// `allowed` now. `None`: no way.
    pub fn way(&mut self, game: &mut dyn Game, start: &str, pos: Pos, goal: &Goal, time: i64, allowed: &dyn Fn(&Link) -> bool) -> Result<Option<Way>, GameUnavailable> {
        let graph = self.graph(game)?;
        let mut fields = std::mem::take(&mut self.fields);
        let way = {
            let mut grids = |name: &str| -> Option<Rc<Grid>> {
                // (nor a floor of the volcano: each is laid out anew when it is walked into, and a map read from afar is
                // of a floor that will never be. Kept, it sent the climb looking for a way up that was not there)
                if self.no_map.contains(name) || name.starts_with("UndergroundMine") || (name.starts_with("VolcanoDungeon") && name != "VolcanoDungeon0") {
                    return None;
                }
                match self.grid(game, name) {
                    Ok(g) => Some(g),
                    Err(_) => {
                        self.no_map.insert(name.to_string());
                        None
                    }
                }
            };
            Travel { graph: &graph, grids: &mut grids, fields: &mut fields, allowed }.way(start, pos, goal, time)
        };
        self.fields = fields;
        Ok(way)
    }

    /// Friendship points by villager, for the doors of their rooms.
    pub fn set_friends(&mut self, friends: HashMap<String, i64>) {
        // (a room's door opened by a friendship made today: the maps drawn with it shut are drawn again)
        let opened = friends.iter().any(|(name, points)| *points >= ROOM_FRIENDS && self.friends.get(name).is_some_and(|old| *old < ROOM_FRIENDS));
        self.friends = friends;
        if opened {
            self.stale.extend(self.grids.keys().cloned());
        }
    }

    /// Forget every grid (a new day: crops grew, debris spawned, shops open again).
    pub fn forget(&mut self) {
        self.no_map.clear();
        self.stale.extend(self.grids.keys().cloned());
        self.npcs = None;
        // (a building finished overnight adds its door)
        self.graph = None;
        self.shut.clear();
        self.barred.clear();
        self.avoid.clear();
    }

    /// A villager could not be got to in this location today: it is left out for the rest of the day.
    pub fn bar(&mut self, location: &str) {
        self.barred.insert(location.to_string());
    }

    /// A tile walks keep out of for the rest of the day.
    pub fn avoid_tile(&mut self, location: &str, at: Pos) {
        self.avoid.insert((location.to_string(), at));
    }

    /// Give up what a location's walks learned to keep out of: so many tiles that no way is left.
    pub fn forget_avoided(&mut self, location: &str) {
        self.avoid.retain(|(l, _)| l != location);
    }

    /// The tiles of a location that walks keep out of today.
    pub fn avoided(&self, location: &str) -> HashSet<Pos> {
        self.avoid.iter().filter(|(l, _)| l == location).map(|(_, p)| *p).collect()
    }

    /// Is this location left out today (see `bar`)?
    pub fn barred(&self, location: &str) -> bool {
        self.barred.contains(location)
    }

    /// The door at `at` stayed shut (a closing day, a locked house, an animal in the doorway): routes go without it
    /// for a while: it is tried again `SHUT_MINUTES` later (`time` is the game's hhmm).
    pub fn shut_door(&mut self, location: &str, at: Pos, time: i64) {
        self.shut.insert((location.to_string(), at), crate::world::minutes_of(time));
    }

    /// The doors shut lately, at game time `time` (hhmm).
    pub fn shut_doors(&self, time: i64) -> HashSet<(String, Pos)> {
        let now = crate::world::minutes_of(time);
        self.shut.iter().filter(|(_, at)| now - **at < SHUT_MINUTES).map(|(k, _)| k.clone()).collect()
    }

    /// The world graph (fetched from the game the first time).
    pub fn graph(&mut self, game: &mut dyn Game) -> Result<Rc<WorldGraph>, GameUnavailable> {
        if let Some(graph) = &self.graph {
            return Ok(graph.clone());
        }
        let graph = Rc::new(WorldGraph::parse(&game.graph()?));
        self.graph = Some(graph.clone());
        Ok(graph)
    }

    /// Every villager's whereabouts, at most `max_age` seconds old.
    pub fn npcs(&mut self, game: &mut dyn Game, max_age: f64) -> Result<Rc<crate::world::Npcs>, GameUnavailable> {
        let now = base::clock();
        match &self.npcs {
            Some((at, v)) if now - at <= max_age => Ok(v.clone()),
            _ => {
                let v = Rc::new(crate::world::Npcs::parse(&game.npcs()?));
                self.npcs = Some((now, v.clone()));
                Ok(v)
            }
        }
    }

    /// Ask where the villagers are again next time (a talk or a gift changed how they stand).
    pub fn forget_npcs(&mut self) {
        self.npcs = None;
    }

    /// (tests) a grid as it is, without asking the game.
    pub fn insert(&mut self, grid: Grid) {
        self.grids.insert(grid.name.clone(), Rc::new(grid));
    }
}

/// What the bot remembers between steps: per day (reset each morning) and for good (saved next to the logs).
#[derive(Clone, Debug, Default)]
pub struct Memory {
    /// the day `today` refers to
    pub day: i64,
    /// shops found closed today, targets that kept failing today
    pub today: HashSet<String>,
    /// how often something failed today
    pub failures: HashMap<String, i64>,
    /// kept for good: the farm plot, the machine area, notes
    pub keep: serde_json::Map<String, Value>,
    /// where it is saved (none: nowhere)
    path: Option<PathBuf>,
}

impl Memory {
    /// What was kept for good, read from `path` (nothing when it cannot be read).
    pub fn load(path: Option<&Path>) -> Memory {
        let keep = path.and_then(|p| std::fs::read_to_string(p).ok()).and_then(|t| serde_json::from_str::<serde_json::Map<String, Value>>(&t).ok()).unwrap_or_default();
        Memory { keep, path: path.map(Path::to_path_buf), ..Memory::default() }
    }

    /// Write what is kept for good to its file (by way of a temporary file, so a crash never leaves half of it).
    pub fn save(&self) {
        if let Some(p) = &self.path {
            if let Some(dir) = p.parent() {
                let _ = std::fs::create_dir_all(dir);
            }
            let tmp = p.with_extension("tmp");
            if serde_json::to_string(&self.keep).is_ok_and(|text| std::fs::write(&tmp, text).is_ok()) {
                let _ = std::fs::rename(tmp, p);
            }
        }
    }

    /// The farm being played: what is remembered about another farm (its plot, its chest) is forgotten.
    pub fn bind(&mut self, game_id: &str) {
        if !game_id.is_empty() && self.recall("game").as_str() != Some(game_id) {
            self.keep.clear();
            self.note("game", json!(game_id));
        }
    }

    /// A new day: forget what failed yesterday.
    pub fn new_day(&mut self, day: i64) {
        if self.day != day {
            self.day = day;
            self.today.clear();
            self.failures.clear();
        }
    }

    /// Count a failure of `key`; true once it has failed `limit` times today.
    pub fn failed(&mut self, key: &str, limit: i64) -> bool {
        let n = self.failures.entry(key.to_string()).or_insert(0);
        *n += 1;
        if *n >= limit {
            self.today.insert(key.to_string());
            true
        } else {
            false
        }
    }

    /// Has this been given up for today?
    pub fn given_up(&self, key: &str) -> bool {
        self.today.contains(key)
    }

    /// Keep a note for good.
    pub fn note(&mut self, key: &str, value: Value) {
        self.keep.insert(key.to_string(), value);
    }

    /// Drop a note kept for good.
    pub fn forget(&mut self, key: &str) {
        self.keep.remove(key);
    }

    /// A note kept for good (null when there is none).
    pub fn recall(&self, key: &str) -> &Value {
        self.keep.get(key).unwrap_or(&Value::Null)
    }

    /// Keep a note for good: a model, written as its JSON.
    pub fn note_as<T: serde::Serialize>(&mut self, key: &str, value: &T) {
        if let Ok(v) = serde_json::to_value(value) {
            self.note(key, v);
        }
    }

    /// A tile kept for good as `[x, y]` (`None` when there is none, or it is not a tile).
    pub fn recall_tile(&self, key: &str) -> Option<Pos> {
        crate::base::lenient::tile(self.recall(key)).ok().flatten()
    }

    /// A note kept for good, read as a model (`None` when there is none, or it is of another shape).
    pub fn recall_as<T: serde::de::DeserializeOwned>(&self, key: &str) -> Option<T> {
        T::deserialize(self.recall(key)).ok()
    }
}

/// Everything a task sees when asked for its next step.
pub struct Ctx<'a> {
    /// the world as last read
    pub world: &'a World,
    /// the game's content
    pub data: &'a GameData,
    /// Perfection and the rest of `/progress`
    pub progress: &'a Progress,
    /// the planner's settings this season
    pub knobs: &'a Knobs,
    /// the grids and the world graph
    pub maps: &'a mut Maps,
    /// what the bot remembers
    pub mem: &'a mut Memory,
    /// the bridge, for what a task asks of it directly
    pub game: &'a mut dyn Game,
}

impl Ctx<'_> {
    /// The grid of a location (fetched if needed).
    pub fn grid(&mut self, name: &str) -> Result<Rc<Grid>, GameUnavailable> {
        self.maps.grid(self.game, name)
    }

    /// The grid of the player's location.
    pub fn here(&mut self) -> Result<Rc<Grid>, GameUnavailable> {
        let name = self.world.player.location.clone();
        self.grid(&name)
    }

    /// The world graph.
    pub fn graph(&mut self) -> Result<Rc<WorldGraph>, GameUnavailable> {
        self.maps.graph(self.game)
    }

    /// The cheapest way from where the player stands to `goal`, by every exit open now (shut doors and festival
    /// ground left out).
    pub fn way_to(&mut self, goal: &Goal) -> Result<Option<Way>, GameUnavailable> {
        let here = self.world.player.location.clone();
        self.way_from(&here, self.world.player.pos(), goal)
    }

    /// [`way_to`](Self::way_to) from another place.
    pub fn way_from(&mut self, start: &str, pos: Pos, goal: &Goal) -> Result<Option<Way>, GameUnavailable> {
        self.way_except(start, pos, goal, None)
    }

    /// [`way_from`](Self::way_from), not leaving `start` straight back into `back` (where the walk just came from):
    /// two locations whose plans disagree a little would otherwise send a walk to and fro between them.
    pub fn way_except(&mut self, start: &str, pos: Pos, goal: &Goal, back: Option<&str>) -> Result<Option<Way>, GameUnavailable> {
        let graph = self.graph()?;
        let clock = self.world.clock.clone();
        let shut = self.maps.shut_doors(clock.time);
        let fest = self.maps.to_festival;
        let allowed = |l: &Link| !shut.contains(&(l.from.clone(), l.exit())) && (fest || !graph.leads_to_festival(&l.from, l.exit(), &clock)) && !(l.from == start && back.is_some_and(|b| l.to == b));
        self.maps.way(self.game, start, pos, goal, clock.time, &allowed)
    }

    /// A villager's stops today by their schedule: (time, location, tile), in order.
    pub fn npc_schedule(&mut self, name: &str) -> Vec<(i64, String, Pos)> {
        let Ok(all) = self.maps.npcs(self.game, 5.0) else { return Vec::new() };
        all.get(name).map(|n| n.schedule.clone()).unwrap_or_default()
    }

    /// Where a villager is now: (location, tile).
    pub fn npc_at(&mut self, name: &str) -> Result<Option<(String, Pos)>, GameUnavailable> {
        if let Some(n) = self.world.here.npc(name) {
            return Ok(Some((self.world.player.location.clone(), (n.x, n.y))));
        }
        let all = self.maps.npcs(self.game, 5.0)?;
        Ok(all.get(name).map(|n| (n.location.clone(), (n.x, n.y))))
    }
}

/// `use_tool` on a tile with the item in `slot` (the bridge selects it and faces the tile).
pub fn use_tool(slot: i64, at: Pos) -> Step {
    Step::act("use_tool", json!({"slot": slot, "x": at.0, "y": at.1}))
}

/// The bot's seconds a farmer already turned towards a monster that is coming waits before looking again (a
/// health lost or a menu wakes the look sooner).
pub const FACING_WAIT: f64 = 0.25;

/// The way the game would turn the farmer from `from` to look at `to` (0 up, 1 right, 2 down, 3 left): the
/// bridge's own rule (`Util.Facing`).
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

/// Turn to a monster that is coming, or, already turned that way, wait for it. (A "face" sent at every look while
/// it came had the game looked at after each of its updates, four hundred times in ten game minutes: the fights
/// ran at a twentieth of the speed asked for.)
pub fn face_monster(w: &crate::world::World, at: Pos) -> Step {
    if w.player.facing == facing(w.player.pos(), at) {
        return Step::Wait(FACING_WAIT);
    }
    Step::act("face", json!({"x": at.0, "y": at.1}))
}

/// The action button on a tile, holding the item in `slot` (or whatever is held).
pub fn interact(at: Pos, slot: Option<i64>) -> Step {
    match slot {
        Some(s) => Step::act("interact", json!({"x": at.0, "y": at.1, "slot": s})),
        None => Step::act("interact", json!({"x": at.0, "y": at.1})),
    }
}

/// Place the item in `slot` on a tile (seeds, fertilizer, machines, sprinklers).
pub fn place(slot: i64, at: Pos) -> Step {
    Step::act("place", json!({"slot": slot, "x": at.0, "y": at.1}))
}

/// Wait while the player is busy (a tool swing, an animation, a walk).
pub fn busy(world: &World) -> Option<Step> {
    if world.player.using_tool || world.player.walking || !world.player.can_move {
        // (the look is answered the moment the swing or the walk ends, or the farmer can move again: the wait is only
        // how long one that never ends goes unseen. Asked every tenth of a second, a swing was five looks, and the
        // game stood still for each. With a monster about it does not wait, and neither does the farmer)
        Some(Step::Wait(if world.here.monsters.iter().any(|m| m.health > 0) { 0.1 } else { BUSY }))
    } else {
        None
    }
}

/// The wait for a swing or a walk to end, with nothing about to hurry it (the bridge wakes the look when it ends).
const BUSY: f64 = 0.5;

/// The most a stack may be worth (price x count) to be thrown away to make way for a purchase.
const WAY_WORTH: i64 = 400;
/// Things kept for what a machine makes of them while the shipping collection lacks it: (input, product).
const MADE_INTO: [(&str, &str); 2] = [("107", "807"), ("812", "447")];

/// A slot freed on the spot for a thing about to be bought (`id`, qualified) into a full pack: the cheapest stack
/// carried that nothing waits for is thrown away. Never a tool, a seed, bait or tackle, nor what a quest, the raccoons,
/// the museum or the shipping collection still lacks. (A full pack refuses every purchase: the cart's rare seed, the
/// stardrop's first step, and a quest's cola were both refused to a pack of small stacks of fish and dandelions.)
pub fn make_way(w: &World, data: &crate::data::GameData, progress: &Progress, id: &str) -> Option<Step> {
    if w.free_slots() > 0 || w.items().any(|i| i.id == id && i.quality == 0 && i.stack < 999) {
        return None;
    }
    use crate::world::item::category;
    let quest = progress.quests.kept();
    let raccoons = crate::tasks::home::raccoon::wants(&progress.extra);
    let cheap = w
        .items()
        .filter(|i| i.kind == crate::world::ItemKind::Object && i.tool.is_none() && !i.is_seed() && !matches!(i.category, category::BAIT | category::TACKLE))
        .filter(|i| i.price > 0 && i.price * i.stack <= WAY_WORTH && !crate::plan::keep::CANNOT_TRASH.contains(&i.id.as_str()))
        .filter(|i| !progress.museum.is_missing(&i.id) && !progress.shipped.is_missing(&i.id))
        // (nor what the shipping collection's last things are made of: a dinosaur egg, a pepper rex's one drop in ten,
        // made way in the cavern while its mayonnaise was the bin's last)
        .filter(|i| !MADE_INTO.iter().any(|(input, product)| i.bare_id() == *input && progress.shipped.is_missing(product)))
        // (nor what the raccoons' flavoured goods are made of: purple mushrooms waiting for the dehydrator went to make
        // way in the Mines, one at a time, and the request waited on)
        .filter(|i| !quest.iter().any(|(q, _)| q == i.bare_id()) && !raccoons.iter().any(|(r, _)| r == i.bare_id() || i.matches_want(r) || r.split_once(':').is_some_and(|(_, of)| of == i.bare_id())))
        // (nor what a dish still to cook takes: the fruit salad's apricots made way in the Mines, two days running)
        .filter(|i| !crate::plan::goals::kitchen::unmade_takes(data, progress, i.bare_id()))
        .min_by_key(|i| i.price * i.stack)?;
    crate::log_info!(crate::logging::Logger::new("sdvbot"), "the pack is full: the {} x{} makes way for {id}", cheap.name, cheap.stack);
    Some(Step::act("trash", json!({"slots": [cheap.slot]})))
}

/// Before a place opens: the wait is spent walking up to its door, not standing where the errand found the farmer
/// (an errand begun an hour early stood that hour out on the farm, then walked an hour more). `goto` is the errand's
/// own walk; it is left empty once the farmer stands at the door.
pub fn wait_at_door(ctx: &mut Ctx, goto: &mut Option<GoTo>, location: &str) -> Step {
    let here = ctx.world.player.location.clone();
    if here == location {
        return Step::Wait(1.0);
    }
    // (the same door every time: the links come in no fixed order)
    let door = ctx.graph().ok().and_then(|g| g.links.values().flatten().filter(|l| l.to == location && l.door && l.from != location).map(|l| (l.from.clone(), l.exit())).min());
    let Some((outside, at)) = door else { return Step::Wait(1.0) };
    if here == outside && crate::world::map::distance(ctx.world.player.pos(), at) <= 2 {
        *goto = None;
        return Step::Wait(1.0);
    }
    match goto.get_or_insert_with(|| GoTo::next_to(&outside, at)).step(ctx) {
        Step::Done | Step::Fail(_) => {
            *goto = None;
            Step::Wait(1.0)
        }
        other => other,
    }
}

/// A list of tasks done one after another.
pub struct Sequence {
    /// what it is called in the log
    pub label: String,
    /// the tasks still to do, in order
    pub tasks: Vec<Box<dyn Task>>,
}

impl Task for Sequence {
    fn skip_one(&mut self) -> bool {
        self.tasks.first_mut().is_some_and(|t| t.skip_one())
    }

    fn shut_today(&self, clock: &crate::world::Clock) -> bool {
        self.tasks.iter().any(|t| t.shut_today(clock))
    }

    fn name(&self) -> String {
        self.label.clone()
    }

    fn step(&mut self, ctx: &mut Ctx) -> Step {
        while let Some(first) = self.tasks.first_mut() {
            match first.step(ctx) {
                Step::Done => {
                    self.tasks.remove(0);
                }
                Step::Fail(why) => return Step::Fail(format!("{}: {}", first.name(), why)),
                other => return other,
            }
        }
        Step::Done
    }

    /// (Whatever holds another task says so for it: with the question left unanswered by an errand's wrapping, the
    /// bot took the line in the water for one left behind and reeled it in at every look. A legend's evening on its
    /// bank was forty-four casts and not one bite, night after night.)
    fn fishes(&self) -> bool {
        self.tasks.first().is_some_and(|t| t.fishes())
    }

    fn stands_by(&self) -> bool {
        self.tasks.first().is_some_and(|t| t.stands_by())
    }

    fn on_menu(&mut self, ctx: &mut Ctx) -> Option<Step> {
        self.tasks.first_mut().and_then(|t| t.on_menu(ctx))
    }

    /// Where its last step with a place is done (a fetch at the farm before a shop visit: the shop).
    fn place(&self) -> Option<String> {
        self.tasks.iter().rev().find_map(|t| t.place())
    }

    fn spot(&self) -> Option<Pos> {
        self.tasks.iter().rev().find(|t| t.place().is_some()).and_then(|t| t.spot())
    }

    /// The latest opening of any step still to do: a fetch before a shop visit does not set off before the shop.
    fn not_before(&self) -> Option<i64> {
        self.tasks.iter().filter_map(|t| t.not_before()).max()
    }

    /// The earliest closing of any step still to do.
    fn deadline(&self) -> Option<i64> {
        self.tasks.iter().filter_map(|t| t.deadline()).min()
    }

    fn wants(&self) -> Vec<(String, i64)> {
        self.tasks.iter().flat_map(|t| t.wants()).collect()
    }
}

/// A short task done first (a word with a villager met on the way), then the task it interrupted goes on as before.
pub struct Interrupt {
    /// the short task, until it is done
    pub first: Option<Box<dyn Task>>,
    /// the task it interrupted
    pub then: Box<dyn Task>,
}

impl Task for Interrupt {
    fn shut_today(&self, clock: &crate::world::Clock) -> bool {
        self.then.shut_today(clock)
    }

    fn name(&self) -> String {
        self.then.name()
    }

    fn step(&mut self, ctx: &mut Ctx) -> Step {
        if let Some(first) = self.first.as_mut() {
            let late = first.deadline().is_some_and(|d| ctx.world.clock.time >= d);
            match if late { Step::Done } else { first.step(ctx) } {
                Step::Done | Step::Fail(_) => self.first = None,
                other => return other,
            }
        }
        self.then.step(ctx)
    }

    fn on_menu(&mut self, ctx: &mut Ctx) -> Option<Step> {
        match self.first.as_mut() {
            Some(first) => first.on_menu(ctx),
            None => self.then.on_menu(ctx),
        }
    }

    fn deadline(&self) -> Option<i64> {
        self.then.deadline()
    }

    fn not_before(&self) -> Option<i64> {
        self.then.not_before()
    }

    fn achieved(&self) -> Option<i64> {
        self.then.achieved()
    }

    fn drop_aside(&mut self) -> bool {
        self.first.take().is_some() || self.then.drop_aside()
    }

    fn skip_one(&mut self) -> bool {
        self.then.skip_one()
    }

    fn fishes(&self) -> bool {
        self.then.fishes()
    }

    fn stands_by(&self) -> bool {
        self.then.stands_by()
    }

    fn place(&self) -> Option<String> {
        self.then.place()
    }

    fn spot(&self) -> Option<Pos> {
        self.then.spot()
    }
}

/// A task held back until `at` (hhmm): it stays behind the errand it depends on, which waits for a shop to open.
pub struct Waits {
    /// the time it waits for (hhmm)
    pub at: i64,
    /// the task held back
    pub task: Box<dyn Task>,
}

impl Task for Waits {
    fn shut_today(&self, clock: &crate::world::Clock) -> bool {
        self.task.shut_today(clock)
    }

    fn name(&self) -> String {
        self.task.name()
    }

    fn fishes(&self) -> bool {
        self.task.fishes()
    }

    fn stands_by(&self) -> bool {
        self.task.stands_by()
    }

    fn place(&self) -> Option<String> {
        self.task.place()
    }

    fn spot(&self) -> Option<Pos> {
        self.task.spot()
    }

    fn keeps_order(&self) -> bool {
        true
    }

    fn step(&mut self, ctx: &mut Ctx) -> Step {
        self.task.step(ctx)
    }

    fn on_menu(&mut self, ctx: &mut Ctx) -> Option<Step> {
        self.task.on_menu(ctx)
    }

    fn not_before(&self) -> Option<i64> {
        Some(self.task.not_before().map_or(self.at, |t| t.max(self.at)))
    }

    fn deadline(&self) -> Option<i64> {
        self.task.deadline()
    }

    fn wants(&self) -> Vec<(String, i64)> {
        self.task.wants()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn tiles_a_walk_learns_to_avoid_last_only_the_day() {
        let mut m = Maps::default();
        m.avoid_tile("Farm", (3, 4));
        m.avoid_tile("Forest", (9, 9));
        assert_eq!(m.avoided("Farm"), HashSet::from([(3, 4)]), "kept per location");
        assert!(m.avoided("Town").is_empty());
        m.forget();
        assert!(m.avoided("Farm").is_empty(), "a new day starts with no tiles avoided");
    }

    #[test]
    fn memory_forgets_failures_each_day() {
        let mut m = Memory::default();
        m.new_day(5);
        assert!(!m.failed("shop:SeedShop", 2));
        assert!(m.failed("shop:SeedShop", 2));
        assert!(m.given_up("shop:SeedShop"));
        m.new_day(6);
        assert!(!m.given_up("shop:SeedShop"));
    }

    #[test]
    fn memory_is_kept_on_disk() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("memory.json");
        let mut m = Memory::load(Some(&path));
        m.note("plot", json!([[1, 2]]));
        m.save();
        let again = Memory::load(Some(&path));
        assert_eq!(again.recall("plot"), &json!([[1, 2]]));
        assert!(again.recall("nothing").is_null());
    }
}
