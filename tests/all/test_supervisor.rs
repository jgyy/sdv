//! The supervisor's launch and restart logic, against a stand-in machine.

use std::cell::{Cell, RefCell};
use std::rc::Rc;

use serde_json::{json, Value};
use sdvbot::bot::{Bot, BotArgs, SharedGame};
use sdvbot::client::{Action, Game, GameUnavailable};
use sdvbot::supervisor::{Cleanup, Host, Supervisor, SupervisorArgs};

/// A game that answers only while it is "up", with the bridge build and the mods it was launched with.
struct Switched(Rc<Machine>);

impl Game for Switched {
    fn get(&mut self, _path: &str) -> Result<Value, GameUnavailable> {
        let m = &self.0;
        if m.up.get() {
            Ok(json!({"ok": true, "tick": 1, "build": *m.running_build.borrow(), "mods": *m.loaded.borrow()}))
        } else {
            Err(GameUnavailable("connection refused".to_string()))
        }
    }

    fn act(&mut self, _action: &Action) -> Result<Value, GameUnavailable> {
        self.get("/")
    }
}

#[derive(Default)]
struct Machine {
    up: Cell<bool>,
    running: Cell<bool>,
    launches: Cell<i64>,
    kills: Cell<i64>,
    rebuilds: Cell<i64>,
    stale: Cell<bool>,
    /// SMAPI refuses the bridge this many more times
    refusals: Cell<i64>,
    /// a rebuild fails
    broken_build: Cell<bool>,
    /// mods in the Mods folder that fight the bridge (by SMAPI id)
    strays: RefCell<Vec<String>>,
    /// a stray mod's folder cannot be renamed
    stubborn: Cell<bool>,
    /// what the running game loaded: its mods, its bridge build
    loaded: RefCell<Vec<String>>,
    running_build: RefCell<String>,
    /// the bridge build installed now
    installed: RefCell<Option<String>>,
    log: RefCell<Vec<String>>,
}

struct Stand(Rc<Machine>);

impl Host for Stand {
    fn running(&self) -> bool {
        self.0.running.get()
    }

    fn launch(&self) -> std::io::Result<()> {
        let m = &self.0;
        m.launches.set(m.launches.get() + 1);
        m.running.set(true);
        if m.refusals.get() > 0 {
            m.refusals.set(m.refusals.get() - 1);
        } else {
            m.up.set(true);
        }
        // a launched game loads what is installed now
        *m.loaded.borrow_mut() = m.strays.borrow().clone();
        *m.running_build.borrow_mut() = m.installed.borrow().clone().unwrap_or_default();
        m.log.borrow_mut().push("launch".to_string());
        Ok(())
    }

    fn kill(&self) {
        let m = &self.0;
        m.kills.set(m.kills.get() + 1);
        m.running.set(false);
        m.up.set(false);
        m.log.borrow_mut().push("kill".to_string());
    }

    fn mod_stale(&self) -> bool {
        self.0.stale.get()
    }

    fn rebuild_mod(&self) -> bool {
        let m = &self.0;
        m.rebuilds.set(m.rebuilds.get() + 1);
        m.log.borrow_mut().push("rebuild".to_string());
        if m.broken_build.get() {
            return false;
        }
        m.stale.set(false);
        true
    }

    fn mod_error(&self, _since: f64) -> Option<String> {
        (self.0.running.get() && !self.0.up.get()).then(|| "SdvBot Bridge failed to load".to_string())
    }

    fn clean_mods(&self) -> Cleanup {
        let m = &self.0;
        if m.strays.borrow().is_empty() {
            return Cleanup::default();
        }
        if m.stubborn.get() {
            return Cleanup { disabled: Vec::new(), failed: m.strays.borrow().clone() };
        }
        m.log.borrow_mut().push("clean".to_string());
        Cleanup { disabled: std::mem::take(&mut *m.strays.borrow_mut()), failed: Vec::new() }
    }

    fn installed_build(&self) -> Option<String> {
        self.0.installed.borrow().clone()
    }
}

fn supervisor(machine: &Rc<Machine>) -> Supervisor {
    let game: SharedGame = Rc::new(RefCell::new(Switched(machine.clone())));
    let bot = Bot::new(game, BotArgs { tune: false, ..BotArgs::default() });
    let mut s = Supervisor::new(bot, Box::new(Stand(machine.clone())), SupervisorArgs { boot_timeout: 5.0, ..SupervisorArgs::default() });
    s.sleep = |_| Ok(());
    s
}

/// A game already running (started before the bot) with what is installed now.
fn running(m: &Rc<Machine>) {
    Stand(m.clone()).launch().unwrap();
    m.launches.set(0);
    m.log.borrow_mut().clear();
}

