//! The command line.
//!
//! ```text
//! sdvbot [OPTIONS]            play forever (launching the game as needed)
//! sdvbot status               Perfection, part by part, from the running game
//! sdvbot install-mod          build the bridge and install it into the game's Mods folder
//! sdvbot service ACTION       install | status | start | stop | enable | disable the systemd user service
//! sdvbot route ...            simulate walks on the running game's maps
//! ```

use std::cell::RefCell;
use std::path::PathBuf;
use std::rc::Rc;

use crate::awake::KeepAwake;
use crate::base;
use crate::bot::{Bot, BotArgs, SharedGame};
use crate::client::{Client, Game, DEFAULT_PORT};
use crate::data::perfection::Progress;
use crate::logging::{self, Handler, Level, RotatingFile, Sink};
use crate::supervisor::{self, RealHost, Supervisor, SupervisorArgs};

pub const HELP: &str = "\
sdvbot: plays Stardew Valley around the clock, working towards 100% Perfection.

usage:
  sdvbot [OPTIONS]          play forever, launching and restarting the game as needed
  sdvbot status             show Perfection, part by part, from the running game
  sdvbot install-mod        build the bridge mod and install it into the game's Mods folder
  sdvbot service ACTION     install | status | start | stop | enable | disable (systemd user service)
  sdvbot keep               what the backpack rules make of the running game's pack (sell, store, trash)
  sdvbot seeds [SEASON DAY GOLD TILES]
                            what would be bought at Pierre's (today, or on that day with that purse and plot)
  sdvbot route [A B | order A B C ...]
                            simulate walks on the running game's maps (old routes against true-cost ones)

options:
  --days N                  stop after N more in-game days
  --save NAME               the save folder to load (default: the first one the title screen lists)
  --farmer NAME             the farmer's name for a new farm (default: a random man's name, a woman's with --female)
  --female                  a new farm's farmer is a woman (default: a man)
  --farm NAME               the farm's name for a new farm (default: Ferris)
  --no-launch               never start or stop the game (start it yourself, with SMAPI)
  --no-heal                 never rebuild the bridge mod by itself
  --launch-cmd CMD          how to start the game (default: SMAPI in the game folder, else steam -applaunch 413150)
  --game-dir DIR            the game's folder (default: $SDV_GAME_DIR or Steam's)
  --no-tuning               always play the planner's default settings
  --stuck-timeout SECONDS   seconds without any change before the bot counts as stuck (default: 240)
  --farm-speed N            the same on the farm itself (default: 60, as everywhere)
  --speed N                 run the game up to N times faster than normal (default: 60; 1 is normal speed). The
                            game and the bot keep in step, so the bot plays the same at any speed; how fast the
                            game really runs is up to the machine
  --fps N                   pictures drawn a second (default: the screen's own refresh rate; the game's updates
                            do not depend on it)
  --host HOST, --port PORT  where the bridge listens (default: 127.0.0.1:15540)
  --log-dir DIR             logs and what is learned (default: ~/.local/state/sdvbot)
  -v, --verbose             log every action
  -h, --help                this text
";

#[derive(Clone, Debug, PartialEq)]
pub struct Args {
    pub command: String,
    pub rest: Vec<String>,
    pub days: Option<i64>,
    pub save: Option<String>,
    pub farmer: String,
    pub farm: String,
    pub female: bool,
    pub launch: bool,
    pub heal: bool,
    pub launch_cmd: Option<String>,
    pub game_dir: PathBuf,
    pub tune: bool,
    pub stuck_timeout: f64,
    pub speed: f64,
    pub farm_speed: f64,
    pub fps: i64,
    pub host: String,
    pub port: u16,
    pub log_dir: PathBuf,
    pub verbose: bool,
}

impl Default for Args {
    fn default() -> Self {
        Args {
            command: "run".to_string(),
            rest: Vec::new(),
            days: None,
            save: None,
            farmer: String::new(),
            farm: "Ferris".to_string(),
            female: false,
            launch: true,
            heal: true,
            launch_cmd: None,
            game_dir: supervisor::default_game_dir(),
            tune: true,
            stuck_timeout: 240.0,
            speed: 60.0,
            farm_speed: 60.0,
            fps: 0,
            host: "127.0.0.1".to_string(),
            port: DEFAULT_PORT,
            log_dir: base::default_state_dir(),
            verbose: false,
        }
    }
}

