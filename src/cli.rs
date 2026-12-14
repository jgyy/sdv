//! The command line.
//!
//! ```text
//! sdvbot [OPTIONS] [run]                      play forever (launching the game as needed)
//! sdvbot status                               Perfection, part by part, from the running game
//! sdvbot install-mod                          build the bridge and install it into the game's Mods folder
//! sdvbot service ACTION                       install | status | start | stop | enable | disable the background service
//! sdvbot route [FROM TO | order START STOP..] simulate walks on the running game's maps
//! sdvbot keep | gifts | blocks | achievements what the planner makes of the running game
//! sdvbot agenda [all]                         the season's agenda: today's, or every season's first day
//! sdvbot seeds [SEASON DAY GOLD TILES]        what would be bought at Pierre's
//! sdvbot almanac [PLACE] [--sells NAME]       what is known of the desert, Ginger Island and the volcano
//! ```

use std::cell::RefCell;
use std::path::PathBuf;
use std::rc::Rc;

use clap::{ArgAction, Parser, Subcommand};

use crate::awake::KeepAwake;
use crate::base;
use crate::bot::{Bot, BotArgs, SharedGame};
use crate::client::{Client, Game, DEFAULT_PORT};
use crate::data::perfection::Progress;
use crate::logging::{self, Handler, Level, RotatingFile, Sink};
use crate::supervisor::{self, RealHost, Supervisor, SupervisorArgs};

/// The command line: what to do, and how the bot plays (the options go before or after the subcommand).
#[derive(Parser, Clone, Debug, PartialEq)]
#[command(name = "sdvbot", version, about = "Plays Stardew Valley around the clock, working towards 100% Perfection.", long_about = None)]
pub struct Args {
    /// What to do (default: play)
    #[command(subcommand)]
    pub command: Option<Command>,
    /// Stop after N more in-game days
    #[arg(long, global = true, value_name = "N")]
    pub days: Option<i64>,
    /// The save folder to load (default: the most recently played)
    #[arg(long, global = true, value_name = "NAME")]
    pub save: Option<String>,
    /// The farmer's name for a new farm (default: a random man's name, a woman's with --female)
    #[arg(long, global = true, value_name = "NAME", default_value = "")]
    pub farmer: String,
    /// The farm's name for a new farm
    #[arg(long, global = true, value_name = "NAME", default_value = "Ferris")]
    pub farm: String,
    /// A new farm's farmer is a woman (default: a man)
    #[arg(long, global = true)]
    pub female: bool,
    /// Start and stop the game (off with --no-launch: start it yourself, with SMAPI)
    #[arg(long = "no-launch", global = true, action = ArgAction::SetFalse)]
    pub launch: bool,
    /// Rebuild the bridge mod by itself (off with --no-heal)
    #[arg(long = "no-heal", global = true, action = ArgAction::SetFalse)]
    pub heal: bool,
    /// How to start the game (default: SMAPI in the game folder, else through Steam)
    #[arg(long, global = true, value_name = "CMD")]
    pub launch_cmd: Option<String>,
    /// The game's folder (default: $SDV_GAME_DIR or Steam's; on macOS the bundle or its Contents/MacOS)
    #[arg(long, global = true, value_name = "DIR", default_value_os_t = supervisor::default_game_dir())]
    pub game_dir: PathBuf,
    /// Draw the planner's settings by Thompson sampling (off with --no-tuning: always the defaults)
    #[arg(long = "no-tuning", global = true, action = ArgAction::SetFalse)]
    pub tune: bool,
    /// Seconds without any change before the bot counts as stuck
    #[arg(long, global = true, value_name = "SECONDS", default_value_t = 240.0)]
    pub stuck_timeout: f64,
    /// Show the bot's mouse and open the game's menus for what it does with items, as a person playing would (off
    /// with --no-human: nothing is shown, and the game runs as fast as it can)
    #[arg(long = "no-human", global = true, action = ArgAction::SetFalse)]
    pub human: bool,
    /// Run the game up to N times faster than normal (1 is normal speed; default: 1, or 60 with --no-human). The game
    /// and the bot keep in step, so the bot plays the same at any speed; how fast the game really runs is up to the
    /// machine
    #[arg(long, global = true, value_name = "N", value_parser = speed)]
    pub speed: Option<f64>,
    /// The same on the farm itself
    #[arg(long, global = true, value_name = "N", default_value_t = 60.0, value_parser = farm_speed)]
    pub farm_speed: f64,
    /// Pictures drawn a second (0: the screen's own refresh rate; the game's updates do not depend on it)
    #[arg(long, global = true, value_name = "N", default_value_t = 0)]
    pub fps: i64,
    /// Where the bridge listens
    #[arg(long, global = true, default_value = "127.0.0.1")]
    pub host: String,
    /// The bridge's port
    #[arg(long, global = true, default_value_t = DEFAULT_PORT)]
    pub port: u16,
    /// Logs and what is learned
    #[arg(long, global = true, value_name = "DIR", default_value_os_t = base::default_state_dir())]
    pub log_dir: PathBuf,
    /// Log every action
    #[arg(short, long, global = true)]
    pub verbose: bool,
}

