//! Things done at one spot of the valley that is neither a shop's counter nor a villager: a tile pressed and its
//! question answered (the broken bridge on the beach, the old mariner with his pendant), and the travelling cart
//! that stands in the forest two days a week.

pub mod gifts;
pub mod glass;
pub mod hunt;
pub mod soil;
pub mod submarine;

use std::collections::HashSet;

use serde_json::json;

use crate::base::JsonExt;
use crate::tasks::shop::{affordable, Want};
use crate::tasks::{busy, interact, Ctx, GoTo, Step, Task};
use crate::world::map::distance;
use crate::world::Pos;

const LOG: crate::logging::Logger = crate::logging::Logger::new("sdvbot.town");

/// Presses of a tile that bring nothing up before it is given up.
const PRESSES: i64 = 4;
/// Looks waited after the answer, for what it sets going (a fade, a thing handed over).
const SETTLE: i64 = 8;

/// The walk next to a tile, the press of the action button on it, and the answer to the question that comes up.
pub struct Press {
    label: String,
    location: String,
    at: Pos,
    answer: String,
    price: i64,
    until: Option<i64>,
    goto: Option<GoTo>,
    tries: i64,
    answered: bool,
    settled: i64,
    /// a map action at the place that is gone once the press has done its work, and the memory key that is noted then
    gone: Option<(String, String)>,
    looked: bool,
    /// the thing held up while pressing (the statue is shown a berry)
    holding: Option<String>,
    /// the tile is the place's spot of this name (looked up on the map when the errand begins)
    spot_name: Option<String>,
    /// the press is a door: done once the farmer stands in this place
    entering: Option<String>,
    /// pressed from this very tile (the thing is reached across a gap: the hull of Willy's boat from his dock's end)
    stand: Option<Pos>,
    /// the tile is wherever the place's map has an action beginning so
    action_name: Option<String>,
}

impl Press {
    pub fn new(label: &str, location: &str, at: Pos, answer: &str) -> Press {
        Press { label: label.to_string(), location: location.to_string(), at, answer: answer.to_string(), price: 0, until: None, goto: None, tries: 0, answered: false, settled: 0, gone: None, looked: false, holding: None, spot_name: None, entering: None, stand: None, action_name: None }
    }

    /// The gold it takes: not walked to with less.
    pub fn costing(mut self, price: i64) -> Press {
        self.price = price;
        self
    }

    /// The hour (hhmm) it can no longer be done after.
    pub fn until(mut self, time: i64) -> Press {
        self.until = Some(time);
        self
    }

    /// Done for good once the place's map no longer shows this action (the broken bridge): noted under `key` then,
    /// and nothing is walked to when it is gone already.
    pub fn gone(mut self, action: &str, key: &str) -> Press {
        self.gone = Some((action.to_string(), key.to_string()));
        self
    }

    /// Pressed with this thing in hand; and no question comes of it: the press itself is the errand.
    pub fn holding(mut self, id: &str) -> Press {
        self.holding = Some(id.to_string());
        self
    }

    /// The tile is a way in: the errand is done once the farmer stands in `place` (no question is asked).
    pub fn entering(mut self, place: &str) -> Press {
        self.entering = Some(place.to_string());
        self
    }

    /// The tile pressed is the one the place's map names so.
    pub fn at_spot(mut self, name: &str) -> Press {
        self.spot_name = Some(name.to_string());
        self
    }

    /// The tile pressed is the one whose action on the place's map begins so.
    pub fn at_action(mut self, action: &str) -> Press {
        self.action_name = Some(action.to_string());
        self
    }

    /// Pressed from this tile (two below it: the game's own reach across a counter or a gap).
    pub fn from(mut self, stand: Pos) -> Press {
        self.stand = Some(stand);
        self
    }

    /// Is the action it is done for still on the place's map? (Unknown counts as still there.)
    fn stands(&self, ctx: &mut Ctx) -> bool {
        let Some((action, _)) = &self.gone else { return true };
        ctx.grid(&self.location).map_or(true, |g| g.actions.iter().any(|(_, _, a)| a.starts_with(action.as_str())))
    }

