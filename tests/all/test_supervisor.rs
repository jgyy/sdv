//! The supervisor's launch and restart logic, against a stand-in machine.

use std::cell::{Cell, RefCell};
use std::rc::Rc;

use serde_json::{json, Value};
use sdvbot::bot::{Bot, BotArgs, SharedGame};
use sdvbot::client::{Action, Game, GameUnavailable};
use sdvbot::supervisor::{Host, Supervisor, SupervisorArgs};

/// A game that answers only while it is "up".
struct Switched {
    up: Rc<Cell<bool>>,
}

impl Game for Switched {
    fn get(&mut self, _path: &str) -> Result<Value, GameUnavailable> {
        if self.up.get() {
            Ok(json!({"ok": true, "tick": 1}))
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
    up: Rc<Cell<bool>>,
    running: Cell<bool>,
    launches: Cell<i64>,
    kills: Cell<i64>,
    rebuilds: Cell<i64>,
    stale: Cell<bool>,
    /// SMAPI refuses the bridge this many more times
    refusals: Cell<i64>,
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
        self.0.rebuilds.set(self.0.rebuilds.get() + 1);
        self.0.stale.set(false);
        self.0.log.borrow_mut().push("rebuild".to_string());
        true
    }

    fn mod_error(&self, _since: f64) -> Option<String> {
        (self.0.running.get() && !self.0.up.get()).then(|| "SdvBot Bridge failed to load".to_string())
    }
}

fn supervisor(machine: &Rc<Machine>) -> Supervisor {
    let game: SharedGame = Rc::new(RefCell::new(Switched { up: machine.up.clone() }));
    let bot = Bot::new(game, BotArgs { tune: false, ..BotArgs::default() });
    let mut s = Supervisor::new(bot, Box::new(Stand(machine.clone())), SupervisorArgs { boot_timeout: 5.0, ..SupervisorArgs::default() });
    s.sleep = |_| Ok(());
    s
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
