//! Dead time, written down so it can be found and fixed: the farmer standing still for more than a second while a walk
//! is under way or a task has nothing to say, and the same action sent three times in a row. Neither changes what the
//! bot does; each lands in the log as one `stall:` or `repeat:` line with what was going on.

use serde_json::Value;

use crate::client::Action;
use crate::logging::Logger;
use crate::world::{Pos, World};
use crate::log_warning;

static LOG: Logger = Logger::new("sdvbot.stalls");

/// Real seconds standing still before it counts.
pub const STALL_SECS: f64 = 1.0;
/// The same action this many times in a row is worth a line.
pub const REPEATS: i64 = 3;

/// Actions that repeat by nature: a tree takes ten swings, a fish is reeled frame by frame, a meal may be two, a monster
/// is waited for face to face.
const REPEATS_BY_NATURE: [&str; 10] = ["use_tool", "fish_hold", "hook", "cast", "fish_ok", "fish_stop", "eat", "menu_ok", "menu_click", "face"];

#[derive(Default)]
pub struct Stalls {
    /// a walk under way that has not moved: where, since when (real seconds)
    still: Option<(String, Pos, f64)>,
    /// the farmer free to act, not walking and not working, on one tile: where, since when
    idle: Option<(String, Pos, f64)>,
    /// the task and the last action meanwhile
    task: String,
    last: String,
    /// the last action sent and how many times in a row
    repeat: (String, i64),
    /// how many of each watched item (what the quests ask for) the pack held at the last look
    held: std::collections::HashMap<String, i64>,
    pub stalls: i64,
    pub repeats: i64,
}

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

    /// One look and what followed from it took `secs`: a long one is written down with how much of it was spent
    /// waiting for the game's answers (the rest was the bot's own thinking).
    pub fn took(&mut self, secs: f64) {
        let Ok(mut waited) = crate::client::WAITED.lock() else { return };
        let (micros, requests, slowest, worst) = std::mem::take(&mut *waited);
        let (asked, worst_secs) = (micros as f64 / 1e6, worst as f64 / 1e6);
        // (the fishing minigame is played frame by frame inside one look: hundreds of quick requests are no stall. A
        // look is slow when the bot's own thinking took long, one answer did, or the answers on the whole did)
        let slow = secs - asked > SLOW_SECS / 2.0 || worst_secs > SLOW_SECS / 2.0 || asked / requests.max(1) as f64 > 0.05;
        if secs > SLOW_SECS && slow {
            self.stalls += 1;
            log_warning!(LOG, "slow: a look took {secs:.1}s ({requests} requests took {:.1}s of it, the slowest {slowest} {:.1}s) during \"{}\" (last action {})", asked, worst_secs, self.task, self.last);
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