    fn note_gone(&self, ctx: &mut Ctx) {
        if let Some((_, key)) = &self.gone {
            ctx.mem.note(key, json!(ctx.world.clock.days_played));
            crate::log_info!(LOG, "{}: done (noted as {key})", self.label);
        }
    }
}

impl Task for Press {
    fn name(&self) -> String {
        self.label.clone()
    }

    fn place(&self) -> Option<String> {
        Some(self.location.clone())
    }

    /// (None until the tile is known: one looked up by its name or its action is found on arrival, and priced as
    /// "the tile (0, 0)" the walk to it had no way: the witch's ink was the day's last errand, every day)
    fn spot(&self) -> Option<Pos> {
        (self.spot_name.is_none() && self.action_name.is_none()).then_some(self.at)
    }

    fn deadline(&self) -> Option<i64> {
        self.until
    }

    fn on_menu(&mut self, ctx: &mut Ctx) -> Option<Step> {
        let menu = ctx.world.menu.as_ref()?;
        let key = menu.responses.iter().find(|r| r.key.starts_with(self.answer.as_str()) || r.text.contains(self.answer.as_str())).map(|r| r.key.clone())?;
        self.answered = true;
        crate::log_info!(LOG, "{}: answering {key}", self.label);
        Some(Step::act("answer", json!({ "key": key })))
    }

    fn step(&mut self, ctx: &mut Ctx) -> Step {
        if let Some(wait) = busy(ctx.world) {
            return wait;
        }
        if self.answered {
            self.settled += 1;
            if self.settled <= SETTLE {
                return Step::Wait(0.3);
            }
            if self.gone.is_some() {
                // (the map as it is now, not as it was walked by)
                ctx.maps.touch(&self.location);
                if self.stands(ctx) {
                    return Step::Fail(format!("answered, and the map of {} is as it was", self.location));
                }
                self.note_gone(ctx);
            }
            return Step::Done;
        }
        if self.entering.as_deref() == Some(ctx.world.player.location.as_str()) {
            return Step::Done;
        }
        if self.gone.is_some() && !self.looked {
            self.looked = true;
            if !self.stands(ctx) {
                self.note_gone(ctx);
                return Step::Done;
            }
        }
        if let Some(name) = self.spot_name.take() {
            match ctx.grid(&self.location).ok().and_then(|g| g.spot(&name)) {
                Some(at) => self.at = at,
                None => return Step::Fail(format!("the map of {} shows no {name}", self.location)),
            }
        }
        if let Some(action) = self.action_name.take() {
            // (of the tiles that bear it, one that can be stood beside: the tunnel's lock-box is two tiles of wall, and
            // the upper has no ground next to it)
            let beside = |g: &crate::world::Grid, x: i64, y: i64| [(x, y + 1), (x - 1, y), (x + 1, y), (x, y - 1)].iter().any(|p| g.passable(p.0, p.1));
            match ctx.grid(&self.location).ok().and_then(|g| {
                let all: Vec<Pos> = g.actions.iter().filter(|(_, _, a)| a.starts_with(action.as_str())).map(|(x, y, _)| (*x, *y)).collect();
                all.iter().copied().find(|p| beside(&g, p.0, p.1)).or(all.first().copied())
            }) {
                Some(at) => self.at = at,
                None => return Step::Fail(format!("the map of {} shows no {action}", self.location)),
            }
        }
        let w = ctx.world;
        if w.player.money < self.price {
            crate::log_info!(LOG, "{}: takes {} gold and {} are left, not walked to", self.label, self.price, w.player.money);
            return Step::Done;
        }
        let held = match &self.holding {
            Some(id) => match w.slot_of(id) {
                Some(slot) => Some(slot),
                None => return Step::Fail(format!("no {id} carried")),
            },
            None => None,
        };
        let there = match self.stand {
            Some(stand) => w.player.pos() == stand,
            None => distance(w.player.pos(), self.at) <= 1,
        };
        if w.player.location == self.location && there {
            self.tries += 1;
            if self.tries > PRESSES {
                return Step::Fail(format!("nothing came of the tile at {} {:?}", self.location, self.at));
            }
            // (a thing held up is the whole of it: no question follows)
            if held.is_some() {
                self.answered = true;
            }
            return interact(self.at, held);
        }
        let (location, at, stand) = (self.location.clone(), self.at, self.stand);
        let goto = self.goto.get_or_insert_with(|| stand.map_or_else(|| GoTo::next_to(&location, at), |s| GoTo::tile(&location, s)));
        match goto.step(ctx) {
            Step::Done => {
                self.goto = None;
                Step::Wait(0.0)
            }
            other => other,
        }
    }
}

