//! Dead time, written down so it can be found and fixed: the farmer standing still for more than a second while a walk
//! is under way or a task has nothing to say, and the same action sent three times in a row. Neither changes what the
//! bot does; each lands in the log as one `stall:` or `repeat:` line with what was going on.

use serde_json::Value;

use crate::client::Action;
use crate::logging::Logger;
use crate::world::{Pos, World};
use crate::{log_info, log_warning};

/// The logger of this module.
static LOG: Logger = Logger::new("sdvbot.stalls");

/// Real seconds standing still before it counts.
pub const STALL_SECS: f64 = 1.0;
/// The same action this many times in a row is worth a line.
pub const REPEATS: i64 = 3;

/// Actions that repeat by nature: a tree takes ten swings, a fish is reeled frame by frame, a meal may be two, a monster
/// is waited for face to face.
const REPEATS_BY_NATURE: [&str; 10] = ["use_tool", "fish_hold", "hook", "cast", "fish_ok", "fish_stop", "eat", "menu_ok", "menu_click", "face"];

/// Actions that do not count as something done on the spot.
const STILL_ALL_THE_SAME: [&str; 7] = ["walk", "walk_to", "step", "unstick", "face", "menu_close", "warp"];

/// Watches for the farmer standing about doing nothing and for actions that repeat, for the log.
#[derive(Default)]
pub struct Stalls {
    /// a walk under way that has not moved: where, since when (real seconds)
    still: Option<(String, Pos, f64)>,
    /// the farmer free to act, not walking and not working, on one tile: where, since when
    idle: Option<(String, Pos, f64)>,
    /// the task and the last action meanwhile
    task: String,
    /// the task's last action
    last: String,
    /// the last action sent and how many times in a row
    repeat: (String, i64),
    /// how many of each watched item (what the quests ask for) the pack held at the last look
    held: std::collections::HashMap<String, i64>,
    /// walks that stood still, and idling, reported so far
    pub stalls: i64,
    /// actions repeated too often, reported so far
    pub repeats: i64,
    /// the farmer on one tile with nothing done: where, since when by the wall clock and by the bot's own
    stand: Option<(String, Pos, f64, f64)>,
    /// how often that was said of this spot, and whether the game took an action since the last look
    said: i64,
    /// whether the game took an action since the last look
    acted: bool,
    /// the farmer on one tile behind a menu, a cutscene or a freeze: where, since when (both clocks), and what it was
    held_up: Option<(String, Pos, f64, f64, String)>,
    /// decisions made again on the same look (see [`Stalls::again`])
    again: i64,
    /// the looks since the last tally, by task: (seconds of the bot's own thinking, looks, seconds in requests made
    /// while deciding, those requests), and when the last tally was written
    think: std::collections::HashMap<String, (f64, i64, f64, i64)>,
    /// when the last tally was written
    tallied: f64,
    /// the rule the user set (2026-12-02): never ten of the game's minutes on one tile doing nothing. Where, since
    /// which game minute, and whether it was said
    lingering: Option<(String, Pos, i64, bool)>,
}

/// Game minutes on one tile with nothing done (no tool swung, no line out, nothing on screen) that break the rule.
pub const IDLE_GAME_MINUTES: i64 = 10;
/// Where the bus from the desert sets the farmer down.
const BUS_DOOR: Pos = (22, 10);

/// Real seconds between two tallies of where the looks' time went.
const TALLY_SECS: f64 = 60.0;

/// Decisions made on one look at most, beyond the first. A task that says "at once" (a walk just ended, the next
/// thing chosen) used to get a fresh look for it: a round trip to the game, which stood still meanwhile, for a world
/// that had not changed. A hundred and forty of the farm's three hundred looks a second were these.
const AGAIN: i64 = 3;

/// Idle this long (real seconds) is worth a line.
pub const IDLE_SECS: f64 = 5.0;
/// One look at the game, with what the bot decided and did about it, taking this long (real seconds) is worth a line:
/// the game's clock runs on meanwhile.
pub const SLOW_SECS: f64 = 1.0;

