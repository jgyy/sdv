//! The Saloon's arcade machine, "Journey of the Prairie King" (two achievements: beat it, and beat it without
//! dying). The bridge plays it frame by frame (its autopilot); this task walks to the machine, starts a new game,
//! turns the autopilot on and waits for the machine to let go. The game's clock stands still meanwhile.

use serde_json::json;

use crate::tasks::{busy, interact, Ctx, GoTo, Step, Task};
use crate::world::map::distance;
use crate::world::Pos;

/// The log of the arcade errand.
const LOG: crate::logging::Logger = crate::logging::Logger::new("sdvbot.arcade");

/// The Saloon, where the cabinet stands.
pub const SALOON: &str = "Saloon";
/// The Prairie King's cabinet in the Saloon.
pub const MACHINE: Pos = (33, 17);
/// Presses of the cabinet that start nothing before the errand is given up.
const PRESSES: i64 = 4;
/// Seconds of the bot's clock between two lines of the game's state in the log.
const REPORT_EVERY: f64 = 20.0;
/// Game overs (each a whole new game the autopilot starts by itself) before the machine is left for the day.
const GAME_OVERS: i64 = 3;
/// Real seconds a visit to the cabinet may last at most. (Not the bot's clock: that is the game's pulse, run on at
/// the bridge's pace while the day stands still, half an hour of it in a real minute; and with no cap at all a stand-off
/// held the farm still for ten real minutes.)
const SESSION: f64 = 120.0;
/// Games begun afresh in one visit while going for a run without a life lost (each ends at the first life lost).
const ATTEMPTS: i64 = 3;
/// Real seconds a run still without a life lost may go on, once it is past the first boss: the cap above ended a
/// run on wave nine that had lost nothing (the late waves' crowds slow the machine), and such a run is the whole point.
const FLAWLESS_SESSION: f64 = 480.0;
/// Real seconds after a new wave began within which a run without a life lost may be left at the visit's end (the
/// game saves as each wave begins: left mid-wave, the next visit plays the wave again from its start, and a boss fight
/// longer than a visit was never got past).
const JUST_SAVED: f64 = 3.0;
/// Real seconds a game may stand with no monster and the same wave before the machine is left whatever the run: a
/// wave that never came held a visit for eight minutes, the farm standing still.
const EMPTY_STALL: f64 = 20.0;
/// Real seconds the cowboy may stand on one tile with the same monsters about and the same wave before the machine is
/// left whatever the run (a stand-off with spikeys behind a fence held a visit for eight minutes).
const STANDOFF: f64 = 25.0;
/// Real seconds a game is up before a lost life is believed: the first look at a game just begun can still show the
/// last one's, and a run was left at once for a life it had not lost.
const SETTLE: f64 = 1.5;
/// Real seconds between orders to leave while the machine has not let go: a game begun anew under the first order
/// cleared it, and the autopilot played on through every life for thirteen minutes, the farm standing still.
const QUIT_AGAIN: f64 = 3.0;
/// Real seconds the end's cutscene is watched before the machine is left (the game counts the achievements as it
/// begins; left alone, it holds the cabinet for good).
const END_WAIT: f64 = 4.0;

/// Play the Prairie King at the Saloon's cabinet with the bridge's autopilot until the machine lets go.
pub struct Arcade {
    /// leave a game in which a life was lost (the run no longer counts for "without dying"); else play it out
    pub flawless_only: bool,
    /// the walk to the cabinet
    goto: Option<GoTo>,
    /// presses of the cabinet so far
    presses: i64,
    /// whether the game has been seen running
    seen: bool,
    /// real seconds (monotonic clock) when the first game of the visit was seen
    since: Option<f64>,
    /// real seconds (monotonic clock) of the last state line logged
    reported: f64,
    /// game overs seen this visit
    game_overs: i64,
    /// whether the last look showed the game over
    was_over: bool,
    /// whether the order to leave the machine has been sent
    quitting: bool,
    /// the autopilot has been told to play this session (whatever it was told before: a "leave" order outlives it)
    armed: bool,
    /// the hour the walk in found the door shut (the Saloon at noon): waited at the door half an hour from then
    shut_at: Option<i64>,
    /// a stand-off's map has been logged
    mapped: bool,
    /// games begun this visit, and the furthest wave reached
    attempts: i64,
    /// the furthest wave reached
    best_wave: i64,
    /// the death cause last logged
    death_logged: String,
    /// when the order to leave was last sent, and when the end's cutscene was first seen
    quit_sent: f64,
    /// when the end's cutscene was first seen
    end_seen: Option<f64>,
    /// when this game (of the visit's) was first seen up
    game_since: f64,
    /// the wave last seen, and when it began
    wave_seen: i64,
    /// when the wave last seen began
    wave_began: f64,
    /// since when no monster has been on the field
    empty_since: Option<f64>,
    /// the cowboy's tile, the monsters' count and the wave last seen, and since when they have not changed
    standing: (i64, i64, i64, i64),
    /// since when the cowboy's tile, the monsters and the wave have not changed
    standing_since: f64,
    /// when the farmer was last freed after the machine let go
    freed_at: f64,
}

