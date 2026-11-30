//! Tasks: one thing the bot is doing (walk somewhere, do the farm chores, fish until noon, give gifts). The bot reads
//! the game, asks the current task for its next step, carries it out, and repeats. A task never blocks: each `step` sees
//! a fresh snapshot of the game and answers with one [`Step`].

pub mod errands;
pub mod farm;
pub mod fish;
pub mod forage;
pub mod fishing_bar;
pub mod goto;
pub mod menus;
pub mod mine;
pub mod plot;

pub use errands::{crabpot, craft, donate, livestock, shop, social, tapper, upkeep};

use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::rc::Rc;

use serde_json::{json, Value};

use crate::base::{self, JsonExt};
use crate::client::{Action, Game, GameUnavailable};
use crate::data::perfection::Progress;
use crate::data::GameData;
use crate::learn::Knobs;
use crate::nav::{Areas, WorldGraph};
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
    pub fn act(name: &str, params: Value) -> Step {
        Step::Act(Action::new(name, params))
    }
}

/// One thing the bot is doing.
pub trait Task {
    /// For the log: "farm chores", "fish at Beach until 17:00".
    fn name(&self) -> String;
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
    /// Is this task the one working the fishing rod?
    fn fishes(&self) -> bool {
        false
    }
    /// A chance to handle a menu the task opened (a shop, a bundle note); `None` leaves it to the usual handling.
    fn on_menu(&mut self, _ctx: &mut Ctx) -> Option<Step> {
        None
    }
}

/// Grids and the world graph, fetched when first needed and again after the bot changes a location.
#[derive(Default)]
pub struct Maps {
    grids: HashMap<String, Rc<Grid>>,
    stale: HashSet<String>,
    /// each grid's connected areas, worked out when first needed
    areas: HashMap<String, Rc<Areas>>,
    graph: Option<Rc<WorldGraph>>,
    /// doors that would not open today: (location, tile)
    shut: HashSet<(String, Pos)>,
    /// places a villager could not be got to today (a bedroom kept from strangers)
    barred: HashSet<String>,
    /// tiles a walk keeps out of today: a door into a private room the farmer is turned away from (its notice comes
    /// back at every step onto it)
    avoid: HashSet<(String, Pos)>,
    /// where each villager is: (when it was asked, the answer)
    npcs: Option<(f64, Rc<Value>)>,
}

