//! The main loop: read the game, decide, act, repeat, day after day.
//!
//! Each look at the game goes, in order, to: the title screen (load the save, or start a new farm), a menu or cutscene
//! (the current task first, then the usual handling), a new day (plan it), and the current task's next step. A
//! watchdog notices a frozen game (its frame counter stops) and a bot that gets nowhere (nothing changes for minutes),
//! and escalates: drop the task, go to bed, and finally hand the problem to the supervisor, which restarts the game.
//! Before any of that, a player left frozen (mid-swing, or unable to move with no menu, cutscene or fishing to explain
//! it) is freed after a few seconds with the bridge's `unstick`.

use std::cell::RefCell;
use std::collections::VecDeque;
use std::io::Write;
use std::path::PathBuf;
use std::rc::Rc;

use serde_json::{json, Value};

use crate::base::{self, Interrupted, JsonExt};
use crate::client::{failed, Action, Game, GameUnavailable};
use crate::data::perfection::Progress;
use crate::data::GameData;
use crate::learn::Learner;
use crate::logging::Logger;
use crate::plan::keep::Keep;
use crate::plan::{self, DayLog, Inputs};
use crate::tasks::goto::WALK_PATIENCE;
use crate::tasks::mine::MEAL_ROOM;
use crate::tasks::{menus, upkeep::Sleep, Ctx, Maps, Memory, Step, Task};
use crate::world::map::distance;
use crate::world::{Fishing, Item, ItemKind, Pos, Storage, Tool, World, MEAL_PRICE};
use crate::{log_debug, log_info, log_warning};

static LOG: Logger = Logger::new("sdvbot");

/// Eat below this share of energy or health, anything worth no more than [`SNACK_PRICE`].
const EAT_ENERGY: f64 = 0.15;
const EAT_HEALTH: f64 = 0.4;
const SNACK_PRICE: i64 = 90;
/// How early an errand sets off for a shop not yet open (hhmm): waiting at the door beats a long block started just
/// before, which the errand would then cut short.
const ERRAND_EARLY: i64 = 100;
/// How long before a shop shuts its errand must be under way (hhmm).
const ERRAND_ROOM: i64 = 300;
/// Seconds a notice with nothing to choose may stay before it is closed rather than clicked.
const NOTICE_PATIENCE: f64 = 5.0;
/// Times running one errand may bring the same box back before it is dropped.
const SAME_BOX_LIMIT: u32 = 3;
/// Days a villagers' room the farmer could not get into is left alone before it is tried again.
const UNREACHABLE_DAYS: i64 = 5;
/// Looks a dialogue box is given to finish opening before it is clicked regardless (about a second).
const OPENING_LOOKS: i64 = 30;
/// Looks, half a second apart, a new date waits for the night's screens before the day is planned.
const NIGHT_SETTLE: i64 = 4;
/// Seconds one menu may stay up, whatever is done about it, before it is just closed.
const MENU_PATIENCE: f64 = 45.0;
/// Seconds frozen in the Mines before being freed (a swing takes under half a second; one a monster's hit cut off
/// never ends).
const MINE_PATIENCE: f64 = 1.2;

/// The game, shared with the supervisor (which pings it) and with tests (which read what their fake game was asked).
pub type SharedGame = Rc<RefCell<dyn Game>>;

/// What ends the loop early; the supervisor tells them apart.
#[derive(Clone, Debug, PartialEq)]
pub enum BotError {
    /// The bridge stopped answering.
    Unavailable(GameUnavailable),
    /// The game's frame counter stopped: it is hung.
    Frozen(String),
    /// Nothing the bot tried changed anything for too long.
    Stuck(String),
    /// Ctrl+C or SIGTERM.
    Interrupted,
}

impl std::fmt::Display for BotError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            BotError::Unavailable(e) => write!(f, "the game is not answering: {e}"),
            BotError::Frozen(why) => write!(f, "the game froze: {why}"),
            BotError::Stuck(why) => write!(f, "stuck: {why}"),
            BotError::Interrupted => f.write_str("interrupted"),
        }
    }
}

impl std::error::Error for BotError {}

impl From<GameUnavailable> for BotError {
    fn from(e: GameUnavailable) -> Self {
        BotError::Unavailable(e)
    }
}

impl From<Interrupted> for BotError {
    fn from(_: Interrupted) -> Self {
        BotError::Interrupted
    }
}

/// How the bot plays.
#[derive(Clone, Debug)]
pub struct BotArgs {
    pub log_dir: Option<PathBuf>,
    /// draw the planner's settings by Thompson sampling (else the defaults)
    pub tune: bool,
    /// seconds between looks when there is nothing to do
    pub poll: f64,
    /// seconds without any change before the bot counts as stuck
    pub stuck_timeout: f64,
    /// seconds the game's frame counter may stand still
    pub freeze_timeout: f64,
    /// seconds the player may stay frozen (a tool swing that never ends, no menu or cutscene) before it is freed
    pub unstick_after: f64,
    /// how many times faster than normal the game runs (the bridge runs extra updates each frame; the bot looks
    /// again that much sooner)
    pub speed: f64,
    /// the save to load (default: the first the title screen lists)
    pub save: Option<String>,
    /// names for a new farm when there is no save
    pub farmer: String,
    pub farm: String,
}

