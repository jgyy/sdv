//! The mayor's prize machine: a prize ticket a pull, its prizes in a fixed order (mixed seeds, flower seeds, three
//! mystery boxes, stardrop tea, a bed, a quality sprinkler, saplings, then "Friendship 101", one of the books of
//! "Well-read", and on). Tickets come with every third Help Wanted notice filled, the board's special orders and the
//! festivals: they lay unused in the chest.

use serde_json::json;

use crate::tasks::{busy, interact, Ctx, GoTo, Step, Task};
use crate::world::map::distance;
use crate::world::Pos;

/// The log of the prize machine errand.
const LOG: crate::logging::Logger = crate::logging::Logger::new("sdvbot.prize");

/// The machine in the mayor's house.
pub const MACHINE: Pos = (1, 5);
/// The ticket, as carried.
pub const TICKET: &str = "PrizeTicket";
/// Presses of the machine that open nothing before the errand is given up.
const PRESSES: i64 = 4;
/// Pulls at most in one visit (a stuck lever is not pulled for ever).
const PULLS: i64 = 30;

/// Pull the prize machine's lever once for every ticket carried.
pub struct PrizeMachine {
    /// the walk to the machine
    goto: Option<GoTo>,
    /// presses of the machine so far
    presses: i64,
    /// pulls of the lever so far
    pulls: i64,
    /// whether the tickets have all been used
    done: bool,
    /// walks over the prizes left lying on the floor
    sweeps: i64,
}

impl PrizeMachine {
    /// The errand with no pulls yet.
    pub fn new() -> PrizeMachine {
        PrizeMachine { goto: None, presses: 0, pulls: 0, done: false, sweeps: 0 }
    }
}

/// Walks over the things lying on the mayor's floor before the errand ends, and the note kept while some lie there.
const SWEEPS: i64 = 12;
/// The note kept while prizes lie on the mayor's floor.
pub const SWEEP: &str = "prize_sweep";

impl Default for PrizeMachine {
    fn default() -> Self {
        PrizeMachine::new()
    }
}

impl Task for PrizeMachine {
    fn name(&self) -> String {
        "pull the mayor's prize machine".to_string()
    }

    fn place(&self) -> Option<String> {
        Some(crate::tasks::home::lost::MANOR.to_string())
    }

    fn on_menu(&mut self, ctx: &mut Ctx) -> Option<Step> {
        let menu = ctx.world.menu.as_ref()?;
        if menu.kind != "PrizeTicketMenu" {
            return None;
        }
        if menu.busy {
            return Some(Step::Wait(0.2));
        }
        if menu.tickets > 0 && self.pulls < PULLS {
            self.pulls += 1;
            crate::log_info!(LOG, "pulling the prize machine's lever ({} tickets left)", menu.tickets);
            return Some(Step::act("menu_click", json!({})));
        }
        self.done = true;
        Some(Step::act("menu_close", json!({})))
    }

    fn step(&mut self, ctx: &mut Ctx) -> Step {
        if let Some(wait) = busy(ctx.world) {
            return wait;
        }
        let w = ctx.world;
        let manor = crate::tasks::home::lost::MANOR;
        // (what the machine gave with the pack full lies on the mayor's floor: picked up, walked over. "Friendship 101",
        // a book of "Well-read", lay there with three other prizes after fourteen pulls into a full pack)
        if w.player.location == manor && w.free_slots() > 0 && self.sweeps < SWEEPS {
            if let Some(&(x, y, _)) = w.here.debris.iter().min_by_key(|(x, y, _)| distance(w.player.pos(), (*x, *y))) {
                self.sweeps += 1;
                // (within two tiles is near enough to draw it in: the prizes lay half inside the wall)
                if let Some(walk) = ctx.here().ok().and_then(|g| crate::tasks::town::gifts::walk_to_reach(&g, w.player.pos(), (x, y))) {
                    return walk;
                }
                return Step::Wait(0.5);
            }
        }
        // (no tickets, but prizes left lying from another day: to the mayor's floor for them)
        let sweep = !ctx.mem.recall(SWEEP).is_null();
        if (self.done || w.count(TICKET) == 0) && !(sweep && w.player.location != manor && self.sweeps == 0) {
            if self.pulls > 0 {
                crate::log_info!(LOG, "the prize machine was pulled {} times", self.pulls);
            }
            // (remembered while something still lies there: the pack was full, or the walks ran out)
            if w.player.location == manor {
                if w.here.debris.is_empty() {
                    ctx.mem.forget(SWEEP);
                } else {
                    crate::log_info!(LOG, "{} prizes left lying on the mayor's floor", w.here.debris.len());
                    ctx.mem.note(SWEEP, json!(w.clock.days_played));
                }
                ctx.mem.save();
            }
            return Step::Done;
        }
        if w.player.location == manor && w.count(TICKET) == 0 {
            // (the sweep is over and nothing is left to pull)
            self.done = true;
            return Step::Wait(0.0);
        }
        if w.player.location == manor && distance(w.player.pos(), MACHINE) <= 1 {
            self.presses += 1;
            if self.presses > PRESSES {
                return Step::Fail("the prize machine opened nothing".to_string());
            }
            return interact(MACHINE, None);
        }
        if w.player.location != manor && w.clock.time < crate::tasks::home::lost::OPENS {
            return crate::tasks::wait_at_door(ctx, &mut self.goto, manor);
        }
        let goto = self.goto.get_or_insert_with(|| GoTo::next_to(manor, MACHINE));
        match goto.step(ctx) {
            Step::Done => {
                self.goto = None;
                Step::Wait(0.0)
            }
            other => other,
        }
    }
}
