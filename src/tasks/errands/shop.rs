//! Buying from a shop: walk to its counter, use it (answering the shopkeeper's question when there is one), buy what is
//! wanted and affordable from the stock the shop shows, and close the shop.

use serde_json::json;

use crate::data::calendar::{self, Shop};
use crate::tasks::{busy, interact, Ctx, GoTo, Step, Task};
use crate::world::map::distance;
use crate::world::{Grid, Menu, Pos};

/// One thing to buy: by id or by name, how many, and the most to spend on it.
#[derive(Clone, Debug, PartialEq)]
pub struct Want {
    /// the item id wanted, when it is asked for by id
    pub id: Option<String>,
    /// the item name wanted, when it is asked for by name
    pub name: Option<String>,
    /// how many to buy
    pub count: i64,
    /// the most to spend on it, in gold
    pub budget: i64,
}

impl Want {
    /// A thing asked for by item id.
    pub fn id(id: &str, count: i64, budget: i64) -> Want {
        Want { id: Some(id.to_string()), name: None, count, budget }
    }

    /// A thing asked for by name.
    pub fn named(name: &str, count: i64, budget: i64) -> Want {
        Want { id: None, name: Some(name.to_string()), count, budget }
    }

    /// Every recipe in stock the player does not know yet, within `budget`.
    pub fn recipes(budget: i64) -> Want {
        Want { id: None, name: Some(RECIPES.to_string()), count: 99, budget }
    }

    /// Does this entry of the shop's stock answer the want?
    fn matches(&self, entry: &crate::world::StockEntry) -> bool {
        match (&self.id, &self.name) {
            (Some(id), _) => crate::world::item::same(entry.id.as_str(), id),
            (None, Some(name)) => entry.name.as_str().eq_ignore_ascii_case(name) || entry.display.as_str().eq_ignore_ascii_case(name),
            _ => false,
        }
    }
}

/// The name a [`Want`] uses for "every unknown recipe".
pub const RECIPES: &str = "*recipes*";

/// How many of a stock entry to buy: no more than wanted, in stock, within the budget and the money.
pub fn affordable(want: &Want, entry: &crate::world::StockEntry, money: i64) -> i64 {
    // (a thing traded for things, not gold (Mrs. Raccoon's journal, for 999 fiber), costs nothing of the budget: with
    // a budget of nothing it was "refused" at her counter, and "Well-read" waited on it)
    if entry.price <= 0 {
        return want.count.min(entry.stock).max(0);
    }
    let price = entry.price;
    let stock = entry.stock;
    want.count.min(stock).min(want.budget / price).min(money / price).max(0)
}

/// Where a customer stands: below the counter (the shopkeeper is behind it), when there is floor there.
pub fn counter_front(grid: &Grid, counter: Pos) -> Option<Pos> {
    let below = (counter.0, counter.1 + 1);
    grid.passable(below.0, below.1).then_some(below)
}

/// Is the farmer standing at the counter: on its front tile, or next to it when there is no front?
fn at_counter(pos: Pos, counter: Pos, front: Option<Pos>) -> bool {
    match front {
        Some(f) => pos == f,
        None => distance(pos, counter) <= 1,
    }
}

/// The walk to the counter: to its front tile when there is one, else next to it.
fn walk_to_counter(location: &str, counter: Pos, front: Option<Pos>) -> GoTo {
    match front {
        Some(f) => GoTo::tile(location, f),
        None => GoTo::next_to(location, counter),
    }
}

/// Tries at a counter that opens no shop, and the game's frames between them (about half an hour of the game in all).
const COUNTER_TRIES: i64 = 12;
/// Who stands behind a shop's counter.
const BEHIND: [(&str, &str); 6] = [("SeedShop", "Pierre"), ("FishShop", "Willy"), ("Blacksmith", "Clint"), ("AnimalShop", "Marnie"), ("ScienceHouse", "Robin"), ("Saloon", "Gus")];
/// The game's ticks between two tries at a counter.
const COUNTER_TICKS: i64 = 90;

/// Shops kept from no counter: (shop, the villager spoken to).
const KEEPERS: [(&str, &str); 3] = [("ShadowShop", "Krobus"), ("Dwarf", "Dwarf"), ("Raccoon", "MrsRaccoon")];