impl Default for BotArgs {
    fn default() -> Self {
        BotArgs {
            log_dir: None,
            tune: true,
            poll: 0.25,
            stuck_timeout: 240.0,
            freeze_timeout: 90.0,
            unstick_after: 10.0,
            speed: 2.0,
            save: None,
            farmer: "Rusty".to_string(),
            farm: "Ferris".to_string(),
        }
    }
}

/// Watches for a game or a bot that has stopped moving.
#[derive(Clone, Debug, Default)]
struct Watchdog {
    tick: i64,
    tick_since: f64,
    print: u64,
    print_since: f64,
    strikes: i64,
}

impl Watchdog {
    /// What the bot sees that should change while it plays. (Not the clock: it runs whether the bot gets anywhere
    /// or not. The longest honest wait, for a shop to open, is under two real minutes.)
    fn fingerprint(world: &World) -> u64 {
        let items: String = world.items().map(|i| format!("{}:{}", i.id, i.stack)).collect::<Vec<_>>().join(",");
        let key = format!(
            "{}|{}|{}|{}|{}|{}|{}|{}",
            world.player.location,
            world.player.x,
            world.player.y,
            world.clock.day_number(),
            world.player.money,
            items,
            world.menu.as_ref().map_or("", |m| &m.kind),
            world.fishing.phase
        );
        base::fnv1a(key.as_bytes())
    }
}

/// Minutes of slack before a shop shuts under which its errand goes ahead of nearer ones.
const URGENT_MINUTES: i64 = 120;

pub struct Bot {
    pub game: SharedGame,
    pub args: BotArgs,
    pub data: Option<GameData>,
    pub progress: Progress,
    /// the farm's chest, read each morning and before the evening
    pub storage: Option<Storage>,
    pub learner: Learner,
    pub mem: Memory,
    pub maps: Maps,
    pub queue: VecDeque<Box<dyn Task>>,
    /// tasks waiting for their start time (a shop's opening)
    pub later: Vec<Box<dyn Task>>,
    pub current: Option<Box<dyn Task>>,
    /// the activity block running: its label and the time it started
    block: Option<(String, i64)>,
    /// the game data was read on the title screen: read it again once a save is loaded (its bundles are its own)
    reload_data: bool,
    /// what the task that just ended got done (`Task::achieved`)
    last_achieved: Option<i64>,
    pub daylog: DayLog,
    /// the day the plan is for
    pub day: i64,
    /// villagers stopped for a word on the way today
    chatted: std::collections::HashSet<String>,
    /// days started since the bot started (for `--days`)
    pub days_started: i64,
    pub actions: i64,
    failures_in_a_row: i64,
    watchdog: Watchdog,
    /// since when (by the bot's clock) the player has looked frozen
    frozen_since: Option<f64>,
    /// dead time and repeated actions, for the log
    stalls: crate::stalls::Stalls,
    /// where a walk was last seen, and since when
    walk_at: Option<(Pos, f64)>,
    /// the menu on screen, and since when
    menu_since: Option<(String, f64)>,
    /// the last box that had to be closed, under which errand, and how many times running
    closed: Option<(String, u32)>,
    /// quiet looks seen since the date changed
    new_day_looks: i64,
    /// looks at a dialogue box still opening
    opening_looks: i64,
    /// the clock this bot runs on (tests replace it)
    pub clock: fn() -> f64,
    /// how the bot waits between looks (tests make it instant)
    pub sleeper: fn(f64) -> Result<(), Interrupted>,
    /// stop with `Stuck` after this many looks (tests: a bug must not hang the suite)
    pub step_limit: Option<u64>,
    pub steps: u64,
}

impl Bot {
    pub fn new(game: SharedGame, args: BotArgs) -> Bot {
        let dir = args.log_dir.clone();
        let mem = Memory::load(dir.as_ref().map(|d| d.join("memory.json")).as_deref());
        let learner = Learner::new(dir.as_ref().map(|d| d.join("seasons.jsonl")).as_deref(), args.tune);
        Bot {
            game,
            args,
            data: None,
            progress: Progress::default(),
            storage: None,
            learner,
            mem,
            maps: Maps::default(),
            queue: VecDeque::new(),
            chatted: Default::default(),
            later: Vec::new(),
            current: None,
            block: None,
            reload_data: false,
            last_achieved: None,
            daylog: DayLog::default(),
            day: 0,
            days_started: 0,
            actions: 0,
            failures_in_a_row: 0,
            watchdog: Watchdog::default(),
            frozen_since: None,
            stalls: Default::default(),
            walk_at: None,
            menu_since: None,
            closed: None,
            new_day_looks: 0,
            opening_looks: 0,
            clock: base::monotonic,
            sleeper: base::sleep,
            step_limit: None,
            steps: 0,
        }
    }

    fn now(&self) -> f64 {
        (self.clock)()
    }

    /// A wait meant for a game at normal speed, for this game: shorter by its speed (but at least a frame or so).
    fn scaled(&self, seconds: f64) -> f64 {
        if seconds <= 0.0 {
            return 0.0;
        }
        (seconds / self.args.speed.max(1.0)).max(0.02)
    }

