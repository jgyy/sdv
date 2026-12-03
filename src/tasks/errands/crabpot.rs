//! Crab pots: baited traps set in the water by the shore catch the fish no rod does (lobster, crab, shrimp, crayfish,
//! snails ...), so the fish collection cannot be finished without them. The bot sets them where it can stand beside the
//! water, remembers where, and each day takes what they hold and baits them again.

use std::collections::HashSet;

use serde_json::Value;

use crate::nav::{Avoid, Distances};
use crate::tasks::{busy, interact, place, Ctx, GoTo, Step, Task};
use crate::world::map::{distance, Grid};
use crate::world::Pos;
use serde::Deserialize;

/// The crab pot's item id.
pub const CRAB_POT: &str = "(O)710";
/// Days a location where no shore took a pot is left alone before it is tried again.
pub const DRY_DAYS: i64 = 5;

/// The locations where no pot could be set lately.
pub fn dry(mem: &crate::tasks::Memory, today: i64) -> Vec<String> {
    mem.recall("crabpot_dry").as_object().map(|o| o.iter().filter(|(_, d)| today - d.as_i64().unwrap_or(0) < DRY_DAYS).map(|(l, _)| l.clone()).collect()).unwrap_or_default()
}
/// The bait's item id (a pot takes one).
pub const BAIT: &str = "(O)685";
/// Where the bot remembers its pots.
pub const KEY: &str = "crabpots";
/// What crab pots catch (all count for the fish collection): lobster, crayfish, crab, cockle, mussel, shrimp, snail,
/// periwinkle, oyster, clam.
pub const CATCH: [&str; 10] = ["715", "716", "717", "718", "719", "720", "721", "722", "723", "372"];
/// Where the pots go, in order: the sea for most kinds, fresh water for the rest.
/// (The third is the first in fresh water: crayfish, snails and periwinkles are caught nowhere else.)
pub const SITES: [&str; 8] = ["Beach", "Beach", "Forest", "Beach", "Forest", "Beach", "Beach", "Town"];

/// The pots remembered: (location, water tile), kept as `[[location, x, y], ...]` (nothing when the note is of
/// another shape).
pub fn placed(v: &Value) -> Vec<(String, Pos)> {
    Vec::<(String, i64, i64)>::deserialize(v).unwrap_or_default().into_iter().map(|(l, x, y)| (l, (x, y))).collect()
}

/// The pots as the JSON the memory keeps: `[[location, x, y], ...]`.
fn remember(pots: &[(String, Pos)]) -> Value {
    serde_json::to_value(pots.iter().map(|(l, (x, y))| (l, x, y)).collect::<Vec<_>>()).unwrap_or_default()
}

/// The nearest water tile a player can stand beside, that holds no pot yet.
pub fn pot_site(grid: &Grid, from: Pos, taken: &HashSet<Pos>) -> Option<Pos> {
    let dist = Distances::new(grid, from, &Avoid::none());
    // the game's own list of tiles that take a pot, when the map has it (open water stands behind a shore of walls)
    let takes_pot = |w: Pos| if grid.pots.is_empty() { grid.water(w.0, w.1) } else { grid.pots.contains(&w) };
    dist.reachable()
        .flat_map(|(stand, d)| grid.neighbours(*stand).map(move |w| (*d, w)))
        .filter(|(_, w)| takes_pot(*w) && !taken.iter().any(|t| distance(*t, *w) <= 1))
        .min_by_key(|(d, w)| (*d, w.0, w.1))
        .map(|(_, w)| w)
}

/// Set one pot in `location`.
pub struct SetPot {
    /// the location the pot is set in
    pub location: String,
    /// the walk to the shore, while it lasts
    goto: Option<GoTo>,
    /// the water tile the pot is asked for
    site: Option<Pos>,
    /// water tiles that took no pot
    refused: HashSet<Pos>,
    /// a pot was asked for at the site and the answer is not looked at yet
    sent: bool,
}

impl SetPot {
    /// Set a pot in `location`.
    pub fn new(location: &str) -> SetPot {
        SetPot { location: location.to_string(), goto: None, site: None, refused: HashSet::new(), sent: false }
    }
}

impl Task for SetPot {
    fn place(&self) -> Option<String> {
        Some(self.location.clone())
    }

    fn name(&self) -> String {
        format!("set a crab pot at {}", self.location)
    }