impl Arcade {
    /// The errand; with `flawless_only` a game with a life lost is left at once.
    pub fn new(flawless_only: bool) -> Arcade {
        Arcade {
            flawless_only,
            goto: None,
            presses: 0,
            seen: false,
            since: None,
            reported: 0.0,
            game_overs: 0,
            was_over: false,
            quitting: false,
            armed: false,
            shut_at: None,
            mapped: false,
            attempts: 0,
            best_wave: 0,
            death_logged: String::new(),
            quit_sent: 0.0,
            end_seen: None,
            game_since: 0.0,
            wave_seen: -1,
            wave_began: 0.0,
            empty_since: None,
            standing: (-1, -1, -1, -1),
            standing_since: 0.0,
            freed_at: 0.0,
        }
    }
}

impl Task for Arcade {
    fn name(&self) -> String {
        "play the Prairie King".to_string()
    }

    fn place(&self) -> Option<String> {
        Some(SALOON.to_string())
    }

    fn spot(&self) -> Option<Pos> {
        Some(MACHINE)
    }

    fn not_before(&self) -> Option<i64> {
        Some(1200)
    }

    fn deadline(&self) -> Option<i64> {
        Some(2300)
    }

    fn stands_by(&self) -> bool {
        self.seen
    }

    fn on_menu(&mut self, ctx: &mut Ctx) -> Option<Step> {
        let menu = ctx.world.menu.as_ref()?;
        // (a question still opening takes no clicked answer: six refusals in a row dropped the errand. The cabinet's
        // own question is answered by the bridge whatever its state)
        if menu.opening && !menu.responses.iter().any(|r| r.key == "NewGame") {
            return Some(Step::Wait(0.2));
        }
        // (saved progress asks: continue, new game, exit. The saved game goes on when no life has been lost in it:
        // the game saves as each wave begins and keeps whether a life was lost, so a run without one that a visit
        // cut short is taken up again where it was. Otherwise a new game: a run with a life lost counts for nothing
        // "without dying")
        let save = ctx.world.arcade_save.as_ref();
        let resume = save.is_some_and(|s| !s.died);
        let order: &[&str] = if resume { &["Continue", "NewGame", "Yes"] } else { &["NewGame", "Yes"] };
        let key = order.iter().find_map(|k| menu.responses.iter().find(|r| r.key == *k)).map(|r| r.key.clone())?;
        if let Some(s) = save.filter(|_| key == "Continue") {
            crate::log_info!(LOG, "the saved game has lost no life (world {} wave {}, {} lives): going on with it", s.world, s.wave, s.lives);
        }
        crate::log_info!(LOG, "the cabinet asks: answering {key}");
        // (the game's own answer done by the bridge, not clicked: clicked, the box could stay half-open for good)
        if key == "Continue" || key == "NewGame" {
            return Some(Step::act("arcade_start", json!({ "resume": key == "Continue" })));
        }
        Some(Step::act("answer", json!({ "key": key })))
    }