    fn act(&mut self, action: &Action) -> Result<Value, BotError> {
        self.actions += 1;
        log_debug!(LOG, "-> {action}");
        let answer = self.game.borrow_mut().act(action)?;
        self.stalls.sent(action, &answer);
        if failed(&answer) {
            // (junk the game will not take, or a player found not to be stuck after all, is no fault of the task)
            self.failures_in_a_row += if matches!(action.name.as_str(), "trash" | "unstick") { 0 } else { 1 };
            // a one-off order refused is worth a line: its task goes on as if done
            let said = action.to_string();
            if ["build", "upgrade_building", "place", "move_building", "buy ", "buy_animal", "craft", "bundle_deposit", "feed", "animal_doors"].iter().any(|a| said.starts_with(a)) {
                log_info!(LOG, "refused: {said} -> {}", answer["error"].text());
            } else {
                log_debug!(LOG, "   refused: {}", answer["error"].text());
            }
        } else {
            self.failures_in_a_row = 0;
        }
        Ok(answer)
    }

    /// Play until `days` more days have started (forever if None).
    pub fn run(&mut self, days: Option<i64>) -> Result<(), BotError> {
        let start = self.days_started;
        loop {
            if base::stopped() {
                return Err(BotError::Interrupted);
            }
            if let Some(n) = days {
                // stop once the n-th day after the first has begun (that day's save is on disk)
                if self.days_started - start > n {
                    return Ok(());
                }
            }
            self.steps += 1;
            if self.step_limit.is_some_and(|limit| self.steps > limit) {
                return Err(BotError::Stuck(format!("{} looks without finishing", self.steps - 1)));
            }
            let raw = self.game.borrow_mut().state()?;
            let world = World::parse(&raw);
            let wait = self.step(world)?;
            if wait > 0.0 {
                (self.sleeper)(wait)?;
            }
        }
    }

    /// One look at the game and what follows from it; returns how long to wait before the next look.
    pub fn step(&mut self, mut world: World) -> Result<f64, BotError> {
        loop {
            self.watch(&world)?;
            let task = self.current.as_ref().map_or_else(String::new, |t| t.name());
            self.stalls.look(self.now(), &world, &task);
            self.stalls.watch_items(&world, &self.progress.quests.kept().into_iter().map(|(id, _)| id).collect::<Vec<_>>());
            if world.title || !world.ready {
                return self.title(&world);
            }
            let stale = self.stale_menu(&world);
            let step = if let Some(step) = stale {
                step
            } else if self.still_opening(&world) {
                // a dialogue box takes no answer until it has opened
                return Ok(self.scaled(0.3));
            } else if world.menu.is_some() || world.event.is_some() {
                self.new_day_looks = 0;
                self.frozen_since = None;
                self.with_ctx(&world, |task, ctx| task.and_then(|t| t.on_menu(ctx))).flatten().unwrap_or_else(|| menus::handle(&world))
            } else if let Some(step) = off_the_map(&world).or_else(|| self.jammed_walk(&world)).or_else(|| self.unstick(&world)) {
                step
            } else if let Some(step) = self.eat(&world) {
                step
            } else if let Some(step) = throw_away(&world) {
                step
            } else {
                if world.clock.day_number() != self.day {
                    // the night's screens (shipping, level ups) can come up a moment after the new date shows: a day
                    // planned then has its first walks run into them
                    self.new_day_looks += 1;
                    if self.day > 0 && self.new_day_looks <= NIGHT_SETTLE {
                        return Ok(0.5);
                    }
                    self.new_day_looks = 0;
                    self.start_day(&world)?;
                }
                self.pick_task(&world);
                self.chat_on_the_way(&world);
                if let Some(step) = self.leftover_fishing(&world) {
                    step
                } else {
                    match self.with_ctx(&world, |task, ctx| task.map(|t| t.step(ctx))) {
                        Some(Some(step)) => step,
                        _ => return Ok(self.scaled(self.args.poll)),
                    }
                }
            };
            match self.carry_out(step, &mut world)? {
                Some(wait) => return Ok(wait),
                // the minigame answered with its next frame: decide again without a full look
                None => continue,
            }
        }
    }

    /// Run `f` on the current task with a context over this world.
    fn with_ctx<R>(&mut self, world: &World, f: impl FnOnce(Option<&mut Box<dyn Task>>, &mut Ctx) -> R) -> Option<R> {
        let data = self.data.as_ref()?;
        let mut game = self.game.borrow_mut();
        let mut ctx = Ctx { world, data, progress: &self.progress, knobs: &self.learner.knobs, maps: &mut self.maps, mem: &mut self.mem, game: &mut *game };
        Some(f(self.current.as_mut(), &mut ctx))
    }

