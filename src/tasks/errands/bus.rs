//! The bus to the Calico Desert (running once the Vault is done, while Pam is at the wheel): the ticket machine at the
//! Bus Stop asks "buy a ticket?", and the bus in the desert asks "back to Pelican Town?". Both are the game's own
//! questions, answered yes; the bus drives off by itself.
//!
//! A day in the desert: Sandy (a talk and a gift she loves), her seeds the shipping collection still lacks, the desert's
//! forage (coconuts, cactus fruit) and its pond's fish (sandfish, scorpion carp), then the bus home.

use serde_json::json;

use crate::tasks::forage::Forage;
use crate::tasks::shop::{Shopping, Want};
use crate::tasks::social::{Social, Visit};
use crate::tasks::upkeep::Fetch;
use crate::tasks::{busy, interact, Ctx, GoTo, Step, Task};
use crate::world::map::distance;

/// What the ticket costs.
pub const TICKET: i64 = 500;
/// Pam drives the bus between these hours (hhmm).
pub const BUS_FROM: i64 = 1000;
pub const BUS_UNTIL: i64 = 1700;
/// The desert bus's door (asked from the tile below it), and looks at the game while the bus drives.
pub const DESERT_BUS_DOOR: crate::world::Pos = (18, 26);
/// A dive in the Skull Cavern turns back by then (hhmm): the bus home and the walk to bed come after.
pub const DIVE_UNTIL: i64 = 2200;
/// A day in the desert is not set out on after this (hhmm).
pub const TRIP_LATEST_START: i64 = 1300;
const RIDE_LOOKS: i64 = 40;
/// A day in the desert starts by this (hhmm): it is the day's main errand.
pub const TRIP_START_BY: i64 = 1200;
/// Out of the desert by this (hhmm): the pond's fish and the forage end then, and the bus goes home.
pub const TRIP_UNTIL: i64 = 1900;
/// Waited for Pam at the bus until this (hhmm).
const PAM_LATE: i64 = 1300;
/// Tries at the ticket machine (or the bus) before giving up for the day.
const TRIES: i64 = 4;

pub struct TakeBus {
    pub to_desert: bool,
    goto: Option<GoTo>,
    asked: i64,
    answered: bool,
}

impl TakeBus {
    pub fn new(to_desert: bool) -> TakeBus {
        TakeBus { to_desert, goto: None, asked: 0, answered: false }
    }

    fn ends(&self) -> (&'static str, &'static str) {
        if self.to_desert {
            ("BusStop", "Desert")
        } else {
            ("Desert", "BusStop")
        }
    }
}

impl Task for TakeBus {
    fn name(&self) -> String {
        if self.to_desert { "take the bus to the desert" } else { "take the bus home" }.to_string()
    }

    fn place(&self) -> Option<String> {
        Some(self.ends().0.to_string())
    }

    fn not_before(&self) -> Option<i64> {
        self.to_desert.then_some(BUS_FROM)
    }

    fn deadline(&self) -> Option<i64> {
        self.to_desert.then_some(BUS_UNTIL)
    }

    fn on_menu(&mut self, ctx: &mut Ctx) -> Option<Step> {
        let menu = ctx.world.menu.as_ref()?;
        if menu.kind != "DialogueBox" || menu.responses.is_empty() || self.answered {
            return None;
        }
        let key = menu.responses.iter().find(|r| r.key.starts_with("Yes") || r.key.ends_with("_Yes")).map(|r| r.key.clone())?;
        self.answered = true;
        crate::log_info!(crate::logging::Logger::new("sdvbot.bus"), "{}: answering {key}", self.name());
        Some(Step::act("answer", json!({ "key": key })))
    }