/// The first step of an errand that costs gold: given up before anything is fetched or walked to when the gold is no
/// longer there. (Planned at dawn with the purse full, a coop's five hundred wood were walked home for at three in
/// the afternoon, and Robin's counter never set out for: the gold had gone on a pig.)
pub struct Afford(pub i64);

impl Task for Afford {
    fn name(&self) -> String {
        "count the purse".to_string()
    }

    fn step(&mut self, ctx: &mut Ctx) -> Step {
        if ctx.world.player.money < self.0 {
            return Step::Fail(format!("it takes {} gold and {} are left", self.0, ctx.world.player.money));
        }
        Step::Done
    }
}

/// The day's one great errand (the hull of Willy's boat, two hundred hardwood carried to the far end of the valley
/// and through a door that opens at nine): it goes before everything else, the farm's own round included. Left to
/// take its turn it was begun at six in the evening, eleven days running, with the shop long shut.
pub struct Foremost(pub Box<dyn Task>);

impl Task for Foremost {
    fn name(&self) -> String {
        self.0.name()
    }

    fn foremost(&self) -> bool {
        true
    }

    fn fishes(&self) -> bool {
        self.0.fishes()
    }

    fn stands_by(&self) -> bool {
        self.0.stands_by()
    }

    fn step(&mut self, ctx: &mut Ctx) -> Step {
        self.0.step(ctx)
    }

    fn on_menu(&mut self, ctx: &mut Ctx) -> Option<Step> {
        self.0.on_menu(ctx)
    }

    fn deadline(&self) -> Option<i64> {
        self.0.deadline()
    }

    fn place(&self) -> Option<String> {
        self.0.place()
    }

    fn wants(&self) -> Vec<(String, i64)> {
        self.0.wants()
    }
}

/// An errand that must be done by `by` (hhmm), as if its shop shut then: once that hour is near it goes before
/// everything else, the farm's own round included. (The seeds on a season's first day: bought after the animals and
/// the town's other counters, at four in the afternoon, they went into the ground at eleven at night.)
pub struct Early {
    pub task: Box<dyn Task>,
    pub by: i64,
}

impl Task for Early {
    fn name(&self) -> String {
        self.task.name()
    }

    fn fishes(&self) -> bool {
        self.task.fishes()
    }

    fn stands_by(&self) -> bool {
        self.task.stands_by()
    }

    fn step(&mut self, ctx: &mut Ctx) -> Step {
        self.task.step(ctx)
    }

    fn on_menu(&mut self, ctx: &mut Ctx) -> Option<Step> {
        self.task.on_menu(ctx)
    }

    fn deadline(&self) -> Option<i64> {
        Some(self.task.deadline().map_or(self.by, |t| t.min(self.by)))
    }

    fn shut_today(&self, clock: &crate::world::Clock) -> bool {
        self.task.shut_today(clock)
    }

    fn not_before(&self) -> Option<i64> {
        self.task.not_before()
    }

    fn place(&self) -> Option<String> {
        self.task.place()
    }

    fn spot(&self) -> Option<Pos> {
        self.task.spot()
    }

    fn wants(&self) -> Vec<(String, i64)> {
        self.task.wants()
    }

    fn pointless(&self, ctx: &mut Ctx) -> bool {
        self.task.pointless(ctx)
    }
}

/// A thing carried is used, once (a totem set off).
pub struct UseItem {
    id: String,
    label: String,
    sent: bool,
}

impl UseItem {
    pub fn new(label: &str, id: &str) -> UseItem {
        UseItem { id: id.to_string(), label: label.to_string(), sent: false }
    }
}

impl Task for UseItem {
    fn name(&self) -> String {
        self.label.clone()
    }

