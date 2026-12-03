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

/// The logger of the story errands.
const LOG: crate::logging::Logger = crate::logging::Logger::new("sdvbot.story");
/// The witch's errand: the void egg and what is made of it, the eggs bought at once (one for the henchman's jar, the
/// rest for the collections), and the memory of the ink handed over.
const VOID_EGG: &str = "305";
/// Item id of void mayonnaise.
const VOID_MAYO: &str = "308";
/// Void eggs bought at once.
const VOID_EGGS: i64 = 4;
/// What the void egg costs, in gold.
const VOID_EGG_PRICE: i64 = 5000;
/// Memory key noting that the magic ink was handed over.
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
/// The map action of the sand dragon in the desert.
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
    // (a diamond for grandpa's shrine, while his verdict is short of four candles: loved by half the valley, every
    // one found had gone as a present)
    if progress.grandpa > 0 && progress.grandpa < 4 {
        out.push(("72", 1));
    }
    // (and a prismatic shard for the galaxy sword of the desert's three pillars: two lay by and both went as
    // birthday presents)
    if !progress.has("galaxySword") {
        out.push(("74", 1));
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
    /// what the errand is called
    label: String,
    /// the place the chest is in
    place: String,
    /// the item id that shows the chest was opened
    got: String,
    /// the walk into the place, once begun
    goto: Option<GoTo>,
    /// chest tiles tried and given up on
    tried: Vec<Pos>,
    /// presses made at the current tile
    presses: i64,
}

impl OpenChest {
    /// Open the chest in `place` until `got` is among the farmer's things.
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
    /// what the errand is called
    label: String,
    /// the place the person stands in
    place: String,
    /// who the thing is handed to
    who: String,
    /// the item id handed over
    item: String,
    /// the walk into the place, once begun
    goto: Option<GoTo>,
    /// how many of the item were held at the start
    had: Option<i64>,
    /// presses made so far
    presses: i64,
}

impl HandTo {
    /// Hand `item` to `who` in `place`.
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

/// The Wizard's obelisks: (the building, its gold, what else it takes). A point of Perfection each.
pub const OBELISKS: [(&str, i64, &[(&str, i64)]); 4] = [
    ("Water Obelisk", 500_000, &[("337", 5), ("372", 10), ("393", 10)]),
    ("Earth Obelisk", 500_000, &[("337", 10), ("86", 10)]),
    ("Desert Obelisk", 1_000_000, &[("337", 20), ("88", 10), ("90", 10)]),
    ("Island Obelisk", 1_000_000, &[("337", 10), ("852", 10), ("91", 10)]),
];
/// ... and his gold clock: ten points of it.
pub const GOLD_CLOCK: (&str, i64) = ("Gold Clock", 10_000_000);
/// Gold left in the purse beside a building's price.
const WIZARD_SPARE: i64 = 20_000;
/// Where the Wizard's book of buildings lies.
const TOWER: &str = "WizardHouse";

/// What the Wizard builds, once he has the ink: the first obelisk whose gold and materials are at hand, and the
/// clock when the purse holds its ten million. (Ordered in his tower and raised at once.)
pub fn wizard(w: &World, all: &World, progress: &Progress) -> Vec<Box<dyn Task>> {
    if !progress.has("hasPickedUpMagicInk") {
        return Vec::new();
    }
    let purse = w.player.purse.max(w.player.money);
    let order = |name: &str| Box::new(Order::new(&format!("have the Wizard raise the {name}"), TOWER, "build", json!({ "building": name })));
    if !progress.gold_clock && purse >= GOLD_CLOCK.1 + WIZARD_SPARE {
        return vec![order(GOLD_CLOCK.0)];
    }
    // (the anchor of Willy's boat has its five iridium bars first: the island beyond it is far more than a point)
    let anchor = if progress.has("willyBackRoomInvitation") && !progress.has("willyBoatAnchor") && !progress.has("willyBoatFixed") { 5 } else { 0 };
    for (name, gold, needs) in OBELISKS {
        if progress.built.iter().any(|b| b == name) || purse < gold + WIZARD_SPARE || needs.iter().any(|(id, n)| all.count(id) < *n + if *id == "337" { anchor } else { 0 }) {
            continue;
        }
        return vec![fetching(needs.iter().map(|(id, n)| (id.to_string(), *n)).collect(), order(name))];
    }
    Vec::new()
}

/// Something ordered where it is ordered: the walk into the place, and the one action sent there (the game's answer
/// is in the log: a refusal is written down by the bot as "refused").
pub struct Order {
    /// what the errand is called
    label: String,
    /// the place the action is sent in
    place: String,
    /// the map action to send
    action: &'static str,
    /// the body sent with the action
    body: serde_json::Value,
    /// the walk into the place, once begun
    goto: Option<GoTo>,
    /// the action has been sent
    sent: bool,
}

impl Order {
    /// Send `action` with `body` once inside `place`.
    pub fn new(label: &str, place: &str, action: &'static str, body: serde_json::Value) -> Order {
        Order { label: label.to_string(), place: place.to_string(), action, body, goto: None, sent: false }
    }
}

impl Task for Order {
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
        if self.sent {
            crate::log_info!(LOG, "{}: ordered", self.label);
            return Step::Done;
        }
        if ctx.world.player.location != self.place {
            let place = self.place.clone();
            return match self.goto.get_or_insert_with(|| GoTo::location(&place)).step(ctx) {
                Step::Done => {
                    self.goto = None;
                    Step::Wait(0.0)
                }
                other => other,
            };
        }
        self.sent = true;
        Step::act(self.action, self.body.clone())
    }
}