    /// Carry out a step: `Some(wait)` before the next look, or `None` when `world` was brought up to date from the
    /// answer (the fishing minigame's next frame) and the next decision can be made at once.
    fn carry_out(&mut self, step: Step, world: &mut World) -> Result<Option<f64>, BotError> {
        match step {
            Step::Act(action) => {
                let touches = matches!(action.name.as_str(), "use_tool" | "place" | "interact" | "craft" | "ship" | "store");
                let answer = self.act(&action)?;
                if touches {
                    self.maps.touch(&world.player.location);
                }
                if self.failures_in_a_row >= 6 {
                    if let Some(task) = self.current.take() {
                        log_warning!(LOG, "dropping \"{}\": six actions in a row refused (last: {} -> {})", task.name(), action, answer["error"].text());
                    }
                    self.failures_in_a_row = 0;
                }
                // the minigame answers with its next frame: play it without a full look
                if answer["fishing"]["phase"].s() == "minigame" && world.menu.as_ref().is_none_or(|m| m.kind == "BobberBar") && self.current.is_some() {
                    world.fishing = parse_fishing(&answer["fishing"]);
                    world.tick = answer["tick"].int_or(world.tick);
                    return Ok(None);
                }
                Ok(Some(0.0))
            }
            Step::Wait(s) => Ok(Some(self.scaled(s.clamp(0.0, 2.0)))),
            Step::Done => {
                if let Some(task) = self.current.take() {
                    log_info!(LOG, "done: {}{}", task.name(), outcome(task.achieved(), world));
                    self.last_achieved = task.achieved();
                }
                Ok(Some(0.0))
            }
            Step::Fail(why) => {
                if let Some(task) = self.current.take() {
                    log_warning!(LOG, "gave up on \"{}\"{}: {}", task.name(), outcome(task.achieved(), world), why);
                    self.last_achieved = task.achieved();
                }
                Ok(Some(0.0))
            }
        }
    }

    fn ensure_data(&mut self) -> Result<(), BotError> {
        if self.data.is_none() {
            let cache = self.args.log_dir.as_ref().map(|d| d.join("data"));
            let mut game = self.game.borrow_mut();
            self.data = Some(GameData::load(&mut *game, cache.as_deref())?);
        }
        Ok(())
    }

    /// The title screen: load the save, or start a new farm when there is none.
    fn title(&mut self, world: &World) -> Result<f64, BotError> {
        self.ensure_data()?;
        self.reload_data = true;
        if !world.title {
            return Ok(1.0); // loading
        }
        let action = match (&self.args.save, world.saves.first()) {
            (Some(name), _) if world.saves.contains(name) => Action::new("load_save", json!({ "name": name })),
            (None, Some(first)) => Action::new("load_save", json!({ "name": first })),
            (Some(name), _) => {
                log_warning!(LOG, "no save called {name}; starting a new farm");
                self.new_farm()
            }
            (None, None) => self.new_farm(),
        };
        log_info!(LOG, "title screen: {action}");
        let answer = self.act(&action)?;
        if failed(&answer) {
            log_warning!(LOG, "the title screen refused {}: {}", action.name, answer["error"].text());
        }
        Ok(3.0)
    }

    fn new_farm(&self) -> Action {
        Action::new("new_game", json!({"name": self.args.farmer, "farm": self.args.farm, "favorite": "Perfection", "farm_type": 0, "skip_intro": true}))
    }

    /// A new day: read the progress, judge the season just ended, plan the morning.
    fn start_day(&mut self, world: &World) -> Result<(), BotError> {
        if std::mem::take(&mut self.reload_data) {
            self.data = None;
        }
        self.ensure_data()?;
        let raw = self.game.borrow_mut().progress()?;
        let previous = self.progress.breakdown().percent();
        self.progress = Progress::parse(&raw);
        self.look_in_chest()?;
        let b = self.progress.breakdown();
        if self.day > 0 {
            self.record_day(world, previous, b.percent());
        }
        let season = format!("Y{} {}", world.clock.year, world.clock.season);
        if world.clock.day == 1 && self.day > 0 {
            self.learner.end(b.percent(), world.player.money);
        }
        self.learner.begin(&season, b.percent(), world.player.money);
        self.day = world.clock.day_number();
        self.days_started += 1;
        self.daylog = DayLog { day: self.day, ..DayLog::default() };
        self.mem.bind(&world.game_id);
        self.mem.new_day(self.day);
        self.maps.forget();
        self.maps.set_friends(self.progress.friends.iter().map(|f| (f.name.clone(), f.points)).collect());
        self.queue.clear();
        self.later.clear();
        self.current = None;
        self.block = None;
        self.chatted.clear();
        log_info!(LOG, "=== {} ({}), {}g, Perfection {}", world.clock, weather_word(world), world.player.money, b.summary());
        let farm = match self.maps.grid(&mut *self.game.borrow_mut(), "Farm") {
            Ok(g) => Some(g),
            Err(e) => {
                log_warning!(LOG, "no farm map: {e}");
                None
            }
        };
        self.refresh_unreachable(world);
        let data = self.data.as_ref().expect("loaded above");
        let inputs = Inputs { world, storage: self.storage.as_ref(), data, progress: &self.progress, knobs: &self.learner.knobs };
        let tasks = plan::morning(&inputs, &mut self.mem, farm.as_deref());
        self.daylog.want_chest = self.mem.recall("chest").is_null();
        self.daylog.junk = (self.mem.recall("farm_junk_start").as_i64().unwrap_or(0), self.mem.recall("farm_junk").as_i64().unwrap_or(0));
        let knows = |name: &str| self.progress.known_crafting.iter().any(|r| r == name);
        self.daylog.want_scarecrow = self.mem.recall("scarecrow").is_null() && knows("Scarecrow");
        self.daylog.want_furnace = self.mem.recall("furnace").is_null() && knows("Furnace");
        let names: Vec<String> = tasks.iter().map(|t| t.name()).collect();
        log_info!(LOG, "morning: {}", names.join("; "));
        self.queue.extend(tasks);
        self.mem.save();
        Ok(())
    }