/// The speed of a game played at full tilt, with nobody to watch it.
const FULL_SPEED: f64 = 60.0;

impl Args {
    /// The speed asked for; unasked, the game's own when the bot is watched and full tilt when it is not.
    pub fn game_speed(&self) -> f64 {
        self.speed.unwrap_or(if self.human { 1.0 } else { FULL_SPEED })
    }
}

/// What the program is asked to do.
#[derive(Subcommand, Clone, Debug, PartialEq)]
pub enum Command {
    /// Play forever, launching and restarting the game as needed (the default)
    Run,
    /// Show Perfection, part by part, from the running game
    Status,
    /// Build the bridge mod and install it into the game's Mods folder
    InstallMod,
    /// Install, start, stop, enable or disable the background service (systemd on Linux, launchd on macOS)
    Service {
        /// What to do with the service
        #[command(subcommand)]
        action: crate::service::ServiceAction,
    },
    /// Simulate walks on the running game's maps: one walk, a round of stops, or every pair of the usual stops
    Route(RouteArgs),
    /// What the backpack rules make of the running game's pack (sell, store, trash)
    Keep,
    /// The gifts the villagers would be given today
    Gifts,
    /// The season's agenda: today's, or every season's first day
    Agenda {
        /// `all`: every season's first day instead of today
        #[arg(value_enum)]
        scope: Option<AgendaScope>,
    },
    /// Every achievement still to earn, with how far it has got
    Achievements,
    /// The activity blocks the planner would weigh now
    Blocks,
    /// What would be bought at Pierre's: today, or on another day with another purse and plot
    Seeds(SeedsArgs),
    /// How a hall of machines (the cellar, a shed) would be laid out, from the running game's map
    Hall {
        /// The hall's location (`Cellar`, or a shed's own name as `status` lists it)
        location: String,
    },
    /// What the almanac holds of the far places (the desert and its cavern, Ginger Island, the volcano): their rules,
    /// their counters and what each sells, their monsters and what is found there
    Almanac(AlmanacArgs),
}

/// `sdvbot almanac`: the pages to show, or a thing to look up.
#[derive(clap::Args, Clone, Debug, PartialEq)]
pub struct AlmanacArgs {
    /// Only the pages whose name holds this (desert, cavern, island, office, qi, volcano)
    pub place: Option<String>,
    /// Where a thing is sold, instead of the pages (its name, or its qualified id)
    #[arg(long, value_name = "NAME")]
    pub sells: Option<String>,
    /// Only what is on offer today (the day is read from the running game)
    #[arg(long)]
    pub today: bool,
}