impl Stalls {
    /// Each look at the game. Waiting on purpose does not count: fishing, a menu or cutscene on screen, the night.
    pub fn look(&mut self, now: f64, world: &World, task: &str) {
        let p = &world.player;
        // (a walk that cannot move is a warp's fade: the clock stands still meanwhile)
        let excused = world.menu.is_some() || world.event.is_some() || !world.fishing.phase.is_empty() || !world.ready || p.eating || world.clock.time >= 2400 || !p.can_move
            // (standing in the bathhouse's water is the soak itself)
            || p.location == crate::tasks::upkeep::POOL.0;
        let here = (p.location.clone(), p.pos());
        // (a tool swing on one tile after another, the chores' hoe, seeds and can, is work, not a stall)
        let walking = !excused && p.walking && !p.using_tool;
        let idle = !excused && !p.walking && !p.using_tool;
        let same = |at: &Option<(String, Pos, f64)>| at.as_ref().is_some_and(|(l, pos, _)| *l == here.0 && *pos == here.1);
        if !(walking && same(&self.still)) {
            if let Some((loc, pos, since)) = self.still.take() {
                if now - since > STALL_SECS {
                    self.stalls += 1;
                    log_warning!(LOG, "stall: {:.1}s walking without moving at {loc} {pos:?}, during \"{}\" (last action {})", now - since, self.task, self.last);
                }
            }
            self.still = walking.then(|| (here.0.clone(), here.1, now));
        }
        if !(idle && same(&self.idle)) {
            if let Some((loc, pos, since)) = self.idle.take() {
                if now - since > IDLE_SECS {
                    self.stalls += 1;
                    log_warning!(LOG, "stall: {:.1}s idle at {loc} {pos:?}, during \"{}\" (last action {})", now - since, self.task, self.last);
                }
            }
            self.idle = idle.then(|| (here.0.clone(), here.1, now));
        }
        self.task = task.to_string();
    }

    /// The rule the bot is held to: a farmer who has not moved for more than a second is stuck. How long the farmer
    /// has stood on one tile, free to act, with nothing done and nothing on screen: (real seconds, the bot's own),
    /// once both pass their marks (`least`: the bot's); `None` while moving, working or waiting on what shows. Said
    /// once a second of standing, not at every look.
    pub fn standing(&mut self, real: f64, now: f64, world: &World, least: f64) -> Option<(f64, f64)> {
        let p = &world.player;
        let acted = std::mem::take(&mut self.acted);
        // (waiting by nature: a line in the water, a meal, the night, a soak)
        let resting = !world.ready || world.title || !world.fishing.phase.is_empty() || p.eating || world.clock.time >= 2400 || p.location == crate::tasks::upkeep::POOL.0;
        // (what shows on screen and holds the farmer: timed apart, and written down when it ends)
        let shown =
            world.menu.as_ref().map(|m| format!("menu {}", m.kind)).or_else(|| world.event.as_ref().map(|_| "a cutscene".to_string())).or_else(|| (!p.can_move).then(|| "cannot move".to_string()));
        let here = (p.location.clone(), p.pos());
        let on = |l: &str, pos: &Pos| *l == here.0 && *pos == here.1;
        let kept = self.held_up.as_ref().is_some_and(|(l, pos, _, _, what)| on(l, pos) && shown.as_deref() == Some(what.as_str()));
        if !kept {
            if let Some((loc, pos, since_real, since, what)) = self.held_up.take() {
                if real - since_real > STALL_SECS && now - since > least {
                    log_warning!(
                        LOG,
                        "still: {:.1}s ({:.0}s of the game's) on one tile at {loc} {pos:?} behind {what}, during \"{}\" (last action {})",
                        real - since_real,
                        now - since,
                        self.task,
                        self.last
                    );
                }
            }
            self.held_up = shown.clone().filter(|_| !resting).map(|what| (here.0.clone(), here.1, real, now, what));
        }
        let excused = resting || shown.is_some() || p.using_tool;
        let same = self.stand.as_ref().is_some_and(|(l, pos, ..)| on(l, pos));
        if excused || acted || !same {
            if !same {
                self.said = 0;
            }
            self.stand = (!excused).then_some((here.0, here.1, real, now));
            return None;
        }
        let (_, _, since_real, since) = self.stand.as_mut()?;
        let stood = (real - *since_real, now - *since);
        if stood.0 <= STALL_SECS || stood.1 <= least {
            return None;
        }
        (*since_real, *since) = (real, now);
        self.stalls += 1;
        Some(stood)
    }