    fn step(&mut self, ctx: &mut Ctx) -> Step {
        if let Some(wait) = busy(ctx.world) {
            return wait;
        }
        if self.sent {
            return Step::Done;
        }
        let Some(slot) = ctx.world.slot_of(&self.id) else { return Step::Fail(format!("no {} carried", self.id)) };
        self.sent = true;
        crate::log_info!(LOG, "{}: using the {}", self.label, self.id);
        Step::act("use", json!({ "slot": slot }))
    }
}

/// Galaxy souls forged into the galaxy sword, one after another, with the mini-forge and the cinder shards carried
/// (the bridge's `forge` asks the forge's own rules): done when none is left or the forge takes no more.
pub struct ForgeSword {
    label: String,
    sword: String,
    with: String,
    tries: i64,
}

impl ForgeSword {
    pub fn new(sword: &str, with: &str) -> ForgeSword {
        ForgeSword { label: "forge the galaxy souls into the sword".to_string(), sword: sword.to_string(), with: with.to_string(), tries: 0 }
    }
}

impl Task for ForgeSword {
    fn name(&self) -> String {
        self.label.clone()
    }

    fn step(&mut self, ctx: &mut Ctx) -> Step {
        if let Some(wait) = busy(ctx.world) {
            return wait;
        }
        let w = ctx.world;
        let soul = w.items().find(|i| i.bare_id() == self.with).map(|i| i.slot);
        // (the sword by its place among the weapons: forged, it is still the first blade carried)
        let sword = w.items().find(|i| i.id == self.sword).or_else(|| w.weapon()).map(|i| (i.slot, i.name.clone()));
        let (Some(soul), Some((sword, name))) = (soul, sword) else { return Step::Done };
        self.tries += 1;
        if self.tries > 5 {
            return Step::Fail(format!("the forge would not take the souls into the {name}"));
        }
        crate::log_info!(LOG, "{}: a soul into the {name}", self.label);
        Step::act("forge", json!({ "slot": sword, "with": soul }))
    }
}

/// A tile dug up with the hoe for what a secret note says lies under it: walked up to, struck, and stood on for what
/// comes out of the ground.
pub struct HoeAt {
    label: String,
    location: String,
    at: Pos,
    goto: Option<GoTo>,
    blows: i64,
    waited: i64,
    /// shaken by hand, not dug: a fruit tree under the greenhouse's glass, whose fruit falls at the farmer's feet
    by_hand: bool,
}

impl HoeAt {
    pub fn new(label: &str, location: &str, at: Pos) -> HoeAt {
        HoeAt { label: label.to_string(), location: location.to_string(), at, goto: None, blows: 0, waited: 0, by_hand: false }
    }

    pub fn by_hand(mut self) -> HoeAt {
        self.by_hand = true;
        self
    }
}

impl Task for HoeAt {
    fn name(&self) -> String {
        self.label.clone()
    }

    fn place(&self) -> Option<String> {
        Some(self.location.clone())
    }

    fn spot(&self) -> Option<Pos> {
        Some(self.at)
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
        let hoe = w.tool(crate::world::Tool::Hoe).map(|t| t.slot);
        if hoe.is_none() && !self.by_hand {
            return Step::Fail("no hoe carried".to_string());
        }
        if self.blows < 2 {
            if w.player.location != self.location || distance(w.player.pos(), self.at) != 1 {
                self.goto = Some(GoTo::next_to(&self.location, self.at));
                return Step::Wait(0.0);
            }
            self.blows += 1;
            if self.by_hand {
                // (what stands there, for the log: a tree that bears nothing says so here)
                let tree = w.here.trees.iter().find(|t| (t.x, t.y) == self.at).map(|t| format!("a {} tree, stage {}, {} fruit", t.kind, t.stage, t.fruit));
                crate::log_info!(LOG, "{}: at {} {:?} stands {}", self.label, self.location, self.at, tree.unwrap_or_else(|| "no tree".to_string()));
                return interact(self.at, None);
            }
            crate::log_info!(LOG, "{}: the hoe into {} {:?}", self.label, self.location, self.at);
            return crate::tasks::use_tool(hoe.unwrap_or(0), self.at);
        }
        if self.by_hand {
            self.waited += 1;
            return if self.waited < 6 { Step::Wait(0.3) } else { Step::Done };
        }
        // onto the tile for what came up (it flies to the farmer from a tile or two off)
        if w.player.pos() != self.at && self.waited == 0 {
            self.waited = 1;
            self.goto = Some(GoTo::tile(&self.location, self.at));
            return Step::Wait(0.0);
        }
        self.waited += 1;
        if self.waited < 6 {
            return Step::Wait(0.3);
        }
        Step::Done
    }
}

