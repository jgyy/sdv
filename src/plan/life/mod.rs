//! Beyond Perfection: the farmer's household and the valley's last achievements. Each morning, from the bridge's
//! "extra" report (`Progress::extra`):
//! - the family: the pet petted and its bowl filled, the children talked to (`tasks::home::Family`);
//! - Joja's route: membership once the five areas it counts are done (or can be bought), its projects one a day,
//!   then the movie theater Morris sells and a walk into it ("Two Thumbs Up"). The Community Center's Bulletin Board
//!   is left undone for it (`data::bundles::HELD_AREAS`).

pub mod gear;
pub mod junimo;
pub mod notes;
pub mod romance;

use crate::base::JsonExt;
use crate::data::perfection::Progress;
use crate::tasks::home::joja::{JojaForm, COUNTER, STORE};
use crate::tasks::quest::Between;
use crate::tasks::town::Press;
use crate::tasks::{GoTo, Task};
use crate::world::World;

const LOG: crate::logging::Logger = crate::logging::Logger::new("sdvbot.life");

/// What Joja asks for membership, and the gold kept back beyond any purchase of Joja's.
pub const MEMBERSHIP: i64 = 5_000;
pub const JOJA_CUSHION: i64 = 30_000;
/// The theater Morris sells once the warehouse is open, and the purse it waits for.
pub const THEATER: i64 = 500_000;
pub const THEATER_PURSE: i64 = 520_000;
/// The movie ticket the box office sells (and its price), and the theater's door on the town's map.
const TICKET_ID: &str = "809";
const TICKET: i64 = 1_000;
const THEATER_DOOR: (i64, i64) = (52, 19);
/// The Lost and Found is emptied when it holds a tool or a thing the museum lacks, or this many things; with room
/// made for so many.
const LOST_MANY: usize = 6;
const LOST_ROOM: i64 = 8;
/// What is still spent while the theater's gold is put by: the boat's fare, a few seeds, a book.
pub const SAVING_ALLOWANCE: i64 = 30_000;

/// The gold put by for the movie theater ("Two Thumbs Up"): its whole purse once the warehouse is open and half of it
/// is together. Before half, what comes in still goes on what makes more. (The purse stood between thirteen and a
/// hundred and twenty thousand for a year and a half after the warehouse opened, spent as it came.)
pub fn theater_fund(progress: &Progress, purse: i64) -> i64 {
    let joja = &progress.extra["joja"];
    if joja["warehouse_event"].flag() && !joja["theater_bought"].flag() && purse * 2 >= THEATER_PURSE {
        THEATER_PURSE
    } else {
        0
    }
}

/// The gold that may be spent today: the purse less what is put by for the theater, but never less than an allowance
/// (or the purse itself, if smaller).
pub fn spendable(progress: &Progress, purse: i64) -> i64 {
    let fund = theater_fund(progress, purse);
    if fund == 0 {
        purse
    } else {
        (purse - fund).max(purse.min(SAVING_ALLOWANCE))
    }
}
/// Requests filled for "Good Neighbors" (eight babies: the ninth request's family).
pub const RACCOON_REQUESTS: i64 = 9;
/// Gold kept by when a machine's recipe is bought.
const RECIPE_CUSHION: i64 = 10_000;

/// The order projects are bought in: the greenhouse, the bus, the minecarts, the bridge, panning (form buttons).
const PROJECT_ORDER: [i64; 5] = [3, 0, 1, 2, 4];

/// The Joja-counted areas not yet done either way: (form button, price).
fn projects_left(joja: &serde_json::Value) -> Vec<(i64, i64)> {
    let areas = joja["areas"].list();
    let mut left: Vec<(i64, i64)> = areas.iter().filter(|a| !a["cc"].flag() && !a["joja"].flag()).map(|a| (a["button"].int(), a["price"].int())).collect();
    left.sort_by_key(|(b, _)| PROJECT_ORDER.iter().position(|o| o == b).unwrap_or(9));
    left
}

/// Is it time to join? When every area Joja counts is done the Community Center's way (membership alone then
/// finishes the route), or from the second year when the purse buys every project left with gold to spare.
pub fn join_now(joja: &serde_json::Value, year: i64, purse: i64) -> bool {
    if !joja["can_join"].flag() || joja["member"].flag() {
        return false;
    }
    let left = projects_left(joja);
    let cost: i64 = left.iter().map(|(_, p)| p).sum();
    left.is_empty() || year >= 2 && purse >= MEMBERSHIP + cost + JOJA_CUSHION
}