/// A visit to a shop to buy what is wanted.
pub struct Shopping {
    /// the shop to buy from
    pub shop: &'static Shop,
    /// what is still to buy
    pub wants: Vec<Want>,
    /// the walk to the counter, while it lasts
    goto: Option<GoTo>,
    /// tries made at the counter
    tries: i64,
    /// the game's frame at the last try
    tried_at: i64,
    /// the shop has been closed after the buying
    finished: bool,
    /// what was bought: item id and count
    pub bought: Vec<(String, i64)>,
}

impl Shopping {
    /// Buy these wants at the shop `shop_id`; none when the shop is unknown.
    pub fn new(shop_id: &str, wants: Vec<Want>) -> Option<Shopping> {
        Some(Shopping { shop: calendar::shop(shop_id)?, wants, goto: None, tries: 0, tried_at: 0, finished: false, bought: Vec::new() })
    }

    /// The tile of the counter, or of the keeper standing in place of one.
    fn counter(&self, ctx: &mut Ctx) -> Option<Pos> {
        let grid = ctx.grid(self.shop.location).ok()?;
        let pos = ctx.world.player.pos();
        let at = grid.actions.iter().filter(|(_, _, a)| self.shop.is_counter(a)).map(|(x, y, _)| (*x, *y)).min_by_key(|p| distance(pos, *p));
        // (a shop with no counter is its keeper: Krobus in the sewer sells from where he stands)
        let keeper = KEEPERS.iter().find(|(shop, _)| *shop == self.shop.id).map(|(_, k)| *k);
        // (a keeper who is no villager, Mrs. Raccoon, is looked for among those standing here)
        let near = |name: &str| (ctx.world.player.location == self.shop.location).then(|| ctx.world.here.npcs.iter().find(|n| n.name == name).map(|n| (n.x, n.y))).flatten();
        at.or_else(|| keeper.and_then(|k| ctx.npc_at(k).ok().flatten().filter(|(place, _)| place == self.shop.location).map(|(_, at)| at).or_else(|| near(k))))
    }

    #[cfg(test)]
    fn shop_menu(&mut self, menu: &Menu, money: i64) -> Step {
        self.shop_menu_in(menu, money, None)
    }

    /// The menu's next step; with the farmer's world and progress, room is made in a full pack before a purchase.
    fn shop_menu_in(&mut self, menu: &Menu, money: i64, here: Option<(&crate::world::World, &crate::data::GameData, &crate::data::perfection::Progress)>) -> Step {
        // unknown recipes first, one at a time (each buy changes the stock)
        if let Some(i) = self.wants.iter().position(|w| w.name.as_deref() == Some(RECIPES)) {
            let budget = self.wants[i].budget;
            let spent: i64 = self.bought.iter().filter_map(|(id, _)| menu.stock.iter().find(|e| e.id.as_str() == id).map(|e| e.price)).sum();
            let next = menu.stock.iter().filter(|e| e.recipe && !e.known && !self.bought.iter().any(|(id, _)| id == e.id.as_str())).find(|e| e.price <= money.min(budget - spent));
            match next {
                Some(e) => {
                    self.bought.push((e.id.clone(), 1));
                    return Step::act("buy", json!({"id": e.id, "count": 1, "recipe": true}));
                }
                None => {
                    self.wants.remove(i);
                }
            }
        }
        while let Some(want) = self.wants.first().cloned() {
            let entry = menu.stock.iter().find(|e| want.matches(e)).cloned();
            self.wants.remove(0);
            let what = want.name.clone().or(want.id.clone()).unwrap_or_default();
            // (a want the shop cannot meet is said out loud: it would come back every day unseen)
            let Some(entry) = entry else {
                crate::log_info!(crate::logging::Logger::new("sdvbot"), "refused: {} sells no {what}", self.shop.id);
                continue;
            };
            let n = affordable(&want, &entry, money);
            if n > 0 {
                // (room made first: a full pack refuses the purchase; the want is asked again on the next look)
                if let Some(way) = here.and_then(|(w, d, p)| crate::tasks::make_way(w, d, p, entry.id.as_str())) {
                    self.wants.insert(0, want);
                    return way;
                }
                crate::log_info!(crate::logging::Logger::new("sdvbot"), "buying {n} {what} at {} ({} each)", self.shop.id, entry.price);
                self.bought.push((entry.id.clone(), n));
                return Step::act("buy", json!({"id": entry.id, "count": n}));
            }
            crate::log_info!(crate::logging::Logger::new("sdvbot"), "refused: {what} at {} costs {} each, budget {} for {}, money {money}", self.shop.id, entry.price, want.budget, want.count);
        }
        self.finished = true;
        Step::act("menu_close", json!({}))
    }
}