/// Read the command line; `Err` holds the message for a line that cannot be read (or the help text).
pub fn parse(argv: &[String]) -> Result<Args, String> {
    let mut a = Args::default();
    let mut i = 0;
    let mut command_seen = false;
    while i < argv.len() {
        let word = argv[i].as_str();
        i += 1;
        let (flag, inline) = match word.split_once('=') {
            Some((f, v)) if f.starts_with("--") => (f, Some(v.to_string())),
            _ => (word, None),
        };
        let mut value = |name: &str| -> Result<String, String> {
            if let Some(v) = inline.clone() {
                return Ok(v);
            }
            let v = argv.get(i).cloned().ok_or_else(|| format!("{name} needs a value"))?;
            i += 1;
            Ok(v)
        };
        let number = |name: &str, v: String| -> Result<f64, String> { v.parse::<f64>().map_err(|_| format!("{name}: not a number: {v}")) };
        match flag {
            "-h" | "--help" | "help" if !command_seen || flag != "help" => return Err(HELP.to_string()),
            "--days" => a.days = Some(number("--days", value("--days")?)? as i64),
            "--save" => a.save = Some(value("--save")?),
            "--farmer" => a.farmer = value("--farmer")?,
            "--farm" => a.farm = value("--farm")?,
            "--female" => a.female = true,
            "--no-launch" => a.launch = false,
            "--no-heal" => a.heal = false,
            "--launch-cmd" => a.launch_cmd = Some(value("--launch-cmd")?),
            "--game-dir" => a.game_dir = PathBuf::from(value("--game-dir")?),
            "--no-tuning" => a.tune = false,
            "--stuck-timeout" => a.stuck_timeout = number("--stuck-timeout", value("--stuck-timeout")?)?,
            "--speed" => {
                let n = number("--speed", value("--speed")?)?;
                if !(1.0..=100.0).contains(&n) {
                    return Err(format!("--speed: between 1 and 100, not {n}"));
                }
                a.speed = n;
            }
            "--farm-speed" => a.farm_speed = number("--farm-speed", value("--farm-speed")?)?.clamp(1.0, 100.0),
            "--fps" => a.fps = number("--fps", value("--fps")?)? as i64,
            "--host" => a.host = value("--host")?,
            "--port" => a.port = number("--port", value("--port")?)? as u16,
            "--log-dir" => a.log_dir = PathBuf::from(value("--log-dir")?),
            "-v" | "--verbose" => a.verbose = true,
            f if f.starts_with('-') && !command_seen => return Err(format!("unknown option {f}\n\n{HELP}")),
            _ if !command_seen && matches!(word, "run" | "status" | "install-mod" | "service" | "route" | "keep" | "gifts" | "agenda" | "achievements" | "seeds" | "blocks") => {
                a.command = word.to_string();
                command_seen = true;
                if word == "service" || word == "route" || word == "seeds" || word == "agenda" {
                    a.rest = argv[i..].to_vec();
                    break;
                }
            }
            _ => return Err(format!("unexpected {word}\n\n{HELP}")),
        }
    }
    Ok(a)
}

/// The checkout this binary was built from (scripts, the systemd template, the bridge's sources).
pub fn repo() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR"))
}