pub fn errands(w: &World, data: &crate::data::GameData, progress: &Progress, storage: Option<&crate::world::Storage>, mem: &mut crate::tasks::Memory, farm: Option<&crate::world::Grid>) -> Vec<Box<dyn Task>> {
    let mut out: Vec<Box<dyn Task>> = Vec::new();
    let extra = &progress.extra;
    if extra.is_null() {
        return out;
    }
    let all = w.with_stored(storage);
    // the Junimo huts that reap the field: raised one by one, and emptied
    out.extend(junimo::errands(w, &all, progress, mem, farm));
    // what the secret notes read tell of
    out.extend(notes::errands(&all, extra));
    // the raccoons: a request a week once they have moved in (nine filled: "Good Neighbors"); what is carried of it
    // goes in, the rest is kept for the next visit
    let r = &extra["raccoons"];
    let fed = r["fed"].int();
    // (only with something of it at hand: with nothing to give, the walk to the Forest was made every day)
    let wants: Vec<(String, i64)> = crate::tasks::home::raccoon::wants(extra).into_iter().map(|(id, n)| (crate::tasks::home::raccoon::resolve(&id, &all), n)).collect();
    let can_give = wants.iter().any(|(id, n)| if id.contains(':') { w.items().filter(|i| i.matches_want(id)).map(|i| i.stack).sum::<i64>() >= *n } else { all.count(id) >= *n });
    if progress.has("raccoonMovedIn") && fed < RACCOON_REQUESTS && (fed == 0 || r["days_since_fed"].int() >= 7) && can_give && w.clock.time < 1700 {
        let plain: Vec<(String, i64)> = wants.iter().filter(|(id, n)| !id.contains(':') && all.count(id) >= *n).cloned().collect();
        crate::log_info!(LOG, "the raccoons: {fed} requests filled, wanted now {:?}", crate::tasks::home::raccoon::wants(extra));
        out.push(Box::new(crate::tasks::Sequence {
            label: "answer the raccoons' request".to_string(),
            tasks: vec![Box::new(crate::tasks::upkeep::Fetch::optional(plain)), Box::new(crate::tasks::home::raccoon::Request::new())],
        }));
    }
    // their flavoured wants (a smoked fish of a bass, a jelly of an apple, dried mushrooms...): what it is made of goes
    // into its machine as soon as it is at hand, and the good stays in the pack until the request takes it
    if progress.has("raccoonMovedIn") && fed < RACCOON_REQUESTS && w.clock.time < 2000 {
        for (good, n) in crate::tasks::home::raccoon::wants(extra).into_iter().filter(|(id, _)| id.contains(':') && !id.starts_with(crate::tasks::home::raccoon::CATEGORY)) {
            let Some((kind, of)) = good.split_once(':') else { continue };
            let made = w.items().filter(|i| i.matches_want(&good)).map(|i| i.stack).sum::<i64>();
            let per = crate::tasks::home::raccoon::inputs_per(kind);
            if made >= n || all.count(of) < per {
                continue;
            }
            // (the fish smoker's coal, bought when none is stored: Clint sells it)
            if kind == "SmokedFish" && all.count("382") == 0 {
                out.extend(crate::tasks::shop::Shopping::new("Blacksmith", vec![crate::tasks::shop::Want::id("(O)382", 5, 1_000)]).map(|s| Box::new(s) as Box<dyn Task>));
                continue;
            }
            if let Some(make) = crate::tasks::home::raccoon::Make::new(kind, of) {
                let mut needs = vec![(of.to_string(), per)];
                // (the fish smoker burns a coal for each fish)
                if kind == "SmokedFish" {
                    needs.push(("382".to_string(), 1));
                }
                out.push(Box::new(crate::tasks::Sequence { label: make.name(), tasks: vec![Box::new(crate::tasks::upkeep::Fetch::optional(needs)), Box::new(make)] }));
            }
        }
    }
    // Mrs. Raccoon's shop, once two requests are filled: the Raccoon Journal ("Well-read") for 999 fiber
    if fed >= 2 && !progress.has("read:Book_WildSeeds") && all.count("Book_WildSeeds") == 0 && all.count("771") >= 999 {
        let shop = crate::tasks::shop::Shopping::new("Raccoon", vec![crate::tasks::shop::Want::id("(O)Book_WildSeeds", 1, 0)]);
        out.extend(shop.map(|s| Box::new(crate::tasks::Sequence { label: "buy the Raccoon Journal".to_string(), tasks: vec![Box::new(crate::tasks::upkeep::Fetch::new(vec![("771".to_string(), 999)])), Box::new(s)] }) as Box<dyn Task>));
    }
    // better rings, a hat, a trinket out of the chests (put on as soon as they are carried)
    if let Some(stored) = storage {
        let fetch = gear::to_fetch(w, &stored.items);
        if !fetch.is_empty() {
            crate::log_info!(LOG, "to put on: {:?}", fetch);
            out.push(Box::new(crate::tasks::Sequence { label: "put on the best rings and hat".to_string(), tasks: vec![Box::new(crate::tasks::upkeep::Fetch::new(fetch))] }));
        }
    }
    // the machine recipes Pierre and Willy sell (the dehydrator, the fish smoker): the crafting collection, the
    // shipping collection's dried and smoked goods and the raccoons' requests wait on them, and neither shop was ever
    // looked at for a recipe
    let known = |r: &str| progress.known_crafting.iter().any(|k| k == r);
    let money = w.player.money;
    for (recipe, shop, price, weekday) in [("Dehydrator", "SeedShop", 5_000, 2), ("Fish Smoker", "FishShop", 10_000, 4)] {
        if !known(recipe) && money >= price + RECIPE_CUSHION && w.clock.weekday() == weekday {
            out.extend(crate::tasks::shop::Shopping::new(shop, vec![crate::tasks::shop::Want::recipes(money - RECIPE_CUSHION)]).map(|s| Box::new(s) as Box<dyn Task>));
        }
    }
    // a tool thrown away comes back to the Lost and Found at the mayor's, and so do the things given to an order of
    // the board's that ran out unfilled: taken back at once (a hoe lay there a year while the farm went unplanted, and
    // a rare disc the museum lacked lay there among eighteen things)
    let lost = extra["lost_found"].list();
    let wanted = lost.iter().any(|i| i["tool"].flag() || progress.museum.is_missing(crate::world::item::bare(i["id"].s())));
    if wanted || lost.len() >= LOST_MANY {
        let tidy = Box::new(crate::tasks::upkeep::Tidy::with_room(crate::plan::keep::Keep::build(w, data, progress, storage.is_some()), LOST_ROOM));
        let fetch = crate::tasks::Sequence { label: "take back what lies in the Lost and Found".to_string(), tasks: vec![tidy, Box::new(crate::tasks::home::lost::LostAndFound::new())] };
        // (the day's first errand: planned in its turn, the walk there began at seven in the evening, out of time)
        // (the mayor's house is open 8:30 to 22:00: a day on the island ends at seven, and a window shut at five was
        // missed every day)
        out.push(Box::new(crate::tasks::town::Foremost(Box::new(Between { from: 830, to: 2130, task: Box::new(fetch) }))));
    }
    // (rain fills the bowl)
    let raining = w.clock.weather.wet();
    if let Some(family) = crate::tasks::home::errand(extra, raining) {
        out.push(Box::new(family));
    }
    let joja = &extra["joja"];
    let purse = w.player.money;
    if join_now(joja, w.clock.year, purse) {
        crate::log_info!(LOG, "joining Joja: {} projects left to buy", projects_left(joja).len());
        let join = Press::new("join Joja at Morris's counter", STORE, COUNTER, "Yes").costing(MEMBERSHIP);
        out.push(Box::new(Between { from: 900, to: 2100, task: Box::new(join) }));
    } else if joja["member"].flag() && !joja["route_done"].flag() {
        if let Some((button, price)) = projects_left(joja).first().copied().filter(|(_, p)| purse >= p + JOJA_CUSHION / 3) {
            out.push(Box::new(Between { from: 900, to: 2100, task: Box::new(JojaForm::new(button, price)) }));
        }
    } else if joja["warehouse_event"].flag() && !joja["theater_bought"].flag() && purse >= THEATER_PURSE {
        let buy = Press::new("buy the movie theater of Morris", STORE, COUNTER, "Yes").costing(THEATER);
        out.push(Box::new(Between { from: 900, to: 2100, task: Box::new(buy) }));
    } else if joja["theater_bought"].flag() && !joja["theater_seen"].flag() && purse >= TICKET {
        // (its door is no warp but a press of the old Community Center's door, and it lets in only with a ticket,
        // spent on the question it asks: walked to as a place, it was "no route from Town to MovieTheater")
        let mut steps: Vec<Box<dyn Task>> = Vec::new();
        if w.count(TICKET_ID) == 0 {
            steps.push(Box::new(crate::tasks::isle::stall::Stall::new("buy a movie ticket", "Town", crate::tasks::isle::stall::At::Action("Theater_BoxOffice"), vec![(format!("(O){TICKET_ID}"), 1)], false)));
        }
        steps.push(Box::new(Press::new("watch a movie", "Town", THEATER_DOOR, "Yes")));
        out.push(Box::new(Between { from: 900, to: 2000, task: Box::new(crate::tasks::Sequence { label: "walk into the movie theater".to_string(), tasks: steps }) }));
    }
    // the arcade cabinet in the Saloon, while either of its achievements is unearned (the game's clock stands still
    // while it is played): once the Prairie King is beaten, a run that loses a life is left at once
    let unearned = |name: &str| progress.achievements.iter().any(|a| a.name == name && !a.earned);
    // (every other day: a visit holds the farm still for up to two real minutes, a farm day takes half of one)
    if (unearned("Prairie King") || unearned("Fector's Challenge")) && w.clock.time < 2100 && w.clock.day % 2 == 0 {
        out.push(Box::new(crate::tasks::home::arcade::Arcade::new(!unearned("Prairie King"))));
    }
    out
}