/// `sdvbot route`: what to simulate (nothing: every pair of the usual stops).
#[derive(clap::Args, Clone, Debug, PartialEq)]
#[command(args_conflicts_with_subcommands = true)]
pub struct RouteArgs {
    /// A round of stops instead of one walk
    #[command(subcommand)]
    pub order: Option<RouteOrder>,
    /// Where the walk starts (a location, or `Location:x,y`)
    #[arg(requires = "to")]
    pub from: Option<String>,
    /// Where it ends
    pub to: Option<String>,
}

/// `sdvbot route order`: a round of stops.
#[derive(Subcommand, Clone, Debug, PartialEq)]
pub enum RouteOrder {
    /// The stops in the order given against the shortest order, from a start
    Order {
        /// Where the round starts
        start: String,
        /// The stops (two at least)
        #[arg(required = true, num_args = 2..)]
        stops: Vec<String>,
    },
}

impl RouteArgs {
    /// The simulator's question.
    fn query(&self) -> crate::nav::sim::RouteQuery {
        use crate::nav::sim::RouteQuery;
        match (&self.order, &self.from, &self.to) {
            (Some(RouteOrder::Order { start, stops }), _, _) => RouteQuery::Order(std::iter::once(start.clone()).chain(stops.iter().cloned()).collect()),
            (None, Some(from), Some(to)) => RouteQuery::Pair(from.clone(), to.clone()),
            _ => RouteQuery::All,
        }
    }
}

/// `sdvbot agenda`'s scope.
#[derive(clap::ValueEnum, Clone, Copy, Debug, PartialEq, Eq)]
pub enum AgendaScope {
    /// Every season's first day
    All,
}

/// `sdvbot seeds`: another day to plan the seeds of, or nothing for today.
#[derive(clap::Args, Clone, Debug, PartialEq)]
pub struct SeedsArgs {
    /// The season (spring, summer, fall or autumn, winter)
    #[arg(requires_all = ["day", "gold", "tiles"], value_parser = season)]
    pub season: Option<String>,
    /// The day of the season
    pub day: Option<i64>,
    /// The gold in the purse
    pub gold: Option<i64>,
    /// The plot's empty tiles
    pub tiles: Option<usize>,
}

/// `--speed`: a number from 1 to 100.
fn speed(v: &str) -> Result<f64, String> {
    let n: f64 = v.parse().map_err(|_| format!("not a number: {v}"))?;
    if (1.0..=100.0).contains(&n) {
        Ok(n)
    } else {
        Err(format!("between 1 and 100, not {n}"))
    }
}

/// A season's name, as the game writes it (any case).
fn season(v: &str) -> Result<String, String> {
    crate::world::Season::parse(v).map(|_| v.to_string()).ok_or_else(|| format!("not a season: {v} (spring, summer, fall or winter)"))
}

/// `--farm-speed`: a number, held between 1 and 100.
fn farm_speed(v: &str) -> Result<f64, String> {
    let n: f64 = v.parse().map_err(|_| format!("not a number: {v}"))?;
    Ok(n.clamp(1.0, 100.0))
}

/// Read the command line (without the program's name).
pub fn parse(argv: &[String]) -> Result<Args, clap::Error> {
    Args::try_parse_from(std::iter::once("sdvbot".to_string()).chain(argv.iter().cloned()))
}

/// The checkout this binary was built from (scripts, the service's templates, the bridge's sources).
pub fn repo() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR"))
}

/// The log's handlers: the terminal at info, and `bot.log` (rotated) at the level asked for. (As launchd's agent
/// there is no terminal: what would go to it goes to a file nobody rotates, and `bot.log` has it all.)
fn setup_logging(a: &Args) {
    let level = if a.verbose { Level::Debug } else { Level::Info };
    let mut handlers = Vec::new();
    if !crate::service::under_launchd() {
        handlers.push(Handler { sink: Sink::Stderr, level: Level::Info, format: "%(datetime)s %(levelname)s %(name)s: %(message)s".to_string() });
    }
    match RotatingFile::new(a.log_dir.join("bot.log"), 20_000_000, 5) {
        Ok(f) => handlers.push(Handler { sink: Sink::File(f), level, format: logging::DEFAULT_FORMAT.to_string() }),
        Err(e) => eprintln!("could not open {}: {e} (logging to the terminal only)", a.log_dir.join("bot.log").display()),
    }
    logging::configure(level, handlers);
}

