//! Donations: artifacts and minerals to the museum (and its rewards collected), and bundle items to the Community
//! Center's notes, one area at a time.

use serde_json::json;

use crate::tasks::{busy, interact, Ctx, GoTo, Step, Task};
use crate::world::map::distance;

/// Donate everything the museum still wants, then collect the rewards.
pub struct Museum {
    goto: Option<GoTo>,
    stage: u8,
}

impl Museum {
    pub fn new() -> Museum {
        Museum { goto: None, stage: 0 }
    }
}

impl Default for Museum {
    fn default() -> Self {
        Museum::new()
    }
}

impl Task for Museum {
    fn name(&self) -> String {
        "donate to the museum".to_string()
    }

    fn step(&mut self, ctx: &mut Ctx) -> Step {
        if let Some(wait) = busy(ctx.world) {
            return wait;
        }
        if ctx.world.player.location != "ArchaeologyHouse" {
            let goto = self.goto.get_or_insert_with(|| GoTo::location("ArchaeologyHouse"));
            return match goto.step(ctx) {
                Step::Done => {
                    self.goto = None;
                    Step::Wait(0.0)
                }
                other => other,
            };
        }
        self.stage += 1;
        match self.stage {
            1 => Step::act("museum_donate", json!({})),
            2 => Step::act("museum_rewards", json!({})),
            _ => Step::Done,
        }
    }
}

/// The Community Center's areas, by the game's area number.
pub const AREAS: [&str; 7] = ["Pantry", "Crafts Room", "Fish Tank", "Boiler Room", "Vault", "Bulletin Board", "Abandoned Joja Mart"];

pub fn area_number(name: &str) -> Option<usize> {
    AREAS.iter().position(|a| *a == name)
}

/// Put what is carried into the bundles of these areas.
pub struct Bundles {
    pub areas: Vec<usize>,
    goto: Option<GoTo>,
    opened: bool,
    deposited: bool,
    tries: i64,
}

impl Bundles {
    pub fn new(areas: Vec<usize>) -> Bundles {
        Bundles { areas, goto: None, opened: false, deposited: false, tries: 0 }
    }

    fn next_area(&mut self) {
        if !self.areas.is_empty() {
            self.areas.remove(0);
        }
        self.goto = None;
        self.opened = false;
        self.deposited = false;
        self.tries = 0;
    }
}

impl Task for Bundles {
    fn name(&self) -> String {
        let names: Vec<&str> = self.areas.iter().filter_map(|a| AREAS.get(*a).copied()).collect();
        format!("fill bundles in {}", names.join(", "))
    }

    fn on_menu(&mut self, ctx: &mut Ctx) -> Option<Step> {
        let menu = ctx.world.menu.as_ref()?;
        if menu.kind != "JunimoNoteMenu" {
            return None;
        }
        if !self.deposited {
            self.deposited = true;
            return Some(Step::act("bundle_deposit", json!({ "area": self.areas.first().copied().unwrap_or(0) })));
        }
        self.next_area();
        Some(Step::act("menu_close", json!({})))
    }

    fn step(&mut self, ctx: &mut Ctx) -> Step {
        if let Some(wait) = busy(ctx.world) {
            return wait;
        }
        let Some(&area) = self.areas.first() else { return Step::Done };
        if self.tries > 3 {
            self.next_area();
            return Step::Wait(0.0);
        }
        let grid = match ctx.grid("CommunityCenter") {
            Ok(g) => g,
            Err(e) => return Step::Fail(e.0),
        };
        let Some(note) = grid.spot(&format!("note_{area}")) else {
            self.next_area();
            return Step::Wait(0.0);
        };
        let w = ctx.world;
        if w.player.location == "CommunityCenter" && distance(w.player.pos(), note) <= 1 {
            self.tries += 1;
            self.opened = true;
            return interact(note, None);
        }
        let goto = self.goto.get_or_insert_with(|| GoTo::next_to("CommunityCenter", note));
        match goto.step(ctx) {
            Step::Done => {
                self.goto = None;
                Step::Wait(0.0)
            }
            Step::Fail(why) => Step::Fail(why),
            other => other,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn area_numbers() {
        assert_eq!(area_number("Pantry"), Some(0));
        assert_eq!(area_number("Bulletin Board"), Some(5));
        assert_eq!(area_number("Nowhere"), None);
    }
}