    fn step(&mut self, ctx: &mut Ctx) -> Step {
        let (from, to) = self.ends();
        if ctx.world.player.location == to {
            return Step::Done;
        }
        // the question answered: the farmer boards and the bus drives off (off the map meanwhile, however long)
        if self.answered {
            let (x, y) = ctx.world.player.pos();
            if x < 0 || y < 0 {
                return Step::Wait(0.5);
            }
            self.asked += 1;
            if self.asked > RIDE_LOOKS {
                self.answered = false;
                return Step::Fail("the bus did not leave".to_string());
            }
            return Step::Wait(0.5);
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
        if w.player.location != from {
            // (home by the bus only from the desert: from Sandy's or the Skull Cavern out to it first; from anywhere
            // else there is nothing to do)
            if !self.to_desert && !matches!(w.player.location.as_str(), "SandyHouse" | "SkullCave") {
                return Step::Done;
            }
            self.goto = Some(GoTo::location(from));
            return Step::Wait(0.0);
        }
        if self.to_desert && w.player.money < TICKET {
            return Step::Fail("no money for a ticket".to_string());
        }
        // (the bus runs while Pam is at the wheel: before ten, or while she is not there yet, wait for her)
        if self.to_desert && !self.answered {
            let pam_here = ctx.npc_at("Pam").ok().flatten().is_some_and(|(l, _)| l == from);
            let now = w.clock.time;
            if now >= BUS_UNTIL {
                return Step::Fail("the bus has stopped for the day".to_string());
            }
            if now < BUS_FROM || !pam_here {
                if now >= PAM_LATE && !pam_here {
                    return Step::Fail("Pam is not at the bus".to_string());
                }
                return Step::Wait(1.0);
            }
        }
        let grid = match ctx.here() {
            Ok(g) => g,
            Err(e) => return Step::Fail(e.0),
        };
        // (the desert's bus has no ticket machine: its door is asked "back to Pelican Town?")
        let Some(bus) = grid.spot("bus").or_else(|| (from == "Desert").then_some(DESERT_BUS_DOOR)) else {
            return Step::Fail(format!("no bus at {from}"));
        };
        if distance(w.player.pos(), bus) > 1 {
            self.goto = Some(GoTo::next_to(from, bus));
            return Step::Wait(0.0);
        }
        self.asked += 1;
        if self.asked > TRIES {
            return Step::Fail("no ticket (is Pam at the bus?)".to_string());
        }
        // the desert's bus asks its question when the farmer steps onto its door, not when the door is clicked: onto it
        // (off it and back on, when the farmer stands there already)
        if from == "Desert" {
            let off = (bus.0, bus.1 + 1);
            let path = if w.player.pos() == bus { vec![[off.0, off.1], [bus.0, bus.1]] } else { vec![[bus.0, bus.1]] };
            return Step::act("walk", json!({ "path": path }));
        }
        // (a tool in hand: an object held would be offered to the machine)
        let tool = w.items().find(|i| i.tool.is_some()).map(|i| i.slot);
        interact(bus, tool)
    }
}

/// Sandy's seeds for crops the collection still lacks: (seed name, harvest id), and how many of each.
pub const OASIS_SEEDS: [(&str, &str, crate::world::Season); 3] =
    [("Rhubarb Seeds", "252", crate::world::Season::Spring), ("Starfruit Seeds", "268", crate::world::Season::Summer), ("Beet Seeds", "284", crate::world::Season::Fall)];
pub const SEED_SAMPLE: i64 = 5;

/// A day out in the desert, until `until` (hhmm): the gift fetched first, the bus, Sandy, her seeds, forage, fishing in
/// the pond, the bus home. Each step ends by its own time; the bus home always comes last, whatever happened before.
pub struct DesertTrip {
    steps: Vec<(Box<dyn Task>, Option<i64>)>,
    /// the trip never got to the desert: nothing more to do there
    gave_up: bool,
}

impl DesertTrip {
    /// `tidy`: room made in the pack first (there is no chest in the desert for what is bought and found there).
    pub fn new(tidy: Option<Box<dyn Task>>, gift: Option<String>, seeds: Vec<Want>, until: i64, fish: bool) -> DesertTrip {
        let mut steps: Vec<(Box<dyn Task>, Option<i64>)> = Vec::new();
        if let Some(t) = tidy {
            steps.push((t, None));
        }
        if let Some(g) = gift.clone() {
            steps.push((Box::new(Fetch::optional(vec![(g, 1)])), None));
        }
        steps.push((Box::new(TakeBus::new(true)), Some(BUS_UNTIL)));
        steps.push((Box::new(Social::new(vec![Visit::new("Sandy", gift)], until)), Some(until)));
        if let Some(shop) = Shopping::new("Sandy", seeds).filter(|s| !s.wants.is_empty()) {
            steps.push((Box::new(shop), Some(until)));
        }
        let forage_until = if fish { crate::world::time_of((crate::world::minutes_of(until) - 120).max(crate::world::minutes_of(1200))) } else { until };
        steps.push((Box::new(Forage::new(vec!["Desert".to_string()], forage_until)), Some(forage_until)));
        if fish {
            steps.push((Box::new(crate::tasks::fish::Fishing::new("Desert", until)), Some(until)));
        }
        steps.push((Box::new(TakeBus::new(false)), None));
        DesertTrip { steps, gave_up: false }
    }

