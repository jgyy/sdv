//! The story's errands that no shop, bundle or collection asks for.
//!
//! Mr. Qi's treasure hunt ("The Mysterious Qi"): a battery pack left in the lock-box of the tunnel by the bus stop,
//! a rainbow shell in the box at the railroad, ten beets in the mayor's fridge, a solar essence for the sand dragon
//! in the desert, and at last the lumber pile by the farmhouse, which holds the Club Card. Each is the thing held up
//! to its tile; each needs the one before, and the game keeps count of them by the letters it files ("TH_Tunnel" ...).

//!
//! The witch's errand ("Dark Talisman", then "Goblin Problem"): Krobus unseals the bug lair off the sewer, the
//! talisman lies in a chest at its far end, the statue before the cave at the railroad gives way to whoever carries
//! it, the cave's rune leads to the swamp, the henchman there leaves for a jar of void mayonnaise (the egg is
//! Krobus's), and the magic ink on the witch's table goes to the Wizard, who then builds: the obelisks and the gold
//! clock are a fifth of Perfection.

use serde_json::json;

use crate::data::perfection::Progress;
use crate::plan::milestones::fetching;
use crate::tasks::shop::{Shopping, Want};
use crate::tasks::town::Press;
use crate::tasks::{busy, interact, Ctx, GoTo, Step, Task};
use crate::world::map::distance;
use crate::world::{Pos, World};

const LOG: crate::logging::Logger = crate::logging::Logger::new("sdvbot.story");
/// The witch's errand: the void egg and what is made of it, the eggs bought at once (one for the henchman's jar, the
/// rest for the collections), and the memory of the ink handed over.
const VOID_EGG: &str = "305";
const VOID_MAYO: &str = "308";
const VOID_EGGS: i64 = 4;
const VOID_EGG_PRICE: i64 = 5000;
const INK_GIVEN: &str = "magic_ink_given";

/// The hunt's steps on foot: (the letter filed when it is done, the one needed first, what the errand is called, the
/// place, the action on its map, the thing held up, how many).
const HUNT: [(&str, &str, &str, &str, &str, &str, i64); 4] = [
    ("TH_Tunnel", "", "leave a battery pack in the tunnel's lock-box", "Tunnel", "TunnelSafe", "787", 1),
    ("TH_Railroad", "TH_Tunnel", "leave a rainbow shell in the box at the railroad", "Railroad", "RailroadBox", "394", 1),
    ("TH_MayorFridge", "TH_Railroad", "put ten beets in the mayor's fridge", "ManorHouse", "MayorFridge", "284", 10),
    ("TH_LumberPile", "TH_SandDragon", "look into the lumber pile by the farmhouse", "Farm", "LumberPile", "", 0),
];
/// The step in the desert (taken along on a day there): the letters as above, and the solar essence.
const DRAGON: (&str, &str, &str) = ("TH_SandDragon", "TH_MayorFridge", "768");
pub const DRAGON_ACTION: &str = "SandDragon";