/// Grandpa's shrine on the farm. From the third year his verdict stands there in candles; with all four lit the
/// shrine holds his statue, which gives a few iridium ore every morning (the obelisks and the boat's anchor take
/// forty bars between them, and the cavern gives them up slowly). With fewer, a diamond set in the shrine has him
/// judge the farm again that night.
const STATUE: &str = "(BC)160";
/// Item id of a diamond.
const DIAMOND: &str = "(O)72";
/// Memory key noting that the statue of perfection stands on the farm.
pub const STATUE_KEY: &str = "statue_of_perfection";

/// The shrine errands: the statue set down, or the shrine pressed with or without a diamond.
pub fn shrine(w: &World, all: &World, progress: &Progress, mem: &crate::tasks::Memory) -> Vec<Box<dyn Task>> {
    if w.clock.year < 3 {
        return Vec::new();
    }
    if all.count(STATUE) > 0 {
        if mem.recall(STATUE_KEY).is_null() {
            return vec![fetching(vec![(STATUE.to_string(), 1)], Box::new(SetDown { id: STATUE, key: STATUE_KEY, inner: None }))];
        }
        return Vec::new();
    }
    if progress.statue || w.free_slots() == 0 {
        return Vec::new();
    }
    if progress.grandpa >= 4 {
        return vec![Box::new(Shrine { diamond: false, goto: None, presses: 0, had: None })];
    }
    if all.count(DIAMOND) > 0 {
        return vec![fetching(vec![(crate::world::item::bare(DIAMOND).to_string(), 1)], Box::new(Shrine { diamond: true, goto: None, presses: 0, had: None }))];
    }
    Vec::new()
}

/// Presses of the shrine before it is left for the day (the first may only show grandpa's note).
const SHRINE_PRESSES: i64 = 4;

/// The shrine pressed: for the statue, or with a diamond held up to it.
pub struct Shrine {
    /// a diamond is held up to the shrine
    diamond: bool,
    /// the walk to the shrine, once begun
    goto: Option<GoTo>,
    /// presses made so far
    presses: i64,
    /// diamonds held when the first press began
    had: Option<i64>,
}

impl Task for Shrine {
    fn name(&self) -> String {
        if self.diamond { "set a diamond in grandpa's shrine" } else { "take grandpa's statue from his shrine" }.to_string()
    }

    fn place(&self) -> Option<String> {
        Some("Farm".to_string())
    }

