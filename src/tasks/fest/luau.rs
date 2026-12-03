//! The Luau (summer 11, on the beach): a thing of the farm's best into the soup's pot, a word to the mayor that the
//! governor may taste, and the day is the governor's. His best word ("An Unforgettable Soup") is for a gold-starred
//! thing to eat worth a hundred and sixty gold or more, by the game's own reckoning (`Event.governorTaste`).

use serde_json::json;

use crate::data::calendar::Festival;
use crate::nav::Avoid;
use crate::tasks::{Ctx, GoTo, Step, Task};
use crate::world::{Fest, Item, Pos, World};

/// The log of the Luau errand.
const LOG: crate::logging::Logger = crate::logging::Logger::new("sdvbot.luau");

/// What the errand is called.
pub const LUAU: &str = "bring the farm's best to the Luau's soup";
/// The festival as the game names it.
pub const ID: &str = "festival_summer11";
/// Looks at the festival before it is left, whatever came of it.
const PATIENCE: i64 = 400;

/// What the governor calls the best soup he has had: gold-starred or better, to be eaten, and dear enough.
pub fn fit(i: &Item) -> bool {
    i.quality >= 2 && i.price >= 160 && i.edibility > 0
}

/// The thing carried that goes into the pot: of those fit for it, the dearest.
pub fn pick(w: &World) -> Option<&Item> {
    w.items().filter(|i| fit(i)).max_by_key(|i| i.price)
}

/// A day at the Luau: a good thing into the soup, then the mayor's tasting.
pub struct Luau {
    /// the festival's calendar entry
    festival: &'static Festival,
    /// the walk onto the festival's ground
    goto: Option<GoTo>,
    /// looks at the festival so far
    looks: i64,
    /// whether the soup has its share (or there was nothing to add)
    added: bool,
    /// times the mayor has been clicked
    asked: i64,
    /// whether the festival has been left
    left: bool,
}

impl Luau {
    /// The Luau errand for the festival `festival`.
    pub fn new(festival: &'static Festival) -> Luau {
        Luau { festival, goto: None, looks: 0, added: false, asked: 0, left: false }
    }

    /// Next to `target`, or the walk there (round the people standing about).
    fn beside(&self, ctx: &mut Ctx, fest: &Fest, target: Pos) -> Option<Step> {
        let w = ctx.world;
        let me = w.player.pos();
        if (me.0 - target.0).abs() <= 1 && (me.1 - target.1).abs() <= 1 && !w.player.walking {
            return None;
        }
        if w.player.walking {
            return Some(Step::Wait(0.2));
        }
        let grid = match ctx.here() {
            Ok(g) => g,
            Err(e) => return Some(Step::Fail(e.0)),
        };
        let avoid = Avoid(fest.actors.iter().map(|(_, p)| *p).filter(|p| *p != target).collect());
        match crate::nav::path_next_to(&grid, me, target, &avoid).or_else(|| crate::nav::path_next_to(&grid, me, target, &Avoid::none())) {
            Some((path, _, _)) if !path.is_empty() => Some(Step::act("walk", json!({"path": path.iter().map(|p| json!([p.0, p.1])).collect::<Vec<_>>()}))),
            _ => Some(Step::Wait(0.3)),
        }
    }

