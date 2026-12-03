//! The travelling cart in the Forest (Fridays and Sundays): walked to while it stands there, and bought from.

use serde_json::json;

use crate::tasks::shop::{affordable, Want};
use crate::tasks::{busy, interact, Ctx, GoTo, Step, Task};
use crate::world::Pos;

use super::{LOG, PRESSES};

/// Where the travelling cart stands, the tile its counter is pressed at, the days of the week it comes (Friday and
/// Sunday) and the hour it leaves.
pub const CART_PLACE: &str = "Forest";
/// The tile the cart's counter is pressed at.
pub const CART_TILE: Pos = (27, 11);
/// Where a customer stands: below the counter (the tiles beside it are the cart's own body).
pub const CART_STAND: Pos = (27, 12);
/// The days of the week the cart comes (Friday and Sunday).
pub const CART_DAYS: [i64; 2] = [5, 7];
/// The hour (hhmm) the cart leaves.
pub const CART_SHUTS: i64 = 2000;

/// A look at the travelling cart: of what it has brought today, whatever is on the list is bought (its stock is ten
/// things out of hundreds, different every time, at three to five times their price: the one shop where a thing out
/// of season, or from a place not yet reached, can be had).
pub struct Cart {
    /// what is wanted from the cart
    pub wants: Vec<Want>,
    /// the walk to the cart's counter
    goto: Option<GoTo>,
    /// presses of the counter so far
    tries: i64,
    /// whether the shopping is over
    finished: bool,
    /// ids of what has been bought
    pub bought: Vec<String>,
}

impl Cart {
    /// A look at the cart for the things in `wants`.
    pub fn new(wants: Vec<Want>) -> Cart {
        Cart { wants, goto: None, tries: 0, finished: false, bought: Vec::new() }
    }

    /// Choose what to buy from the open shop menu, given the gold, the world and the progress, or close it.
    fn shop_menu(&mut self, menu: &crate::world::Menu, money: i64, w: &crate::world::World, data: &crate::data::GameData, progress: &crate::data::perfection::Progress) -> Step {
        let stock = &menu.stock;
        for entry in stock.iter() {
            let id = entry.id.clone();
            if self.bought.contains(&id) || entry.recipe {
                continue;
            }
            let Some(want) = self.wants.iter().find(|w| w.id.as_deref().is_some_and(|w| crate::world::item::same(&id, w))) else { continue };
            let n = affordable(want, entry, money);
            // (room made first: a full pack refuses the purchase)
            if n > 0 {
                if let Some(way) = crate::tasks::make_way(w, data, progress, &id) {
                    return way;
                }
            }
            self.bought.push(id.clone());
            if n > 0 {
                crate::log_info!(LOG, "the cart has {} ({}): buying {n} at {} each", entry.name.as_str(), id, entry.price);
                return Step::act("buy", json!({"id": entry.id, "count": n, "recipe": false}));
            }
            crate::log_info!(LOG, "the cart has {} ({}) at {} each: too dear ({} in the purse, {} allowed)", entry.name.as_str(), id, entry.price, money, want.budget);
        }
        if self.bought.is_empty() {
            let names: Vec<String> = stock.iter().map(|e| e.name.clone()).collect();
            crate::log_info!(LOG, "nothing wanted on the cart today: {}", names.join(", "));
        }
        self.finished = true;
        Step::act("menu_close", json!({}))
    }
}

impl Task for Cart {
    fn name(&self) -> String {
        "look over the travelling cart".to_string()
    }

    fn place(&self) -> Option<String> {
        Some(CART_PLACE.to_string())
    }

    fn spot(&self) -> Option<Pos> {
        Some(CART_STAND)
    }

    fn deadline(&self) -> Option<i64> {
        Some(CART_SHUTS)
    }

    fn shut_today(&self, clock: &crate::world::Clock) -> bool {
        !CART_DAYS.contains(&clock.weekday())
    }

    fn on_menu(&mut self, ctx: &mut Ctx) -> Option<Step> {
        let menu = ctx.world.menu.as_ref()?;
        (menu.kind == "ShopMenu" && !self.finished).then(|| self.shop_menu(menu, ctx.world.player.money, ctx.world, ctx.data, ctx.progress))
    }

    fn step(&mut self, ctx: &mut Ctx) -> Step {
        if self.finished {
            return Step::Done;
        }
        if let Some(wait) = busy(ctx.world) {
            return wait;
        }
        let w = ctx.world;
        if w.clock.time >= CART_SHUTS {
            return Step::Fail("the cart has gone for the day".to_string());
        }
        if w.player.location == CART_PLACE && w.player.pos() == CART_STAND {
            self.tries += 1;
            if self.tries > PRESSES {
                return Step::Fail(format!("the cart did not open at {CART_TILE:?}"));
            }
            return interact(CART_TILE, None);
        }
        let goto = self.goto.get_or_insert_with(|| GoTo::tile(CART_PLACE, CART_STAND));
        match goto.step(ctx) {
            Step::Done => {
                self.goto = None;
                Step::Wait(0.0)
            }
            other => other,
        }
    }
}