    /// Has the farmer stood on one tile doing nothing for [`IDLE_GAME_MINUTES`] of the game's clock? (Said once a
    /// spot: where, and for how many minutes.) Pressing a shut door over and over is nothing done: only moving, a tool
    /// swung, a line out, a meal, a menu or a cutscene count.
    pub fn lingering(&mut self, world: &World) -> Option<(String, Pos, i64)> {
        let p = &world.player;
        // (nor held by the game: the bus home sets the farmer down at the stop with the clock run on; a farmer frozen
        // for real has a watch of its own)
        let busy = !world.ready
            || world.title
            || !world.fishing.phase.is_empty()
            || p.eating
            || p.using_tool
            || p.walking
            || !p.can_move
            || world.menu.is_some()
            || world.event.is_some()
            || world.clock.time >= 2400
            || world.clock.festival.is_some();
        // (the bus home's own ride: the farmer sits at its door while the drive runs the clock on, free to move as far
        // as the game says)
        let busy = busy || p.location == "BusStop" && p.pos() == BUS_DOOR;
        let here = (p.location.clone(), p.pos());
        let now = crate::world::minutes_of(world.clock.time);
        match self.lingering.as_mut() {
            Some((l, pos, since, said)) if !busy && *l == here.0 && *pos == here.1 => {
                // (the clock moves ten minutes at a time: two of its steps are more than ten minutes for sure; one can
                // be a moment, and a farmer just in at the door was "idle ten minutes" 30 ms after arriving)
                if now - *since > IDLE_GAME_MINUTES && !*said {
                    *said = true;
                    return Some((l.clone(), *pos, now - *since));
                }
                None
            }
            _ => {
                self.lingering = (!busy).then_some((here.0, here.1, now, false));
                None
            }
        }
    }

    /// A standstill was said or dealt with (`given_up`: the errand dropped, so the count for this spot begins again):
    /// how many times it has been said here.
    pub fn stood(&mut self, given_up: bool) -> i64 {
        self.said = if given_up { 0 } else { self.said + 1 };
        self.said
    }

    /// May the task's "at once" be decided on the look in hand? (So many times a look; then the game is looked at.)
    pub fn again(&mut self) -> bool {
        self.again += 1;
        self.again <= AGAIN
    }

    /// One look and what followed from it took `secs`: a long one is written down with how much of it was spent
    /// waiting for the game's answers (the rest was the bot's own thinking).
    pub fn took(&mut self, secs: f64) {
        self.again = 0;
        let secs = secs - crate::client::SHOWN.swap(0, std::sync::atomic::Ordering::Relaxed) as f64 / 1e6;
        let Ok(mut waited) = crate::client::WAITED.lock() else { return };
        let (micros, requests, slowest, worst) = std::mem::take(&mut *waited);
        let (asked, worst_secs) = (micros as f64 / 1e6, worst as f64 / 1e6);
        // (and a tally by task, once a minute: the game stands still while the bot thinks, so a task that thinks
        // long at every look is what the whole game's speed is waiting for)
        let tally = self.think.entry(self.task.chars().take(28).collect()).or_default();
        *tally = (tally.0 + (secs - asked).max(0.0), tally.1 + 1, tally.2 + asked, tally.3 + requests as i64);
        let now = crate::base::monotonic();
        if now - self.tallied > TALLY_SECS {
            let mut all: Vec<(String, (f64, i64, f64, i64))> = self.think.drain().collect();
            all.sort_by(|a, b| (b.1 .0 + b.1 .2).total_cmp(&(a.1 .0 + a.1 .2)));
            let said: Vec<String> = all
                .iter()
                .take(7)
                .map(|(task, (think, looks, asked, requests))| {
                    format!("\"{task}\" {looks} looks, thinking {:.0}ms ({:.2}ms each), {requests} requests {:.0}ms", think * 1e3, think * 1e3 / (*looks).max(1) as f64, asked * 1e3)
                })
                .collect();
            if self.tallied > 0.0 {
                log_info!(LOG, "looks in the last {:.0}s: {}", now - self.tallied, said.join("; "));
            }
            self.tallied = now;
        }
        // (the fishing minigame is played frame by frame inside one look: hundreds of quick requests are no stall. A
        // look is slow when the bot's own thinking took long, one answer did, or the answers on the whole did)
        let slow = secs - asked > SLOW_SECS / 2.0 || worst_secs > SLOW_SECS / 2.0 || asked / requests.max(1) as f64 > 0.05;
        if secs > SLOW_SECS && slow {
            self.stalls += 1;
            log_warning!(
                LOG,
                "slow: a look took {secs:.1}s ({requests} requests took {:.1}s of it, the slowest {slowest} {:.1}s) during \"{}\" (last action {})",
                asked,
                worst_secs,
                self.task,
                self.last
            );
        }
    }

    /// Items worth watching (what the quests wait for): one that leaves the pack is written down with what was going on,
    /// to tell a delivery from a loss.
    pub fn watch_items(&mut self, world: &World, ids: &[String]) {
        for id in ids {
            let now = world.count(id);
            let before = self.held.insert(id.clone(), now).unwrap_or(now);
            if now < before && world.ready {
                log_warning!(LOG, "lost: {} of {id} left the pack ({before} -> {now}) during \"{}\" (last action {})", before - now, self.task, self.last);
            }
        }
    }

