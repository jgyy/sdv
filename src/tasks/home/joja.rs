//! Joja's community development form at Morris's counter: one project bought a visit (the form shuts itself a second
//! after a purchase, and Morris takes no second order until the work is done next morning).

use serde_json::json;

use crate::tasks::{busy, interact, Ctx, GoTo, Step, Task};
use crate::world::map::distance;
use crate::world::Pos;

/// The log of the Joja form errand.
const LOG: crate::logging::Logger = crate::logging::Logger::new("sdvbot.joja");

/// Morris's counter: the tile that asks about membership, the form and the theater.
pub const COUNTER: Pos = (21, 25);
/// The JojaMart, where Morris's counter is.
pub const STORE: &str = "JojaMart";
/// The hour the store's door is unlocked.
const OPENS: i64 = 900;
/// Presses of the counter that open nothing before the errand is given up.
const PRESSES: i64 = 4;
/// Looks waited for the form to take the purchase and shut.
const SETTLE: i64 = 6;

/// Buy one project off the form: 0 bus, 1 minecarts, 2 bridge, 3 greenhouse, 4 panning.
pub struct JojaForm {
    /// the form's button for the project
    button: i64,
    /// the project's price in gold
    price: i64,
    /// the walk to the counter
    goto: Option<GoTo>,
    /// presses of the counter so far
    presses: i64,
    /// whether the purchase has been made
    bought: bool,
    /// looks spent waiting for the form to shut after the purchase
    settled: i64,
}

impl JojaForm {
    /// The errand to buy the project of form button `button` for `price` gold.
    pub fn new(button: i64, price: i64) -> JojaForm {
        JojaForm { button, price, goto: None, presses: 0, bought: false, settled: 0 }
    }
}

impl Task for JojaForm {
    fn name(&self) -> String {
        format!("buy Joja's development project {}", self.button)
    }

    fn place(&self) -> Option<String> {
        Some(STORE.to_string())
    }

    fn spot(&self) -> Option<Pos> {
        Some(COUNTER)
    }

    fn not_before(&self) -> Option<i64> {
        Some(OPENS)
    }

    fn deadline(&self) -> Option<i64> {
        Some(2200)
    }

    fn on_menu(&mut self, ctx: &mut Ctx) -> Option<Step> {
        let menu = ctx.world.menu.as_ref()?;
        if menu.kind == "JojaCDMenu" {
            if self.bought {
                return Some(Step::Wait(0.3));
            }
            self.bought = true;
            crate::log_info!(LOG, "buying project {} ({} gold)", self.button, self.price);
            return Some(Step::act("joja_buy", json!({"button": self.button})));
        }
        // "Care to take a look?" at the form: yes
        let yes = menu.responses.iter().find(|r| r.key == "Yes")?;
        Some(Step::act("answer", json!({"key": yes.key})))
    }

    fn step(&mut self, ctx: &mut Ctx) -> Step {
        if let Some(wait) = busy(ctx.world) {
            return wait;
        }
        let w = ctx.world;
        if self.bought {
            self.settled += 1;
            return if self.settled > SETTLE { Step::Done } else { Step::Wait(0.3) };
        }
        if w.player.money < self.price {
            crate::log_info!(LOG, "project {} takes {} gold and {} are left: not walked to", self.button, self.price, w.player.money);
            return Step::Done;
        }
        if w.player.location == STORE && distance(w.player.pos(), COUNTER) <= 1 {
            self.presses += 1;
            if self.presses > PRESSES {
                return Step::Fail("Morris's counter opened no form".to_string());
            }
            return interact(COUNTER, None);
        }
        // (the store is locked before nine: begun early for the walk, the errand waits at its door. Walked to, the
        // locked door gave "no route" and the day's project was given up at twenty past seven)
        if w.player.location != STORE && w.clock.time < OPENS {
            return crate::tasks::wait_at_door(ctx, &mut self.goto, STORE);
        }
        let goto = self.goto.get_or_insert_with(|| GoTo::next_to(STORE, COUNTER));
        match goto.step(ctx) {
            Step::Done => {
                self.goto = None;
                Step::Wait(0.0)
            }
            other => other,
        }
    }
}