/// `sdvbot status`: Perfection from the running game.
fn status(a: &Args) -> i32 {
    let mut client = Client::new(&a.host, a.port, 5.0);
    match client.progress() {
        Ok(v) => {
            let p = Progress::parse(&v);
            let b = p.breakdown();
            println!("Perfection: {:.1}% (the game says {:.1}%)", b.percent(), p.game_percent * 100.0);
            for part in &b.parts {
                println!("  {:13} {:>5.2} / {:>4.1}   {} of {}", part.name, part.score(), part.weight, part.have, part.total);
            }
            0
        }
        Err(e) => {
            eprintln!("the bridge is not answering on {}:{} ({e}); is the game running with SMAPI?", a.host, a.port);
            1
        }
    }
}

/// What the bot would buy at Pierre's with the running game's purse and progress: today for the plot's tiles, or on
/// `SEASON DAY` with `GOLD` for `TILES` empty tiles (to see a season's first morning before it comes).
fn seeds(a: &Args, day: &SeedsArgs) -> i32 {
    let mut game = Client::new(&a.host, a.port, 15.0);
    let run = |game: &mut Client| -> Result<(), crate::GameUnavailable> {
        let mut world = crate::world::World::parse(&game.state()?);
        let progress = Progress::parse(&game.progress()?);
        let data = crate::data::GameData::load(game, None)?;
        let mut free = 40;
        if let SeedsArgs { season: Some(season), day: Some(on), gold: Some(gold), tiles: Some(tiles) } = day {
            world.clock.season = crate::world::Season::parse(season).unwrap_or(world.clock.season);
            world.clock.day = *on;
            world.player.money = *gold;
            free = *tiles;
            // (the pack's seeds are this season's: the season asked about starts without them)
            world.inventory.iter_mut().for_each(|slot| {
                if slot.as_ref().is_some_and(|i| i.is_seed()) {
                    *slot = None;
                }
            });
        }
        let knobs = crate::learn::Knobs::default();
        println!("{} {}, {}g, {free} empty tiles; short of gold: {}", world.clock.season, world.clock.day, world.player.money, crate::plan::activities::poor(&world));
        for (crop, profit) in data.crops.plantable("SeedShop", world.clock.season, world.clock.day, 0.0, 1.0).iter().take(8) {
            println!("  on sale: {:20} seed {:>4}g  profit a tile {:>6.0}", data.objects.name(&crop.harvest), crop.shops.get("SeedShop").copied().unwrap_or(0), profit);
        }
        // (as if a sprinkler watered every empty tile: what is worth planting there)
        for want in crate::plan::farming::seeds_to_buy(&world, &data, &progress, &knobs, "SeedShop", free, free, &[]) {
            let id = want.id.clone().unwrap_or_default();
            println!("  buy {:>3} {:24} for {}g", want.count, data.objects.name(crate::world::item::bare(&id)), want.budget);
        }
        Ok(())
    };
    match run(&mut game) {
        Ok(()) => 0,
        Err(e) => {
            eprintln!("the bridge is not answering: {e}");
            1
        }
    }
}