    /// One look at the festival: answer the menu in front of the farmer, add to the pot, or go to the mayor.
    fn festival(&mut self, ctx: &mut Ctx, fest: &Fest) -> Step {
        let w = ctx.world;
        self.looks += 1;
        if let Some(menu) = &w.menu {
            return match menu.kind.as_str() {
                // the mayor's question, once the pot has the farm's share: yes, let the governor taste
                "DialogueBox" if !menu.responses.is_empty() => {
                    let yes = menu.responses.iter().find(|r| r.key.to_lowercase().contains("yes")).filter(|_| self.added);
                    let no = menu.responses.iter().find(|r| r.key.to_lowercase().contains("no")).or(menu.responses.last());
                    match yes.or(no) {
                        Some(r) => Step::act("answer", json!({ "key": r.key })),
                        None => Step::act("menu_click", json!({})),
                    }
                }
                "DialogueBox" => Step::act("menu_click", json!({})),
                _ => Step::act("menu_close", json!({})),
            };
        }
        if !w.player.can_move {
            return Step::Wait(0.5);
        }
        if self.looks > PATIENCE {
            crate::log_info!(LOG, "leaving the Luau: added to the soup {}, the mayor asked {} times", self.added, self.asked);
            self.left = true;
            return Step::act("festival_leave", json!({}));
        }
        // the pot
        if !self.added {
            let pot = fest.spots.iter().find(|(kind, _)| kind.contains("LuauSoup")).map(|(_, p)| *p);
            let (Some(pot), Some(item)) = (pot, pick(w)) else {
                crate::log_info!(LOG, "nothing for the soup (pot {pot:?}, carried {:?}): the Luau is watched, not cooked for", pick(w).map(|i| i.name.as_str()));
                self.added = true;
                return Step::Wait(0.2);
            };
            if let Some(step) = self.beside(ctx, fest, pot) {
                return step;
            }
            crate::log_info!(LOG, "into the soup: {} (quality {}, {}g)", item.name, item.quality, item.price);
            self.added = true;
            return Step::act("festival_soup", json!({ "slot": item.slot }));
        }
        // the mayor: his question begins the tasting
        let Some(lewis) = fest.actors.iter().find(|(n, _)| n == "Lewis").map(|(_, p)| *p) else { return Step::Wait(0.5) };
        if let Some(step) = self.beside(ctx, fest, lewis) {
            return step;
        }
        self.asked += 1;
        Step::act("festival_use", json!({"x": lewis.0, "y": lewis.1}))
    }
}

impl Task for Luau {
    fn stands_by(&self) -> bool {
        true
    }

    fn name(&self) -> String {
        LUAU.to_string()
    }

    fn place(&self) -> Option<String> {
        Some(self.festival.location.to_string())
    }

    fn step(&mut self, ctx: &mut Ctx) -> Step {
        if self.left {
            ctx.maps.to_festival = false;
            return Step::Done;
        }
        if ctx.world.festival.is_none() && ctx.world.clock.time < self.festival.open {
            ctx.maps.to_festival = false;
            return Step::Wait(1.0);
        }
        // (the tasting over, the day is ended by the game itself)
        if ctx.world.festival.is_none() && self.asked > 0 {
            ctx.maps.to_festival = false;
            return Step::Done;
        }
        ctx.maps.to_festival = true;
        let place = self.festival.location;
        match self.goto.get_or_insert_with(|| GoTo::location(place)).step(ctx) {
            Step::Done => {
                self.goto = None;
                self.looks += 1;
                if self.looks > 20 {
                    ctx.maps.to_festival = false;
                    return Step::Fail(format!("no festival in {place}"));
                }
                Step::Wait(0.5)
            }
            Step::Fail(why) => {
                ctx.maps.to_festival = false;
                Step::Fail(why)
            }
            other => other,
        }
    }

    fn on_menu(&mut self, ctx: &mut Ctx) -> Option<Step> {
        let fest = ctx.world.festival.clone()?;
        if self.left {
            return Some(Step::Wait(0.5));
        }
        Some(self.festival(ctx, &fest))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_pot_takes_the_dearest_gold_starred_thing_to_eat() {
        let w = World::parse(&json!({"inventory": [
            {"slot": 0, "id": "(O)424", "name": "Cheese", "type": "object", "quality": 2, "price": 345, "edibility": 50, "stack": 2},
            {"slot": 1, "id": "(O)254", "name": "Melon", "type": "object", "quality": 0, "price": 250, "edibility": 45, "stack": 9},
            {"slot": 2, "id": "(O)336", "name": "Gold Bar", "type": "object", "quality": 2, "price": 500, "edibility": -300, "stack": 1},
            {"slot": 3, "id": "(O)258", "name": "Blueberry", "type": "object", "quality": 2, "price": 75, "edibility": 10, "stack": 30}
        ]}));
        assert_eq!(pick(&w).map(|i| i.name.as_str()), Some("Cheese"));
    }
}