    /// And a dive in the Skull Cavern down to `target` (a mine floor: 145 is its 25th) before the bus home, with
    /// `staircases` crafted first from the chest's stone.
    pub fn dive(mut self, target: Option<i64>, staircases: i64) -> DesertTrip {
        let Some(target) = target else { return self };
        if staircases > 0 {
            let craft = crate::plan::milestones::fetching(vec![("390".to_string(), staircases * 99)], Box::new(crate::tasks::craft::Craft::new("Staircase", false, staircases)));
            self.steps.insert(0, (craft, None));
        }
        let mut mining = crate::tasks::mine::Mining::new(DIVE_UNTIL, target, true);
        mining.skull = true;
        // (right after Sandy: the dive is the day, the shopping and foraging fit round it or not at all)
        let at = self.steps.iter().position(|(t, _)| t.name().starts_with("visit")).map_or(self.steps.len() - 1, |i| i + 1);
        self.steps.insert(at, (Box::new(mining), Some(DIVE_UNTIL + 100)));
        self
    }

    /// And the Skull Cavern's door opened before the bus home (the Skull Key's quest is done by unlocking it).
    pub fn skull(mut self, go: bool) -> DesertTrip {
        if go {
            let at = self.steps.len() - 1;
            let (cave, door) = crate::tasks::quest::SKULL_DOOR;
            self.steps.insert(at, (Box::new(crate::tasks::quest::Touch::new("open the Skull Cavern's door", cave, door)), Some(TRIP_UNTIL)));
        }
        self
    }
}

impl Task for DesertTrip {
    fn name(&self) -> String {
        "a day in the desert".to_string()
    }

    fn place(&self) -> Option<String> {
        Some("BusStop".to_string())
    }

    fn not_before(&self) -> Option<i64> {
        Some(BUS_FROM)
    }

    fn start_by(&self) -> Option<i64> {
        Some(TRIP_START_BY)
    }

    fn fishes(&self) -> bool {
        self.steps.first().is_some_and(|(t, _)| t.fishes())
    }

    fn on_menu(&mut self, ctx: &mut Ctx) -> Option<Step> {
        self.steps.first_mut().and_then(|(t, _)| t.on_menu(ctx))
    }

    fn step(&mut self, ctx: &mut Ctx) -> Step {
        let now = ctx.world.clock.time;
        let in_desert = matches!(ctx.world.player.location.as_str(), "Desert" | "SandyHouse" | "SkullCave");
        // not left yet and the afternoon come (a restart replanned the day, an errand ran long): too late to be worth it
        if !in_desert && now >= TRIP_LATEST_START && self.steps.iter().any(|(t, _)| t.name().contains("to the desert")) {
            crate::log_info!(crate::logging::Logger::new("sdvbot.bus"), "too late in the day for the desert");
            return Step::Done;
        }
        loop {
            let left = self.steps.len();
            let Some((task, until)) = self.steps.first_mut() else { break };
            // (a step past its time is cut short, unless it is the bus home; a fish on the line is landed first)
            let late = until.is_some_and(|u| now >= u) && ctx.world.fishing.phase != "minigame";
            // never got there: the rest is for the desert, and only the way home is left (if it is needed at all)
            let skip = self.gave_up && left > 1;
            if late || skip {
                crate::log_info!(crate::logging::Logger::new("sdvbot.bus"), "{}: {}", task.name(), if skip { "skipped" } else { "out of time" });
                self.steps.remove(0);
                continue;
            }
            match task.step(ctx) {
                Step::Done => {
                    self.steps.remove(0);
                }
                Step::Fail(why) => {
                    crate::log_info!(crate::logging::Logger::new("sdvbot.bus"), "{} failed: {why}", task.name());
                    let last = left == 1;
                    self.steps.remove(0);
                    if last {
                        return Step::Fail(why);
                    }
                    if !in_desert {
                        self.gave_up = true;
                    }
                }
                other => return other,
            }
        }
        Step::Done
    }
}