/// An errand that is to be begun by `by` (hhmm) though nothing shuts on it: it goes ahead of the journal's errands and
/// the rest once the farm's own round is done, and no block of the day is begun before it. (Not marked as one of the
/// journal's: those are planned anew whenever the journal changes, and an errand marked so that the journal knows
/// nothing of was dropped from the day at the first quest handed in.)
pub struct Pressing {
    pub task: Box<dyn Task>,
    pub by: i64,
}

impl Pressing {
    pub fn new(task: Box<dyn Task>, by: i64) -> Box<dyn Task> {
        Box::new(Pressing { task, by })
    }
}

impl Task for Pressing {
    fn skip_one(&mut self) -> bool {
        self.task.skip_one()
    }

    fn name(&self) -> String {
        self.task.name()
    }

    fn fishes(&self) -> bool {
        self.task.fishes()
    }

    fn stands_by(&self) -> bool {
        self.task.stands_by()
    }

    fn step(&mut self, ctx: &mut Ctx) -> Step {
        self.task.step(ctx)
    }

    fn on_menu(&mut self, ctx: &mut Ctx) -> Option<Step> {
        self.task.on_menu(ctx)
    }

    fn start_by(&self) -> Option<i64> {
        Some(self.task.start_by().map_or(self.by, |t| t.min(self.by)))
    }

    fn deadline(&self) -> Option<i64> {
        self.task.deadline()
    }

    fn shut_today(&self, clock: &crate::world::Clock) -> bool {
        self.task.shut_today(clock)
    }

    fn not_before(&self) -> Option<i64> {
        self.task.not_before()
    }

    fn place(&self) -> Option<String> {
        self.task.place()
    }

    fn spot(&self) -> Option<Pos> {
        self.task.spot()
    }

    fn wants(&self) -> Vec<(String, i64)> {
        self.task.wants()
    }

    fn achieved(&self) -> Option<i64> {
        self.task.achieved()
    }
}

/// Where the travelling cart stands, the tile its counter is pressed at, the days of the week it comes (Friday and
/// Sunday) and the hour it leaves.
pub const CART_PLACE: &str = "Forest";
pub const CART_TILE: Pos = (27, 11);
/// Where a customer stands: below the counter (the tiles beside it are the cart's own body).
pub const CART_STAND: Pos = (27, 12);
pub const CART_DAYS: [i64; 2] = [5, 7];
pub const CART_SHUTS: i64 = 2000;

/// A look at the travelling cart: of what it has brought today, whatever is on the list is bought (its stock is ten
/// things out of hundreds, different every time, at three to five times their price: the one shop where a thing out
/// of season, or from a place not yet reached, can be had).
pub struct Cart {
    pub wants: Vec<Want>,
    goto: Option<GoTo>,
    tries: i64,
    finished: bool,
    pub bought: Vec<String>,
}

impl Cart {
    pub fn new(wants: Vec<Want>) -> Cart {
        Cart { wants, goto: None, tries: 0, finished: false, bought: Vec::new() }
    }