    /// The next task: the queue's, else the next activity block, else the evening, else bed again.
    fn pick_task(&mut self, world: &World) {
        // past the deadline: drop the task (a fish on the line is landed first)
        if let Some(task) = &self.current {
            if task.deadline().is_some_and(|d| world.clock.time >= d) && world.fishing.phase != "minigame" {
                log_info!(LOG, "out of time for \"{}\"{}", task.name(), outcome(task.achieved(), world));
                self.last_achieved = task.achieved();
                self.current = None;
            }
        }
        // midnight: whatever the plan says, home and bed
        if world.clock.time >= 2400 && !self.daylog.evening {
            log_info!(LOG, "midnight: heading to bed");
            self.queue.clear();
            self.current = None;
            self.begin_evening(world);
        }
        if self.current.is_some() {
            return;
        }
        let now = world.clock.time;
        // a block that got nothing done found nothing to do: not again today
        if let Some((label, started)) = self.block.take() {
            let quick = crate::world::minutes_of(now) - crate::world::minutes_of(started) < plan::EMPTY_BLOCK;
            // (a full backpack is not the block's fault: it may be tried again once there is room)
            let full = world.free_slots() == 0 && label != plan::TIDY;
            if world.free_slots() == 0 && label == plan::TIDY {
                self.daylog.stayed_full += 1;
            }
            if self.last_achieved.map_or(quick, |n| n <= 0) && !full {
                self.daylog.exhausted.insert(label);
            }
        }
        self.last_achieved = None;
        // errands whose time has come go first, in the order they were planned
        let (due, waiting): (Vec<_>, Vec<_>) = std::mem::take(&mut self.later).into_iter().partition(|t| t.not_before().is_none_or(|at| now >= at - ERRAND_EARLY));
        self.later = waiting;
        for task in due.into_iter().rev() {
            self.queue.push_front(task);
        }
        // of the errands that can start now, the nearest goes first (one whose shop shuts soon before all)
        if !self.daylog.evening {
            if let Some(i) = self.nearest_errand(world).filter(|i| *i > 0) {
                if let Some(task) = self.queue.remove(i) {
                    self.queue.push_front(task);
                }
            }
        }
        // a queued errand that cannot start yet waits
        while let Some(task) = self.queue.pop_front() {
            if task.not_before().is_some_and(|at| now < at - ERRAND_EARLY) && !self.daylog.evening {
                log_info!(LOG, "later: {}", task.name());
                self.later.push(task);
                continue;
            }
            self.current = Some(task);
            break;
        }
        if self.current.is_none() {
            // what a fetch took out since the morning must not count as still stored, or the tidying after a failed
            // errand ships it
            if self.look_in_chest().is_err() {
                self.storage = None;
            }
            // an errand that waits for a shop can run any time until the shop shuts: blocks need only end in time for it
            let cap = self.later.iter().filter_map(|t| t.deadline().map(|d| d - ERRAND_ROOM).max(t.not_before())).min();
            // villagers that failed a visit a moment ago are left out of the next round too
            self.refresh_unreachable(world);
            let Some(data) = self.data.as_ref() else { return };
            let inputs = Inputs { world, storage: self.storage.as_ref(), data, progress: &self.progress, knobs: &self.learner.knobs };
            match plan::next_block(&inputs, &mut self.daylog, cap) {
                Some((task, label)) => {
                    log_info!(LOG, "next: {label}");
                    self.block = Some((label, now));
                    self.current = Some(task);
                }
                // nothing left but errands that wait for a shop: go and wait for the first
                None if !self.daylog.evening && !self.later.is_empty() => {
                    let first = (0..self.later.len()).min_by_key(|i| self.later[*i].not_before().unwrap_or(0)).unwrap_or(0);
                    self.current = Some(self.later.remove(first));
                }
                None if !self.daylog.evening => {
                    self.begin_evening(world);
                    self.current = self.queue.pop_front();
                }
                None => self.current = Some(Box::new(Sleep::new())),
            }
        }
        if let Some(task) = &self.current {
            log_info!(LOG, "start: {}", task.name());
        }
    }

    /// The queued errand to do next: of those that can start now, the one whose place is the fewest steps away
    /// (errands without a place are done where the farmer stands), unless one must start soon to be done before its
    /// shop shuts. Ties keep the planned order.
    fn nearest_errand(&mut self, world: &World) -> Option<usize> {
        let now = world.clock.time;
        let here = world.player.location.clone();
        let pos = world.player.pos();
        let mut best: Option<(i64, usize)> = None;
        let mut costs: Vec<String> = Vec::new();
        for (i, task) in self.queue.iter().enumerate() {
            if task.not_before().is_some_and(|at| now < at - ERRAND_EARLY) {
                continue;
            }
            // (one that depends on the errands before it waits for them all)
            if task.keeps_order() && i > 0 {
                continue;
            }
            // (priced for when the errand can start: a shop's door is shut before it opens, which is no reason to
            // count the shop as out of reach)
            let at = now.max(task.not_before().unwrap_or(now));
            let steps = match task.place() {
                Some(place) if place != here => {
                    let way = self.maps.way(&mut *self.game.borrow_mut(), &here, pos, &crate::nav::travel::Goal::location(&place), at, &|_| true).ok().flatten();
                    way.map_or(crate::nav::travel::NO_WAY, |w| w.steps)
                }
                _ => 0,
            };
            // (a shop that shuts within two hours of the walk there comes first; one with no way there never does)
            let walk = crate::nav::travel::minutes(steps);
            let urgent = steps < crate::nav::travel::NO_WAY && task.start_by().is_some_and(|d| crate::world::minutes_of(d) - crate::world::minutes_of(now) - walk < URGENT_MINUTES);
            let key = if urgent { steps - crate::nav::travel::NO_WAY * 2 } else { steps };
            costs.push(format!("{}={}", task.name().chars().take(24).collect::<String>(), steps));
            if best.is_none_or(|(b, _)| key < b) {
                best = Some((key, i));
            }
        }
        if costs.len() > 1 {
            log_info!(LOG, "errands from {here}: {}", costs.join(", "));
        }
        best.map(|(_, i)| i)
    }

