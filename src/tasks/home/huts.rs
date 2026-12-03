//! The Junimo huts emptied: each hut that holds a harvest is walked to, pressed from below (its bag hangs on its
//! bottom row), and all it holds taken.

use serde_json::json;

use crate::tasks::{busy, interact, Ctx, GoTo, Step, Task};
use crate::world::map::distance;
use crate::world::Pos;

/// The log of the Junimo huts errand.
const LOG: crate::logging::Logger = crate::logging::Logger::new("sdvbot.junimo");

/// Presses of one hut that open nothing before it is left for the day.
const PRESSES: i64 = 3;

/// Walk to each Junimo hut holding a harvest and take it all.
pub struct EmptyHuts {
    /// the huts left, by their top-left tile
    huts: Vec<Pos>,
    /// the walk to the hut in hand
    goto: Option<GoTo>,
    /// presses of the hut in hand so far
    presses: i64,
    /// stands below the hut's bag tried and found cut off
    tried: usize,
    /// the hut's menu: taken from, then shut
    lid: i64,
}

impl EmptyHuts {
    /// The errand for the huts at the given top-left tiles.
    pub fn new(huts: Vec<Pos>) -> EmptyHuts {
        EmptyHuts { huts, goto: None, presses: 0, tried: 0, lid: 0 }
    }

    /// Leave the hut in hand and go on to the next.
    fn next(&mut self) {
        self.huts.remove(0);
        self.goto = None;
        self.presses = 0;
        self.tried = 0;
        self.lid = 0;
    }
}

impl Task for EmptyHuts {
    fn name(&self) -> String {
        "empty the Junimo huts".to_string()
    }

    fn place(&self) -> Option<String> {
        Some("Farm".to_string())
    }

    fn on_menu(&mut self, ctx: &mut Ctx) -> Option<Step> {
        let _ = ctx.world.menu.as_ref().filter(|m| m.kind == "ItemGrabMenu")?;
        self.lid += 1;
        if self.lid % 2 == 1 {
            return Some(Step::act("grab_all", json!({})));
        }
        // (taken from: the lid shut, and on to the next hut)
        self.next();
        Some(Step::act("menu_close", json!({})))
    }

    fn step(&mut self, ctx: &mut Ctx) -> Step {
        if let Some(wait) = busy(ctx.world) {
            return wait;
        }
        let Some(&hut) = self.huts.first() else { return Step::Done };
        // the bag: the hut's bottom middle, pressed from the tile below it, or from either tile cornerwise below (the
        // bridge presses a tile cornerwise too: a quality sprinkler set on the tile below had both huts "cut off" for
        // days, their harvests left in them)
        let bag = (hut.0 + 1, hut.1 + 1);
        let stands = [(bag.0, bag.1 + 1), (bag.0 - 1, bag.1 + 1), (bag.0 + 1, bag.1 + 1)];
        let w = ctx.world;
        if w.player.location == "Farm" && (stands.contains(&w.player.pos()) || distance(w.player.pos(), bag) <= 1) {
            self.presses += 1;
            if self.presses > PRESSES {
                crate::log_info!(LOG, "the hut at {hut:?} opened nothing: left for today");
                self.next();
                return Step::Wait(0.0);
            }
            return interact(bag, None);
        }
        let Some(&stand) = stands.get(self.tried) else {
            crate::log_info!(LOG, "the hut at {hut:?} cannot be got to from below: left for today");
            self.next();
            return Step::Wait(0.0);
        };
        let goto = self.goto.get_or_insert_with(|| GoTo::tile("Farm", stand));
        match goto.step(ctx) {
            Step::Done => {
                self.goto = None;
                Step::Wait(0.0)
            }
            Step::Fail(why) => {
                crate::log_info!(LOG, "the hut at {hut:?} cannot be got to at {stand:?} ({why})");
                self.goto = None;
                self.tried += 1;
                Step::Wait(0.0)
            }
            other => other,
        }
    }
}
