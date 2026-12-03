//! The family at home: the cat or dog (petted every day and its water bowl filled: a thousand points of friendship
//! is five hearts), and the children (talked to once a day from the time they crawl: twenty points a day, ten hearts
//! at 2,500).

pub mod arcade;
pub mod huts;
pub mod joja;
pub mod lost;
pub mod ponds;
pub mod prize;
pub mod raccoon;

use crate::tasks::{busy, interact, use_tool, Ctx, GoTo, Step, Task};
use crate::world::map::distance;
use crate::world::{Pos, Tool};

/// The log of the family errand.
const LOG: crate::logging::Logger = crate::logging::Logger::new("sdvbot.home");

/// Looks spent looking for someone who is not where they were last seen, before the other place is tried.
const SEARCH: i64 = 3;
/// Presses of the action button on one who does not answer, before they are left for the day.
const PRESSES: i64 = 3;

/// One to be gone up to and pressed once: the pet (petted) or a child (talked to).
#[derive(Clone, Debug)]
pub struct Visit {
    /// who to go up to (the pet's or a child's name)
    pub name: String,
    /// where they were last seen, then where else they may be
    pub places: Vec<String>,
}

/// The pet's water bowl: the tile the watering can is used on and the tile it is used from.
#[derive(Clone, Debug)]
pub struct Bowl {
    /// the tile the watering can is used on
    pub at: Pos,
}

/// Look after the family: the bowl filled, then each one gone up to and pressed.
pub struct Family {
    /// what the errand is called
    label: String,
    /// the pet's water bowl, when there is a pet
    bowl: Option<Bowl>,
    /// the ones still to visit, the one in hand first
    visits: Vec<Visit>,
    /// the walk to the place in hand
    goto: Option<GoTo>,
    /// the place tried for the visit in hand (index into its places)
    tried: usize,
    /// looks spent on the visit in hand
    looks: i64,
    /// presses spent on the visit in hand
    presses: i64,
    /// whether the bowl has been dealt with (filled, or not to be)
    watered: bool,
}

impl Family {
    /// The errand named `label` for the bowl (if any) and the visits, in order.
    pub fn new(label: &str, bowl: Option<Bowl>, visits: Vec<Visit>) -> Family {
        Family { label: label.to_string(), bowl, visits, goto: None, tried: 0, looks: 0, presses: 0, watered: false }
    }

    /// Drop the visit in hand and start on the next.
    fn next_visit(&mut self) {
        if !self.visits.is_empty() {
            self.visits.remove(0);
        }
        self.goto = None;
        self.tried = 0;
        self.looks = 0;
        self.presses = 0;
    }

    /// Fill the pet's bowl with the watering can, or the walk to it; `None` when there is nothing more to do for it.
    fn fill_bowl(&mut self, ctx: &mut Ctx) -> Option<Step> {
        let bowl = self.bowl.clone()?;
        if self.watered {
            return None;
        }
        let w = ctx.world;
        let Some(can) = w.tool(Tool::WateringCan) else {
            self.watered = true;
            crate::log_info!(LOG, "no watering can for the pet's bowl");
            return None;
        };
        if can.water <= 0 {
            // (an empty can fills nothing: left for tomorrow's chores, which fill it)
            self.watered = true;
            crate::log_info!(LOG, "the watering can is empty: the pet's bowl waits");
            return None;
        }
        let stand = (bowl.at.0, bowl.at.1 + 1);
        if w.player.location == "Farm" && distance(w.player.pos(), stand) <= 1 && distance(w.player.pos(), bowl.at) <= 1 {
            self.watered = true;
            self.goto = None;
            crate::log_info!(LOG, "filling the pet's water bowl at {:?}", bowl.at);
            return Some(use_tool(can.slot, bowl.at));
        }
        let goto = self.goto.get_or_insert_with(|| GoTo::tile("Farm", stand));
        match goto.step(ctx) {
            Step::Done => {
                self.goto = None;
                Some(Step::Wait(0.0))
            }
            Step::Fail(why) => {
                crate::log_info!(LOG, "could not get to the pet's bowl: {why}");
                self.watered = true;
                self.goto = None;
                Some(Step::Wait(0.0))
            }
            other => Some(other),
        }
    }
}

impl Task for Family {
    fn name(&self) -> String {
        self.label.clone()
    }

    fn place(&self) -> Option<String> {
        self.visits.first().and_then(|v| v.places.first().cloned()).or_else(|| self.bowl.as_ref().map(|_| "Farm".to_string()))
    }

