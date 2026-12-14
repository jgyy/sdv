//! The almanac: what is known of the valley's far places and is in none of the data files the bridge exports. It is
//! written down from the Stardew Valley Wiki's pages (game 1.6): the Calico Desert with the Oasis, the casino, the
//! Desert Trader and the Skull Cavern ([`desert`]); Ginger Island with its field office, the Island Trader and Mr.
//! Qi's Walnut Room ([`island`]); and the Volcano Dungeon ([`volcano`]).
//!
//! | Kind | What it holds |
//! |---|---|
//! | [`Seller`] | a counter: where it is, its hours, the days it is shut, and its [`Offer`]s (for gold, Qi coins, Qi gems or in barter, some on certain days only) |
//! | [`Foe`] | a monster: its health and the harm it does |
//! | [`Find`] | a thing found (dug up, in a chest, in a crate): how many and how often |
//! | [`Fact`] | a rule in a sentence, under a heading |
//! | [`Dish`] | a dish or drink whose buffs help in a place |
//! | [`Order`] | a special order: its days and its Qi gems |
//!
//! `sdvbot almanac` prints it; the planner asks it what a thing costs and where ([`sold`], [`gold_price`]).

pub mod desert;
pub mod island;
pub mod volcano;

use crate::world::{Clock, Season};

/// What a thing costs.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Price {
    /// gold
    Gold(i64),
    /// Qi coins (the casino's: ten gold a coin, never changed back)
    Coins(i64),
    /// Qi gems (Mr. Qi's Walnut Room)
    Gems(i64),
    /// so many of another thing (its name and qualified id), in barter
    Barter(&'static str, &'static str, i64),
}

impl Price {
    /// The price in gold, for what is sold for gold or for Qi coins (ten gold a coin).
    pub fn gold(&self) -> Option<i64> {
        match self {
            Price::Gold(g) => Some(*g),
            Price::Coins(c) => Some(c * desert::COIN_GOLD),
            _ => None,
        }
    }
}

impl std::fmt::Display for Price {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Price::Gold(g) => write!(f, "{g}g"),
            Price::Coins(c) => write!(f, "{c} Qi coins"),
            Price::Gems(g) => write!(f, "{g} Qi gems"),
            Price::Barter(name, _, n) => write!(f, "{n} {name}"),
        }
    }
}

/// The days a thing is offered.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum When {
    /// every day
    Always,
    /// one day of the week (1 Monday .. 7 Sunday)
    Weekday(i64),
    /// the even days of the season
    Even,
    /// the odd days of the season
    Odd,
    /// the season's last day
    SeasonEnd,
}

impl When {
    /// Is it offered on this day?
    pub fn on(&self, clock: &Clock) -> bool {
        match self {
            When::Always => true,
            When::Weekday(d) => clock.weekday() == *d,
            When::Even => clock.day % 2 == 0,
            When::Odd => clock.day % 2 == 1,
            When::SeasonEnd => clock.day == 28,
        }
    }
}

impl std::fmt::Display for When {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        /// The weekdays' names, Monday first.
        const DAYS: [&str; 7] = ["Mondays", "Tuesdays", "Wednesdays", "Thursdays", "Fridays", "Saturdays", "Sundays"];
        match self {
            When::Always => Ok(()),
            When::Weekday(d) => write!(f, "{}", DAYS.get((*d as usize).wrapping_sub(1)).copied().unwrap_or("some days")),
            When::Even => write!(f, "even days"),
            When::Odd => write!(f, "odd days"),
            When::SeasonEnd => write!(f, "the season's last day"),
        }
    }
}

/// One thing a seller offers.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Offer {
    /// what it is called
    pub name: &'static str,
    /// its qualified id ("" for what the bot has no id of: furniture, clothes, recipes)
    pub id: &'static str,
    /// how many one purchase gives
    pub count: i64,
    /// what one purchase costs
    pub price: Price,
    /// the days it is offered
    pub when: When,
    /// purchases to be had of it in a day (0: as many as wanted)
    pub stock: i64,
    /// what else there is to say of it
    pub note: &'static str,
}

impl Offer {
    /// An offer made every day, without limit.
    pub const fn new(name: &'static str, id: &'static str, price: Price) -> Offer {
        Offer { name, id, count: 1, price, when: When::Always, stock: 0, note: "" }
    }

    /// The offer for gold.
    pub const fn gold(name: &'static str, id: &'static str, gold: i64) -> Offer {
        Offer::new(name, id, Price::Gold(gold))
    }

