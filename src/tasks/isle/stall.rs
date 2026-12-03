//! The island's counters, each opened by pressing its own tile: the trader's hut in the north (who takes bone, shards
//! and dragon's teeth, not gold), the bar of the resort on the beach, and the dwarf's shop on the volcano's fifth
//! floor. What is wanted of one is bought the moment its menu is up: every recipe not yet known that the purse (or
//! the pack) can pay for, and the things named.

use serde_json::json;

use crate::tasks::{busy, interact, Ctx, GoTo, Step, Task};
use crate::world::map::distance;
use crate::world::Pos;

/// The log of the island tasks.
const LOG: crate::logging::Logger = crate::logging::Logger::new("sdvbot.isle");

/// Presses of a counter that bring no shop up before it is left (its keeper is away).
const PRESSES: i64 = 4;
/// Things bought of one counter in one visit, at most.
const MOST: usize = 12;

/// Where a counter is pressed.
#[derive(Clone, Debug, PartialEq)]
pub enum At {
    /// the place's spot of this name
    Spot(&'static str),
    /// the tile whose action on the place's map begins so
    Action(&'static str),
    /// this very tile (a counter the map does not name: the desert's trader)
    Tile(Pos),
}

/// A visit to a counter that sells things (a trader's), buying what is wanted of it.
pub struct Stall {
    /// what the visit is named in the log
    label: String,
    /// the location of the counter
    place: String,
    /// where the counter is pressed
    at: At,
    /// things to buy: (qualified id, how many)
    wants: Vec<(String, i64)>,
    /// and every recipe not yet known
    recipes: bool,
    /// the walk to the counter
    goto: Option<GoTo>,
    /// presses made on the counter
    presses: i64,
    /// what was bought: the id and whether it was a recipe
    bought: Vec<String>,
    /// the shop was shut with nothing left to buy, so the visit is over
    finished: bool,
}

impl Stall {
    /// A visit to a counter of a place, to buy these things (and the recipes when asked).
    pub fn new(label: &str, place: &str, at: At, wants: Vec<(String, i64)>, recipes: bool) -> Stall {
        Stall { label: label.to_string(), place: place.to_string(), at, wants, recipes, goto: None, presses: 0, bought: Vec::new(), finished: false }
    }

    /// The step for the shop's menu: the next thing to buy, or the menu shut when there is none.
    pub fn shop(&mut self, ctx: &mut Ctx) -> Option<Step> {
        let menu = ctx.world.menu.as_ref().filter(|m| m.kind == "ShopMenu")?;
        let stock = &menu.stock;
        let fresh = |id: &str, recipe: bool, bought: &[String]| !bought.iter().any(|b| *b == format!("{id}:{recipe}"));
        let mut next: Option<(String, i64, bool)> = None;
        if self.recipes {
            next = stock.iter().find(|e| e.recipe && !e.known && fresh(e.id.as_str(), true, &self.bought)).map(|e| (e.id.clone(), 1, true));
        }
        // (a want named "name:<name>" is matched by the thing's name: the key to the town has no id of its own)
        let is = |e: &crate::world::StockEntry, id: &str| match id.strip_prefix("name:") {
            Some(name) => e.name.as_str() == name || e.display.as_str() == name,
            None => e.id.as_str() == id,
        };
        if next.is_none() {
            next = self.wants.iter().find(|(id, _)| fresh(id, false, &self.bought) && stock.iter().any(|e| is(e, id) && !e.recipe)).map(|(id, n)| (id.clone(), *n, false));
            // (of a thing paid for in kind, no more than what is carried pays for: eleven troves asked for with the
            // geodes for three were refused altogether)
            if let Some((id, n, _)) = next.as_mut() {
                if let Some(e) = stock.iter().find(|e| is(e, id) && !e.recipe && !e.trade.is_empty()) {
                    let pay = e.trade.as_str();
                    // (Mr. Qi's gems are a count the farmer has, not a thing carried: reckoned as none, three galaxy
                    // souls asked for with 123 gems in hand were not bought)
                    let carried = if pay == "(O)858" { ctx.progress.qi_gems } else { ctx.world.count(pay.rsplit(')').next().unwrap_or(pay)) };
                    *n = (*n).min(carried / e.trade_count.max(1));
                }
            }
            next = next.filter(|(_, n, _)| *n > 0);
        }
        match next.filter(|_| self.bought.len() < MOST) {
            Some((id, n, recipe)) => {
                // (room made first: a full pack refuses the purchase)
                if !recipe && !id.starts_with("name:") {
                    if let Some(way) = crate::tasks::make_way(ctx.world, ctx.data, ctx.progress, &id) {
                        return Some(way);
                    }
                }
                self.bought.push(format!("{id}:{recipe}"));
                crate::log_info!(LOG, "{}: buying {n} {id}{}", self.label, if recipe { " (the recipe)" } else { "" });
                match id.strip_prefix("name:") {
                    Some(name) => Some(Step::act("buy", json!({"name": name, "count": n}))),
                    None => Some(Step::act("buy", json!({"id": id, "count": n, "recipe": recipe}))),
                }
            }
            None => {
                self.finished = true;
                Some(Step::act("menu_close", json!({})))
            }
        }
    }
}

impl Task for Stall {
    fn name(&self) -> String {
        self.label.clone()
    }

    fn place(&self) -> Option<String> {
        Some(self.place.clone())
    }

    fn on_menu(&mut self, ctx: &mut Ctx) -> Option<Step> {
        // (a counter that asks first what is wanted: the bookseller, once any book has been read, asks "buy, trade
        // or leave", and four presses that only ever met the question were "nobody at the counter", every visit)
        if let Some(menu) = ctx.world.menu.as_ref().filter(|m| m.kind != "ShopMenu" && m.responses.iter().any(|r| r.key == "Buy")) {
            if menu.opening {
                return Some(Step::Wait(0.2));
            }
            return Some(Step::act("answer", json!({ "key": "Buy" })));
        }
        self.shop(ctx)
    }

    fn step(&mut self, ctx: &mut Ctx) -> Step {
        if self.finished {
            return Step::Done;
        }
        if let Some(wait) = busy(ctx.world) {
            return wait;
        }
        if let Some(goto) = self.goto.as_mut() {
            match goto.step(ctx) {
                Step::Done => self.goto = None,
                other => return other,
            }
        }
        let w = ctx.world;
        if w.player.location != self.place {
            self.goto = Some(GoTo::location(&self.place));
            return Step::Wait(0.0);
        }
        let grid = match ctx.here() {
            Ok(g) => g,
            Err(e) => return Step::Fail(e.0),
        };
        let at: Option<Pos> = match &self.at {
            At::Spot(name) => grid.spot(name),
            At::Action(prefix) => grid.actions.iter().find(|(_, _, a)| a.starts_with(prefix)).map(|(x, y, _)| (*x, *y)),
            At::Tile(at) => Some(*at),
        };
        let Some(at) = at else { return Step::Fail(format!("the map of {} shows no counter ({:?})", self.place, self.at)) };
        // (pressed from beside it, or across it from two tiles below: a counter is reached over)
        let near = distance(w.player.pos(), at) <= 1 || w.player.pos() == (at.0, at.1 + 2);
        if !near {
            let below = (at.0, at.1 + 2);
            self.goto = Some(if grid.passable(at.0, at.1 + 1) || !grid.passable(below.0, below.1) { GoTo::next_to(&self.place, at) } else { GoTo::tile(&self.place, below) });
            return Step::Wait(0.0);
        }
        self.presses += 1;
        if self.presses > PRESSES {
            return Step::Fail(format!("nobody at the counter of {} {at:?}", self.place));
        }
        interact(at, w.items().find(|i| i.tool.is_some()).map(|i| i.slot))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_stall_is_at_its_place() {
        let s = Stall::new("shop at the resort's bar", "IslandSouth", At::Spot("bar"), vec![("(O)303".to_string(), 1)], true);
        assert_eq!(s.place().as_deref(), Some("IslandSouth"));
        assert_eq!(s.name(), "shop at the resort's bar");
    }
}