    /// A villager close by who still wants today's talk: a word with them before the task goes on.
    fn chat_on_the_way(&mut self, world: &World) {
        let Some(task) = self.current.as_ref() else { return };
        let near = |b: &crate::world::Being| b.villager && crate::world::map::distance((b.x, b.y), world.player.pos()) <= crate::tasks::social::PASSING;
        if task.fishes() || !world.free() || world.clock.festival.is_some() || task.name().starts_with("visit ") || !world.here.npcs.iter().any(near) {
            return;
        }
        let Ok(npcs) = self.maps.npcs(&mut *self.game.borrow_mut(), 5.0) else { return };
        let Some(data) = self.data.as_ref() else { return };
        let Some(visit) = crate::tasks::social::passer_by(world, data, &self.progress, &npcs, &self.chatted) else { return };
        self.chatted.insert(visit.npc.clone());
        log_info!(LOG, "on the way: a word with {} (gift {:?})", visit.npc, visit.gift);
        let until = crate::world::time_of(crate::world::minutes_of(world.clock.time) + crate::tasks::social::PASSING_MINUTES);
        if let Some(then) = self.current.take() {
            self.current = Some(Box::new(crate::tasks::Interrupt { first: Some(Box::new(crate::tasks::social::Social::new(vec![visit], until))), then }));
        }
    }

    /// Is a dialogue box still opening? (Only so long: a locked door's notice can say it is for ever, and clicks.)
    fn still_opening(&mut self, world: &World) -> bool {
        if !world.menu.as_ref().is_some_and(|m| m.raw["opening"].flag()) {
            self.opening_looks = 0;
            return false;
        }
        self.opening_looks += 1;
        self.opening_looks <= OPENING_LOOKS
    }

    /// A menu that outlasts everything done about it (a click it does not take) would hang the bot for good.
    fn stale_menu(&mut self, world: &World) -> Option<Step> {
        let Some(menu) = world.menu.as_ref().filter(|m| m.kind != "BobberBar") else {
            self.menu_since = None;
            return None;
        };
        let now = self.now();
        // a notice with nothing to choose should go at a click or two: some stay for good (a bedroom door's) and only
        // closing them works. (Cutscenes' lines are left to be clicked through.)
        let notice = menu.kind == "DialogueBox" && menu.responses.is_empty() && world.event.is_none();
        // a bedroom notice is closed at once: its walk steps onto the door again at every turn
        let bedroom = menu.kind == "DialogueBox" && menu.text.contains("not good enough friends");
        let patience = if bedroom {
            0.0
        } else if notice {
            NOTICE_PATIENCE
        } else {
            MENU_PATIENCE
        };
        let key = format!("{} {}", menu.kind, menu.text);
        match &self.menu_since {
            Some((seen, since)) if *seen == key => {
                if now - since < patience {
                    return None;
                }
            }
            _ => {
                self.menu_since = Some((key, now));
                return None;
            }
        }
        self.menu_since = None;
        let choices: Vec<&str> = menu.responses.iter().map(|r| r.key.as_str()).collect();
        log_warning!(LOG, "the {} has not gone away: closing it (text {:?}, choices {:?}, {})", menu.kind, menu.text, choices, menu.raw);
        // a bedroom the villager has not let the farmer into (the notice comes back at every try): the room is left
        // for the day, and its villagers wait for another one
        if bedroom {
            let here = world.player.location.clone();
            let at = world.player.pos();
            // the private door beside the farmer is the one the walk went through: walks keep out of it for the day
            if let Ok(grid) = self.maps.grid(&mut *self.game.borrow_mut(), &here) {
                for (x, y, action) in grid.actions.iter() {
                    if action.starts_with("Door ") && (x - at.0).abs() <= 1 && (y - at.1).abs() <= 1 {
                        self.maps.avoid_tile(&here, (*x, *y));
                    }
                }
            }
            self.maps.bar(&here);
        }
        // an errand that keeps bringing the same box back is going round in circles
        let under = format!("{} {} {}", menu.kind, menu.text, self.current.as_ref().map(|t| t.name()).unwrap_or_default());
        let times = match &self.closed {
            Some((seen, times)) if *seen == under => times + 1,
            _ => 1,
        };
        self.closed = Some((under, times));
        if times >= SAME_BOX_LIMIT {
            self.closed = None;
            if let Some(task) = self.current.take() {
                log_warning!(LOG, "dropping \"{}\": the same box keeps coming back", task.name());
            }
        }
        Some(Step::act("menu_close", json!({})))
    }

