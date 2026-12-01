//! Farm animals: a coop ordered from Robin, chickens bought from Marnie, and their daily round: pet them, pick up the
//! eggs, keep hay in the trough and the door open for them to graze.

use serde_json::json;

use crate::data::calendar::{self, Shop};
use crate::nav::{Avoid, Distances};
use crate::tasks::{busy, interact, Ctx, GoTo, Step, Task};
use crate::world::map::distance;
use crate::world::{Pos, World};

pub const HAY: &str = "(O)178";
/// What Robin asks for a coop: gold, wood, stone.
pub const COOP_GOLD: i64 = 4000;
pub const COOP_WOOD: i64 = 300;
pub const COOP_STONE: i64 = 100;
/// A chicken at Marnie's.
pub const CHICKEN_PRICE: i64 = 800;
/// What Robin asks for a barn, a cow at Marnie's and the pail she sells to milk it with.
pub const BARN_GOLD: i64 = 6000;
pub const BARN_WOOD: i64 = 350;
pub const BARN_STONE: i64 = 150;
pub const COW_PRICE: i64 = 1500;
pub const PAIL: &str = "(T)MilkPail";
pub const PAIL_PRICE: i64 = 1000;
pub const SHEARS: &str = "(T)Shears";
/// What a pig digs up out on the farm.
pub const TRUFFLE: &str = "(O)430";
pub const SHEARS_PRICE: i64 = 1000;

/// The tool that takes this animal's produce, for the ones that do not leave it lying.
pub fn harvest_tool(kind: &str) -> Option<&'static str> {
    if milkable(kind) {
        Some(PAIL)
    } else if kind.ends_with("Sheep") {
        Some(SHEARS)
    } else {
        None
    }
}

/// Is this an animal the pail milks?
pub fn milkable(kind: &str) -> bool {
    kind.ends_with("Cow") || kind.ends_with("Goat")
}

/// Walk to a counter (an action tile of the shop's location) and send one action there.
pub struct AtCounter {
    shop: &'static Shop,
    label: String,
    action: &'static str,
    body: serde_json::Value,
    /// how many times it is sent
    times: i64,
    goto: Option<GoTo>,
    /// the gold one sending takes (0: not known)
    price: i64,
}

impl AtCounter {
    pub fn new(shop_id: &str, label: &str, action: &'static str, body: serde_json::Value, times: i64) -> Option<AtCounter> {
        Some(AtCounter { shop: calendar::shop(shop_id)?, label: label.to_string(), action, body, times, goto: None, price: 0 })
    }

    /// What it costs: with less gold than that when the walk would begin, the counter is not walked to. (Planned
    /// in the morning with a full purse, a barn was walked an hour to after the day's other shopping had emptied it.)
    pub fn costing(mut self, price: i64) -> AtCounter {
        self.price = price;
        self
    }
}

impl Task for AtCounter {
    fn place(&self) -> Option<String> {
        Some(self.shop.location.to_string())
    }

    fn shut_today(&self, clock: &crate::world::Clock) -> bool {
        !self.shop.opens_today(clock)
    }

    fn name(&self) -> String {
        self.label.clone()
    }

    fn not_before(&self) -> Option<i64> {
        Some(self.shop.open)
    }

    fn deadline(&self) -> Option<i64> {
        Some(self.shop.close)
    }

    fn step(&mut self, ctx: &mut Ctx) -> Step {
        if self.times <= 0 {
            return Step::Done;
        }
        if let Some(wait) = busy(ctx.world) {
            return wait;
        }
        let w = ctx.world;
        if w.player.location != self.shop.location && self.price > w.player.money {
            crate::log_info!(crate::logging::Logger::new("sdvbot"), "\"{}\" takes {} gold and {} are left: not walked to", self.label, self.price, w.player.money);
            return Step::Done;
        }
        if w.player.location == self.shop.location {
            let grid = match ctx.here() {
                Ok(g) => g,
                Err(e) => return Step::Fail(e.0),
            };
            let counter = grid.actions.iter().find(|(_, _, a)| self.shop.is_counter(a)).map(|(x, y, _)| (*x, *y));
            let Some(counter) = counter else { return Step::Fail(format!("no counter in {}", self.shop.location)) };
            let front = (counter.0, counter.1 + 1);
            if w.player.pos() == front || distance(w.player.pos(), counter) <= 1 {
                self.times -= 1;
                return Step::act(self.action, self.body.clone());
            }
            let goto = self.goto.get_or_insert_with(|| if grid.passable(front.0, front.1) { GoTo::tile(self.shop.location, front) } else { GoTo::next_to(self.shop.location, counter) });
            return match goto.step(ctx) {
                Step::Done => {
                    self.goto = None;
                    Step::Wait(0.0)
                }
                other => other,
            };
        }
        let goto = self.goto.get_or_insert_with(|| GoTo::location(self.shop.location));
        match goto.step(ctx) {
            Step::Done => {
                self.goto = None;
                Step::Wait(0.0)
            }
            other => other,
        }
    }
}

/// The animals' round: in each building pet whoever has not been, pick up what lies on the floor and fill the trough
/// with the hay carried; then open the doors from the farm.
pub struct TendAnimals {
    buildings: Vec<String>,
    goto: Option<GoTo>,
    fed: bool,
    /// tries per animal (by name) and per thing lying on the floor (by tile): animals walk about, so a try counted by
    /// tile never runs out
    tries: std::collections::HashMap<String, i64>,
    /// the job walked to or acted on last
    target: Option<String>,
    open_doors: bool,
    doors_sent: bool,
    /// when the farmer came into the building (game minutes)
    entered: Option<i64>,
}