impl Task for Shopping {
    fn place(&self) -> Option<String> {
        Some(self.shop.location.to_string())
    }

    fn shut_today(&self, clock: &crate::world::Clock) -> bool {
        !self.shop.opens_today(clock)
    }

    fn name(&self) -> String {
        let what: Vec<String> = self.wants.iter().map(|w| format!("{} x{}", w.name.clone().or(w.id.clone()).unwrap_or_default(), w.count)).collect();
        format!("shop at {} ({})", self.shop.id, what.join(", "))
    }

    fn deadline(&self) -> Option<i64> {
        Some(self.shop.close)
    }

    fn not_before(&self) -> Option<i64> {
        Some(self.shop.open)
    }

    fn on_menu(&mut self, ctx: &mut Ctx) -> Option<Step> {
        let menu = ctx.world.menu.as_ref()?;
        match menu.kind.as_str() {
            "ShopMenu" if !self.finished => Some(self.shop_menu_in(menu, ctx.world.player.money, Some((ctx.world, ctx.data, ctx.progress)))),
            "DialogueBox" if !menu.responses.is_empty() && !self.shop.answer.is_empty() && !self.finished => {
                let key = menu.responses.iter().find(|r| r.key.starts_with(self.shop.answer)).map(|r| r.key.clone())?;
                Some(Step::act("answer", json!({ "key": key })))
            }
            other if !self.finished && self.tries > 0 => {
                crate::log_info!(crate::logging::Logger::new("sdvbot"), "at {}: a {other} came up, not the shop", self.shop.id);
                None
            }
            _ => None,
        }
    }

