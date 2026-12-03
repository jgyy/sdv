//! Donations: artifacts and minerals to the museum (and its rewards collected), and bundle items to the Community
//! Center's notes, one area at a time.

use serde_json::json;

use crate::tasks::shop::Service;
use crate::tasks::{busy, interact, Ctx, GoTo, Step, Task};
use crate::world::map::distance;

/// Donate everything the museum still wants, then collect the rewards.
pub struct Museum {
    /// the walk to the museum, while it lasts
    goto: Option<GoTo>,
    /// how far the visit has come: the donation, then the rewards
    stage: u8,
}

impl Museum {
    /// A visit to the museum.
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
    fn place(&self) -> Option<String> {
        Some("ArchaeologyHouse".to_string())
    }

    fn name(&self) -> String {
        "donate to the museum".to_string()
    }

    fn shut_today(&self, clock: &crate::world::Clock) -> bool {
        locked_for_a_festival(clock)
    }

    /// Its door opens at eight and shuts at six.
    fn not_before(&self) -> Option<i64> {
        Some(800)
    }

    fn deadline(&self) -> Option<i64> {
        Some(1800)
    }

    fn step(&mut self, ctx: &mut Ctx) -> Step {
        if let Some(wait) = busy(ctx.world) {
            return wait;
        }
        // set off early or not, there is no way in before the door opens
        if ctx.world.clock.time < 800 {
            return crate::tasks::wait_at_door(ctx, &mut self.goto, "ArchaeologyHouse");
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

/// The first note in the Community Center cannot be read yet: looking at it is what brings the Wizard's letter.
pub struct FirstNote {
    /// the walk to the note, while it lasts
    goto: Option<GoTo>,
    /// times the note has been looked at
    looked: i64,
}

impl FirstNote {
    /// Look at the first note.
    pub fn new() -> FirstNote {
        FirstNote { goto: None, looked: 0 }
    }
}

impl Default for FirstNote {
    fn default() -> Self {
        FirstNote::new()
    }
}

impl Task for FirstNote {
    fn shut_today(&self, clock: &crate::world::Clock) -> bool {
        locked_for_a_festival(clock)
    }

    fn name(&self) -> String {
        "look at the Junimo note".to_string()
    }

    fn on_menu(&mut self, ctx: &mut Ctx) -> Option<Step> {
        let menu = ctx.world.menu.as_ref()?;
        (menu.kind == "JunimoNoteMenu").then(|| Step::act("menu_close", json!({})))
    }

    fn step(&mut self, ctx: &mut Ctx) -> Step {
        if let Some(wait) = busy(ctx.world) {
            return wait;
        }
        if self.looked >= 2 {
            return Step::Done;
        }
        let grid = match ctx.grid("CommunityCenter") {
            Ok(g) => g,
            Err(e) => return Step::Fail(e.0),
        };
        // the Crafts Room's note is the one that shows first
        let Some(note) = grid.spot("note_1") else { return Step::Fail("no note in the Community Center".to_string()) };
        let w = ctx.world;
        if w.player.location == "CommunityCenter" && distance(w.player.pos(), note) <= 1 {
            self.looked += 1;
            return interact(note, None);
        }
        let goto = self.goto.get_or_insert_with(|| GoTo::next_to("CommunityCenter", note));
        match goto.step(ctx) {
            Step::Done => {
                self.goto = None;
                Step::Wait(0.0)
            }
            other => other,
        }
    }
}

/// Geode, frozen geode, magma geode, omni geode; and the mystery boxes, which Clint opens the same way.
/// (And artifact troves and golden coconuts: five troves lay in a chest unopened while the museum waited for nine
/// things only they and the ground give.)
pub const GEODES: [&str; 8] = ["535", "536", "537", "749", "MysteryBox", "GoldenMysteryBox", "275", "791"];
/// The omni geode: five buy an artifact trove of the desert's trader.
pub const OMNI_GEODE: &str = "749";

/// Are omni geodes kept for the desert trader's troves (the bus runs and "Treasure Appraisal Guide", which a trove
/// holds one time in twenty-eight, is unread)? Then Clint does not break them.
pub fn troves_wanted(progress: &crate::data::perfection::Progress) -> bool {
    progress.has("ccVault") && !progress.has("read:Book_Artifact")
}

/// The geodes (of every kind, carried or stored) for Clint to break: (bare id, how many). Not the omni geodes the
/// desert's trader takes for troves, while those are wanted.
pub fn to_crack(all: &crate::world::World, progress: &crate::data::perfection::Progress) -> Vec<(String, i64)> {
    let spared = troves_wanted(progress);
    GEODES.iter().filter(|id| !(spared && **id == OMNI_GEODE)).map(|id| (id.to_string(), all.count(id))).filter(|(_, n)| *n > 0).collect()
}
/// What Clint charges to break one.
pub const GEODE_PRICE: i64 = 25;

/// Have Clint break the geodes carried: minerals for the museum.
pub struct Geodes {
    /// Clint's counter, where the geodes are handed over
    counter: Service,
    /// Clint's screen has come up
    open: bool,
    /// the geodes are done with (or none can be broken)
    finished: bool,
    /// looks spent waiting for Clint's screen to come up
    waited: i64,
}

impl Geodes {
    /// Break the geodes carried at Clint's, if his counter can be found.
    pub fn new() -> Option<Geodes> {
        Some(Geodes { counter: Service::new("Geodes", "crack geodes", &["Process"])?, open: false, finished: false, waited: 0 })
    }

    /// One more geode onto the anvil, or close the screen.
    fn crack(&mut self, ctx: &mut Ctx) -> Step {
        let w = ctx.world;
        let Some(menu) = w.menu.as_ref() else { return Step::Wait(0.2) };
        if menu.busy {
            return Step::Wait(0.3);
        }
        let held = menu.held > 0;
        // (the golden coconuts first: one of them in a while holds the fossilized skull the field office waits
        // for, and behind thirty mystery boxes, with the pack filling up, their turn never came)
        let spared = troves_wanted(ctx.progress);
        let slot = w.items().find(|i| i.bare_id() == "791").or_else(|| w.items().find(|i| GEODES.contains(&i.bare_id()) && !(spared && i.bare_id() == OMNI_GEODE))).map(|i| i.slot);
        // (Clint breaks nothing into a pack with fewer than two slots free: asked all the same, he refused six
        // times and the errand was dropped with the geodes unbroken)
        if (!held && slot.is_none()) || w.player.money < GEODE_PRICE || w.free_slots() < 2 {
            self.finished = true;
            return Step::act("menu_close", json!({}));
        }
        Step::act("crack_geode", json!({ "slot": slot.unwrap_or(-1) }))
    }
}

impl Task for Geodes {
    fn place(&self) -> Option<String> {
        Some("Blacksmith".to_string())
    }

    fn name(&self) -> String {
        "have Clint break geodes".to_string()
    }

    fn not_before(&self) -> Option<i64> {
        self.counter.not_before()
    }

    /// (Clint's counter shuts at four: without the hour said, a block ran past it and the errand found him gone)
    fn deadline(&self) -> Option<i64> {
        self.counter.deadline()
    }

    fn shut_today(&self, clock: &crate::world::Clock) -> bool {
        self.counter.shut_today(clock)
    }

    fn on_menu(&mut self, ctx: &mut Ctx) -> Option<Step> {
        if ctx.world.menu.as_ref().is_some_and(|m| m.kind == "GeodeMenu") {
            self.open = true;
            return Some(self.crack(ctx));
        }
        self.counter.on_menu(ctx)
    }

    fn step(&mut self, ctx: &mut Ctx) -> Step {
        if self.finished || self.open {
            return Step::Done;
        }
        match self.counter.step(ctx) {
            // asked: the screen takes a moment to come up
            Step::Done if self.waited < 20 => {
                self.waited += 1;
                Step::Wait(0.2)
            }
            // nothing carried to break (the count came from a chest read the evening before, and the geodes were
            // broken that morning): nothing to do here
            Step::Done if !ctx.world.items().any(|i| GEODES.contains(&i.bare_id())) => Step::Done,
            Step::Done => Step::Fail("Clint's geode screen never opened".to_string()),
            other => other,
        }
    }
}

/// The Community Center's areas, by the game's area number.
pub const AREAS: [&str; 7] = ["Pantry", "Crafts Room", "Fish Tank", "Boiler Room", "Vault", "Bulletin Board", "Abandoned Joja Mart"];

/// The game's number for a Community Center area, by its name.
pub fn area_number(name: &str) -> Option<usize> {
    AREAS.iter().position(|a| *a == name)
}

/// Put what is carried into the bundles of these areas.
pub struct Bundles {
    /// the areas still to fill, by the game's area number
    pub areas: Vec<usize>,
    /// the walk to the area's note, while it lasts
    goto: Option<GoTo>,
    /// the note has been clicked and its screen is expected
    opened: bool,
    /// the carried items have been put into the area's bundles
    deposited: bool,
    /// times the note has been clicked for this area
    tries: i64,
}

impl Bundles {
    /// Fill the bundles of these areas, one after another.
    pub fn new(areas: Vec<usize>) -> Bundles {
        Bundles { areas, goto: None, opened: false, deposited: false, tries: 0 }
    }

    /// Pass over the area at the front and turn to the next.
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

/// Days an area whose board could not be reached is passed over.
pub const DRY_AREA_DAYS: i64 = 200;

/// The areas whose board could not be reached lately.
pub fn dry_areas(mem: &crate::tasks::Memory, today: i64) -> Vec<String> {
    mem.recall("bundle_dry").as_object().map(|o| o.iter().filter(|(_, d)| today - d.as_i64().unwrap_or(0) < DRY_AREA_DAYS).map(|(a, _)| a.clone()).collect()).unwrap_or_default()
}

/// The town's doors stay shut while a big festival is on.
fn locked_for_a_festival(clock: &crate::world::Clock) -> bool {
    crate::data::calendar::big_festival(clock).is_some()
}

impl Task for Bundles {
    fn place(&self) -> Option<String> {
        Some("CommunityCenter".to_string())
    }

    fn shut_today(&self, clock: &crate::world::Clock) -> bool {
        locked_for_a_festival(clock)
    }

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
        // before the walk there: is anything carried that a board still asks for? (The fetch found the chest without
        // it, and the evening's walk to the Crafts Room, an hour and twenty minutes, put in nothing. The Vault's
        // boards take gold, which is always carried.)
        let vault = self.areas.iter().any(|a| AREAS.get(*a) == Some(&"Vault"));
        // (and the Vault's only with the gold its cheapest board still open asks for)
        if ctx.world.player.location != "CommunityCenter" && vault && self.areas.len() == 1 {
            let states = crate::data::bundles::states(&ctx.data.bundles, &ctx.progress.center.bundles);
            let least = states.iter().filter(|s| !s.complete() && s.bundle.area == "Vault").flat_map(|s| s.wanted()).filter(|it| it.is_gold()).map(|it| it.count).min();
            // (by all the gold carried: what is held back for this very board is not "money to spend")
            if least.is_some_and(|gold| ctx.world.player.purse < gold) {
                crate::log_info!(crate::logging::Logger::new("sdvbot"), "the Vault's boards ask for more gold than is carried: not walked to");
                return Step::Done;
            }
        }
        if ctx.world.player.location != "CommunityCenter" && !vault {
            let states = crate::data::bundles::states(&ctx.data.bundles, &ctx.progress.center.bundles);
            let wanted = crate::data::bundles::wanted_items(&states);
            let carried = ctx.world.items().any(|i| wanted.get(i.bare_id()).is_some_and(|(_, quality, _)| i.quality >= *quality));
            if !carried {
                crate::log_info!(crate::logging::Logger::new("sdvbot"), "nothing carried goes into the bundles: not walked to");
                return Step::Done;
            }
        }
        let grid = match ctx.grid("CommunityCenter") {
            Ok(g) => g,
            Err(e) => return Step::Fail(e.0),
        };
        let Some(note) = grid.spot(&format!("note_{area}")) else {
            self.next_area();
            return Step::Wait(0.0);
        };
        // (a note on a wall has no open side: it is two tiles tall, and the lower one is clicked from below)
        let open_side = |p: (i64, i64)| grid.neighbours(p).any(|n| grid.passable(n.0, n.1));
        let note = if open_side(note) { note } else { (note.0, note.1 + 1) };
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
            Step::Fail(why) => {
                // no way to the board: the area is passed over for a few days (the planner leaves it out meanwhile)
                if let Some(name) = self.areas.first().and_then(|a| AREAS.get(*a)) {
                    let mut dry = ctx.mem.recall("bundle_dry").as_object().cloned().unwrap_or_default();
                    dry.insert(name.to_string(), serde_json::json!(ctx.world.clock.days_played));
                    ctx.mem.note("bundle_dry", serde_json::Value::Object(dry));
                }
                Step::Fail(why)
            }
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