    fn shop_menu(&mut self, menu: &crate::world::Menu, money: i64, w: &crate::world::World, progress: &crate::data::perfection::Progress) -> Step {
        let stock = menu.raw["stock"].list();
        for entry in stock.iter() {
            let id = entry["id"].text();
            if self.bought.contains(&id) || entry["recipe"].flag() {
                continue;
            }
            let Some(want) = self.wants.iter().find(|w| w.id.as_deref().is_some_and(|w| crate::world::item::same(&id, w))) else { continue };
            let n = affordable(want, entry, money);
            // (room made first: a full pack refuses the purchase)
            if n > 0 {
                if let Some(way) = crate::tasks::make_way(w, progress, &id) {
                    return way;
                }
            }
            self.bought.push(id.clone());
            if n > 0 {
                crate::log_info!(LOG, "the cart has {} ({}): buying {n} at {} each", entry["name"].s(), id, entry["price"].int());
                return Step::act("buy", json!({"id": entry["id"], "count": n, "recipe": false}));
            }
            crate::log_info!(LOG, "the cart has {} ({}) at {} each: too dear ({} in the purse, {} allowed)", entry["name"].s(), id, entry["price"].int(), money, want.budget);
        }
        if self.bought.is_empty() {
            let names: Vec<String> = stock.iter().map(|e| e["name"].text()).collect();
            crate::log_info!(LOG, "nothing wanted on the cart today: {}", names.join(", "));
        }
        self.finished = true;
        Step::act("menu_close", json!({}))
    }
}

impl Task for Cart {
    fn name(&self) -> String {
        "look over the travelling cart".to_string()
    }

    fn place(&self) -> Option<String> {
        Some(CART_PLACE.to_string())
    }

    fn spot(&self) -> Option<Pos> {
        Some(CART_STAND)
    }

    fn deadline(&self) -> Option<i64> {
        Some(CART_SHUTS)
    }

    fn shut_today(&self, clock: &crate::world::Clock) -> bool {
        !CART_DAYS.contains(&clock.weekday())
    }

    fn on_menu(&mut self, ctx: &mut Ctx) -> Option<Step> {
        let menu = ctx.world.menu.as_ref()?;
        (menu.kind == "ShopMenu" && !self.finished).then(|| self.shop_menu(menu, ctx.world.player.money, ctx.world, ctx.progress))
    }

    fn step(&mut self, ctx: &mut Ctx) -> Step {
        if self.finished {
            return Step::Done;
        }
        if let Some(wait) = busy(ctx.world) {
            return wait;
        }
        let w = ctx.world;
        if w.clock.time >= CART_SHUTS {
            return Step::Fail("the cart has gone for the day".to_string());
        }
        if w.player.location == CART_PLACE && w.player.pos() == CART_STAND {
            self.tries += 1;
            if self.tries > PRESSES {
                return Step::Fail(format!("the cart did not open at {CART_TILE:?}"));
            }
            return interact(CART_TILE, None);
        }
        let goto = self.goto.get_or_insert_with(|| GoTo::tile(CART_PLACE, CART_STAND));
        match goto.step(ctx) {
            Step::Done => {
                self.goto = None;
                Step::Wait(0.0)
            }
            other => other,
        }
    }
}

/// Where it is noted that the statue in the Secret Woods has had its berry (the day).
pub const STATUE_FED: &str = "statue_fed";
/// The sweet gem berry and the stardrop, as things carried.
const BERRY: &str = "(O)417";
const STARDROP: &str = "(O)434";
/// Presses of the statue before it is given up for the day, and the looks between two.
const STATUE_PRESSES: i64 = 10;
const STATUE_PAUSE: i64 = 6;

/// The old statue in the Secret Woods: shown a sweet gem berry it takes the berry (its eyes light up a moment later);
/// pressed again, with a slot free in the pack, it hands over a stardrop. Two presses, a second apart at least: the
/// first errand made one, took the berry there, and went home without the stardrop.
pub struct Statue {
    goto: Option<GoTo>,
    at: Option<Pos>,
    presses: i64,
    pause: i64,
}

impl Statue {
    pub fn new() -> Statue {
        Statue { goto: None, at: None, presses: 0, pause: 0 }
    }
}

impl Default for Statue {
    fn default() -> Self {
        Statue::new()
    }
}

impl Task for Statue {
    fn stands_by(&self) -> bool {
        true
    }

    fn name(&self) -> String {
        "have the statue in the woods give its stardrop".to_string()
    }

    fn place(&self) -> Option<String> {
        Some("Woods".to_string())
    }