/// The round of visits as it would be planned from the running game: who, with what gift, for how many points.
fn gifts(a: &Args) -> i32 {
    let mut game = Client::new(&a.host, a.port, 15.0);
    let run = |game: &mut Client| -> Result<(), crate::GameUnavailable> {
        let world = crate::world::World::parse(&game.state()?);
        let storage = crate::world::Storage::parse(&game.chests()?);
        let progress = Progress::parse(&game.progress()?);
        let data = crate::data::GameData::load(game, None)?;
        let all = world.with_stored(storage.as_ref());
        let keep = crate::plan::keep::Keep::build(&all, &data, &progress, storage.is_some());
        println!("stock {:?}; food {:?}; the one courted: {:?}", keep.stock, keep.food, crate::plan::goals::sweetheart(&progress));
        for (visit, points) in crate::plan::activities::plan_visits(&all, &data, &progress, &keep, 40) {
            let f = progress.friend(&visit.npc);
            let gift = visit.gift.as_ref().map(|g| format!("{} ({:?})", data.objects.name(g), data.social.taste(&visit.npc, g, &data.objects)));
            println!(
                "  {:10} {:>5}/{:<5} gifts this week {} -> {:>4.0} points with {}",
                visit.npc,
                f.map_or(0, |f| f.points),
                f.map_or(0, |f| f.max),
                f.map_or(0, |f| f.gifts_week),
                points,
                gift.unwrap_or_else(|| "a word".to_string())
            );
        }
        Ok(())
    };
    match run(&mut game) {
        Ok(()) => 0,
        Err(e) => {
            eprintln!("the bridge is not answering: {e}");
            1
        }
    }
}

/// `sdvbot hall LOCATION`: the hall's plan drawn on its map (`M` a free machine tile, `m` one taken, `:` a lane).
fn hall(a: &Args, location: &str) -> i32 {
    let mut game = Client::new(&a.host, a.port, 15.0);
    let grid = match game.map(location) {
        Ok(raw) => crate::world::Grid::parse(&raw),
        Err(e) => {
            eprintln!("{e}");
            return 1;
        }
    };
    let Some(plan) = crate::tasks::works::layout::layout(&grid) else {
        eprintln!("{location} has no way in to lay a hall out from");
        return 1;
    };
    let free = plan.machines.iter().filter(|m| grid.passable(m.0, m.1)).count();
    println!("{location}: {} machine tiles ({free} free), {} lane tiles, the way in at {:?}", plan.machines.len(), plan.lanes.len(), plan.entry);
    for y in 0..grid.h {
        let row: String = (0..grid.w)
            .map(|x| match (plan.machines.contains(&(x, y)), plan.lanes.contains(&(x, y))) {
                (true, _) if grid.passable(x, y) => 'M',
                (true, _) => 'm',
                (_, true) => ':',
                _ => grid.at(x, y).to_char(),
            })
            .collect();
        println!("{y:3} {row}");
    }
    0
}

/// The activity blocks the planner would weigh now, from the running game: each with its value an hour, hours and
/// window, best first (with the season's settings from `season.json` when the log directory holds one).
fn blocks(a: &Args) -> i32 {
    let mut game = Client::new(&a.host, a.port, 15.0);
    let run = |game: &mut Client| -> Result<(), crate::GameUnavailable> {
        let world = crate::world::World::parse(&game.state()?);
        let storage = crate::world::Storage::parse(&game.chests()?);
        let progress = Progress::parse(&game.progress()?);
        let data = crate::data::GameData::load(game, None)?;
        let all = world.with_stored(storage.as_ref());
        let keep = crate::plan::keep::Keep::build(&all, &data, &progress, storage.is_some());
        let dir = a.log_dir.clone();
        let knobs = std::fs::read_to_string(dir.join("season.json")).ok().and_then(|t| serde_json::from_str::<crate::learn::UnderWay>(&t).ok()).map(|u| u.knobs).unwrap_or_default();
        let mut offered = crate::plan::activities::candidates(&all, &data, &progress, &knobs, &keep);
        offered.sort_by(|x, y| y.value.partial_cmp(&x.value).unwrap_or(std::cmp::Ordering::Equal));
        println!("{} {}, {}g (poor: {})", world.clock, world.player.location, world.player.money, crate::plan::activities::poor(&all));
        for act in offered {
            println!("  {:6.2} {:4.1}h {:04}-{:04}  {}", act.value, act.hours, act.from, act.to, act.label());
        }
        Ok(())
    };
    match run(&mut game) {
        Ok(()) => 0,
        Err(e) => {
            eprintln!("the bridge is not answering: {e}");
            1
        }
    }
}