    /// The villagers shut in a room that were not got to lately: left out of the visits for a few days.
    fn refresh_unreachable(&mut self, world: &World) {
        let today = world.clock.days_played;
        self.progress.unreachable = self
            .mem
            .recall("unreachable")
            .as_object()
            .map(|known| known.iter().filter(|(_, day)| today - day.as_i64().unwrap_or(0) < UNREACHABLE_DAYS).map(|(name, _)| name.clone()).collect())
            .unwrap_or_default();
    }

    /// What the farm's chest holds now.
    fn look_in_chest(&mut self) -> Result<(), BotError> {
        let chests = self.game.borrow_mut().chests()?;
        self.storage = Storage::parse(&chests);
        Ok(())
    }

    fn begin_evening(&mut self, world: &World) {
        self.daylog.evening = true;
        if self.look_in_chest().is_err() {
            self.storage = None;
        }
        let Some(data) = self.data.as_ref() else { return };
        let inputs = Inputs { world, storage: self.storage.as_ref(), data, progress: &self.progress, knobs: &self.learner.knobs };
        self.queue.extend(plan::evening(&inputs, &self.mem));
    }

    /// A line left in the water by a task that is gone (a restart, a task dropped): finish with it, or no other task
    /// can move the player.
    fn leftover_fishing(&mut self, world: &World) -> Option<Step> {
        if self.current.as_ref().is_some_and(|t| t.fishes()) {
            return None;
        }
        match world.fishing.phase.as_str() {
            "caught" => Some(Step::Act(Action::bare("fish_ok"))),
            "waiting" => Some(Step::Act(Action::bare("fish_stop"))),
            "nibble" => Some(Step::Act(Action::bare("hook"))),
            "timing" | "casting" | "reeling" | "treasure" => Some(Step::Wait(0.5)),
            _ => None,
        }
    }

    /// A walk that stays on one tile is up against something: end it (the task sends another, round the tile ahead).
    fn jammed_walk(&mut self, world: &World) -> Option<Step> {
        if !world.player.walking || !world.player.can_move {
            self.walk_at = None;
            return None;
        }
        let (now, pos) = (self.now(), world.player.pos());
        match self.walk_at {
            Some((at, since)) if at == pos => {
                // (a backstop for walks no GoTo watches: a GoTo's own check comes first, and goes round what is in the way)
                if now - since < WALK_PATIENCE * 3.0 {
                    return None;
                }
            }
            _ => {
                self.walk_at = Some((pos, now));
                return None;
            }
        }
        self.walk_at = None;
        log_info!(LOG, "walk jammed at {} {:?}: ending it", world.player.location, pos);
        Some(Step::Act(Action::bare("unstick")))
    }

    /// Out of energy or badly hurt: eat something cheap that nothing else is waiting for.
    fn eat(&mut self, world: &World) -> Option<Step> {
        let p = &world.player;
        let health = p.health as f64 / p.max_health.max(1) as f64;
        let (dying, hurt) = (health < 0.25, health < EAT_HEALTH);
        if !(p.energy() < EAT_ENERGY || hurt) || !world.free() || p.walking || !world.fishing.phase.is_empty() || world.clock.time >= 2300 {
            return None;
        }
        // a monster upon the farmer would only knock the meal away: it is hit first, unless the next blow ends it
        if !dying && world.here.monsters.iter().any(|m| m.health > 0 && distance(p.pos(), (m.x, m.y)) <= MEAL_ROOM) {
            return None;
        }
        // what a bundle, a recipe or a friend is waiting for is not a snack (food for the Mines is)
        let keep = Keep::build(world, self.data.as_ref()?, &self.progress, self.storage.is_some());
        let spoken_for = |i: &Item| !keep.food.iter().any(|f| f == i.bare_id()) && keep.counts.get(i.bare_id()).is_some_and(|n| *n >= i.stack);
        let food = world
            .items()
            .filter(|i| i.edibility > 0 && i.kind == ItemKind::Object && (dying || i.price <= if hurt { MEAL_PRICE } else { SNACK_PRICE }))
            // the first of its kind is shipped, not eaten
            .filter(|i| dying || (i.stack >= 2 || !self.progress.shipped.is_missing(&i.id)) && !spoken_for(i))
            // hurt: what heals most; only tired: what is least missed
            .max_by_key(|i| if hurt { (i.edibility, -i.price) } else { (i.edibility * 100 / i.price.max(1), 0) })?;
        log_info!(LOG, "eating {} x{} (energy {:.0}, health {})", food.name, food.stack, p.stamina, p.health);
        Some(Step::act("eat", json!({"slot": food.slot})))
    }