    fn step(&mut self, ctx: &mut Ctx) -> Step {
        let w = ctx.world;
        if let Some(game) = w.minigame.as_ref() {
            let now = crate::base::monotonic();
            let since = *self.since.get_or_insert(now);
            if !self.seen {
                self.seen = true;
                self.game_since = now;
                crate::log_info!(LOG, "the Prairie King is up");
            }
            if now - self.reported >= REPORT_EVERY {
                self.reported = now;
                let foes = game.foes.clone();
                crate::log_info!(
                    LOG,
                    "world {} wave {}, lives {}, coins {}, lost {} (died {}), {} monsters: {} (at {},{}{})",
                    game.world,
                    game.wave,
                    game.lives,
                    game.coins,
                    game.deaths,
                    game.died,
                    game.monsters,
                    game.doing.as_str(),
                    game.x,
                    game.y,
                    if foes.is_empty() { format!("; {}", game.phase.as_str()) } else { format!("; {}", foes.join(", ")) }
                );
                // (a stand-off: the map as the machine shows it, once)
                if game.doing.as_str().contains("no clear line") && !self.mapped {
                    self.mapped = true;
                    crate::log_info!(LOG, "the map (P cowboy, M monsters, digits tile types; 0 1 5-9 walls, 7 stops bullets):\n{}", game.map.clone().join("\n"));
                }
            }
            self.best_wave = self.best_wave.max(game.wave);
            let death = game.last_death.clone();
            if !death.is_empty() && death != self.death_logged {
                crate::log_info!(LOG, "a life lost: {death}");
                self.death_logged = death;
            }
            let over = game.game_over;
            if over && !self.was_over {
                self.game_overs += 1;
                crate::log_info!(LOG, "game over ({} of {GAME_OVERS})", self.game_overs);
            }
            self.was_over = over;
            let settled = now - self.game_since > SETTLE;
            let lost = self.flawless_only && settled && game.died && !game.the_end;
            if game.wave != self.wave_seen {
                self.wave_seen = game.wave;
                self.wave_began = now;
            }
            // (a run without a life lost is left only as a wave begins, just saved, or at the long cap)
            let going_well = self.flawless_only && !game.died;
            let just_saved = now - self.wave_began < JUST_SAVED && now - self.game_since > JUST_SAVED;
            if game.monsters > 0 {
                self.empty_since = None;
            }
            let empty_for = now - self.empty_since.get_or_insert(now).max(self.wave_began);
            if empty_for > EMPTY_STALL && !self.quitting {
                crate::log_warning!(LOG, "no monster and no new wave for {empty_for:.0}s: the game is stuck ({}; {})", game.phase.as_str(), game.sim.as_str());
            }
            let standing = (game.x, game.y, game.monsters, game.wave);
            if standing != self.standing {
                self.standing = standing;
                self.standing_since = now;
            }
            let standoff = now - self.standing_since > STANDOFF && game.monsters > 0;
            if standoff && !self.quitting {
                crate::log_warning!(LOG, "a stand-off: nothing has changed for {:.0}s ({})", now - self.standing_since, game.sim.as_str());
            }
            let stalled = empty_for > EMPTY_STALL || standoff;
            let tired = self.game_overs >= GAME_OVERS || stalled || now - since > FLAWLESS_SESSION || now - since > SESSION && (!going_well || just_saved);
            let ended = game.the_end && now - *self.end_seen.get_or_insert(now) > END_WAIT;
            if (lost || tired || ended) && !self.quitting {
                self.quitting = true;
                self.quit_sent = now;
                crate::log_info!(
                    LOG,
                    "leaving the machine ({})",
                    if ended {
                        "the game is won"
                    } else if lost {
                        "a life lost: this run cannot be flawless"
                    } else {
                        "enough for today"
                    }
                );
                return Step::act("arcade", json!({"on": true, "quit": true}));
            }
            if self.quitting {
                if now - self.quit_sent > QUIT_AGAIN {
                    self.quit_sent = now;
                    crate::log_info!(LOG, "the machine has not let go: telling the autopilot again to leave");
                    return Step::act("arcade", json!({"on": true, "quit": true}));
                }
                return Step::Wait(0.5);
            }
            if !self.armed || !game.on {
                self.armed = true;
                return Step::act("arcade", json!({"on": true, "quit": false}));
            }
            return Step::Wait(1.0);
        }
        if self.seen {
            // (the farmer freed first: left frozen at the cabinet, the next errand's walk never began, nothing frees
            // a walk that cannot move, and the supervisor restarted the game)
            if !w.player.can_move && w.menu.is_none() && w.event.is_none() {
                let now = crate::base::monotonic();
                if now - self.freed_at > 1.0 {
                    self.freed_at = now;
                    return Step::act("unstick", json!({}));
                }
                return Step::Wait(0.3);
            }
            self.attempts += 1;
            crate::log_info!(LOG, "the machine has let go ({} game overs; attempt {}, furthest wave {})", self.game_overs, self.attempts, self.best_wave);
            // (going for a run with no life lost: another game at once, the clock standing still, while the visit lasts)
            let fresh = self.flawless_only && self.attempts < ATTEMPTS && self.since.is_some_and(|t| crate::base::monotonic() - t < SESSION) && self.game_overs < GAME_OVERS;
            if !fresh {
                return Step::Done;
            }
            self.seen = false;
            self.armed = false;
            self.quitting = false;
            self.end_seen = None;
            self.wave_seen = -1;
            self.empty_since = None;
            self.presses = 0;
            self.mapped = false;
            return Step::Wait(0.5);
        }
        // (the machine lets go of the farmer still frozen, nothing on screen: freed here, a second apart; the bot's own
        // freeing is held off at the cabinet, and the next game was never begun)
        if !w.player.can_move && !w.player.using_tool && w.menu.is_none() && w.event.is_none() && w.player.location == SALOON {
            let now = crate::base::monotonic();
            if now - self.freed_at > 1.0 {
                self.freed_at = now;
                return Step::act("unstick", json!({}));
            }
        }
        if let Some(wait) = busy(w) {
            return wait;
        }
        // (the Saloon opens at noon: before that, the walk goes to its door and waits there; at noon itself the door
        // may still read as shut for a few minutes)
        if (w.clock.time < 1200 || self.shut_at.is_some_and(|t| w.clock.time < t + 30)) && w.player.location != SALOON {
            return crate::tasks::wait_at_door(ctx, &mut self.goto, SALOON);
        }
        if w.player.location == SALOON && distance(w.player.pos(), MACHINE) <= 1 {
            self.presses += 1;
            if self.presses > PRESSES {
                return Step::Fail("the cabinet started no game".to_string());
            }
            return interact(MACHINE, None);
        }
        let goto = self.goto.get_or_insert_with(|| GoTo::next_to(SALOON, MACHINE));
        match goto.step(ctx) {
            Step::Done => {
                self.goto = None;
                Step::Wait(0.0)
            }
            Step::Fail(why) if self.shut_at.is_none() && w.clock.time < 1300 => {
                crate::log_info!(LOG, "no way in yet ({why}): waiting at the Saloon's door");
                self.shut_at = Some(w.clock.time);
                self.goto = None;
                Step::Wait(0.5)
            }
            other => other,
        }
    }
}