/// A walk into a place, and done there (the theater's lobby is the achievement).
pub struct Enter {
    label: String,
    place: String,
    goto: GoTo,
}

impl Enter {
    pub fn new(label: &str, place: &str) -> Enter {
        Enter { label: label.to_string(), place: place.to_string(), goto: GoTo::location(place) }
    }
}

impl Task for Enter {
    fn name(&self) -> String {
        self.label.clone()
    }

    fn place(&self) -> Option<String> {
        Some(self.place.clone())
    }

    fn step(&mut self, ctx: &mut crate::tasks::Ctx) -> crate::tasks::Step {
        if ctx.world.player.location == self.place {
            return crate::tasks::Step::Done;
        }
        self.goto.step(ctx)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn joja(done: [bool; 5], member: bool) -> serde_json::Value {
        let names = ["Vault", "BoilerRoom", "CraftsRoom", "Pantry", "FishTank"];
        let prices = [40000, 15000, 25000, 35000, 20000];
        json!({
            "can_join": !member, "member": member,
            "areas": (0..5).map(|i| json!({"area": names[i], "cc": done[i], "joja": false, "button": i, "price": prices[i]})).collect::<Vec<_>>()
        })
    }

    #[test]
    fn joja_is_joined_when_its_areas_are_done_or_affordable() {
        // all five done by bundles: membership alone finishes the route, any year, any purse
        assert!(join_now(&joja([true; 5], false), 1, 6_000));
        // two left (bus 40k, greenhouse 35k): only from year two with 5k + 75k + 30k in the purse
        let two = joja([false, true, true, false, true], false);
        assert!(!join_now(&two, 1, 1_000_000));
        assert!(!join_now(&two, 2, 100_000));
        assert!(join_now(&two, 2, 110_000));
        // projects are bought greenhouse first, then the bus
        assert_eq!(projects_left(&two), vec![(3, 35000), (0, 40000)]);
        assert!(!join_now(&joja([true; 5], true), 3, 1_000_000), "a member does not join again");
    }

    #[test]
    fn the_theaters_gold_is_put_by_once_half_of_it_is_together() {
        let open = Progress::parse(&json!({"extra": {"joja": {"warehouse_event": true, "theater_bought": false}}}));
        // under half: all of it may go on what makes more
        assert_eq!(spendable(&open, 200_000), 200_000);
        // past half: only the allowance
        assert_eq!(spendable(&open, 300_000), SAVING_ALLOWANCE);
        assert_eq!(spendable(&open, THEATER_PURSE + 50_000), 50_000);
        // the theater bought, or the warehouse shut: nothing put by
        let bought = Progress::parse(&json!({"extra": {"joja": {"warehouse_event": true, "theater_bought": true}}}));
        assert_eq!(spendable(&bought, 300_000), 300_000);
        assert_eq!(spendable(&Progress::parse(&json!({})), 300_000), 300_000);
    }
}