    fn step(&mut self, ctx: &mut Ctx) -> Step {
        if let Some(wait) = busy(ctx.world) {
            return wait;
        }
        if let Some(step) = self.fill_bowl(ctx) {
            return step;
        }
        let Some(visit) = self.visits.first().cloned() else { return Step::Done };
        let w = ctx.world;
        let Some(place) = visit.places.get(self.tried).cloned() else {
            crate::log_info!(LOG, "{} was not found ({}): left for today", visit.name, visit.places.join(", "));
            self.next_visit();
            return Step::Wait(0.0);
        };
        if w.player.location == place {
            match w.here.npcs.iter().find(|n| n.name == visit.name) {
                Some(found) => {
                    let at = (found.x, found.y);
                    if distance(w.player.pos(), at) <= 1 {
                        self.presses += 1;
                        if self.presses > PRESSES {
                            crate::log_info!(LOG, "{} did not answer: left for today", visit.name);
                            self.next_visit();
                            return Step::Wait(0.0);
                        }
                        if self.presses > 1 {
                            // (pressed once already and still here: the press took, unless it was refused; one look
                            // more, then the next)
                            crate::log_info!(LOG, "{}: pressed", visit.name);
                            self.next_visit();
                            return Step::Wait(0.2);
                        }
                        return interact(at, None);
                    }
                    // (they wander: the walk is aimed afresh at where they stand now)
                    let stale = match &self.goto {
                        Some(g) => g.goal() != Some(at),
                        None => true,
                    };
                    if stale {
                        self.goto = Some(GoTo::next_to(&place, at));
                    }
                }
                None => {
                    self.looks += 1;
                    if self.looks > SEARCH {
                        self.tried += 1;
                        self.looks = 0;
                        self.goto = None;
                    }
                    return Step::Wait(0.2);
                }
            }
        } else if self.goto.is_none() {
            self.goto = Some(GoTo::location(&place));
        }
        let Some(goto) = self.goto.as_mut() else { return Step::Wait(0.0) };
        match goto.step(ctx) {
            Step::Done => {
                self.goto = None;
                Step::Wait(0.0)
            }
            Step::Fail(why) => {
                crate::log_info!(LOG, "no way to {} in {place}: {why}", visit.name);
                self.tried += 1;
                self.goto = None;
                Step::Wait(0.0)
            }
            other => other,
        }
    }
}

/// The family's errand for today, from the bridge's report: the pet (petted until its friendship is full, its bowl
/// filled whenever it is dry) and each child old enough to talk who has not been talked to.
pub fn errand(extra: &crate::data::extra::Extra, raining: bool) -> Option<Family> {
    let mut visits = Vec::new();
    let mut bowl = None;
    for pet in &extra.pets {
        if !pet.petted && pet.points < pet.max {
            let seen = pet.location.clone();
            let other = if seen == "FarmHouse" { "Farm" } else { "FarmHouse" };
            visits.push(Visit { name: pet.name.clone(), places: vec![if seen.is_empty() { "Farm".to_string() } else { seen.clone() }, other.to_string()] });
        }
        // (a full bowl only adds six points a day, up to the thousand, and a dry one costs nothing: at the thousand the
        // daily walk to it is for nothing, and a bowl hemmed in by the coop was "no way" four hundred times)
        if let Some(b) = pet.bowl.as_ref().filter(|b| !b.watered && !raining && pet.points < pet.max) {
            bowl = Some(Bowl { at: (b.x, b.y + b.h - 1) });
        }
    }
    for child in &extra.children {
        // (a newborn and a baby in the crib do not talk; from crawling on, twenty points a day)
        if child.age >= 2 && !child.talked_today && child.points < 2500 {
            visits.push(Visit { name: child.name.clone(), places: vec!["FarmHouse".to_string(), "Farm".to_string()] });
        }
    }
    if visits.is_empty() && bowl.is_none() {
        return None;
    }
    let names: Vec<String> = visits.iter().map(|v| v.name.clone()).collect();
    let label = if names.is_empty() { "look after the family: the pet's bowl".to_string() } else { format!("look after the family: {}", names.join(", ")) };
    Some(Family::new(&label, bowl, visits))
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn the_pet_is_petted_and_its_bowl_filled_and_the_children_talked_to() {
        let read = |v: serde_json::Value| crate::base::lenient::model::<crate::data::extra::Extra>(&v);
        let extra = read(json!({
            "pets": [{"name": "Dudley", "points": 42, "max": 1000, "petted": false, "location": "Farm", "bowl": {"watered": false, "x": 53, "y": 7, "w": 2, "h": 2}}],
            "children": [
                {"name": "Ava", "age": 3, "points": 300, "talked_today": false},
                {"name": "Leo", "age": 1, "points": 0, "talked_today": false},
                {"name": "Max", "age": 3, "points": 2500, "talked_today": false}
            ]
        }));
        let f = errand(&extra, false).unwrap();
        assert_eq!(f.visits.iter().map(|v| v.name.as_str()).collect::<Vec<_>>(), vec!["Dudley", "Ava"]);
        assert_eq!(f.bowl.as_ref().unwrap().at, (53, 8));
        // (rain fills the bowl; a pet at full friendship is not gone to)
        let done = read(json!({"pets": [{"name": "Dudley", "points": 1000, "max": 1000, "petted": false, "location": "Farm", "bowl": {"watered": false, "x": 53, "y": 7, "w": 2, "h": 2}}]}));
        assert!(errand(&done, true).is_none());
    }
}