/// Tries at one animal or one egg before it is left for the day.
const ANIMAL_TRIES: i64 = 3;
/// Game minutes one building's round may take (on a wet day the animals mill about indoors all day).
const BUILDING_MINUTES: i64 = 120;

impl TendAnimals {
    pub fn new(buildings: Vec<String>, open_doors: bool) -> TendAnimals {
        TendAnimals { buildings, goto: None, fed: false, tries: Default::default(), target: None, open_doors, doors_sent: false, entered: None }
    }

    fn jobs(&self, w: &World) -> Vec<(Pos, String)> {
        let ready = |kind: &str| harvest_tool(kind).is_some_and(|t| w.slot_of(t).is_some());
        let animals = w.here.animals.iter().filter(|a| !a.petted || a.produce && ready(&a.kind)).map(|a| ((a.x, a.y), format!("animal {}", a.name)));
        // (out on the farm only the truffles the pigs dig up: the farm's wild forage is not this round's)
        let outside = w.player.location == "Farm";
        let eggs = w.here.objects.iter().filter(|o| o.kind == "forage" && (!outside || o.id == TRUFFLE)).map(|o| ((o.x, o.y), format!("lying {} {}", o.x, o.y)));
        animals.chain(eggs).filter(|(_, k)| self.tries.get(k).copied().unwrap_or(0) < ANIMAL_TRIES).collect()
    }

    fn next_building(&mut self) {
        self.buildings.remove(0);
        self.fed = false;
        self.tries.clear();
        self.target = None;
        self.entered = None;
    }
}

impl Task for TendAnimals {
    fn place(&self) -> Option<String> {
        Some("Farm".to_string())
    }

    fn name(&self) -> String {
        "tend the animals".to_string()
    }

    fn step(&mut self, ctx: &mut Ctx) -> Step {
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
        let Some(building) = self.buildings.first().cloned() else {
            if !self.open_doors || self.doors_sent {
                return Step::Done;
            }
            if w.player.location != "Farm" {
                self.goto = Some(GoTo::location("Farm"));
                return Step::Wait(0.0);
            }
            self.doors_sent = true;
            return Step::act("animal_doors", json!({}));
        };
        if w.player.location != building {
            self.goto = Some(GoTo::location(&building));
            return Step::Wait(0.0);
        }
        let now = crate::world::minutes_of(w.clock.time);
        if now - *self.entered.get_or_insert(now) > BUILDING_MINUTES {
            crate::log_info!(crate::logging::Logger::new("sdvbot.animals"), "{building}: the round has taken {BUILDING_MINUTES} minutes; on to the next");
            self.next_building();
            return Step::Wait(0.0);
        }
        if !self.fed && w.count(HAY) > 0 && building != "Farm" {
            self.fed = true;
            return Step::act("feed", json!({}));
        }
        let grid = match ctx.here() {
            Ok(g) => g,
            Err(e) => return Step::Fail(e.0),
        };
        let jobs = self.jobs(w);
        let dist = Distances::new(&grid, w.player.pos(), &Avoid::none());
        let Some((&(at, ref key), _)) = dist.nearest_next_to(&jobs, |(p, _)| *p) else {
            self.next_building();
            return Step::Wait(0.0);
        };
        let key = key.clone();
        if distance(w.player.pos(), at) <= 1 {
            *self.tries.entry(key).or_insert(0) += 1;
            // a cow, goat or sheep already petted is milked or sheared
            let ripe = w.here.animals.iter().find(|a| (a.x, a.y) == at).filter(|a| a.petted && a.produce);
            if let Some(tool) = ripe.and_then(|a| harvest_tool(&a.kind)).and_then(|t| w.slot_of(t)) {
                ctx.maps.touch(&building);
                return crate::tasks::use_tool(tool, at);
            }
            // an animal not yet petted: petted (a click on its tile misses a chicken standing between tiles)
            if w.here.animals.iter().any(|a| (a.x, a.y) == at && !a.petted) {
                ctx.maps.touch(&building);
                return Step::act("pet", json!({"x": at.0, "y": at.1}));
            }
            // empty-handed or with a tool: an object held would be offered instead
            let tool = w.items().find(|i| i.tool.is_some()).map(|i| i.slot);
            ctx.maps.touch(&building);
            return interact(at, tool);
        }
        // (a walk to an animal counts as a try too: one that keeps walking off is not chased all day)
        if self.target.as_ref() != Some(&key) {
            self.target = Some(key.clone());
        } else {
            *self.tries.entry(key).or_insert(0) += 1;
        }
        self.goto = Some(GoTo::next_to(&building, at));
        Step::Wait(0.0)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn pets_and_eggs_are_jobs() {
        let w = World::parse(&serde_json::json!({"here": {
            "animals": [{"name": "A", "x": 2, "y": 2, "petted": false}, {"name": "B", "x": 3, "y": 2, "petted": true}],
            "objects": [{"x": 4, "y": 4, "kind": "forage", "id": "(O)176"}]
        }}));
        let jobs: Vec<Pos> = TendAnimals::new(vec![], false).jobs(&w).into_iter().map(|(p, _)| p).collect();
        assert_eq!(jobs, vec![(2, 2), (4, 4)]);
        assert!(milkable("White Cow") && !milkable("White Chicken"));
    }
}