/// The season's agenda as the running game stands, for this season or (`agenda all`) for each of the four from its
/// first day: what could only be done then, and by when.
fn agenda(a: &Args, scope: Option<AgendaScope>) -> i32 {
    let mut game = Client::new(&a.host, a.port, 15.0);
    let run = |game: &mut Client| -> Result<(), crate::GameUnavailable> {
        let world = crate::world::World::parse(&game.state()?);
        let storage = crate::world::Storage::parse(&game.chests()?);
        let progress = Progress::parse(&game.progress()?);
        let data = crate::data::GameData::load(game, None)?;
        let seasons: Vec<(crate::world::Season, i64)> =
            if scope == Some(AgendaScope::All) { crate::world::Season::ALL.iter().map(|s| (*s, 1)).collect() } else { vec![(world.clock.season, world.clock.day)] };
        for (season, day) in seasons {
            let mut w = world.clone();
            w.clock.season = season;
            w.clock.day = day;
            let all = w.with_stored(storage.as_ref());
            println!("{}\n", crate::plan::goals::seasons::say(&w.clock, &crate::plan::goals::seasons::agenda(&w, &all, &data, &progress)).replace(" | ", "\n  ").replace("): ", "):\n  "));
        }
        Ok(())
    };
    match run(&mut game) {
        Ok(()) => 0,
        Err(e) => {
            eprintln!("the bridge is not answering: {e}");
            1
        }
    }
}

/// Every achievement still to earn in the running game, with how far it has got.
fn achievements(a: &Args) -> i32 {
    let mut game = Client::new(&a.host, a.port, 15.0);
    let run = |game: &mut Client| -> Result<(), crate::GameUnavailable> {
        let world = crate::world::World::parse(&game.state()?);
        let storage = crate::world::Storage::parse(&game.chests()?);
        let progress = Progress::parse(&game.progress()?);
        for line in crate::plan::goals::honours::report(&world.with_stored(storage.as_ref()), &progress) {
            println!("{line}");
        }
        Ok(())
    };
    match run(&mut game) {
        Ok(()) => 0,
        Err(e) => {
            eprintln!("the bridge is not answering: {e}");
            1
        }
    }
}

/// What the backpack's rules make of the live game's pack: each item's priority, and what a tidy would sell, store
/// and throw away.
fn keep(a: &Args) -> i32 {
    let mut game = Client::new(&a.host, a.port, 15.0);
    let run = |game: &mut Client| -> Result<(), crate::GameUnavailable> {
        let world = crate::world::World::parse(&game.state()?);
        let storage = crate::world::Storage::parse(&game.chests()?);
        let progress = Progress::parse(&game.progress()?);
        let data = crate::data::GameData::load(game, None)?;
        let keep = crate::plan::keep::Keep::build(&world, &data, &progress, storage.is_some());
        println!("{} of {} slots free", world.free_slots(), world.player.backpack);
        for i in world.items() {
            println!("  {:>2} {:28} x{:<4} priority {:?} keep {:?}", i.slot, i.name, i.stack, keep.priority(i), keep.counts.get(i.bare_id()));
        }
        println!("sell {:?}", keep.sell(&world));
        println!("trash {:?}", keep.trash(&world));
        println!("store {:?}", keep.store_slots(&world, crate::plan::keep::ROOM));
        if let Some(s) = &storage {
            for c in &s.chests {
                println!("chest {c:?}: {} slots used", s.used(*c));
            }
        }
        Ok(())
    };
    match run(&mut game) {
        Ok(()) => 0,
        Err(e) => {
            eprintln!("the bridge is not answering: {e}");
            1
        }
    }
}