    /// A player frozen for too long with nothing on screen to explain it: free it. A tool swing ends in under a second
    /// and a cutscene or menu shows; a swing that never ends (another mod fighting over the player, a broken animation)
    /// leaves the player unable to act for good, and every task waits for it forever.
    fn unstick(&mut self, world: &World) -> Option<Step> {
        let p = &world.player;
        let held = world.inventory.get(p.slot.max(0) as usize).and_then(|i| i.as_ref());
        // (a rod left "reeling" with no minigame on screen is stuck like anything else)
        let reeling = world.fishing.phase == "reeling";
        let fishing = !reeling && (!world.fishing.phase.is_empty() || held.is_some_and(|i| i.tool == Some(Tool::FishingRod)));
        if !(p.using_tool || !p.can_move) || p.walking || fishing || !world.ready {
            self.frozen_since = None;
            return None;
        }
        let now = self.now();
        let since = *self.frozen_since.get_or_insert(now);
        // a monster's hit can leave a swing unfinished, and monsters do not wait (but a meal takes a few seconds)
        let patience = if world.here.mine_level > 0 && !p.eating { self.args.unstick_after.min(MINE_PATIENCE) } else { self.args.unstick_after };
        if now - since < patience {
            return None;
        }
        self.frozen_since = None;
        log_warning!(
            LOG,
            "the player has been frozen for {:.0}s at {} {:?} (using a tool: {}, can move: {}); freeing it",
            now - since,
            p.location,
            p.pos(),
            p.using_tool,
            p.can_move
        );
        Some(Step::Act(crate::client::Action::bare("unstick")))
    }

    /// The watchdog: a frozen game, or a bot that gets nowhere.
    fn watch(&mut self, world: &World) -> Result<(), BotError> {
        let now = self.now();
        let w = &mut self.watchdog;
        if world.tick != w.tick || w.tick_since == 0.0 {
            w.tick = world.tick;
            w.tick_since = now;
        } else if now - w.tick_since > self.args.freeze_timeout {
            return Err(BotError::Frozen(format!("frame {} for {:.0}s", world.tick, now - w.tick_since)));
        }
        let print = Watchdog::fingerprint(world);
        if print != w.print || w.print_since == 0.0 {
            w.print = print;
            w.print_since = now;
            return Ok(());
        }
        if now - w.print_since < self.args.stuck_timeout {
            return Ok(());
        }
        w.strikes += 1;
        w.print_since = now;
        let strikes = w.strikes;
        let doing = self.current.as_ref().map_or("nothing".to_string(), |t| t.name());
        match strikes {
            1 => {
                log_warning!(LOG, "nothing has changed for {:.0}s while doing \"{doing}\"; dropping it", self.args.stuck_timeout);
                self.current = None;
                Ok(())
            }
            2 => {
                log_warning!(LOG, "still stuck; calling it a day");
                self.queue.clear();
                self.current = None;
                self.begin_evening(world);
                Ok(())
            }
            _ => {
                self.watchdog.strikes = 0;
                Err(BotError::Stuck(format!("at {} {:?} doing \"{doing}\"", world.player.location, world.player.pos())))
            }
        }
    }

    /// One line per day in days.jsonl.
    fn record_day(&self, world: &World, before: f64, after: f64) {
        let Some(dir) = &self.args.log_dir else { return };
        let line = json!({
            "at": base::local_timestamp(),
            "day": self.day,
            "date": world.clock.to_string(),
            "money": world.player.money,
            "perfection": (after * 100.0).round() / 100.0,
            "gained": ((after - before) * 100.0).round() / 100.0,
            "game_percent": self.progress.game_percent,
            "actions": self.actions,
            "blocks": self.daylog.blocks,
            "knobs": self.learner.knobs.to_json(),
        });
        let _ = std::fs::create_dir_all(dir);
        if let Ok(mut f) = std::fs::OpenOptions::new().create(true).append(true).open(dir.join("days.jsonl")) {
            let _ = writeln!(f, "{line}");
        }
    }
}

/// How a task ended, for the log: the game time, where, and how much it got done.
fn outcome(achieved: Option<i64>, world: &World) -> String {
    let time = world.clock.to_string();
    let time = time.split(' ').next_back().unwrap_or("");
    match achieved {
        Some(n) => format!(" [{time} {} {:?}, got {n}]", world.player.location, world.player.pos()),
        None => format!(" [{time} {} {:?}]", world.player.location, world.player.pos()),
    }
}

/// Outside the house's walls (a walk that ran on overnight): back to bed.
fn off_the_map(world: &World) -> Option<Step> {
    let p = &world.player;
    let outside = p.location == "FarmHouse" && world.here.width > 0 && (p.x < 0 || p.y < 0 || p.x >= world.here.width || p.y >= world.here.height);
    outside.then(|| Step::Act(Action::bare("unstick")))
}

/// Junk takes a slot and needs no walk to be rid of: thrown away as soon as the hands are free.
fn throw_away(world: &World) -> Option<Step> {
    if !world.free() || world.player.walking || !world.fishing.phase.is_empty() {
        return None;
    }
    let slots: Vec<i64> = world.items().filter(|i| crate::plan::keep::junk(i)).map(|i| i.slot).collect();
    (!slots.is_empty()).then(|| Step::act("trash", json!({ "slots": slots })))
}

fn weather_word(world: &World) -> &'static str {
    match world.clock.weather {
        crate::world::Weather::Sun => "sunny",
        crate::world::Weather::Rain => "rain",
        crate::world::Weather::Storm => "storm",
        crate::world::Weather::Snow => "snow",
        crate::world::Weather::Wind => "windy",
        crate::world::Weather::GreenRain => "green rain",
    }
}

/// The fishing state an action's answer carries.
pub fn parse_fishing(v: &Value) -> Fishing {
    World::parse(&json!({ "fishing": v })).fishing
}