    fn step(&mut self, ctx: &mut Ctx) -> Step {
        if self.finished || self.wants.is_empty() {
            return Step::Done;
        }
        if let Some(wait) = busy(ctx.world) {
            return wait;
        }
        // (the Adventurer's Guild lets in only its members: from the quest after the first ten slimes. Before it, its
        // door "stays shut" whatever the hour, and a sword's errand knocked at it two afternoons running)
        if self.shop.id == "AdventureShop" && !ctx.progress.has("guildMember") && !ctx.progress.quests.open().any(|q| q.id == "16") {
            crate::log_info!(crate::logging::Logger::new("sdvbot"), "\"{}\": the Guild lets in only its members (ten slimes first): not walked to", self.name());
            return Step::Done;
        }
        // (the purse first: a shop not yet open was waited for at its door, twenty minutes, and only then found to
        // ask for more gold than was carried)
        let least = self.wants.iter().filter(|x| x.count > 0).map(|x| x.budget / x.count).min().unwrap_or(0);
        if ctx.world.player.location != self.shop.location && least > ctx.world.player.money {
            crate::log_info!(crate::logging::Logger::new("sdvbot"), "\"{}\" takes {least} gold and {} are left: not walked to", self.name(), ctx.world.player.money);
            return Step::Done;
        }
        if !self.shop.open_at(&ctx.world.clock) {
            // not open yet today: wait for it at its door
            let opens_later = ctx.world.clock.time < self.shop.open && self.shop.open_at(&crate::world::Clock { time: self.shop.open, ..ctx.world.clock.clone() });
            return if opens_later { crate::tasks::wait_at_door(ctx, &mut self.goto, self.shop.location) } else { Step::Fail(format!("{} is closed", self.shop.id)) };
        }
        if ctx.mem.given_up(&format!("shop:{}", self.shop.id)) {
            return Step::Fail(format!("{} did not open today", self.shop.id));
        }
        let w = ctx.world;
        // (planned in the morning with a full purse: by the time its turn comes the gold may be gone. The Iridium
        // Rod, 7,500 gold, was walked to Willy's for with 3,152 left after the day's pickaxe)
        let least = self.wants.iter().filter(|x| x.count > 0).map(|x| x.budget / x.count).min().unwrap_or(0);
        if w.player.location != self.shop.location && least > w.player.money {
            crate::log_info!(crate::logging::Logger::new("sdvbot"), "\"{}\" takes {least} gold and {} are left: not walked to", self.name(), w.player.money);
            return Step::Done;
        }
        if w.player.location == self.shop.location {
            let Some(counter) = self.counter(ctx) else { return Step::Fail(format!("no counter found in {}", self.shop.location)) };
            let front = match ctx.here() {
                Ok(g) => counter_front(&g, counter),
                Err(e) => return Step::Fail(e.0),
            };
            if at_counter(w.player.pos(), counter, front) {
                // (the shopkeeper may be a few minutes late to the counter: Willy walks in from his pier at nine, and
                // three tries in the first second of the hour gave the errand up after a two hours' wait at his door)
                if self.tries > 0 && w.tick - self.tried_at < COUNTER_TICKS {
                    return Step::Wait(0.3);
                }
                self.tried_at = w.tick;
                self.tries += 1;
                // (where the keeper really is says whether to wait: one still on the way through the shop is waited
                // for, three times as long; one gone elsewhere is not. Gus, ten minutes late to his counter at
                // noon, was given up as "away" four times in two weeks, each a walk to the Saloon for nothing)
                let keeper = BEHIND.iter().find(|(place, _)| *place == self.shop.location).and_then(|(_, who)| ctx.npc_at(who).ok().flatten().map(|(place, _)| (*who, place)));
                let patience = match &keeper {
                    Some((who, place)) if place != self.shop.location && self.tries > 2 => {
                        ctx.mem.failed(&format!("shop:{}", self.shop.id), 1);
                        return Step::Fail(format!("{} is closed: {who} is in {place}", self.shop.id));
                    }
                    Some(_) => COUNTER_TRIES * 3,
                    None => COUNTER_TRIES,
                };
                if self.tries > patience {
                    ctx.mem.failed(&format!("shop:{}", self.shop.id), 1);
                    return Step::Fail(format!("{} did not open (shopkeeper away?)", self.shop.id));
                }
                self.goto = None;
                return interact(counter, None);
            }
            let goto = self.goto.get_or_insert_with(|| walk_to_counter(self.shop.location, counter, front));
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

/// Eat what is carried of one dish until the farmer's strength is back (or the dish is gone): the meal bought at the
/// Saloon when the day's energy is spent.
pub struct Feast {
    /// the id of the dish
    pub id: String,
    /// energy one helping gives (no more is eaten once less than that is missing)
    pub gives: f64,
    /// helpings eaten so far
    pub eaten: i64,
}

impl Feast {
    /// Eat the dish `id`, each helping giving `gives` energy.
    pub fn new(id: &str, gives: f64) -> Feast {
        Feast { id: id.to_string(), gives, eaten: 0 }
    }
}

impl Task for Feast {
    fn stands_by(&self) -> bool {
        true
    }

    fn name(&self) -> String {
        "eat a meal".to_string()
    }

    fn achieved(&self) -> Option<i64> {
        Some(self.eaten)
    }

    fn step(&mut self, ctx: &mut Ctx) -> Step {
        let p = &ctx.world.player;
        if p.eating || p.using_tool || !p.can_move {
            return Step::Wait(0.2);
        }
        let Some(dish) = ctx.world.items().find(|i| i.is(&self.id)) else { return Step::Done };
        if p.max_stamina - p.stamina < self.gives * 0.8 || self.eaten >= 12 {
            return Step::Done;
        }
        // (the first order takes the dish in hand, the second eats it)
        if p.slot == dish.slot {
            self.eaten += 1;
        }
        Step::act("eat", json!({"slot": dish.slot}))
    }
}

/// A counter service that is not a shop: answer its questions in order (Robin: "Upgrade" then "Yes" for the house).
pub struct Service {
    /// the shop whose counter gives the service
    pub shop: &'static Shop,
    /// the answers given to its questions, in order
    pub answers: Vec<String>,
    /// what the errand is called in the log
    label: String,
    /// the walk to the counter, while it lasts
    goto: Option<GoTo>,
    /// the counter has been used
    used: bool,
    /// the position in `answers` of the next one to give
    next_answer: usize,
    /// looks spent waiting for the next question to show
    waited: i64,
    /// what the service costs: not walked to with less in the purse
    price: i64,
}

impl Service {
    /// Use the counter of the shop `shop_id` and give these answers, called `label` in the log; none when the shop
    /// is unknown.
    pub fn new(shop_id: &str, label: &str, answers: &[&str]) -> Option<Service> {
        Some(Service {
            shop: calendar::shop(shop_id)?,
            answers: answers.iter().map(|a| a.to_string()).collect(),
            label: label.to_string(),
            goto: None,
            used: false,
            next_answer: 0,
            waited: 0,
            price: 0,
        })
    }

    /// The gold it takes. (Planned at dawn with gold for it, the house's upgrade was walked to at four with three
    /// hundred left: the morning's backpack had been bought on the way.)
    pub fn costing(mut self, price: i64) -> Service {
        self.price = price;
        self
    }
}

impl Task for Service {
    fn place(&self) -> Option<String> {
        Some(self.shop.location.to_string())
    }

    fn shut_today(&self, clock: &crate::world::Clock) -> bool {
        !self.shop.opens_today(clock)
    }

    fn name(&self) -> String {
        self.label.clone()
    }

    /// (a counter's service ends when its shop shuts, like its sales)
    fn deadline(&self) -> Option<i64> {
        Some(self.shop.close)
    }

    fn not_before(&self) -> Option<i64> {
        Some(self.shop.open)
    }

    fn on_menu(&mut self, ctx: &mut Ctx) -> Option<Step> {
        let menu = ctx.world.menu.as_ref()?;
        if menu.responses.is_empty() {
            return None;
        }
        let want = self.answers.get(self.next_answer)?;
        let key = menu.responses.iter().find(|r| r.key.starts_with(want.as_str()) || r.text.contains(want.as_str())).map(|r| r.key.clone())?;
        self.next_answer += 1;
        Some(Step::act("answer", json!({ "key": key })))
    }

    fn step(&mut self, ctx: &mut Ctx) -> Step {
        if let Some(wait) = busy(ctx.world) {
            return wait;
        }
        if self.used {
            // the next question can take a moment to show
            if self.next_answer < self.answers.len() && self.waited < 10 {
                self.waited += 1;
                return Step::Wait(0.1);
            }
            return Step::Done;
        }
        if ctx.world.player.money < self.price {
            crate::log_info!(crate::logging::Logger::new("sdvbot"), "{}: {}g is not the {}g it takes now, not walked to", self.label, ctx.world.player.money, self.price);
            return Step::Done;
        }
        if !self.shop.open_at(&ctx.world.clock) {
            let opens_later = ctx.world.clock.time < self.shop.open && self.shop.open_at(&crate::world::Clock { time: self.shop.open, ..ctx.world.clock.clone() });
            return if opens_later { crate::tasks::wait_at_door(ctx, &mut self.goto, self.shop.location) } else { Step::Fail(format!("{} is closed", self.shop.id)) };
        }
        let w = ctx.world;
        let grid = match ctx.grid(self.shop.location) {
            Ok(g) => g,
            Err(e) => return Step::Fail(e.0),
        };
        let counter = grid.actions.iter().filter(|(_, _, a)| self.shop.is_counter(a)).map(|(x, y, _)| (*x, *y)).min_by_key(|p| distance(w.player.pos(), *p));
        let Some(counter) = counter else { return Step::Fail(format!("no counter in {}", self.shop.location)) };
        let front = counter_front(&grid, counter);
        if w.player.location == self.shop.location && at_counter(w.player.pos(), counter, front) {
            self.used = true;
            return interact(counter, None);
        }
        let goto = self.goto.get_or_insert_with(|| walk_to_counter(self.shop.location, counter, front));
        match goto.step(ctx) {
            Step::Done => {
                self.goto = None;
                Step::Wait(0.0)
            }
            other => other,
        }
    }
}

/// Take back an upgraded tool: the action button at Clint's counter hands it over.
pub struct Collect {
    /// Clint's upgrade counter
    shop: &'static Shop,
    /// the walk to the counter, while it lasts
    goto: Option<GoTo>,
    /// times the counter has been used
    tries: i64,
}

impl Collect {
    /// Take back the upgraded tool, if Clint's counter can be found.
    pub fn new() -> Option<Collect> {
        Some(Collect { shop: calendar::shop("ClintUpgrade")?, goto: None, tries: 0 })
    }
}

impl Task for Collect {
    fn place(&self) -> Option<String> {
        Some("Blacksmith".to_string())
    }

    fn shut_today(&self, clock: &crate::world::Clock) -> bool {
        !self.shop.opens_today(clock)
    }

    fn name(&self) -> String {
        "collect the tool from Clint".to_string()
    }

    fn not_before(&self) -> Option<i64> {
        Some(self.shop.open)
    }

    fn deadline(&self) -> Option<i64> {
        Some(self.shop.close)
    }

    fn step(&mut self, ctx: &mut Ctx) -> Step {
        if let Some(wait) = busy(ctx.world) {
            return wait;
        }
        let w = ctx.world;
        if w.player.upgrading.is_none() {
            return Step::Done;
        }
        // the door is locked until Clint opens
        if w.clock.time < self.shop.open {
            return crate::tasks::wait_at_door(ctx, &mut self.goto, self.shop.location);
        }
        if self.tries > 4 {
            return Step::Fail("Clint did not hand the tool over".to_string());
        }
        if w.player.location == self.shop.location {
            let grid = match ctx.here() {
                Ok(g) => g,
                Err(e) => return Step::Fail(e.0),
            };
            let counter = grid.actions.iter().find(|(_, _, a)| self.shop.is_counter(a)).map(|(x, y, _)| (*x, *y));
            let Some(counter) = counter else { return Step::Fail("no counter at Clint's".to_string()) };
            let front = counter_front(&grid, counter);
            if at_counter(w.player.pos(), counter, front) {
                self.tries += 1;
                return interact(counter, None);
            }
            let goto = self.goto.get_or_insert_with(|| walk_to_counter(self.shop.location, counter, front));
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

#[cfg(test)]
mod tests {
    use super::*;
    use crate::world::World;

    #[test]
    fn buys_unknown_recipes() {
        let mut s = Shopping::new("Saloon", vec![Want::recipes(1000)]).unwrap();
        let w = World::parse(&json!({"menu": {"type": "ShopMenu", "stock": [
            {"id": "(O)195", "name": "Omelet Recipe", "price": 100, "recipe": true, "known": true},
            {"id": "(O)196", "name": "Salad Recipe", "price": 220, "recipe": true, "known": false},
            {"id": "(O)201", "name": "Pizza Recipe", "price": 900, "recipe": true, "known": false},
            {"id": "(O)346", "name": "Beer", "price": 400}
        ]}}));
        let menu = w.menu.as_ref().unwrap();
        assert_eq!(s.shop_menu(menu, 5000), Step::act("buy", json!({"id": "(O)196", "count": 1, "recipe": true})));
        // 220 spent: the pizza recipe no longer fits the budget
        assert_eq!(s.shop_menu(menu, 5000), Step::act("menu_close", json!({})));
    }

    #[test]
    fn buys_what_it_can_afford() {
        let stock = |v: serde_json::Value| crate::base::lenient::model::<crate::world::StockEntry>(&v);
        let entry = stock(json!({"id": "(O)472", "name": "Parsnip Seeds", "price": 20, "stock": 2147483647}));
        assert_eq!(affordable(&Want::id("472", 15, 1000), &entry, 500), 15);
        assert_eq!(affordable(&Want::id("472", 15, 100), &entry, 500), 5);
        assert_eq!(affordable(&Want::id("472", 15, 1000), &entry, 50), 2);
        let scarce = stock(json!({"id": "(O)499", "price": 1000, "stock": 1}));
        assert_eq!(affordable(&Want::id("499", 3, 99999), &scarce, 99999), 1);
        assert!(Want::named("copper pickaxe", 1, 1).matches(&stock(json!({"name": "Copper Pickaxe"}))));
        assert_eq!(affordable(&Want::id("499", 3, 99999), &stock(json!({"id": "(O)499", "price": 1000})), 99999), 3, "no stock said: no limit");
        // traded for things, not gold: the budget does not hold it back
        let traded = stock(json!({"id": "(O)Book_WildSeeds", "price": 0, "stock": 1}));
        assert_eq!(affordable(&Want::id("(O)Book_WildSeeds", 1, 0), &traded, 0), 1);
    }

    #[test]
    fn works_the_shop_menu() {
        let mut s = Shopping::new("SeedShop", vec![Want::id("472", 10, 1000), Want::id("999", 1, 10)]).unwrap();
        let w = World::parse(&json!({"menu": {"type": "ShopMenu", "stock": [{"id": "(O)472", "price": 20, "stock": 99}]}}));
        let menu = w.menu.as_ref().unwrap();
        assert_eq!(s.shop_menu(menu, 100), Step::act("buy", json!({"id": "(O)472", "count": 5})));
        assert_eq!(s.shop_menu(menu, 100), Step::act("menu_close", json!({})));
        assert!(s.finished);
        assert_eq!(s.bought, vec![("(O)472".to_string(), 5)]);
    }
}