    /// The offer in barter: `n` of the thing called `pay` (qualified id `pay_id`) for it.
    pub const fn barter(name: &'static str, id: &'static str, pay: &'static str, pay_id: &'static str, n: i64) -> Offer {
        Offer::new(name, id, Price::Barter(pay, pay_id, n))
    }

    /// The same, on certain days only.
    pub const fn on(mut self, when: When) -> Offer {
        self.when = when;
        self
    }

    /// The same, giving `count` a purchase.
    pub const fn times(mut self, count: i64) -> Offer {
        self.count = count;
        self
    }

    /// The same, with `stock` purchases to be had in a day.
    pub const fn limited(mut self, stock: i64) -> Offer {
        self.stock = stock;
        self
    }

    /// The same, with a note.
    pub const fn noted(mut self, note: &'static str) -> Offer {
        self.note = note;
        self
    }

    /// The offer in a line.
    pub fn line(&self) -> String {
        let mut line = if self.count > 1 { format!("{} x{}: {}", self.name, self.count, self.price) } else { format!("{}: {}", self.name, self.price) };
        if self.when != When::Always {
            line.push_str(&format!(", {}", self.when));
        }
        if self.stock > 0 {
            line.push_str(&format!(", {} a day", self.stock));
        }
        if !self.note.is_empty() {
            line.push_str(&format!(" ({})", self.note));
        }
        line
    }
}

/// A counter where things are sold or bartered.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Seller {
    /// what it is called
    pub name: &'static str,
    /// the location it is in
    pub location: &'static str,
    /// the hhmm time it opens
    pub open: i64,
    /// the hhmm time it shuts
    pub close: i64,
    /// days of the year it is shut: (season, first day, last day)
    pub shut: &'static [(Season, i64, i64)],
    /// what else there is to say of it (how it is reached, what opens it)
    pub note: &'static str,
    /// what it offers
    pub offers: &'static [Offer],
}

impl Seller {
    /// Does it open at all on this day?
    pub fn opens_on(&self, clock: &Clock) -> bool {
        !self.shut.iter().any(|(season, from, to)| *season == clock.season && (*from..=*to).contains(&clock.day))
    }

    /// Is it open at this time of this day?
    pub fn open_at(&self, clock: &Clock) -> bool {
        self.opens_on(clock) && clock.time >= self.open && clock.time < self.close
    }

    /// What it offers on this day (nothing on a day it is shut).
    pub fn today<'a>(&'a self, clock: &'a Clock) -> impl Iterator<Item = &'a Offer> + 'a {
        self.offers.iter().filter(move |o| self.opens_on(clock) && o.when.on(clock))
    }

    /// Its offer of a thing, by qualified id.
    #[cfg(test)]
    pub fn offer(&self, id: &str) -> Option<&Offer> {
        self.offers.iter().find(|o| !o.id.is_empty() && o.id == id)
    }
}

/// A monster of a far place.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Foe {
    /// what it is called
    pub name: &'static str,
    /// its health, least and most
    pub health: (i64, i64),
    /// the harm of one blow, least and most
    pub damage: (i64, i64),
    /// what else there is to say of it
    pub note: &'static str,
}

impl Foe {
    /// A monster of one strength.
    pub const fn new(name: &'static str, health: i64, damage: i64, note: &'static str) -> Foe {
        Foe { name, health: (health, health), damage: (damage, damage), note }
    }

    /// The monster in a line.
    pub fn line(&self) -> String {
        let range = |r: (i64, i64)| if r.0 == r.1 { r.0.to_string() } else { format!("{}-{}", r.0, r.1) };
        format!("{}: {} health, {} damage ({})", self.name, range(self.health), range(self.damage), self.note)
    }
}

/// A thing found: dug up, fished up, in a chest or in a crate.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Find {
    /// what it is called
    pub name: &'static str,
    /// its qualified id ("" for what the bot has no id of)
    pub id: &'static str,
    /// how many at once, least and most
    pub count: (i64, i64),
    /// the chance of it, of one
    pub chance: f64,
}

impl Find {
    /// A find of `count` at once.
    pub const fn new(name: &'static str, id: &'static str, count: i64, chance: f64) -> Find {
        Find { name, id, count: (count, count), chance }
    }

    /// A find of `least` to `most` at once.
    pub const fn some(name: &'static str, id: &'static str, least: i64, most: i64, chance: f64) -> Find {
        Find { name, id, count: (least, most), chance }
    }

