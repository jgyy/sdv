//! The mayor's prize machine: a prize ticket a pull, its prizes in a fixed order (mixed seeds, flower seeds, three
//! mystery boxes, stardrop tea, a bed, a quality sprinkler, saplings, then "Friendship 101", one of the books of
//! "Well-read", and on). Tickets come with every third Help Wanted notice filled, the board's special orders and the
//! festivals: they lay unused in the chest.

use serde_json::json;

use crate::base::JsonExt;
use crate::tasks::{busy, interact, Ctx, GoTo, Step, Task};
use crate::world::map::distance;
use crate::world::Pos;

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
    goto: Option<GoTo>,
    presses: i64,
    pulls: i64,
    done: bool,
}

impl PrizeMachine {
    pub fn new() -> PrizeMachine {
        PrizeMachine { goto: None, presses: 0, pulls: 0, done: false }
    }
}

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
        if menu.raw["busy"].flag() {
            return Some(Step::Wait(0.2));
        }
        if menu.raw["tickets"].int() > 0 && self.pulls < PULLS {
            self.pulls += 1;
            crate::log_info!(LOG, "pulling the prize machine's lever ({} tickets left)", menu.raw["tickets"].int());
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
        if self.done || w.count(TICKET) == 0 {
            if self.pulls > 0 {
                crate::log_info!(LOG, "the prize machine was pulled {} times", self.pulls);
            }
            return Step::Done;
        }
        let manor = crate::tasks::home::lost::MANOR;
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