/// Leave the cabinet: the autopilot told to press Exit until the machine lets go.
pub struct LeaveArcade {
    /// presses of the cabinet's exit so far
    tries: i64,
}

impl Task for LeaveArcade {
    fn name(&self) -> String {
        "leave the arcade cabinet".to_string()
    }

    fn stands_by(&self) -> bool {
        true
    }

    fn step(&mut self, ctx: &mut Ctx) -> Step {
        if ctx.world.minigame.is_none() {
            return Step::Done;
        }
        self.tries += 1;
        if self.tries > 60 {
            return Step::Fail("the arcade cabinet does not let go".to_string());
        }
        if self.tries % 10 == 1 {
            return Step::act("arcade", json!({"on": true, "quit": true}));
        }
        Step::Wait(0.5)
    }
}

/// An arcade game up with anything but the arcade's own task in hand (a task dropped by a watchdog, a restart): out
/// of the cabinet first, or nothing else can be done.
pub fn shut_in(world: &crate::world::World, current: Option<&dyn Task>) -> Option<Box<dyn Task>> {
    if world.minigame.is_none() || current.is_some_and(|t| t.name() == "play the Prairie King" || t.name() == "leave the arcade cabinet") {
        return None;
    }
    crate::log_info!(LOG, "at the arcade cabinet with {}: out of it first", current.map_or("nothing in hand".to_string(), |t| format!("\"{}\" in hand", t.name())));
    Some(Box::new(LeaveArcade { tries: 0 }))
}
