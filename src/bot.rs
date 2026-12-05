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

use crate::base::{self, Interrupted};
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
use crate::world::{Item, ItemKind, Pos, Storage, Tool, World};
use crate::{log_debug, log_info, log_warning};

mod gap;
mod guard;
mod journal;
mod meals;
mod pack;
mod reports;
mod stuck;

/// The logger of this module.
static LOG: Logger = Logger::new("sdvbot");

/// Eat below this share of energy or health, anything worth no more than [`SNACK_PRICE`].
const EAT_ENERGY: f64 = 0.15;
/// The speed the bot's waits were tuned at: a wait is so many of its seconds, 120 of the game's pulse units each.
const PACE: f64 = 2.0;
/// Eat below this share of health.
const EAT_HEALTH: f64 = 0.4;
/// The longest wait (as a task's `Step::Wait`) while the farmer is in the middle of a swing or a meal: the bridge
/// answers the look the moment that ends (its mark has "using a tool", "free to move" and "eating"), so this is only
/// a cap. (Tasks asked to look again at once, or in a twentieth of a second, all through a swing or a meal: a look
/// after every one of the game's updates, and the fights and meals ran at a twentieth of the speed asked for.)
const BUSY_WAIT: f64 = 3.0;
/// Gold a food may cost to be eaten as a snack (more with a full purse).
const SNACK_PRICE: i64 = 90;
/// How early an errand sets off for a shop not yet open (hhmm): waiting at the door beats a long block started just
/// before, which the errand would then cut short.
const ERRAND_EARLY: i64 = 100;
/// An errand that must begin within this many minutes goes before a block for a quest off the board.
const PRESSED_MINUTES: i64 = 150;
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
/// Seconds a farmer who is eating is left to it before being taken for stuck. (The bridge finishes a meal cut off
/// by itself, and freeing one finishes it too, its energy and health given: at forty-five a farmer whose meal had
/// been cut off stood in the Skull Cavern among its monsters for game hours, and the meal was lost.)
const EATING_PATIENCE: f64 = 8.0;

/// The game, shared with the supervisor (which pings it) and with tests (which read what their fake game was asked).
pub type SharedGame = Rc<RefCell<dyn Game>>;

/// What ends the loop early; the supervisor tells them apart.
#[derive(Clone, Debug, PartialEq, thiserror::Error)]
pub enum BotError {
    /// The bridge stopped answering.
    #[error("the game is not answering: {0}")]
    Unavailable(#[from] GameUnavailable),
    /// The game's frame counter stopped: it is hung.
    #[error("the game froze: {0}")]
    Frozen(String),
    /// Nothing the bot tried changed anything for too long.
    #[error("stuck: {0}")]
    Stuck(String),
    /// Ctrl+C or SIGTERM.
    #[error("interrupted")]
    Interrupted,
}

impl From<Interrupted> for BotError {
    fn from(_: Interrupted) -> Self {
        BotError::Interrupted
    }
}

/// How the bot plays.
#[derive(Clone, Debug)]
pub struct BotArgs {
    /// where the logs and what is learned are kept (`None`: nowhere, as in tests)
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
    /// how many times faster than normal the game may run (the bridge runs extra updates between two pictures, in
    /// step with the bot), and the pictures drawn a second (0: the screen's own rate)
    pub speed: f64,
    /// the same on the farm itself (the heaviest place to draw)
    pub farm_speed: f64,
    /// pictures drawn a second (0: the screen's own rate)
    pub fps: i64,
    /// the save to load (default: the first the title screen lists)
    pub save: Option<String>,
    /// names for a new farm when there is no save (no farmer's name: a random one of the farmer's sex)
    pub farmer: String,
    /// the new farm's name
    pub farm: String,
    /// a new farm's farmer is a woman (the default is a man)
    pub female: bool,
    /// play to be watched: the bridge shows a mouse pointer and opens the game's menus for what is done with items
    pub human: bool,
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
            speed: 60.0,
            farm_speed: 60.0,
            fps: 0,
            save: None,
            farmer: String::new(),
            farm: "Ferris".to_string(),
            female: false,
            human: false,
        }
    }
}