    fn step(&mut self, ctx: &mut Ctx) -> Step {
        if let Some(wait) = busy(ctx.world) {
            return wait;
        }
        if ctx.world.count(STARDROP) > 0 || ctx.progress.stardrop("CF_Statue") {
            crate::log_info!(LOG, "the statue in the woods has given its stardrop (after {} presses)", self.presses);
            ctx.mem.forget(STATUE_FED);
            return Step::Done;
        }
        if self.pause > 0 {
            self.pause -= 1;
            return Step::Wait(0.3);
        }
        let at = match self.at {
            Some(at) => at,
            None => match ctx.grid("Woods").ok().and_then(|g| g.spot("statue")) {
                Some(at) => {
                    self.at = Some(at);
                    at
                }
                None => return Step::Fail("the map of the Woods shows no statue".to_string()),
            },
        };
        let w = ctx.world;
        if w.player.location == "Woods" && distance(w.player.pos(), at) <= 1 {
            if self.presses >= STATUE_PRESSES {
                return Step::Fail(format!("the statue at {at:?} gave nothing in {} presses ({} slots free)", self.presses, w.free_slots()));
            }
            // (the berry held up while there is one; once it is taken the note says so, for a day begun without it)
            let berry = w.slot_of(BERRY);
            if berry.is_none() && self.presses > 0 && ctx.mem.recall(STATUE_FED).is_null() {
                ctx.mem.note(STATUE_FED, json!(ctx.world.clock.days_played));
            }
            self.presses += 1;
            self.pause = STATUE_PAUSE;
            return interact(at, berry);
        }
        let goto = self.goto.get_or_insert_with(|| GoTo::next_to("Woods", at));
        match goto.step(ctx) {
            Step::Done => {
                self.goto = None;
                Step::Wait(0.0)
            }
            other => other,
        }
    }
}

/// Hoe swings at bare ground that turn nothing up before a place is left, and the most in all.
const DIG_TRIES: i64 = 3;
const DIG_MOST: i64 = 150;
/// The share of strength below which the digging stops.
const DIG_RESERVE: f64 = 0.25;

/// Digging for what lies under a place's bare ground (in winter a snow yam or a winter root comes up under one hoed
/// tile in twelve anywhere off the farm): tile after tile hoed, the nearest first, and what comes up picked up, until
/// `wanted` is carried, the hour is up, or the strength is.
pub struct Dig {
    place: String,
    wanted: String,
    until: i64,
    goto: Option<GoTo>,
    dug: HashSet<Pos>,
    swings: i64,
    target: Option<(Pos, i64)>,
    /// dug for as many as the morning gives, not for the first one (winter's packets of seed take a yam each)
    many: bool,
    /// the tile a walk was last sent beside: a walk that ended without getting there gives that tile up
    walked_to: Option<Pos>,
}

impl Dig {
    pub fn new(place: &str, wanted: &str, until: i64) -> Dig {
        Dig { place: place.to_string(), wanted: wanted.to_string(), until, goto: None, dug: HashSet::new(), swings: 0, target: None, many: false, walked_to: None }
    }

    /// For as many as come up before the hour, the swings or the strength run out.
    pub fn many(mut self) -> Dig {
        self.many = true;
        self
    }
}

impl Task for Dig {
    fn name(&self) -> String {
        format!("dig in {} for {}", self.place, self.wanted)
    }

    fn place(&self) -> Option<String> {
        Some(self.place.clone())
    }

    fn deadline(&self) -> Option<i64> {
        Some(self.until)
    }

    fn achieved(&self) -> Option<i64> {
        Some(self.swings)
    }

