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
use crate::plan::{self, DayLog, Inputs};
use crate::tasks::{menus, upkeep::Sleep, Ctx, Maps, Memory, Step, Task};
use crate::world::{Fishing, Tool, World};
use crate::{log_debug, log_info, log_warning};

static LOG: Logger = Logger::new("sdvbot");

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
            speed: 10.0,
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

pub struct Bot {
    pub game: SharedGame,
    pub args: BotArgs,
    pub data: Option<GameData>,
    pub progress: Progress,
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
    /// days started since the bot started (for `--days`)
    pub days_started: i64,
    pub actions: i64,
    failures_in_a_row: i64,
    watchdog: Watchdog,
    /// since when (by the bot's clock) the player has looked frozen
    frozen_since: Option<f64>,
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
            learner,
            mem,
            maps: Maps::default(),
            queue: VecDeque::new(),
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
        if failed(&answer) {
            self.failures_in_a_row += 1;
            log_debug!(LOG, "   refused: {}", answer["error"].text());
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
            if world.title || !world.ready {
                return self.title(&world);
            }
            let step = if world.menu.is_some() || world.event.is_some() {
                self.frozen_since = None;
                self.with_ctx(&world, |task, ctx| task.and_then(|t| t.on_menu(ctx))).flatten().unwrap_or_else(|| menus::handle(&world))
            } else if let Some(step) = self.unstick(&world) {
                step
            } else {
                if world.clock.day_number() != self.day {
                    self.start_day(&world)?;
                }
                self.pick_task(&world);
                match self.with_ctx(&world, |task, ctx| task.map(|t| t.step(ctx))) {
                    Some(Some(step)) => step,
                    _ => return Ok(self.scaled(self.args.poll)),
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
                if answer["fishing"]["phase"].s() == "minigame" && world.menu.is_none() && self.current.is_some() {
                    world.fishing = parse_fishing(&answer["fishing"]);
                    world.tick = answer["tick"].int_or(world.tick);
                    return Ok(None);
                }
                Ok(Some(0.0))
            }
            Step::Wait(s) => Ok(Some(self.scaled(s.clamp(0.0, 2.0)))),
            Step::Done => {
                if let Some(task) = self.current.take() {
                    log_info!(LOG, "done: {}", task.name());
                    self.last_achieved = task.achieved();
                }
                Ok(Some(0.0))
            }
            Step::Fail(why) => {
                if let Some(task) = self.current.take() {
                    log_warning!(LOG, "gave up on \"{}\": {}", task.name(), why);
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
        self.mem.new_day(self.day);
        self.maps.forget();
        self.queue.clear();
        self.later.clear();
        self.current = None;
        self.block = None;
        log_info!(LOG, "=== {} ({}), {}g, Perfection {}", world.clock, weather_word(world), world.player.money, b.summary());
        let farm = match self.maps.grid(&mut *self.game.borrow_mut(), "Farm") {
            Ok(g) => Some(g),
            Err(e) => {
                log_warning!(LOG, "no farm map: {e}");
                None
            }
        };
        let data = self.data.as_ref().expect("loaded above");
        let inputs = Inputs { world, data, progress: &self.progress, knobs: &self.learner.knobs };
        let tasks = plan::morning(&inputs, &mut self.mem, farm.as_deref());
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
                log_info!(LOG, "out of time for \"{}\"", task.name());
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
        // a block that ended at once found nothing to do: not again today
        if let Some((label, started)) = self.block.take() {
            let quick = crate::world::minutes_of(now) - crate::world::minutes_of(started) < plan::EMPTY_BLOCK;
            if quick || self.last_achieved == Some(0) {
                self.daylog.exhausted.insert(label);
            }
        }
        self.last_achieved = None;
        // errands whose time has come go first, in the order they were planned
        let (due, waiting): (Vec<_>, Vec<_>) = std::mem::take(&mut self.later).into_iter().partition(|t| t.not_before().is_none_or(|at| now >= at - 30));
        self.later = waiting;
        for task in due.into_iter().rev() {
            self.queue.push_front(task);
        }
        // a queued errand that cannot start yet waits
        while let Some(task) = self.queue.pop_front() {
            if task.not_before().is_some_and(|at| now < at - 30) && !self.daylog.evening {
                log_info!(LOG, "later: {}", task.name());
                self.later.push(task);
                continue;
            }
            self.current = Some(task);
            break;
        }
        if self.current.is_none() {
            let cap = self.later.iter().filter_map(|t| t.not_before()).min();
            let Some(data) = self.data.as_ref() else { return };
            let inputs = Inputs { world, data, progress: &self.progress, knobs: &self.learner.knobs };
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

    fn begin_evening(&mut self, world: &World) {
        self.daylog.evening = true;
        let Some(data) = self.data.as_ref() else { return };
        let inputs = Inputs { world, data, progress: &self.progress, knobs: &self.learner.knobs };
        self.queue.extend(plan::evening(&inputs, &self.mem));
    }

    /// A player frozen for too long with nothing on screen to explain it: free it. A tool swing ends in under a second
    /// and a cutscene or menu shows; a swing that never ends (another mod fighting over the player, a broken animation)
    /// leaves the player unable to act for good, and every task waits for it forever.
    fn unstick(&mut self, world: &World) -> Option<Step> {
        let p = &world.player;
        let held = world.inventory.get(p.slot.max(0) as usize).and_then(|i| i.as_ref());
        let fishing = !world.fishing.phase.is_empty() || held.is_some_and(|i| i.tool == Some(Tool::FishingRod));
        if !(p.using_tool || !p.can_move) || p.walking || fishing || !world.ready {
            self.frozen_since = None;
            return None;
        }
        let now = self.now();
        let since = *self.frozen_since.get_or_insert(now);
        if now - since < self.args.unstick_after {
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