    /// The find in a line.
    pub fn line(&self) -> String {
        let count = if self.count == (1, 1) {
            String::new()
        } else if self.count.0 == self.count.1 {
            format!(" x{}", self.count.0)
        } else {
            format!(" x{}-{}", self.count.0, self.count.1)
        };
        format!("{}{count}: {:.2}%", self.name, self.chance * 100.0)
    }
}

/// A table of finds, under its heading.
pub type Finds = (&'static str, &'static [Find]);

/// A rule of a place, in a sentence: (its heading, the sentence).
pub type Fact = (&'static str, &'static str);

/// A dish or drink worth taking to a place: (its name, its qualified id, its buffs).
pub type Dish = (&'static str, &'static str, &'static str);

/// A special order of a board: what is asked, in how many days, for how many Qi gems.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Order {
    /// what the order is called
    pub name: &'static str,
    /// the days it may take
    pub days: i64,
    /// the Qi gems it brings
    pub gems: i64,
    /// what is asked
    pub task: &'static str,
}

/// One of the almanac's pages: a place and everything known of it.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Page {
    /// the place's name
    pub name: &'static str,
    /// its rules
    pub facts: &'static [Fact],
    /// its counters
    pub sellers: &'static [&'static Seller],
    /// its monsters
    pub foes: &'static [Foe],
    /// what is found there, table by table
    pub finds: &'static [Finds],
    /// the dishes and drinks whose buffs help there
    pub dishes: &'static [Dish],
    /// the special orders of its board
    pub orders: &'static [Order],
}

/// Every page of the almanac.
pub const PAGES: [Page; 6] = [desert::DESERT, desert::SKULL_CAVERN, island::GINGER_ISLAND, island::FIELD_OFFICE, island::WALNUT_ROOM, volcano::VOLCANO];

/// Every counter of the almanac.
pub fn sellers() -> impl Iterator<Item = &'static Seller> {
    PAGES.iter().flat_map(|p| p.sellers.iter().copied())
}

/// A counter by its name.
#[cfg(test)]
pub fn seller(name: &str) -> Option<&'static Seller> {
    sellers().find(|s| s.name == name)
}

/// Every offer of a thing (by qualified id), with its counter.
pub fn sold(id: &str) -> Vec<(&'static Seller, &'static Offer)> {
    sellers().flat_map(|s| s.offers.iter().filter(|o| !o.id.is_empty() && o.id == id).map(move |o| (s, o))).collect()
}

/// The least gold one of a thing costs on this day at the almanac's counters, and where (Qi coins at ten gold each).
pub fn gold_price(id: &str, clock: &Clock) -> Option<(i64, &'static Seller)> {
    sold(id).into_iter().filter(|(s, o)| s.opens_on(clock) && o.when.on(clock)).filter_map(|(s, o)| Some((o.price.gold()? / o.count.max(1), s))).min_by_key(|(gold, _)| *gold)
}

/// A page as text: its rules, its counters (with `clock`, what each offers that day and whether it opens; without,
/// everything it ever offers), its monsters and its finds.
pub fn describe(page: &Page, clock: Option<&Clock>) -> Vec<String> {
    let mut out = vec![format!("== {} ==", page.name)];
    out.extend(page.facts.iter().map(|(heading, fact)| format!("  {heading}: {fact}")));
    for seller in page.sellers {
        let hours = if seller.open <= 600 && seller.close >= 2600 { "always open".to_string() } else { format!("{:04}-{:04}", seller.open, seller.close) };
        let today = match clock {
            Some(c) if !seller.opens_on(c) => ", shut today",
            Some(c) if seller.open_at(c) => ", open now",
            Some(_) => ", shut at this hour",
            None => "",
        };
        out.push(format!("  {} ({}, {hours}{today}): {}", seller.name, seller.location, seller.note));
        match clock {
            Some(c) => out.extend(seller.today(c).map(|o| format!("    {}", o.line()))),
            None => out.extend(seller.offers.iter().map(|o| format!("    {}", o.line()))),
        }
    }
    if !page.foes.is_empty() {
        out.push("  monsters:".to_string());
        out.extend(page.foes.iter().map(|f| format!("    {}", f.line())));
    }
    for (heading, finds) in page.finds {
        out.push(format!("  {heading}:"));
        out.extend(finds.iter().map(|f| format!("    {}", f.line())));
    }
    if !page.orders.is_empty() {
        out.push("  special orders:".to_string());
        out.extend(page.orders.iter().map(|o| format!("    {} ({} days, {} Qi gems): {}", o.name, o.days, o.gems, o.task)));
    }
    if !page.dishes.is_empty() {
        out.push("  dishes and drinks to take:".to_string());
        out.extend(page.dishes.iter().map(|(name, _, buffs)| format!("    {name}: {buffs}")));
    }
    out
}