impl Maps {
    pub fn grid(&mut self, game: &mut dyn Game, name: &str) -> Result<Rc<Grid>, GameUnavailable> {
        if self.stale.remove(name) || !self.grids.contains_key(name) {
            let v = game.map(name)?;
            if crate::client::failed(&v) {
                return Err(GameUnavailable(format!("no map of {name}: {}", v["error"].text())));
            }
            self.grids.insert(name.to_string(), Rc::new(Grid::parse(&v)));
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

    /// Forget every grid (a new day: crops grew, debris spawned, shops open again).
    pub fn forget(&mut self) {
        self.stale.extend(self.grids.keys().cloned());
        self.npcs = None;
        // (a building finished overnight adds its door)
        self.graph = None;
        self.shut.clear();
        self.barred.clear();
        self.avoid.clear();
    }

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

    pub fn barred(&self, location: &str) -> bool {
        self.barred.contains(location)
    }

    /// The door at `at` stayed shut (a closing day, a locked house): routes go without it until tomorrow.
    pub fn shut_door(&mut self, location: &str, at: Pos) {
        self.shut.insert((location.to_string(), at));
    }

    pub fn shut_doors(&self) -> HashSet<(String, Pos)> {
        self.shut.clone()
    }

    pub fn graph(&mut self, game: &mut dyn Game) -> Result<Rc<WorldGraph>, GameUnavailable> {
        if self.graph.is_none() {
            let v = game.graph()?;
            self.graph = Some(Rc::new(WorldGraph::parse(&v)));
        }
        Ok(self.graph.clone().unwrap())
    }

    /// Every villager's whereabouts, at most `max_age` seconds old.
    pub fn npcs(&mut self, game: &mut dyn Game, max_age: f64) -> Result<Rc<Value>, GameUnavailable> {
        let now = base::monotonic();
        match &self.npcs {
            Some((at, v)) if now - at <= max_age => Ok(v.clone()),
            _ => {
                let v = Rc::new(game.npcs()?);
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
    path: Option<PathBuf>,
}

impl Memory {
    pub fn load(path: Option<&Path>) -> Memory {
        let keep = path.and_then(|p| std::fs::read_to_string(p).ok()).and_then(|t| serde_json::from_str::<Value>(&t).ok()).and_then(|v| v.as_object().cloned()).unwrap_or_default();
        Memory { keep, path: path.map(Path::to_path_buf), ..Memory::default() }
    }

    pub fn save(&self) {
        if let Some(p) = &self.path {
            if let Some(dir) = p.parent() {
                let _ = std::fs::create_dir_all(dir);
            }
            let tmp = p.with_extension("tmp");
            if std::fs::write(&tmp, Value::Object(self.keep.clone()).to_string()).is_ok() {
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

    pub fn given_up(&self, key: &str) -> bool {
        self.today.contains(key)
    }

    pub fn note(&mut self, key: &str, value: Value) {
        self.keep.insert(key.to_string(), value);
    }

    pub fn forget(&mut self, key: &str) {
        self.keep.remove(key);
    }

    pub fn recall(&self, key: &str) -> &Value {
        self.keep.get(key).unwrap_or(&Value::Null)
    }
}

/// Everything a task sees when asked for its next step.
pub struct Ctx<'a> {
    pub world: &'a World,
    pub data: &'a GameData,
    pub progress: &'a Progress,
    pub knobs: &'a Knobs,
    pub maps: &'a mut Maps,
    pub mem: &'a mut Memory,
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

    pub fn graph(&mut self) -> Result<Rc<WorldGraph>, GameUnavailable> {
        self.maps.graph(self.game)
    }

    /// Where a villager is now: (location, tile).
    pub fn npc_at(&mut self, name: &str) -> Result<Option<(String, Pos)>, GameUnavailable> {
        if let Some(n) = self.world.here.npc(name) {
            return Ok(Some((self.world.player.location.clone(), (n.x, n.y))));
        }
        let all = self.maps.npcs(self.game, 5.0)?;
        Ok(all["npcs"].list().iter().find(|n| n["name"].s() == name).map(|n| (n["location"].text(), (n["x"].int(), n["y"].int()))))
    }
}

/// `use_tool` on a tile with the item in `slot` (the bridge selects it and faces the tile).
pub fn use_tool(slot: i64, at: Pos) -> Step {
    Step::act("use_tool", json!({"slot": slot, "x": at.0, "y": at.1}))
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
        Some(Step::Wait(0.1))
    } else {
        None
    }
}

/// A list of tasks done one after another.
pub struct Sequence {
    pub label: String,
    pub tasks: Vec<Box<dyn Task>>,
}

impl Task for Sequence {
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

    fn on_menu(&mut self, ctx: &mut Ctx) -> Option<Step> {
        self.tasks.first_mut().and_then(|t| t.on_menu(ctx))
    }

    /// The latest opening of any step still to do: a fetch before a shop visit does not set off before the shop.
    fn not_before(&self) -> Option<i64> {
        self.tasks.iter().filter_map(|t| t.not_before()).max()
    }

    /// The earliest closing of any step still to do.
    fn deadline(&self) -> Option<i64> {
        self.tasks.iter().filter_map(|t| t.deadline()).min()
    }
}

/// A task held back until `at` (hhmm): it stays behind the errand it depends on, which waits for a shop to open.
pub struct Waits {
    pub at: i64,
    pub task: Box<dyn Task>,
}

impl Task for Waits {
    fn shut_today(&self, clock: &crate::world::Clock) -> bool {
        self.task.shut_today(clock)
    }

    fn name(&self) -> String {
        self.task.name()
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