/// Watches for a game or a bot that has stopped moving.
#[derive(Clone, Debug, Default)]
struct Watchdog {
    /// the last frame counter seen
    tick: i64,
    /// when it last changed (the bot's clock; 0: not yet seen)
    tick_since: f64,
    /// a fingerprint of what the bot sees that should change as it plays
    print: u64,
    /// when that fingerprint last changed (the bot's clock; 0: not yet seen)
    print_since: f64,
    /// how many times in a row nothing changed for the stuck timeout
    strikes: i64,
}

impl Watchdog {
    /// What the bot sees that should change while it plays. (Not the clock: it runs whether the bot gets anywhere
    /// or not. The longest honest wait, for a shop to open, is under two real minutes.)
    fn fingerprint(world: &World) -> u64 {
        let items: String = world.items().map(|i| format!("{}:{}", i.id, i.stack)).collect::<Vec<_>>().join(",");
        // (an arcade game is progress of its own: its waves, monsters and coins, while the farmer stands still)
        let arcade = match &world.minigame {
            None => String::new(),
            Some(g) => format!("{}:{}:{}:{}:{}:{}:{}:{}", g.world, g.wave, g.monsters, g.coins, g.lives, g.x, g.y, g.frame),
        };
        let key = format!(
            "{}|{}|{}|{}|{}|{}|{}|{}|{}",
            world.player.location,
            world.player.x,
            world.player.y,
            world.clock.day_number(),
            world.player.money,
            items,
            world.menu.as_ref().map_or("", |m| &m.kind),
            world.fishing.phase,
            arcade
        );
        base::fnv1a(key.as_bytes())
    }
}

/// Minutes of slack before a shop shuts under which its errand goes ahead of nearer ones.
const URGENT_MINUTES: i64 = 120;
/// Steps a quest's errand counts as nearer than it is.
const QUEST_AHEAD: i64 = 90;