    /// Each action sent, with the game's answer.
    pub fn sent(&mut self, action: &Action, answer: &Value) {
        let said = action.to_string();
        self.last = said.chars().take(120).collect();
        // (something done on the spot, a thing crafted, taken, bought or picked, is no standstill; a walk that goes
        // nowhere and a click on nothing are)
        let reply = crate::client::Answer::of(answer);
        if !reply.refused() && reply.did != Some(false) && !STILL_ALL_THE_SAME.contains(&action.name.as_str()) {
            self.acted = true;
        }
        if REPEATS_BY_NATURE.contains(&action.name.as_str()) {
            self.repeat = (String::new(), 0);
            return;
        }
        if self.repeat.0 == said {
            self.repeat.1 += 1;
        } else {
            self.repeat = (said, 1);
        }
        if self.repeat.1 == REPEATS {
            self.repeats += 1;
            let error: String = answer.to_string().chars().take(160).collect();
            log_warning!(LOG, "repeat: {} sent {} times in a row during \"{}\" -> {error}", self.last, REPEATS, self.task);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn at(x: i64, walking: bool) -> World {
        World::parse(&json!({"ready": true, "time": {"time": 900}, "player": {"location": "Town", "x": x, "y": 5, "walking": walking, "can_move": true}}))
    }

    #[test]
    fn a_walk_that_does_not_move_is_a_stall() {
        let mut s = Stalls::default();
        s.look(0.0, &at(1, true), "visit Abigail");
        s.look(0.5, &at(1, true), "visit Abigail");
        s.look(2.0, &at(1, true), "visit Abigail");
        assert_eq!(s.stalls, 0, "reported once it ends");
        s.look(2.1, &at(2, true), "visit Abigail");
        assert_eq!(s.stalls, 1);
        s.look(2.5, &at(3, false), "x");
        s.look(3.0, &at(4, false), "x");
        assert_eq!(s.stalls, 1, "moving along");
    }

    #[test]
    fn a_farmer_on_one_tile_for_over_a_second_is_stuck() {
        let mut s = Stalls::default();
        assert_eq!(s.standing(0.0, 0.0, &at(1, false), 8.0), None);
        assert_eq!(s.standing(0.9, 20.0, &at(1, false), 8.0), None, "not yet a second");
        let (real, game) = s.standing(1.5, 30.0, &at(1, false), 8.0).unwrap();
        assert!(real > 1.0 && game > 8.0);
        assert_eq!(s.standing(1.6, 31.0, &at(1, false), 8.0), None, "said once a second");
        assert!(s.standing(2.7, 60.0, &at(1, false), 8.0).is_some());
        // something done on the spot starts the count again; so does a step
        s.sent(&Action::new("craft", json!({"name": "Staircase"})), &json!({"status": "ok"}));
        assert_eq!(s.standing(4.0, 90.0, &at(1, false), 8.0), None);
        s.sent(&Action::new("interact", json!({"x": 1, "y": 2})), &json!({"status": "ok", "did": false}));
        assert!(s.standing(5.5, 120.0, &at(1, false), 8.0).is_some(), "a click on nothing is nothing done");
        assert_eq!(s.standing(7.0, 150.0, &at(2, false), 8.0), None);
        // a game that hardly ran is no standstill, however long the wall clock says
        assert_eq!(s.standing(9.0, 152.0, &at(2, false), 8.0), None);
        // a menu on screen is waited on, not stood through
        let menu = World::parse(&json!({"ready": true, "time": {"time": 900}, "menu": {"type": "ShopMenu"}, "player": {"location": "Town", "x": 2, "y": 5, "can_move": true}}));
        assert_eq!(s.standing(20.0, 300.0, &menu, 8.0), None);
    }

    #[test]
    fn the_same_action_thrice() {
        let mut s = Stalls::default();
        let walk = Action::new("walk", json!({"path": [[1, 2]]}));
        for _ in 0..3 {
            s.sent(&walk, &json!({"status": "ok"}));
        }
        assert_eq!(s.repeats, 1);
        let swing = Action::new("use_tool", json!({"slot": 1, "x": 3, "y": 4}));
        for _ in 0..5 {
            s.sent(&swing, &json!({"status": "ok"}));
        }
        assert_eq!(s.repeats, 1, "swings repeat by nature");
    }
}