fn setup_logging(a: &Args) {
    let level = if a.verbose { Level::Debug } else { Level::Info };
    let mut handlers = vec![Handler { sink: Sink::Stderr, level: Level::Info, format: "%(datetime)s %(levelname)s %(name)s: %(message)s".to_string() }];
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

/// What the backpack's rules make of the live game's pack: each item's priority, and what a tidy would sell, store
/// and throw away.
/// What the bot would buy at Pierre's with the running game's purse and progress: today for the plot's tiles, or on
/// `SEASON DAY` with `GOLD` for `TILES` empty tiles (to see a season's first morning before it comes).
fn seeds(a: &Args) -> i32 {
    let mut game = Client::new(&a.host, a.port, 15.0);
    let run = |game: &mut Client| -> Result<(), crate::GameUnavailable> {
        let mut world = crate::world::World::parse(&game.state()?);
        let progress = Progress::parse(&game.progress()?);
        let data = crate::data::GameData::load(game, None)?;
        let mut free = 40;
        if let [season, day, gold, tiles] = &a.rest[..] {
            world.clock.season = crate::world::Season::parse(season).unwrap_or(world.clock.season);
            world.clock.day = day.parse().unwrap_or(world.clock.day);
            world.player.money = gold.parse().unwrap_or(world.player.money);
            free = tiles.parse().unwrap_or(free);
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
            println!("  {:10} {:>5}/{:<5} gifts this week {} -> {:>4.0} points with {}", visit.npc, f.map_or(0, |f| f.points), f.map_or(0, |f| f.max), f.map_or(0, |f| f.gifts_week), points, gift.unwrap_or_else(|| "a word".to_string()));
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
        let knobs = std::fs::read_to_string(dir.join("season.json")).ok().and_then(|t| serde_json::from_str::<serde_json::Value>(&t).ok()).map(|v| crate::learn::Knobs::from_json(&v["knobs"])).unwrap_or_default();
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
fn agenda(a: &Args) -> i32 {
    let mut game = Client::new(&a.host, a.port, 15.0);
    let run = |game: &mut Client| -> Result<(), crate::GameUnavailable> {
        let world = crate::world::World::parse(&game.state()?);
        let storage = crate::world::Storage::parse(&game.chests()?);
        let progress = Progress::parse(&game.progress()?);
        let data = crate::data::GameData::load(game, None)?;
        let seasons: Vec<(crate::world::Season, i64)> = if a.rest.first().map(String::as_str) == Some("all") {
            crate::world::Season::ALL.iter().map(|s| (*s, 1)).collect()
        } else {
            vec![(world.clock.season, world.clock.day)]
        };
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

fn install_mod(a: &Args) -> i32 {
    let status = std::process::Command::new("bash").arg(repo().join("scripts/install_mod.sh")).env("SDV_GAME_DIR", &a.game_dir).status();
    match status {
        Ok(s) => s.code().unwrap_or(1),
        Err(e) => {
            eprintln!("could not run scripts/install_mod.sh: {e}");
            1
        }
    }
}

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
            speed: a.speed,
            farm_speed: a.farm_speed,
            fps: a.fps,
            save: a.save.clone(),
            farmer: a.farmer.clone(),
            farm: a.farm.clone(),
            female: a.female,
            ..BotArgs::default()
        },
    );
    let host = RealHost { game_dir: a.game_dir.clone(), launch_cmd: a.launch_cmd.clone(), repo: repo(), log_dir: Some(a.log_dir.clone()) };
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

pub fn main(argv: Vec<String>) -> i32 {
    let a = match parse(&argv) {
        Ok(a) => a,
        Err(text) if text == HELP => {
            print!("{HELP}");
            return 0;
        }
        Err(text) => {
            eprintln!("{text}");
            return 2;
        }
    };
    // (what the Steam account has already unlocked is not chased again: read by the real bot and its tools only, so
    // tests play the same whatever account the machine has)
    crate::host::achievements::use_account();
    match a.command.as_str() {
        "status" => status(&a),
        "install-mod" => install_mod(&a),
        "service" => crate::service::main(&a.rest, &repo()),
        "route" => {
            let mut game = Client::new(&a.host, a.port, 15.0);
            crate::nav::sim::main(&mut game, &a.rest)
        }
        "keep" => keep(&a),
        "gifts" => gifts(&a),
        "agenda" => agenda(&a),
        "achievements" => achievements(&a),
        "blocks" => blocks(&a),
        "seeds" => seeds(&a),
        _ => play(&a),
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
        assert_eq!(a.speed, 4.0);
        assert_eq!(parse(&words("run")).unwrap().speed, 60.0, "sixty times as fast unless told otherwise");
        assert_eq!(parse(&words("run")).unwrap().farm_speed, 60.0, "on the farm as everywhere");
        assert!(parse(&words("--speed 500")).unwrap_err().contains("between 1 and 100"));
        assert_eq!(a.days, Some(3));
        assert!(!a.launch && a.verbose);
        assert_eq!(a.port, 15999);
        assert_eq!(a.save.as_deref(), Some("Rusty_123"));
        assert_eq!(a.stuck_timeout, 60.0);
        assert_eq!(a.command, "run");
    }

    #[test]
    fn commands() {
        assert_eq!(parse(&words("status")).unwrap().command, "status");
        let s = parse(&words("service enable")).unwrap();
        assert_eq!((s.command.as_str(), s.rest.clone()), ("service", words("enable")));
        assert_eq!(parse(&words("--help")), Err(HELP.to_string()));
        assert!(parse(&words("--bogus")).unwrap_err().starts_with("unknown option --bogus"));
        assert!(parse(&words("--days")).unwrap_err().contains("needs a value"));
        assert!(parse(&words("--days x")).unwrap_err().contains("not a number"));
    }
}