/// The bot: what it knows of the game, the day's plan, and the task in hand, played one look at a time.
pub struct Bot {
    /// the game it plays (the bridge's client, or a test's fake)
    pub game: SharedGame,
    /// how it plays
    pub args: BotArgs,
    /// the game's own data tables, read once a save is loaded
    pub data: Option<GameData>,
    /// Perfection and the collections, as last read
    pub progress: Progress,
    /// the farm's chest, read each morning and before the evening
    pub storage: Option<Storage>,
    /// the planner's tuned settings
    pub learner: Learner,
    /// what is remembered across days and restarts
    pub mem: Memory,
    /// the locations' tile maps and routes, as read
    pub maps: Maps,
    /// the day's errands still to do, in order
    pub queue: VecDeque<Box<dyn Task>>,
    /// tasks waiting for their start time (a shop's opening)
    pub later: Vec<Box<dyn Task>>,
    /// the task in hand
    pub current: Option<Box<dyn Task>>,
    /// the activity block running: its label and the time it started
    block: Option<(String, i64)>,
    /// the game data was read on the title screen: read it again once a save is loaded (its bundles are its own)
    reload_data: bool,
    /// what the task that just ended got done (`Task::achieved`)
    last_achieved: Option<i64>,
    /// what happened today (blocks tried, walks, the evening begun)
    pub daylog: DayLog,
    /// the day the plan is for
    pub day: i64,
    /// villagers stopped for a word on the way today
    chatted: std::collections::HashSet<String>,
    /// what fills the wait for a door to open: (its kind, when it began), and the kinds that found nothing to do today
    gap: Option<(&'static str, i64)>,
    /// the kinds of filler that found nothing to do today
    gap_tried: std::collections::HashSet<&'static str>,
    /// steps to the errand `nearest_errand` last put first
    front_steps: i64,
    /// days started since the bot started (for `--days`)
    pub days_started: i64,
    /// actions sent to the game so far
    pub actions: i64,
    /// actions in a row the game did not take
    failures_in_a_row: i64,
    /// the watchdog for a frozen game or a bot that gets nowhere
    watchdog: Watchdog,
    /// since when (by the bot's clock) the player has looked frozen
    frozen_since: Option<f64>,
    /// when the journal was last read and polled
    journal: journal::Journal,
    /// when the farmer last ate (the bot's clock)
    ate_at: f64,
    /// watches for monsters near the farmer
    guard: guard::Guard,
    /// dead time and repeated actions, for the log
    stalls: crate::stalls::Stalls,
    /// where a walk was last seen, and since when
    walk_at: Option<(Pos, f64)>,
    /// the menu on screen, and since when
    menu_since: Option<(String, f64)>,
    /// the last box that had to be closed, under which errand, and how many times running
    closed: Option<(String, u32)>,
    /// the dialogue box up at the last look, and how many times each (errand, text) appeared today (the day)
    last_box: Option<String>,
    /// the day, and how many times each (errand, text) dialogue box appeared on it
    boxes: (i64, std::collections::HashMap<(String, String), u32>),
    /// the last of the bridge's red messages and slow ten-minute steps logged (-1: none read yet)
    red_seen: i64,
    /// the last of the bridge's slow ten-minute steps logged (-1: none read yet)
    slow_seen: i64,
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
    /// looks taken so far
    pub steps: u64,
}

impl Bot {
    /// A bot for this game, with nothing planned yet: the first look reads the game and plans the day.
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
            gap: None,
            gap_tried: Default::default(),
            front_steps: 0,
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
            journal: Default::default(),
            ate_at: 0.0,
            guard: Default::default(),
            walk_at: None,
            menu_since: None,
            closed: None,
            red_seen: -1,
            slow_seen: -1,
            last_box: None,
            boxes: (0, std::collections::HashMap::new()),
            new_day_looks: 0,
            opening_looks: 0,
            clock: base::clock,
            sleeper: base::sleep,
            step_limit: None,
            steps: 0,
        }
    }

    /// The bot's clock, in real seconds.
    fn now(&self) -> f64 {
        (self.clock)()
    }

    /// A wait meant for a game at normal speed, in the bot's own seconds: half as long (the bot was tuned on a game
    /// at double speed, and its seconds are the game's time since: see `base::clock`), but at least a frame or so.
    fn scaled(&self, seconds: f64) -> f64 {
        if seconds <= 0.0 {
            return 0.0;
        }
        (seconds / PACE).max(0.02)
    }

    /// Send this action to the game and return its answer, counting it and the failures in a row.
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
                log_info!(LOG, "refused: {said} -> {}", crate::client::refusal(&answer));
            } else {
                log_debug!(LOG, "   refused: {}", crate::client::refusal(&answer));
            }
        } else {
            self.failures_in_a_row = 0;
        }
        Ok(answer)
    }

    /// Play until `days` more days have started (forever if None).
    pub fn run(&mut self, days: Option<i64>) -> Result<(), BotError> {
        let (start, mut wait) = (self.days_started, 0.0);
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
            // the wait before this look is spent inside the game, in its own time (a game that cannot: slept through)
            let waited = self.game.borrow_mut().state_after((wait * PACE * 60.0).round() as i64);
            let raw = match waited {
                Some(raw) => raw?,
                None => {
                    if wait > 0.0 {
                        (self.sleeper)(wait)?;
                    }
                    self.game.borrow_mut().state()?
                }
            };
            let began = base::monotonic();
            let mut world = World::parse(&raw);
            crate::plan::goals::hold(&mut world, &mut self.mem);
            wait = self.step(world)?;
            self.stalls.took(base::monotonic() - began);
        }
    }

    /// One look at the game and what follows from it; returns how long to wait before the next look.
    pub fn step(&mut self, mut world: World) -> Result<f64, BotError> {
        loop {
            self.watch(&world)?;
            self.reports(&world);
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
            } else if let Some(step) = self.repeated_box(&world) {
                step
            } else if world.menu.is_some() || world.event.is_some() {
                self.new_day_looks = 0;
                self.frozen_since = None;
                // on a festival's ground the errand in hand is the festival, whatever the day's plan was
                if let Some(task) = crate::tasks::fest::errand(&world, self.current.as_ref().map(|t| t.name())) {
                    log_info!(LOG, "at a festival: the errand in hand is \"{}\"", task.name());
                    self.current = Some(task);
                }
                self.maps.cart_answer(&world).or_else(|| self.with_ctx(&world, |task, ctx| task.and_then(|t| t.on_menu(ctx))).flatten()).unwrap_or_else(|| menus::handle(&world))
            } else if let Some(step) = off_the_map(&world).or_else(|| self.jammed_walk(&world)).or_else(|| self.unstick(&world)).or_else(|| self.standstill(&world)) {
                step
            } else if let Some(step) = self.journal_news(&world) {
                step
            } else if let Some(step) = self.eat(&world).or_else(|| self.guard(&world)) {
                step
            } else if let Some(step) = throw_away(&world, &self.progress.quests.kept()).or_else(|| meals::wear(&world)) {
                step
            } else if let Some(step) = self.read(&world) {
                step
            } else {
                if world.clock.day_number() != self.day {
                    // the night's screens (shipping, level ups) can come up a moment after the new date shows: a day
                    // planned then has its first walks run into them
                    self.new_day_looks += 1;
                    // (nor one planned while the clock still shows the night before: seen once with the new date and
                    // 24:00, and the day was spent "heading to bed")
                    if self.day > 0 && (self.new_day_looks <= NIGHT_SETTLE || world.clock.time >= 2400) {
                        return Ok(0.5);
                    }
                    self.new_day_looks = 0;
                    self.start_day(&world)?;
                }
                self.pick_task(&world);
                self.chat_on_the_way(&world);
                self.forage_on_the_way(&world);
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
                // (a blow or a press that fell "out of reach" in the Mines or on a day's trip: the farmer was pushed
                // by a monster, or still sliding, when it was sent. Not a refusal to give the trip up for: six of
                // them in a second dropped two days in the desert and Mr. Qi's floor of the Mines, three from its
                // end. The next look is taken a moment later, from where the farmer has come to rest)
                if crate::client::refusal(&answer).contains("out of reach") && self.current.as_ref().is_some_and(|t| t.stands_by()) {
                    self.failures_in_a_row = 0;
                    return Ok(Some(0.3));
                }
                if self.failures_in_a_row >= 6 {
                    if let Some(task) = self.current.take() {
                        log_warning!(LOG, "dropping \"{}\": six actions in a row refused (last: {} -> {})", task.name(), action, crate::client::refusal(&answer));
                    }
                    self.failures_in_a_row = 0;
                }
                // the minigame answers with its next frame: play it without a full look
                let said = crate::client::Answer::of(&answer);
                if let Some(fishing) = said.fishing.filter(|f| f.phase == "minigame" && world.menu.as_ref().is_none_or(|m| m.kind == "BobberBar") && self.current.is_some()) {
                    world.fishing = fishing;
                    world.tick = said.tick.unwrap_or(world.tick);
                    return Ok(None);
                }
                Ok(Some(0.0))
            }
            Step::Wait(s) if busy(world) => Ok(Some(self.scaled(s.max(BUSY_WAIT)))),
            Step::Wait(s) if s <= 0.0 && self.stalls.again() => Ok(None),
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

    /// Load the game's data files once (from the cache in the log directory when it has them).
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
            log_warning!(LOG, "the title screen refused {}: {}", action.name, crate::client::refusal(&answer));
        }
        Ok(3.0)
    }

    /// The action that starts a new farm with the chosen farmer and farm.
    fn new_farm(&self) -> Action {
        Action::new("new_game", json!({"name": self.args.farmer, "farm": self.args.farm, "male": !self.args.female, "favorite": "Perfection", "farm_type": 0, "skip_intro": true}))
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
        self.gap_tried.clear();
        log_info!(LOG, "=== {} ({}), {}g, Perfection {}", world.clock, weather_word(world), world.player.money, b.summary());
        // grandpa's judging, from the autumn before it (the third year's first morning) until his statue is taken
        let judging = world.clock.year >= 3 || world.clock.year == 2 && matches!(world.clock.season, crate::world::Season::Fall | crate::world::Season::Winter);
        if judging && !self.progress.statue {
            let p = self.progress.grandpa_points;
            let candles = if p >= 12 {
                4
            } else if p >= 8 {
                3
            } else if p >= 4 {
                2
            } else {
                1
            };
            log_info!(LOG, "grandpa: {p} points today ({candles} candles if judged now; four from 12), his verdict {} candles", self.progress.grandpa);
        }
        let farm = match self.maps.grid(&mut *self.game.borrow_mut(), "Farm") {
            Ok(g) => Some(g),
            Err(e) => {
                log_warning!(LOG, "no farm map: {e}");
                None
            }
        };
        self.refresh_unreachable(world);
        let Some(data) = self.data.as_ref() else {
            log_warning!(LOG, "no game data to plan the day by");
            return Ok(());
        };
        let inputs = Inputs { world, storage: self.storage.as_ref(), data, progress: &self.progress, knobs: &self.learner.knobs };
        let tasks = plan::morning(&inputs, &mut self.mem, farm.as_deref());
        self.daylog.want_chest = self.mem.recall("chest").is_null();
        self.daylog.junk = plan::junk_now(&self.mem, world);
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
        if let Some(out) = crate::tasks::town::submarine::shut_in(world, self.current.as_deref()) {
            self.queue.extend(self.current.replace(out));
        }
        if let Some(out) = crate::tasks::home::arcade::shut_in(world, self.current.as_deref()) {
            self.queue.extend(self.current.replace(out));
        }
        if self.current.is_some() {
            return;
        }
        self.maps.to_festival = false;
        let now = world.clock.time;
        // a block that got nothing done found nothing to do: not again today
        if let Some((label, started)) = self.block.take() {
            let quick = crate::world::minutes_of(now) - crate::world::minutes_of(started) < plan::EMPTY_BLOCK;
            // (a full backpack is not the block's fault: it may be tried again once there is room)
            // (but a round of visits carries nothing home: found idle with a full pack it was begun again at once, a
            // thousand times in an afternoon in the sewer)
            let full = world.free_slots() == 0 && label != plan::TIDY && !label.starts_with("visit");
            if world.free_slots() == 0 && label == plan::TIDY {
                self.daylog.stayed_full += 1;
            }
            if self.last_achieved.map_or(quick, |n| n <= 0) && !full {
                self.daylog.exhausted.insert(label);
            }
        }
        self.last_achieved = None;
        // errands whose time has come go first, in the order they were planned
        let (due, waiting): (Vec<_>, Vec<_>) = std::mem::take(&mut self.later).into_iter().partition(|t| !pack::too_early(t.as_ref(), now));
        self.later = waiting;
        for task in due.into_iter().rev() {
            self.queue.push_front(task);
        }
        // (late: what is not done at home waits for tomorrow. Back from the Fair at ten, the Secret Woods' log was set
        // out for, and bed was after midnight)
        if now >= plan::LAST_ERRAND && !self.daylog.evening {
            self.queue.retain(|t| t.place().is_some_and(|p| matches!(p.as_str(), "Farm" | "FarmHouse")));
        }
        // by the chest with errands waiting: what they will want out of it is taken along in one visit
        if let Some(task) = self.pack(world) {
            log_info!(LOG, "start: {}", task.name());
            self.current = Some(task);
            return;
        }
        // of the errands that can start now, the nearest goes first (one whose shop shuts soon before all)
        if !self.daylog.evening {
            if let Some(i) = self.nearest_errand(world).filter(|i| *i > 0) {
                if let Some(task) = self.queue.remove(i) {
                    self.queue.push_front(task);
                }
            }
            // the farm's round done and the journal's own errands walked: a quest off the board that takes a block
            // of the day has its block now, and the town's errands after
            let front = self.queue.front().map(|t| (t.name(), t.for_quest(), t.place()));
            let farm = front
                .as_ref()
                .is_some_and(|(name, quest, place)| *quest || pack::FARM_FIRST.iter().any(|f| name.starts_with(f)) || place.as_deref().is_some_and(|p| matches!(p, "Farm" | "FarmHouse")));
            // (not with a shop about to shut on an errand waiting: the seeds are bought first)
            let pressed = self.queue.iter().any(|t| t.start_by().is_some_and(|by| crate::world::minutes_of(by) - crate::world::minutes_of(now) < PRESSED_MINUTES));
            // (nor with an errand a few steps off: Pierre's door was seven steps away when a block for the board's
            // quest was begun instead, with a walk home first)
            if !farm && !pressed && self.front_steps > pack::AT_HAND {
                self.daylog.walks = self.walks(world);
                if let Some(data) = self.data.as_ref() {
                    let inputs = Inputs { world, storage: self.storage.as_ref(), data, progress: &self.progress, knobs: &self.learner.knobs };
                    // (a block of the Mines until four left Clint's counter shut and the ore unbought)
                    // (and every errand with an hour to keep wants its own walk: the block ends forty minutes sooner for
                    // each after the first. With five waiting and the block run to ten to four, Willy, the museum and
                    // Clint were all walked to and found shut)
                    let hours: Vec<i64> = self.queue.iter().chain(self.later.iter()).filter(|t| !t.for_quest()).filter_map(|t| t.start_by()).collect();
                    let shops = hours.iter().min().map(|first| crate::world::time_of(crate::world::minutes_of(*first) - 40 * (hours.len() as i64 - 1)));
                    if let Some((task, label)) = plan::urgent_block(&inputs, &mut self.daylog, shops) {
                        log_info!(LOG, "next: {label} (for a quest off the board, ahead of the errands)");
                        self.block = Some((label, now));
                        self.current = Some(task);
                        log_info!(LOG, "start: {}", self.current.as_ref().map(|t| t.name()).unwrap_or_default());
                        return;
                    }
                }
            }
        }
        // (room in the pack before the farm is left; then) an errand whose door is not open yet: the wait is put to
        // use, not stood out at the door
        if let Some(task) = self.room_to_leave(world).or_else(|| self.fill_gap(world)).filter(|_| !self.daylog.evening) {
            log_info!(LOG, "start: {}", task.name());
            self.current = Some(task);
            return;
        }
        // a queued errand that cannot start yet waits
        while let Some(task) = self.queue.pop_front() {
            if pack::too_early(task.as_ref(), now) && !self.daylog.evening {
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
            // (errands that turned out to have nothing to do hold no block to their hours)
            let mut later = std::mem::take(&mut self.later);
            self.with_ctx(world, |_, ctx| later.retain(|t| !t.pointless(ctx)));
            self.later = later;
            let cap = pack::block_cap(&self.later);
            // villagers that failed a visit a moment ago are left out of the next round too
            self.refresh_unreachable(world);
            (self.daylog.walks, self.daylog.home) = (self.walks(world), self.home_walks(world));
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

    /// The evening begins: look in the chest and queue the evening's errands.
    fn begin_evening(&mut self, world: &World) {
        self.daylog.evening = true;
        if self.look_in_chest().is_err() {
            self.storage = None;
        }
        let Some(data) = self.data.as_ref() else { return };
        let inputs = Inputs { world, storage: self.storage.as_ref(), data, progress: &self.progress, knobs: &self.learner.knobs };
        self.queue.extend(plan::evening(&inputs, &self.mem));
    }

    /// One line per day in days.jsonl.
    fn record_day(&self, world: &World, before: f64, after: f64) {
        let Some(dir) = &self.args.log_dir else { return };
        let record = DayRecord {
            at: base::local_timestamp(),
            day: self.day,
            date: world.clock.to_string(),
            money: world.player.money,
            perfection: (after * 100.0).round() / 100.0,
            gained: ((after - before) * 100.0).round() / 100.0,
            game_percent: self.progress.game_percent,
            actions: self.actions,
            blocks: self.daylog.blocks.iter().map(|(k, v)| (k.clone(), *v)).collect(),
            knobs: self.learner.knobs.clone(),
            grandpa: Grandpa { candles: self.progress.grandpa, points: self.progress.grandpa_points },
        };
        let _ = std::fs::create_dir_all(dir);
        if let (Ok(line), Ok(mut f)) = (serde_json::to_string(&record), std::fs::OpenOptions::new().create(true).append(true).open(dir.join("days.jsonl"))) {
            let _ = writeln!(f, "{line}");
        }
    }
}

/// One day as `days.jsonl` keeps it.
#[derive(Clone, Debug, serde::Serialize, serde::Deserialize)]
pub struct DayRecord {
    /// When the line was written (local time).
    pub at: String,
    /// The day of the save, counted from its first.
    pub day: i64,
    /// The game's date and time (`Y2 spring 3 06:00`).
    pub date: String,
    /// Gold in the purse.
    pub money: i64,
    /// Perfection, in percent.
    pub perfection: f64,
    /// Perfection gained since the day before, in percent.
    pub gained: f64,
    /// Perfection as the game itself reckons it (a fraction).
    pub game_percent: f64,
    /// Actions sent to the game so far.
    pub actions: i64,
    /// The activity blocks played, and how often.
    pub blocks: std::collections::BTreeMap<String, i64>,
    /// The planner's settings in force.
    pub knobs: crate::learn::Knobs,
    /// Grandpa's verdict and the points he would count today.
    pub grandpa: Grandpa,
}

/// Grandpa's evaluation: his verdict in candles (0 before the third year's), and the points he would count today.
/// (No run kept them, and the last two each spent a year of diamonds on re-judgings.)
#[derive(Clone, Debug, serde::Serialize, serde::Deserialize)]
pub struct Grandpa {
    /// Candles lit at his verdict.
    pub candles: i64,
    /// Points he would count today.
    pub points: i64,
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

/// The farmer is in the middle of something no action can cut into (a swing, a meal, a moment held still), with no
/// menu, cutscene or line in the water: the next look can wait for it to end.
fn busy(world: &World) -> bool {
    world.ready && world.menu.is_none() && world.event.is_none() && world.fishing.phase.is_empty() && world.minigame.is_none() && (world.player.using_tool || !world.player.can_move)
}

/// Outside the house's walls (a walk that ran on overnight): back to bed.
fn off_the_map(world: &World) -> Option<Step> {
    let p = &world.player;
    let outside = p.location == "FarmHouse" && world.here.width > 0 && (p.x < 0 || p.y < 0 || p.x >= world.here.width || p.y >= world.here.height);
    outside.then(|| Step::Act(Action::bare("unstick")))
}

/// Junk takes a slot and needs no walk to be rid of: thrown away as soon as the hands are free.
/// (Never what a quest asks for: Evelyn's Joja Cola, bought at the counter, was in the bin before the door.)
fn throw_away(world: &World, asked: &[(String, i64)]) -> Option<Step> {
    if !world.free() || world.player.walking || !world.fishing.phase.is_empty() {
        return None;
    }
    let slots: Vec<i64> = world.items().filter(|i| crate::plan::keep::junk(i) && !asked.iter().any(|(id, _)| id == i.bare_id())).map(|i| i.slot).collect();
    (!slots.is_empty()).then(|| Step::act("trash", json!({ "slots": slots })))
}

/// The weather as a word for the log.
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