    fn step(&mut self, ctx: &mut Ctx) -> Step {
        if let Some(wait) = busy(ctx.world) {
            return wait;
        }
        let w = ctx.world;
        if !self.many && w.count(&self.wanted) > 0 {
            crate::log_info!(LOG, "dug up a {} in {} after {} swings of the hoe", self.wanted, self.place, self.swings);
            return Step::Done;
        }
        if self.swings >= DIG_MOST || w.player.energy() < DIG_RESERVE {
            crate::log_info!(LOG, "{} of {} carried after {} swings of the hoe in {} (energy {:.0}%)", w.count(&self.wanted), self.wanted, self.swings, self.place, w.player.energy() * 100.0);
            return Step::Done;
        }
        let Some(hoe) = w.slot_of("(T)Hoe").or_else(|| w.tool(crate::world::Tool::Hoe).map(|t| t.slot)) else { return Step::Fail("no hoe carried".to_string()) };
        if let Some(goto) = self.goto.as_mut() {
            match goto.step(ctx) {
                Step::Done => self.goto = None,
                // (no way to the place at all: a festival had taken the Forest over, the walk failed at once and was
                // begun again at every look, and the farmer stood on the farm from ten to noon)
                Step::Fail(why) if ctx.world.player.location != self.place => return Step::Fail(why),
                Step::Fail(_) => {
                    if let Some((at, _)) = self.target.take() {
                        self.dug.insert(at);
                    }
                    self.goto = None;
                    return Step::Wait(0.0);
                }
                other => return other,
            }
        }
        if w.player.location != self.place {
            self.goto = Some(GoTo::location(&self.place));
            return Step::Wait(0.0);
        }
        // what the hoe turned up lies on the ground: picked up first
        if let Some(found) = w.here.objects.iter().find(|o| o.kind == "forage" && distance(w.player.pos(), (o.x, o.y)) <= 6 && !self.dug.contains(&(o.x, o.y))) {
            let at = (found.x, found.y);
            if distance(w.player.pos(), at) <= 1 {
                self.dug.insert(at);
                return interact(at, None);
            }
            self.goto = Some(GoTo::next_to(&self.place, at));
            return Step::Wait(0.0);
        }
        let grid = match ctx.here() {
            Ok(g) => g,
            Err(e) => return Step::Fail(e.0),
        };
        // the tile in hand: hoed until it is tilled (or will not be)
        if let Some((at, tries)) = self.target {
            let done = !matches!(grid.at(at.0, at.1), crate::world::map::Tile::Soil | crate::world::map::Tile::Floor) || tries >= DIG_TRIES;
            if done {
                self.dug.insert(at);
                self.target = None;
            } else if distance(w.player.pos(), at) <= 1 && w.player.pos() != at {
                self.target = Some((at, tries + 1));
                self.swings += 1;
                return crate::tasks::use_tool(hoe, at);
            } else if w.player.pos() == at || self.walked_to == Some(at) {
                // (standing on it, or a walk beside it already ended short: another tile. The farmer stood frozen at
                // the forest's (89, 19) on four winter mornings, each walk there "done" at once)
                self.dug.insert(at);
                self.target = None;
                self.walked_to = None;
                return Step::Wait(0.0);
            } else {
                self.walked_to = Some(at);
                self.goto = Some(GoTo::next_to(&self.place, at));
                return Step::Wait(0.0);
            }
        }
        // the nearest bare, diggable tile not tried yet
        let pos = w.player.pos();
        let mut best: Option<(i64, Pos)> = None;
        for y in 0..grid.h {
            for x in 0..grid.w {
                if grid.diggable(x, y) && grid.at(x, y) == crate::world::map::Tile::Soil && !self.dug.contains(&(x, y)) {
                    let d = (x - pos.0).abs() + (y - pos.1).abs();
                    if d > 0 && best.is_none_or(|(b, _)| d < b) {
                        best = Some((d, (x, y)));
                    }
                }
            }
        }
        match best {
            Some((_, at)) => {
                self.target = Some((at, 0));
                Step::Wait(0.0)
            }
            None => {
                crate::log_info!(LOG, "no bare ground left to dig in {} ({} swings)", self.place, self.swings);
                Step::Done
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_cart_comes_on_fridays_and_sundays() {
        let cart = Cart::new(Vec::new());
        let on = |day: i64| crate::world::Clock { day, ..Default::default() };
        assert!(cart.shut_today(&on(4)));
        assert!(!cart.shut_today(&on(5)));
        assert!(cart.shut_today(&on(6)));
        assert!(!cart.shut_today(&on(7)));
        assert!(!cart.shut_today(&on(26)));
    }

    #[test]
    fn a_press_is_done_at_its_tile() {
        let press = Press::new("mend the bridge on the beach", "Beach", (58, 13), "Yes").costing(0).until(2200);
        assert_eq!(press.place().as_deref(), Some("Beach"));
        assert_eq!(press.spot(), Some((58, 13)));
        assert_eq!(press.deadline(), Some(2200));
    }
}
