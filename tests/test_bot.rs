//! The bot loop against the fake game: whole days, from the title screen to parsnips in the shipping bin.

use std::cell::RefCell;
use std::rc::Rc;

use sdvbot::bot::{Bot, BotArgs, BotError, SharedGame};

use crate::fake_game::{FakeGame, PARSNIP, PARSNIP_SEEDS};

fn bot(game: &Rc<RefCell<FakeGame>>, dir: Option<&std::path::Path>) -> Bot {
    let shared: SharedGame = game.clone();
    let mut b = Bot::new(shared, BotArgs { log_dir: dir.map(|d| d.to_path_buf()), tune: false, ..BotArgs::default() });
    b.sleeper = |_| Ok(());
    b.step_limit = Some(60_000);
    b
}

#[test]
fn a_new_farm_is_planted_watered_harvested_and_shipped() {
    let dir = tempfile::tempdir().unwrap();
    let game = Rc::new(RefCell::new(FakeGame::new()));
    let mut b = bot(&game, Some(dir.path()));
    b.run(Some(5)).unwrap();
    let g = game.borrow();
    assert!(g.ready, "a new farm was started");
    assert!(g.actions.iter().any(|a| a.starts_with("new_game")));
    assert!(g.slept >= 5, "slept {} times", g.slept);
    assert_eq!(g.passed_out, 0, "never out past 2 am");
    assert!(g.shipped.contains(PARSNIP), "parsnips were harvested and shipped; refused: {:?}", &g.refused[g.refused.len().saturating_sub(10)..]);
    assert!(!g.actions.iter().any(|a| a == "unstick"), "a player that is never frozen is never freed");
    // Pierre's was visited for more seeds
    assert!(g.actions.iter().any(|a| a.starts_with("buy")), "seeds were bought");
    // what the bot keeps between runs
    let memory = std::fs::read_to_string(dir.path().join("memory.json")).unwrap();
    assert!(memory.contains("plot"));
    let days = std::fs::read_to_string(dir.path().join("days.jsonl")).unwrap();
    assert!(days.lines().count() >= 4);
}

#[test]
fn an_existing_save_is_loaded() {
    let game = Rc::new(RefCell::new(FakeGame::new()));
    game.borrow_mut().saves = vec!["Rusty_1".to_string()];
    let mut b = bot(&game, None);
    b.run(Some(0)).unwrap();
    let g = game.borrow();
    assert!(g.actions.iter().any(|a| a.contains("load_save") && a.contains("Rusty_1")));
    assert!(!g.actions.iter().any(|a| a.starts_with("new_game")));
}

#[test]
fn a_frozen_game_is_reported() {
    let game = Rc::new(RefCell::new(FakeGame::new()));
    game.borrow_mut().frozen = true;
    let mut b = bot(&game, None);
    b.args.freeze_timeout = 0.0;
    std::thread::sleep(std::time::Duration::from_millis(5));
    match b.run(None) {
        Err(BotError::Frozen(_)) => {}
        other => panic!("expected the freeze to be noticed, got {other:?}"),
    }
}

#[test]
fn a_frozen_player_is_freed_and_the_day_goes_on() {
    let game = Rc::new(RefCell::new(FakeGame::new()));
    let mut b = bot(&game, None);
    b.args.unstick_after = 0.0;
    // the new farm loads with the player frozen mid-swing, as when another mod fought over it
    b.run(Some(0)).unwrap();
    game.borrow_mut().stuck = true;
    b.run(Some(1)).unwrap();
    let g = game.borrow();
    assert!(!g.stuck, "the player was freed");
    assert!(g.actions.iter().any(|a| a == "unstick"));
    assert!(g.slept >= 1, "and the day was played to bed");
    assert!(g.dirt.values().any(|(_, c)| c.is_some()), "seeds went in after the player was freed");
}

#[test]
fn a_skipped_cutscene_is_left_to_fade_out() {
    // Willy's fishing-rod cutscene on the second morning: the bot skipped it again every look while it faded out,
    // which started the fade over each time and held the game in the cutscene for good
    let game = Rc::new(RefCell::new(FakeGame::new()));
    let mut b = bot(&game, None);
    b.run(Some(0)).unwrap();
    game.borrow_mut().cutscene("739330", true);
    b.run(Some(1)).unwrap();
    let g = game.borrow();
    assert!(g.event.is_none(), "the cutscene ended");
    assert_eq!(g.actions.iter().filter(|a| a.starts_with("skip_event")).count(), 1, "skipped once, then left to fade out");
    assert!(g.slept >= 1, "and the day was played to bed");
}

#[test]
fn the_seeds_carried_are_planted_first() {
    let game = Rc::new(RefCell::new(FakeGame::new()));
    let mut b = bot(&game, None);
    b.run(Some(1)).unwrap();
    let g = game.borrow();
    let planted = g.dirt.values().filter(|(_, c)| c.is_some()).count();
    assert!(planted >= 15, "the 15 starting seeds (and more bought) are in the ground: {planted}");
    assert!(g.actions.iter().any(|a| a.starts_with("place")));
    assert!(!g.inventory.iter().flatten().any(|i| i["id"] == PARSNIP_SEEDS && i["stack"].as_i64().unwrap_or(0) > 0) || planted >= 15);
}

/// A trace of the bot against the fake game: `DAYS=3 cargo test --release --test all debug_trace -- --ignored --nocapture`.
#[test]
#[ignore]
fn debug_trace() {
    sdvbot::logging::configure(
        sdvbot::logging::Level::Debug,
        vec![sdvbot::logging::Handler { sink: sdvbot::logging::Sink::Stderr, level: sdvbot::logging::Level::Debug, format: "%(levelname)s %(name)s: %(message)s".to_string() }],
    );
    let game = Rc::new(RefCell::new(FakeGame::new()));
    let mut b = bot(&game, None);
    b.step_limit = Some(30000);
    let r = b.run(Some(std::env::var("DAYS").ok().and_then(|d| d.parse().ok()).unwrap_or(1)));
    let g = game.borrow();
    eprintln!("result {r:?}; at {} {:?} time {} day {}", g.loc, g.pos, g.time, g.day);
    eprintln!("last actions: {:?}", &g.actions[g.actions.len().saturating_sub(30)..]);
    eprintln!("refused: {:?}", &g.refused[g.refused.len().saturating_sub(10)..]);
    let crops: Vec<_> = g.dirt.iter().map(|(p, (w, c))| (p, w, c.as_ref().map(|c| c.days))).collect();
    eprintln!("dirt: {crops:?}");
    eprintln!("inventory: {:?}", g.inventory.iter().flatten().map(|i| format!("{} x{}", i["name"], i["stack"])).collect::<Vec<_>>());
    eprintln!("shipped {:?} money {} bin {:?}", g.shipped, g.money, g.bin);
}

#[test]
fn a_whole_season_runs_without_passing_out() {
    let game = Rc::new(RefCell::new(FakeGame::new()));
    let mut b = bot(&game, None);
    b.step_limit = Some(400_000);
    b.run(Some(27)).unwrap();
    let g = game.borrow();
    assert_eq!(g.passed_out, 0);
    assert!(g.slept >= 27);
    assert!(g.money > 500, "the farm earns: {}g", g.money);
    assert!(g.dirt.len() > 15, "the plot grew: {} tiles", g.dirt.len());
}