/// `sdvbot almanac [PLACE] [--sells NAME] [--today]`: the almanac's pages, or where a thing is sold; with `--today`
/// for the running game's day (what each counter offers then, and the least gold a thing costs).
fn almanac(a: &Args, what: &AlmanacArgs) -> i32 {
    use crate::data::almanac;
    let clock = if what.today {
        match Client::new(&a.host, a.port, 5.0).state() {
            Ok(v) => Some(crate::world::World::parse(&v).clock),
            Err(e) => {
                eprintln!("the bridge is not answering on {}:{} ({e}); is the game running with SMAPI?", a.host, a.port);
                return 1;
            }
        }
    } else {
        None
    };
    if let Some(name) = &what.sells {
        let lines = almanac::sells(name, clock.as_ref());
        if lines.is_empty() {
            eprintln!("the almanac knows no counter that sells {name}");
            return 1;
        }
        lines.iter().for_each(|line| println!("{line}"));
        return 0;
    }
    let pages = almanac::pages(what.place.as_deref().unwrap_or(""));
    if pages.is_empty() {
        eprintln!("the almanac has no page of that name; it has: {}", almanac::PAGES.iter().map(|p| p.name).collect::<Vec<_>>().join(", "));
        return 1;
    }
    for page in pages {
        almanac::describe(page, clock.as_ref()).iter().for_each(|line| println!("{line}"));
        println!();
    }
    0
}

/// `sdvbot install-mod`: `scripts/install_mod.sh` for the game folder given.
fn install_mod(a: &Args) -> i32 {
    let status = std::process::Command::new("bash").arg(repo().join("scripts/install_mod.sh")).env("SDV_GAME_DIR", crate::host::os::game_files(&a.game_dir)).status();
    match status {
        Ok(s) => s.code().unwrap_or(1),
        Err(e) => {
            eprintln!("could not run scripts/install_mod.sh: {e}");
            1
        }
    }
}

/// `sdvbot run`: the bot under its supervisor, until it is stopped or the days asked for are played; the exit code.
fn play(a: &Args) -> i32 {
    base::signals::install_handlers();
    setup_logging(a);
    // held until play returns (and released by the helpers themselves if the bot dies)
    let _awake = KeepAwake::start();
    let game: SharedGame = Rc::new(RefCell::new(Client::new(&a.host, a.port, 15.0)));
    let bot = Bot::new(
        game,
        BotArgs {
            log_dir: Some(a.log_dir.clone()),
            tune: a.tune,
            stuck_timeout: a.stuck_timeout,
            speed: a.game_speed(),
            human: a.human,
            farm_speed: a.farm_speed,
            fps: a.fps,
            save: a.save.clone(),
            farmer: a.farmer.clone(),
            farm: a.farm.clone(),
            female: a.female,
            ..BotArgs::default()
        },
    );
    let host = RealHost { game_dir: crate::host::os::game_files(&a.game_dir), launch_cmd: a.launch_cmd.clone(), repo: repo(), log_dir: Some(a.log_dir.clone()) };
    let mut sup = Supervisor::new(bot, Box::new(host), SupervisorArgs { manage_game: a.launch, heal_mod: a.heal, ..SupervisorArgs::default() });
    match sup.run(a.days) {
        Ok(()) => 0,
        Err(_) => {
            sup.bot.mem.save();
            eprintln!("stopped");
            130
        }
    }
}