/// Where a thing is sold, as text: every counter's offer of what is called `name` (any case, or its qualified id),
/// and with `clock` the least gold it costs that day.
pub fn sells(name: &str, clock: Option<&Clock>) -> Vec<String> {
    let wanted = name.to_lowercase();
    let mut ids: Vec<&'static str> = sellers().flat_map(|s| s.offers.iter()).filter(|o| !o.id.is_empty() && (o.name.to_lowercase() == wanted || o.id.to_lowercase() == wanted)).map(|o| o.id).collect();
    ids.sort_unstable();
    ids.dedup();
    let mut out = Vec::new();
    for id in ids {
        out.extend(sold(id).into_iter().map(|(s, o)| format!("{} ({}): {}", s.name, s.location, o.line())));
        if let Some((gold, s)) = clock.and_then(|c| gold_price(id, c)) {
            out.push(format!("  today {id} is cheapest at {}: {gold}g each", s.name));
        }
    }
    out
}

/// The pages whose name holds `place` (any case; every page for an empty one).
pub fn pages(place: &str) -> Vec<&'static Page> {
    let wanted = place.to_lowercase();
    PAGES.iter().filter(|p| p.name.to_lowercase().contains(&wanted)).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn day(season: Season, day: i64, time: i64) -> Clock {
        Clock { season, day, time, ..Clock::default() }
    }

    #[test]
    fn every_page_is_found_and_says_something() {
        assert_eq!(pages("").len(), PAGES.len());
        assert_eq!(pages("desert").len(), 1);
        assert_eq!(pages("island").len(), 2, "the island and its field office");
        for page in &PAGES {
            let lines = describe(page, None);
            assert!(lines.len() > 3, "{} is all but empty", page.name);
            assert!(page.facts.iter().all(|(h, f)| !h.is_empty() && f.ends_with('.')), "{}: a rule is a sentence", page.name);
        }
        let names: Vec<&str> = sellers().map(|s| s.name).collect();
        for name in ["Oasis", "Casino", "Desert Trader", "Island Trader", "Qi's Walnut Room", "Volcano Dwarf", "Beach Resort Bar"] {
            assert!(names.contains(&name), "{name} is missing of {names:?}");
            assert!(seller(name).is_some_and(|s| !s.offers.is_empty() && s.open < s.close));
        }
    }

    #[test]
    fn ids_are_qualified_and_chances_are_shares() {
        let qualified = |id: &str| id.is_empty() || ["(O)", "(BC)", "(B)", "(H)", "(W)", "(F)", "(T)"].iter().any(|k| id.starts_with(k) && id.len() > k.len());
        for s in sellers() {
            for o in s.offers {
                assert!(qualified(o.id), "{}: {} has the id {:?}", s.name, o.name, o.id);
                assert!(o.count >= 1 && o.stock >= 0);
                if let Price::Barter(name, id, n) = o.price {
                    assert!(!name.is_empty() && id.starts_with("(O)") && n >= 1, "{}: {} is paid for in {name:?} {id:?}", s.name, o.name);
                }
            }
        }
        for page in &PAGES {
            for (heading, finds) in page.finds {
                assert!(!finds.is_empty(), "{heading}");
                for f in *finds {
                    assert!(qualified(f.id) && f.chance > 0.0 && f.chance <= 1.0 && f.count.0 >= 1 && f.count.0 <= f.count.1, "{heading}: {f:?}");
                }
            }
            for foe in page.foes {
                assert!(foe.health.0 >= 1 && foe.health.0 <= foe.health.1 && foe.damage.0 <= foe.damage.1, "{foe:?}");
            }
        }
    }

    #[test]
    fn offers_by_the_day() {
        let oasis = seller("Oasis").unwrap();
        // spring 4 is a Thursday: Sandy's deluxe speed-gro at eighty gold, against Pierre's hundred and fifty
        let thursday = day(Season::Spring, 4, 1000);
        assert!(oasis.open_at(&thursday) && !oasis.open_at(&day(Season::Spring, 4, 800)));
        assert!(oasis.today(&thursday).any(|o| o.id == "(O)466" && o.price == Price::Gold(80)));
        assert!(!oasis.today(&day(Season::Spring, 5, 1000)).any(|o| o.id == "(O)466"));
        assert_eq!(gold_price("(O)466", &thursday).map(|(gold, s)| (gold, s.name)), Some((80, "Oasis")));
        assert_eq!(gold_price("(O)466", &day(Season::Spring, 5, 1000)), None);
        // the Desert Festival shuts her shop, the Night Market the trader's
        assert!(!oasis.opens_on(&day(Season::Spring, 16, 1000)) && oasis.today(&day(Season::Spring, 16, 1000)).next().is_none());
        let trader = seller("Desert Trader").unwrap();
        assert!(!trader.opens_on(&day(Season::Winter, 16, 1000)) && trader.opens_on(&day(Season::Winter, 18, 1000)));
        // a staircase for a jade on Sundays, the hats on even and odd days
        assert!(trader.today(&day(Season::Summer, 7, 1200)).any(|o| o.name == "Staircase" && o.price == Price::Barter("Jade", "(O)70", 1)));
        assert!(trader.today(&day(Season::Summer, 8, 1200)).any(|o| o.name == "Magic Turban") && !trader.today(&day(Season::Summer, 8, 1200)).any(|o| o.name == "Magic Cowboy Hat"));
        // the island trader's galaxy soul on the season's last day only
        let isle = seller("Island Trader").unwrap();
        assert!(isle.today(&day(Season::Fall, 28, 1200)).any(|o| o.id == "(O)896") && !isle.today(&day(Season::Fall, 27, 1200)).any(|o| o.id == "(O)896"));
    }

    #[test]
    fn where_a_thing_is_sold() {
        // a farm totem: a thousand Qi coins at the casino (ten thousand gold), five taro roots on the island
        let totems = sold("(O)688");
        assert_eq!(totems.len(), 2);
        assert_eq!(gold_price("(O)688", &day(Season::Spring, 1, 1000)).map(|(gold, s)| (gold, s.name)), Some((10_000, "Casino")));
        assert!(totems.iter().any(|(s, o)| s.name == "Island Trader" && o.price == Price::Barter("Taro Root", "(O)830", 5)));
        // pressure nozzles by the four for twenty gems
        let room = seller("Qi's Walnut Room").unwrap();
        let nozzle = room.offer("(O)915").unwrap();
        assert_eq!((nozzle.count, nozzle.price), (4, Price::Gems(20)));
        assert_eq!(nozzle.line(), "Pressure Nozzle x4: 20 Qi gems");
        assert_eq!(seller("Oasis").unwrap().offer("(O)88").unwrap().line(), "Coconut: 200g, Mondays, 10 a day");
    }

    #[test]
    fn a_thing_by_its_name() {
        let lines = sells("warp totem: farm", Some(&day(Season::Spring, 1, 1000)));
        assert_eq!(lines.len(), 3, "{lines:?}");
        assert!(lines[0].starts_with("Casino (Club): Warp Totem: Farm: 1000 Qi coins") && lines[2].contains("cheapest at Casino: 10000g"), "{lines:?}");
        assert!(sells("Parsnip", None).is_empty());
        assert_eq!(seller("Volcano Dwarf").map(|s| s.location), Some("VolcanoDungeon5"));
    }

    #[test]
    fn the_rest_of_the_bot_agrees_with_the_almanac() {
        use crate::plan::goals::isle;
        use crate::tasks::bus;
        assert_eq!(Price::Coins(10_000).gold(), Some(bus::CASINO_GOLD), "the casino's rarecrow");
        assert_eq!(seller("Casino").unwrap().offer(bus::CASINO_RARECROW).map(|o| o.price), Some(Price::Coins(10_000)));
        assert_eq!(island::BOAT_FARE, crate::tasks::isle::FARE);
        let beds: i64 = isle::MONEY_BEDS.iter().map(|(bed, _, _)| isle::bed_tiles(bed)).sum();
        assert!(beds <= island::west_tiles(), "the island's beds of ancient fruit are {beds} tiles: more than can be planted there");
        assert_eq!(seller("Oasis").unwrap().offer("(O)486").map(|o| o.price), Some(Price::Gold(400)), "Sandy's starfruit seed");
    }
}