/// What the hunt still wants kept by (bare ids with how many): never sold, never given away.
pub fn kept(progress: &Progress) -> Vec<(&'static str, i64)> {
    let mut out: Vec<(&'static str, i64)> = HUNT.iter().filter(|(done, _, _, _, _, _, n)| !progress.has(done) && *n > 0).map(|(_, _, _, _, _, item, n)| (*item, *n)).collect();
    if !progress.has(DRAGON.0) {
        out.push((DRAGON.2, 1));
    }
    // (the henchman's jar)
    if !progress.has("henchmanGone") {
        out.push((VOID_MAYO, 1));
    }
    out
}

/// The hunt's next step, when what it takes is at hand.
pub fn errands(all: &World, progress: &Progress) -> Vec<Box<dyn Task>> {
    for (done, needs, label, place, action, item, n) in HUNT {
        if progress.has(done) {
            continue;
        }
        if (!needs.is_empty() && !progress.has(needs)) || (n > 0 && all.count(item) < n) {
            break;
        }
        let press = Press::new(label, place, (0, 0), "").at_action(action);
        return vec![if n > 0 { fetching(vec![(item.to_string(), n)], Box::new(press.holding(&format!("(O){item}")))) } else { Box::new(press) }];
    }
    Vec::new()
}

/// A chest in a place off the beaten track, walked up to and opened, until `got` shows among the farmer's own things.
pub struct OpenChest {
    label: String,
    place: String,
    got: String,
    goto: Option<GoTo>,
    tried: Vec<Pos>,
    presses: i64,
}

impl OpenChest {
    pub fn new(label: &str, place: &str, got: &str) -> OpenChest {
        OpenChest { label: label.to_string(), place: place.to_string(), got: got.to_string(), goto: None, tried: Vec::new(), presses: 0 }
    }
}

impl Task for OpenChest {
    fn name(&self) -> String {
        self.label.clone()
    }

    fn place(&self) -> Option<String> {
        Some(self.place.clone())
    }

    fn step(&mut self, ctx: &mut Ctx) -> Step {
        if ctx.world.player.has(&self.got) {
            crate::log_info!(LOG, "{}: done", self.label);
            return Step::Done;
        }
        if let Some(wait) = busy(ctx.world) {
            return wait;
        }
        if let Some(goto) = self.goto.as_mut() {
            match goto.step(ctx) {
                Step::Done => self.goto = None,
                Step::Fail(why) if ctx.world.player.location != self.place => return Step::Fail(why),
                Step::Fail(_) => self.goto = None,
                other => return other,
            }
        }
        let w = ctx.world;
        if w.player.location != self.place {
            self.goto = Some(GoTo::location(&self.place));
            return Step::Wait(0.0);
        }
        let me = w.player.pos();
        let Some(at) = w.here.objects.iter().filter(|o| o.kind == "chest" && !self.tried.contains(&(o.x, o.y))).map(|o| (o.x, o.y)).min_by_key(|p| distance(me, *p)) else {
            let kinds: Vec<String> = w.here.objects.iter().map(|o| format!("{} {:?}", o.name, (o.x, o.y))).take(12).collect();
            return Step::Fail(format!("no chest left to open in {} (things there: {kinds:?})", self.place));
        };
        if distance(me, at) > 1 {
            self.goto = Some(GoTo::next_to(&self.place, at));
            return Step::Wait(0.0);
        }
        self.presses += 1;
        if self.presses > 4 {
            self.presses = 0;
            self.tried.push(at);
            return Step::Wait(0.3);
        }
        interact(at, None)
    }
}

/// A thing handed to someone who stands in a place of their own and keeps no hours (the henchman before the witch's
/// hut): walked up to, the thing held out.
pub struct HandTo {
    label: String,
    place: String,
    who: String,
    item: String,
    goto: Option<GoTo>,
    had: Option<i64>,
    presses: i64,
}

impl HandTo {
    pub fn new(label: &str, place: &str, who: &str, item: &str) -> HandTo {
        HandTo { label: label.to_string(), place: place.to_string(), who: who.to_string(), item: item.to_string(), goto: None, had: None, presses: 0 }
    }
}

impl Task for HandTo {
    fn name(&self) -> String {
        self.label.clone()
    }

    fn place(&self) -> Option<String> {
        Some(self.place.clone())
    }

    fn step(&mut self, ctx: &mut Ctx) -> Step {
        if let Some(wait) = busy(ctx.world) {
            return wait;
        }
        if let Some(goto) = self.goto.as_mut() {
            match goto.step(ctx) {
                Step::Done => self.goto = None,
                Step::Fail(why) if ctx.world.player.location != self.place => return Step::Fail(why),
                Step::Fail(_) => self.goto = None,
                other => return other,
            }
        }
        let w = ctx.world;
        let had = *self.had.get_or_insert(w.count(&self.item));
        if w.count(&self.item) < had {
            crate::log_info!(LOG, "{}: taken", self.label);
            return Step::Done;
        }
        let Some(slot) = w.slot_of(&self.item) else { return Step::Fail(format!("no {} carried", self.item)) };
        if w.player.location != self.place {
            self.goto = Some(GoTo::location(&self.place));
            return Step::Wait(0.0);
        }
        let Some(at) = w.here.npcs.iter().find(|n| n.name == self.who).map(|n| (n.x, n.y)) else { return Step::Fail(format!("{} is not in {}", self.who, self.place)) };
        if distance(w.player.pos(), at) > 1 {
            self.goto = Some(GoTo::next_to(&self.place, at));
            return Step::Wait(0.0);
        }
        self.presses += 1;
        if self.presses > 6 {
            return Step::Fail(format!("{} would not take the {}", self.who, self.item));
        }
        interact(at, Some(slot))
    }
}

/// The witch's errand, a step at a time (see the head of this file). `mem`: where the ink's handing over is noted.
pub fn witch(all: &World, progress: &Progress, mem: &crate::tasks::Memory) -> Vec<Box<dyn Task>> {
    let talisman = all.player.has("dark_talisman");
    let (statue, henchman, ink) = (progress.has("witchStatueGone"), progress.has("henchmanGone"), progress.has("hasPickedUpMagicInk"));
    if ink {
        // (the Wizard takes it as the farmer walks in)
        if mem.recall(INK_GIVEN).is_null() && all.player.has("magic_ink") {
            return vec![Box::new(crate::tasks::upkeep::Visit::new("bring the magic ink to the Wizard", GoTo::location("WizardHouse")))];
        }
        return Vec::new();
    }
    if henchman {
        return vec![Box::new(Press::new("take the magic ink from the witch's hut", "WitchHut", (0, 0), "").at_action("MagicInk"))];
    }
    if statue {
        if all.count(VOID_MAYO) > 0 {
            let hand = HandTo::new("give the henchman a jar of void mayonnaise", "WitchSwamp", "Henchman", &format!("(O){VOID_MAYO}"));
            return vec![fetching(vec![(VOID_MAYO.to_string(), 1)], Box::new(hand))];
        }
        // (no jar and no egg to make one of: Krobus sells the eggs)
        if all.count(VOID_EGG) == 0 && all.player.money >= VOID_EGGS * VOID_EGG_PRICE * 2 {
            return Shopping::new("ShadowShop", vec![Want::id(&format!("(O){VOID_EGG}"), VOID_EGGS, VOID_EGGS * VOID_EGG_PRICE * 2)]).map(|s| Box::new(s) as Box<dyn Task>).into_iter().collect();
        }
        return Vec::new();
    }
    if talisman {
        return vec![Box::new(Press::new("show the dark talisman to the statue by the railroad", "Railroad", (0, 0), "").at_action("WitchCaveBlock").gone("WitchCaveBlock", "witch_statue"))];
    }
    if progress.has("krobusUnseal") {
        return vec![Box::new(OpenChest::new("fetch the dark talisman from the bug lair", "BugLand", "dark_talisman"))];
    }
    Vec::new()
}

/// The ink is the Wizard's once the farmer has stood in his tower with it.
pub fn note_ink(world: &World, mem: &mut crate::tasks::Memory) {
    if world.player.location == "WizardHouse" && world.player.has("magic_ink") && mem.recall(INK_GIVEN).is_null() {
        mem.note(INK_GIVEN, json!(world.clock.days_played));
    }
}

/// Is the sand dragon's meal due? (A day in the desert takes the essence along.)
pub fn dragon_due(all: &World, progress: &Progress) -> Option<String> {
    (!progress.has(DRAGON.0) && progress.has(DRAGON.1) && all.count(DRAGON.2) > 0).then(|| DRAGON.2.to_string())
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn the_hunt_goes_step_by_step() {
        let with = |flags: serde_json::Value| Progress::parse(&json!({ "flags": flags }));
        let stock = World::parse(&json!({"inventory": [{"slot": 0, "id": "(O)787", "type": "object", "stack": 3}, {"slot": 1, "id": "(O)284", "type": "object", "stack": 10}, {"slot": 2, "id": "(O)768", "type": "object", "stack": 2}]}));
        let first = errands(&stock, &with(json!([])));
        assert_eq!(first.iter().map(|t| t.name()).collect::<Vec<_>>(), vec!["leave a battery pack in the tunnel's lock-box"]);
        // the shell is not at hand: the beets wait behind it, whatever the chest holds
        assert!(errands(&stock, &with(json!(["TH_Tunnel"]))).is_empty());
        let fridge = errands(&stock, &with(json!(["TH_Tunnel", "TH_Railroad"])));
        assert_eq!(fridge[0].name(), "put ten beets in the mayor's fridge");
        // the dragon's meal goes with the day in the desert, and the lumber pile comes after it
        let fed = with(json!(["TH_Tunnel", "TH_Railroad", "TH_MayorFridge"]));
        assert!(errands(&stock, &fed).is_empty());
        assert_eq!(dragon_due(&stock, &fed).as_deref(), Some("768"));
        let last = errands(&stock, &with(json!(["TH_Tunnel", "TH_Railroad", "TH_MayorFridge", "TH_SandDragon"])));
        assert_eq!(last[0].name(), "look into the lumber pile by the farmhouse");
        assert!(kept(&with(json!(["TH_Tunnel"]))).contains(&("394", 1)));
    }

    #[test]
    fn the_witchs_errand_goes_step_by_step() {
        let with = |flags: serde_json::Value| Progress::parse(&json!({ "flags": flags }));
        let mem = crate::tasks::Memory::default();
        let world = |flags: serde_json::Value, items: serde_json::Value| World::parse(&json!({"player": {"money": 900000, "flags": flags}, "inventory": items}));
        let names = |tasks: Vec<Box<dyn Task>>| tasks.iter().map(|t| t.name()).collect::<Vec<_>>();
        assert!(witch(&world(json!([]), json!([])), &with(json!([])), &mem).is_empty(), "nothing before Krobus has unsealed the lair");
        assert_eq!(names(witch(&world(json!([]), json!([])), &with(json!(["krobusUnseal"])), &mem)), vec!["fetch the dark talisman from the bug lair"]);
        assert_eq!(names(witch(&world(json!(["dark_talisman"]), json!([])), &with(json!(["krobusUnseal"])), &mem)), vec!["show the dark talisman to the statue by the railroad"]);
        // past the statue: eggs from Krobus, then the jar to the henchman
        let past = with(json!(["krobusUnseal", "witchStatueGone"]));
        assert_eq!(names(witch(&world(json!([]), json!([])), &past, &mem)), vec!["shop at ShadowShop ((O)305 x4)"]);
        assert!(witch(&world(json!([]), json!([{"slot": 0, "id": "(O)305", "type": "object", "stack": 2}])), &past, &mem).is_empty(), "the eggs are in the machine's hands");
        assert_eq!(names(witch(&world(json!([]), json!([{"slot": 0, "id": "(O)308", "type": "object", "stack": 1}])), &past, &mem)), vec!["give the henchman a jar of void mayonnaise"]);
        assert_eq!(names(witch(&world(json!([]), json!([])), &with(json!(["witchStatueGone", "henchmanGone"])), &mem)), vec!["take the magic ink from the witch's hut"]);
        assert_eq!(names(witch(&world(json!(["magic_ink"]), json!([])), &with(json!(["henchmanGone", "hasPickedUpMagicInk"])), &mem)), vec!["bring the magic ink to the Wizard"]);
    }
}