/// Run the program with these arguments (without the program's name): the exit code.
pub fn main(argv: Vec<String>) -> i32 {
    let a = match parse(&argv) {
        Ok(a) => a,
        Err(e) => {
            // (help and version are printed to the terminal and end well; a line that cannot be read does not)
            let code = if e.use_stderr() { 2 } else { 0 };
            let _ = e.print();
            return code;
        }
    };
    // (what the Steam account has already unlocked is not chased again: read by the real bot and its tools only, so
    // tests play the same whatever account the machine has)
    crate::host::achievements::use_account();
    match a.command.clone().unwrap_or(Command::Run) {
        Command::Status => status(&a),
        Command::Almanac(what) => almanac(&a, &what),
        Command::InstallMod => install_mod(&a),
        Command::Service { action } => crate::service::main(action, &repo()),
        Command::Route(route) => {
            let mut game = Client::new(&a.host, a.port, 15.0);
            crate::nav::sim::main(&mut game, &route.query())
        }
        Command::Keep => keep(&a),
        Command::Gifts => gifts(&a),
        Command::Agenda { scope } => agenda(&a, scope),
        Command::Achievements => achievements(&a),
        Command::Blocks => blocks(&a),
        Command::Seeds(day) => seeds(&a, &day),
        Command::Hall { location } => hall(&a, &location),
        Command::Run => play(&a),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn words(s: &str) -> Vec<String> {
        s.split_whitespace().map(str::to_string).collect()
    }

    #[test]
    fn reads_options() {
        let a = parse(&words("--days 3 --no-launch --port=15999 -v --save Rusty_123 --stuck-timeout 60 --speed 4")).unwrap();
        assert_eq!(a.game_speed(), 4.0);
        let watched = parse(&words("run")).unwrap();
        assert!(watched.human && watched.game_speed() == 1.0, "played to be watched, at the game's own speed, unless told otherwise");
        let unwatched = parse(&words("run --no-human")).unwrap();
        assert!(!unwatched.human && unwatched.game_speed() == 60.0, "nobody watching: as fast as it can");
        assert_eq!(parse(&words("run")).unwrap().farm_speed, 60.0, "on the farm as everywhere");
        assert!(parse(&words("--speed 500")).unwrap_err().to_string().contains("between 1 and 100"));
        assert_eq!(a.days, Some(3));
        assert!(!a.launch && a.verbose && a.heal && a.tune);
        assert_eq!(a.port, 15999);
        assert_eq!(a.save.as_deref(), Some("Rusty_123"));
        assert_eq!(a.stuck_timeout, 60.0);
        assert_eq!(a.command, None, "play by default");
        assert_eq!(a.farm, "Ferris");
    }

    /// The `route` subcommand's question, from a command line.
    fn route(s: &str) -> Result<crate::nav::sim::RouteQuery, String> {
        match parse(&words(s)).map_err(|e| e.to_string())?.command {
            Some(Command::Route(r)) => Ok(r.query()),
            other => Err(format!("not a route: {other:?}")),
        }
    }

    #[test]
    fn commands() {
        use crate::nav::sim::RouteQuery;
        use crate::service::ServiceAction;
        assert_eq!(parse(&words("status")).unwrap().command, Some(Command::Status));
        assert_eq!(parse(&words("service enable")).unwrap().command, Some(Command::Service { action: ServiceAction::Enable }));
        assert!(parse(&words("service explode")).is_err(), "only the actions the service knows");
        assert!(parse(&words("service")).is_err(), "an action is wanted");
        assert_eq!(route("route order Farm Town Beach"), Ok(RouteQuery::Order(words("Farm Town Beach"))));
        assert_eq!(route("route Farm Town"), Ok(RouteQuery::Pair("Farm".to_string(), "Town".to_string())));
        assert_eq!(route("route"), Ok(RouteQuery::All));
        assert!(route("route Farm").is_err(), "a walk has two ends");
        assert!(route("route order Farm Town").is_err(), "a round has two stops at least");
        assert_eq!(parse(&words("agenda all")).unwrap().command, Some(Command::Agenda { scope: Some(AgendaScope::All) }));
        assert_eq!(parse(&words("agenda")).unwrap().command, Some(Command::Agenda { scope: None }));
        let day = SeedsArgs { season: Some("fall".to_string()), day: Some(1), gold: Some(5000), tiles: Some(40) };
        assert_eq!(parse(&words("seeds fall 1 5000 40")).unwrap().command, Some(Command::Seeds(day)));
        assert!(parse(&words("seeds fall 1")).is_err(), "a day is its season, day, gold and tiles");
        assert!(parse(&words("seeds monsoon 1 5000 40")).is_err(), "a season the game knows");
        assert_eq!(parse(&words("status --port 15999")).unwrap().port, 15999, "options after the subcommand too");
        assert!(parse(&words("--help")).is_err_and(|e| !e.use_stderr()), "help is printed, not an error");
        assert!(parse(&words("--bogus")).is_err_and(|e| e.use_stderr()));
        assert!(parse(&words("--days")).is_err());
        assert!(parse(&words("--days x")).is_err());
    }
}