#[test]
fn a_game_that_is_not_running_is_launched() {
    let m = Rc::new(Machine::default());
    let mut s = supervisor(&m);
    s.ensure_game().unwrap();
    assert_eq!(m.launches.get(), 1);
    assert!(m.up.get());
    // already up: nothing more happens
    s.ensure_game().unwrap();
    assert_eq!(m.launches.get(), 1);
}

#[test]
fn a_stale_bridge_is_rebuilt_before_launching() {
    let m = Rc::new(Machine::default());
    m.stale.set(true);
    let mut s = supervisor(&m);
    s.ensure_game().unwrap();
    assert_eq!(*m.log.borrow(), vec!["rebuild", "launch"]);
}

#[test]
fn a_refused_bridge_is_rebuilt_and_the_game_relaunched() {
    let m = Rc::new(Machine::default());
    m.refusals.set(1);
    let mut s = supervisor(&m);
    s.ensure_game().unwrap();
    assert_eq!(*m.log.borrow(), vec!["launch", "kill", "rebuild", "launch"]);
}

#[test]
fn a_restart_stops_the_game() {
    let m = Rc::new(Machine::default());
    let mut s = supervisor(&m);
    s.ensure_game().unwrap();
    s.restart("testing").unwrap();
    assert_eq!(s.restarts, 1);
    assert_eq!(m.kills.get(), 1);
    assert!(!m.up.get());
    s.ensure_game().unwrap();
    assert_eq!(m.launches.get(), 2);
}

#[test]
fn mods_that_fight_the_bridge_are_disabled_before_launching() {
    let m = Rc::new(Machine::default());
    *m.strays.borrow_mut() = vec!["jgyy.StardewBot".to_string()];
    let mut s = supervisor(&m);
    s.ensure_game().unwrap();
    assert_eq!(*m.log.borrow(), vec!["clean", "launch"]);
    assert!(m.loaded.borrow().is_empty(), "the game started without it");
}

#[test]
fn a_running_game_with_a_mod_that_fights_the_bridge_is_restarted_without_it() {
    let m = Rc::new(Machine::default());
    *m.strays.borrow_mut() = vec!["jgyy.StardewBot".to_string()];
    running(&m);
    assert_eq!(*m.loaded.borrow(), vec!["jgyy.StardewBot"]);
    let mut s = supervisor(&m);
    s.ensure_game().unwrap();
    assert_eq!(*m.log.borrow(), vec!["clean", "kill", "launch"]);
    assert!(m.loaded.borrow().is_empty());
    // up to date now: nothing more happens
    s.ensure_game().unwrap();
    assert_eq!(m.launches.get(), 1);
}

#[test]
fn a_running_game_that_loaded_a_conflict_disabled_since_is_restarted() {
    let m = Rc::new(Machine::default());
    running(&m);
    // loaded at launch, its folder disabled by hand since
    *m.loaded.borrow_mut() = vec!["jgyy.StardewBot".to_string()];
    let mut s = supervisor(&m);
    s.ensure_game().unwrap();
    assert_eq!(*m.log.borrow(), vec!["kill", "launch"]);
}

#[test]
fn a_running_game_with_an_older_bridge_is_restarted_with_the_installed_one() {
    let m = Rc::new(Machine::default());
    *m.installed.borrow_mut() = Some("aaaa".to_string());
    running(&m);
    *m.installed.borrow_mut() = Some("bbbb".to_string());
    let mut s = supervisor(&m);
    s.ensure_game().unwrap();
    assert_eq!(*m.log.borrow(), vec!["kill", "launch"]);
    assert_eq!(*m.running_build.borrow(), "bbbb");
}

#[test]
fn a_running_game_with_a_stale_bridge_is_stopped_rebuilt_and_relaunched() {
    let m = Rc::new(Machine::default());
    running(&m);
    m.stale.set(true);
    let mut s = supervisor(&m);
    s.ensure_game().unwrap();
    assert_eq!(*m.log.borrow(), vec!["kill", "rebuild", "launch"], "never rebuilt under a running game");
}

#[test]
fn a_fix_that_does_not_take_restarts_the_game_only_once() {
    // the build keeps failing: one restart to try, then play on with what there is
    let m = Rc::new(Machine::default());
    running(&m);
    m.stale.set(true);
    m.broken_build.set(true);
    let mut s = supervisor(&m);
    s.ensure_game().unwrap();
    s.ensure_game().unwrap();
    assert_eq!(m.kills.get(), 1);
    assert_eq!(m.launches.get(), 1);
    // a mod that cannot be renamed: no restart at all (it would only load again)
    let m = Rc::new(Machine::default());
    *m.strays.borrow_mut() = vec!["jgyy.StardewBot".to_string()];
    m.stubborn.set(true);
    running(&m);
    let mut s = supervisor(&m);
    s.ensure_game().unwrap();
    assert_eq!(m.kills.get(), 0);
}