    fn step(&mut self, ctx: &mut Ctx) -> Step {
        if let Some(wait) = busy(ctx.world) {
            return wait;
        }
        let w = ctx.world;
        let had = *self.had.get_or_insert(w.count(DIAMOND));
        if !self.diamond && w.count(STATUE) > 0 || self.diamond && w.count(DIAMOND) < had {
            crate::log_info!(LOG, "{}: done", self.name());
            return Step::Done;
        }
        if w.player.location != "Farm" {
            return match self.goto.get_or_insert_with(|| GoTo::location("Farm")).step(ctx) {
                Step::Done => {
                    self.goto = None;
                    Step::Wait(0.0)
                }
                other => other,
            };
        }
        let Some(at) = ctx.here().ok().and_then(|g| g.spot("shrine")) else { return Step::Fail("the farm's map shows no shrine".to_string()) };
        if distance(w.player.pos(), at) > 1 {
            return match self.goto.get_or_insert_with(|| GoTo::next_to("Farm", at)).step(ctx) {
                Step::Done => {
                    self.goto = None;
                    Step::Wait(0.0)
                }
                other => other,
            };
        }
        self.presses += 1;
        if self.presses > SHRINE_PRESSES {
            return Step::Fail(format!("nothing came of the shrine at {at:?} (grandpa's candles: {})", ctx.progress.grandpa));
        }
        let slot = if self.diamond { w.slot_of(DIAMOND) } else { w.items().find(|i| i.tool.is_some()).map(|i| i.slot) };
        if self.diamond && slot.is_none() {
            return Step::Fail("no diamond carried".to_string());
        }
        interact(at, slot)
    }
}

/// A thing set down on a free spot of the farm near the shipping bin, and its place remembered under `key`.
pub struct SetDown {
    /// the item id of the thing
    id: &'static str,
    /// the memory key its place is noted under
    key: &'static str,
    /// the placing, once begun
    inner: Option<crate::tasks::craft::Place>,
}

impl Task for SetDown {
    fn name(&self) -> String {
        format!("set up the {}", self.id)
    }

    fn place(&self) -> Option<String> {
        Some("Farm".to_string())
    }

    fn step(&mut self, ctx: &mut Ctx) -> Step {
        if let Some(place) = self.inner.as_mut() {
            return place.step(ctx);
        }
        if let Some(wait) = busy(ctx.world) {
            return wait;
        }
        let grid = match ctx.grid("Farm") {
            Ok(g) => g,
            Err(e) => return Step::Fail(e.0),
        };
        let near = grid.spot("bin").unwrap_or((grid.w / 2, grid.h / 2));
        let mut taken: std::collections::HashSet<Pos> = crate::tasks::plot::from_json(ctx.mem.recall("plot")).into_iter().collect();
        taken.extend(crate::tasks::plot::from_json(ctx.mem.recall(crate::tasks::craft::BAD_SPOTS)));
        taken.extend(crate::plan::goals::orchard::grounds(ctx.mem));
        let Some(at) = crate::plan::milestones::free_spot(&grid, near, &taken) else { return Step::Fail("no free spot on the farm".to_string()) };
        let mut place = crate::tasks::craft::Place::new(self.id, "Farm", at);
        place.remember = Some(self.key.to_string());
        self.inner = Some(place);
        Step::Wait(0.0)
    }
}

/// The cave of the masteries (in the forest's east, open to a farmer with every skill at ten): a pedestal for each
/// skill, claimed for a level of mastery earned. In the order claimed: (the skill's number in the game's order, its
/// name on the cave's map). Mining's teaches the heavy furnace and the dwarf king's statue, foraging's the mystic
/// tree's seed and the treasure totem, combat's the anvil and the mini-forge, fishing's the challenge bait,
/// farming's the statue of blessings: eight recipes the crafting collection counts.
const MASTERIES: [(usize, &str); 5] = [(3, "Mining"), (2, "Foraging"), (4, "Combat"), (1, "Fishing"), (0, "Farming")];
/// The name of the mastery cave's map.
const CAVE: &str = "MasteryCave";