    fn step(&mut self, ctx: &mut Ctx) -> Step {
        if let Some(wait) = busy(ctx.world) {
            return wait;
        }
        if let Some(goto) = self.goto.as_mut() {
            match goto.step(ctx) {
                Step::Done => self.goto = None,
                Step::Fail(why) => return Step::Fail(why),
                other => return other,
            }
        }
        let w = ctx.world;
        if w.player.location != self.location {
            self.goto = Some(GoTo::location(&self.location));
            return Step::Wait(0.0);
        }
        // the pot placed last time shows where it was asked for
        if let Some(at) = self.site.filter(|_| self.sent) {
            self.sent = false;
            if w.here.object_at(at.0, at.1).is_some_and(|o| o.kind == "crabpot") {
                let mut pots = placed(ctx.mem.recall(KEY));
                pots.push((self.location.clone(), at));
                ctx.mem.note(KEY, remember(&pots));
                ctx.mem.save();
                return Step::Done;
            }
            self.refused.insert(at);
            self.site = None;
        }
        if self.refused.len() > 6 {
            return Step::Fail(format!("no water in {} takes a pot", self.location));
        }
        let Some(slot) = w.slot_of(CRAB_POT) else { return Step::Fail("no crab pot carried".to_string()) };
        if self.site.is_none() {
            let grid = match ctx.here() {
                Ok(g) => g,
                Err(e) => return Step::Fail(e.0),
            };
            let mut taken: HashSet<Pos> = placed(ctx.mem.recall(KEY)).into_iter().filter(|(l, _)| *l == self.location).map(|(_, p)| p).collect();
            taken.extend(&self.refused);
            self.site = pot_site(&grid, w.player.pos(), &taken);
        }
        let Some(at) = self.site else {
            // no shore this side of the location takes a pot: the planner leaves this location alone for a few days
            let mut dry = ctx.mem.recall("crabpot_dry").as_object().cloned().unwrap_or_default();
            dry.insert(self.location.clone(), serde_json::json!(w.clock.days_played));
            ctx.mem.note("crabpot_dry", serde_json::Value::Object(dry));
            return Step::Fail(format!("no water to set a pot in {}", self.location));
        };
        if distance(w.player.pos(), at) != 1 {
            self.goto = Some(GoTo::next_to(&self.location, at));
            return Step::Wait(0.0);
        }
        self.sent = true;
        ctx.maps.touch(&self.location);
        place(slot, at)
    }
}

/// Walk the pots: take what they hold, bait the empty ones.
pub struct TendPots {
    /// the pots still to be tended: location and water tile
    pots: Vec<(String, Pos)>,
    /// the walk to the next pot, while it lasts
    goto: Option<GoTo>,
    /// looks at the pot being tended
    tries: i64,
    /// pots emptied so far
    pub collected: i64,
    /// the round was put in walking order from where it began
    ordered: bool,
}

impl TendPots {
    /// Tend these pots, nearest shore first.
    pub fn new(mut pots: Vec<(String, Pos)>) -> TendPots {
        // one location after another
        pots.sort();
        TendPots { pots, goto: None, tries: 0, collected: 0, ordered: false }
    }

    /// Give up the pot at the front of the round and turn to the next.
    fn next(&mut self) {
        if !self.pots.is_empty() {
            self.pots.remove(0);
        }
        self.tries = 0;
        self.goto = None;
    }
}

impl Task for TendPots {
    fn place(&self) -> Option<String> {
        self.pots.first().map(|(l, _)| l.clone())
    }

    fn spot(&self) -> Option<Pos> {
        self.pots.first().map(|(_, at)| *at)
    }

    fn name(&self) -> String {
        format!("tend {} crab pots", self.pots.len())
    }

    fn step(&mut self, ctx: &mut Ctx) -> Step {
        if let Some(wait) = busy(ctx.world) {
            return wait;
        }
        if let Some(goto) = self.goto.as_mut() {
            match goto.step(ctx) {
                Step::Done => self.goto = None,
                Step::Fail(_) => {
                    self.next();
                    return Step::Wait(0.0);
                }
                other => return other,
            }
        }
        // the nearest shore first (by the walk there, not the alphabet: from the farm the round went to the beach,
        // back to the forest's pond, and then to Willy's on the beach again)
        if !self.ordered {
            self.ordered = true;
            let mut steps: std::collections::HashMap<String, i64> = std::collections::HashMap::new();
            for (location, _) in self.pots.clone() {
                if let std::collections::hash_map::Entry::Vacant(e) = steps.entry(location) {
                    let way = ctx.way_to(&crate::nav::travel::Goal::location(e.key())).ok().flatten();
                    e.insert(way.map_or(crate::nav::travel::NO_WAY, |w| w.steps));
                }
            }
            self.pots.sort_by_key(|(location, at)| (steps.get(location).copied().unwrap_or(0), location.clone(), *at));
        }
        let Some((location, at)) = self.pots.first().cloned() else { return Step::Done };
        let w = ctx.world;
        if w.player.location != location || distance(w.player.pos(), at) != 1 {
            self.goto = Some(GoTo::next_to(&location, at));
            return Step::Wait(0.0);
        }
        let Some(pot) = w.here.object_at(at.0, at.1).filter(|o| o.kind == "crabpot") else {
            // gone: forget it
            let pots: Vec<(String, Pos)> = placed(ctx.mem.recall(KEY)).into_iter().filter(|p| *p != (location.clone(), at)).collect();
            ctx.mem.note(KEY, remember(&pots));
            self.next();
            return Step::Wait(0.0);
        };
        self.tries += 1;
        if self.tries > 3 {
            self.next();
            return Step::Wait(0.0);
        }
        // holding a tool, so nothing is put into the pot by mistake
        let tool = w.items().find(|i| i.tool.is_some()).map(|i| i.slot);
        if pot.ready {
            self.collected += 1;
            return interact(at, tool);
        }
        match w.slot_of(BAIT).filter(|_| !pot.bait) {
            Some(bait) => interact(at, Some(bait)),
            None => {
                self.next();
                Step::Wait(0.0)
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn pots_go_where_the_water_can_be_reached() {
        let g = Grid::from_rows("Beach", &["######", "#..#~#", "#..~~#", "######"]);
        let first = pot_site(&g, (1, 1), &HashSet::new()).unwrap();
        assert_eq!(first, (3, 2), "the water beside the floor");
        assert!(pot_site(&g, (1, 1), &HashSet::from([(3, 2)])).is_none(), "the other water cannot be reached");
        assert_eq!(placed(&remember(&[("Beach".to_string(), (3, 2))])), vec![("Beach".to_string(), (3, 2))]);
    }
}
