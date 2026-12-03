//! The fish ponds: each is pressed from below its middle, to take out what it has made (a squid's ink, a fish's roe)
//! or, standing empty, to put in the fish it is to keep.

use crate::tasks::{busy, interact, Ctx, GoTo, Step, Task};
use crate::world::map::distance;
use crate::world::Pos;

/// The log of the fish ponds.
const LOG: crate::logging::Logger = crate::logging::Logger::new("sdvbot.ponds");
/// Presses of one pond before the errand goes on to the next.
const PRESSES: i64 = 2;

/// A pond to see to: its top-left tile, and the fish (a qualified id) to put in it, if it stands empty.
#[derive(Clone, Debug, PartialEq)]
pub struct PondJob {
    /// the pond's top-left tile
    pub at: Pos,
    /// the fish to put in it, when it is empty
    pub stock: Option<String>,
    /// its fish make nothing wanted: thrown out first (as its menu's "empty the pond" does), and `stock` put in
    pub empty: bool,
}

/// Walk to each fish pond in turn and press it: what it made comes out, and an empty one is given its fish.
pub struct TendPonds {
    /// the ponds left
    jobs: Vec<PondJob>,
    /// the walk to the pond in hand
    goto: Option<GoTo>,
    /// presses of the pond in hand so far
    presses: i64,
}

impl TendPonds {
    /// The errand for these ponds.
    pub fn new(jobs: Vec<PondJob>) -> TendPonds {
        TendPonds { jobs, goto: None, presses: 0 }
    }
}

impl Task for TendPonds {
    fn name(&self) -> String {
        "tend the fish ponds".to_string()
    }

    fn place(&self) -> Option<String> {
        Some("Farm".to_string())
    }

    fn step(&mut self, ctx: &mut Ctx) -> Step {
        if let Some(wait) = busy(ctx.world) {
            return wait;
        }
        if let Some(goto) = self.goto.as_mut() {
            match goto.step(ctx) {
                Step::Done => self.goto = None,
                Step::Fail(why) => {
                    crate::log_info!(LOG, "the pond at {:?} cannot be got to ({why}): left for today", self.jobs.first().map(|j| j.at));
                    self.goto = None;
                    self.presses = 0;
                    if !self.jobs.is_empty() {
                        self.jobs.remove(0);
                    }
                    return Step::Wait(0.0);
                }
                other => return other,
            }
        }
        let Some(job) = self.jobs.first().cloned() else { return Step::Done };
        // (its middle's bottom tile, pressed from the tile below it)
        let edge = (job.at.0 + 2, job.at.1 + 4);
        let w = ctx.world;
        if w.player.location != "Farm" || distance(w.player.pos(), edge) > 1 {
            self.goto = Some(GoTo::next_to("Farm", edge));
            return Step::Wait(0.0);
        }
        if self.presses >= PRESSES {
            self.jobs.remove(0);
            self.presses = 0;
            return Step::Wait(0.0);
        }
        // a pond whose fish make nothing wanted is emptied first (once: then it takes the new fish like any empty pond)
        if job.empty {
            if let Some(j) = self.jobs.first_mut() {
                j.empty = false;
            }
            crate::log_info!(LOG, "emptying the pond at {:?} for a fish that makes roe", job.at);
            return Step::act("pond_empty", serde_json::json!({"x": job.at.0, "y": job.at.1}));
        }
        self.presses += 1;
        // the first press takes out what it made; the fish goes in with the second, held (an empty pond takes it at once)
        let fish = job.stock.as_deref().and_then(|id| w.items().find(|i| i.id == id));
        if let Some(f) = fish.filter(|_| self.presses == PRESSES || job.stock.is_some()) {
            crate::log_info!(LOG, "putting a {} into the pond at {:?}", f.name, job.at);
            return interact(edge, Some(f.slot));
        }
        interact(edge, None)
    }
}