/// A mastery to claim today, when a level of it is earned and not yet spent.
pub fn mastery(progress: &Progress) -> Vec<Box<dyn Task>> {
    let (level, spent) = progress.mastery;
    if level <= spent {
        return Vec::new();
    }
    match MASTERIES.iter().find(|(skill, _)| !progress.mastered.get(*skill).copied().unwrap_or(true)) {
        Some((_, name)) => vec![Box::new(Claim { skill: name, goto: None, presses: 0, claimed: false })],
        None => Vec::new(),
    }
}

/// A pedestal of the mastery cave pressed, and its mastery claimed in the menu that comes up.
pub struct Claim {
    /// the skill's name on the cave's map
    skill: &'static str,
    /// the walk to its pedestal, once begun
    goto: Option<GoTo>,
    /// presses made so far
    presses: i64,
    /// the mastery has been claimed in the menu
    claimed: bool,
}

impl Task for Claim {
    fn name(&self) -> String {
        format!("claim the mastery of {}", self.skill.to_lowercase())
    }

    fn place(&self) -> Option<String> {
        Some("Forest".to_string())
    }

    fn on_menu(&mut self, ctx: &mut Ctx) -> Option<Step> {
        let menu = ctx.world.menu.as_ref().filter(|m| m.kind == "MasteryTrackerMenu")?;
        let _ = menu;
        if self.claimed {
            // (the menu shuts itself once its candles are lit)
            return Some(Step::Wait(0.5));
        }
        self.claimed = true;
        crate::log_info!(LOG, "{}: claiming it", self.name());
        Some(Step::act("mastery_claim", json!({})))
    }

    fn step(&mut self, ctx: &mut Ctx) -> Step {
        if let Some(wait) = busy(ctx.world) {
            return wait;
        }
        if self.claimed {
            return Step::Done;
        }
        if let Some(goto) = self.goto.as_mut() {
            match goto.step(ctx) {
                Step::Done => self.goto = None,
                other => return other,
            }
        }
        let w = ctx.world;
        if w.player.location != CAVE {
            self.goto = Some(GoTo::location(CAVE));
            return Step::Wait(0.0);
        }
        let action = format!("MasteryCave_{}", self.skill);
        let Some(at) = ctx.here().ok().and_then(|g| g.actions.iter().find(|(_, _, a)| *a == action).map(|(x, y, _)| (*x, *y))) else {
            return Step::Fail(format!("the mastery cave shows no pedestal of {}", self.skill));
        };
        // (pressed from below it, across the pedestal's own tile if need be)
        if distance(w.player.pos(), at) > 1 && w.player.pos() != (at.0, at.1 + 2) {
            let below = (at.0, at.1 + 1);
            let passable = ctx.here().is_ok_and(|g| g.passable(below.0, below.1));
            self.goto = Some(if passable { GoTo::tile(CAVE, below) } else { GoTo::tile(CAVE, (at.0, at.1 + 2)) });
            return Step::Wait(0.0);
        }
        self.presses += 1;
        if self.presses > 4 {
            return Step::Fail(format!("the pedestal of {} at {at:?} showed nothing", self.skill));
        }
        interact(at, w.items().find(|i| i.tool.is_some()).map(|i| i.slot))
    }
}

/// Is the galaxy sword still to be had, and a prismatic shard by that nothing else waits for? (A day in the desert
/// takes the shard between the three pillars.)
pub fn sword_due(all: &World, progress: &Progress) -> bool {
    !all.player.has("galaxySword") && !all.items().any(|i| i.id == crate::tasks::bus::GALAXY_SWORD) && all.count("74") > 0 && !progress.museum.is_missing("(O)74")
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
        let stock = World::parse(
            &json!({"inventory": [{"slot": 0, "id": "(O)787", "type": "object", "stack": 3}, {"slot": 1, "id": "(O)284", "type": "object", "stack": 10}, {"slot": 2, "id": "(O)768", "type": "object", "stack": 2}]}),
        );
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
