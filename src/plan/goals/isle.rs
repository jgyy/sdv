//! Ginger Island, as a day's plan: once Willy's boat is mended, a day there whenever there is something to be had
//! of it (see [`crate::tasks::isle`]). The first days are the walnuts': those within reach gathered, the golden
//! parrot paid for the rest, and the other parrots paid in their order as the walnuts come in. After that the
//! island's own fish (three the collection counts), and Leo, the boy in the jungle's hut, who is befriended like any
//! villager.

use crate::data::perfection::Progress;
use crate::data::social::Taste;
use crate::data::GameData;
use crate::tasks::isle::stall::{At, Stall};
use crate::tasks::isle::volcano::{Fill, Volcano, FARM_TOTEM};
use crate::tasks::isle::{Gather, Perches, Trip, FARE, GOLDEN, LEAVE_BY, PARROT_GOLD, WALNUTS};
use crate::tasks::social::{best_gift, Social, Visit};
use crate::tasks::upkeep::{Fetch, Tidy};
use crate::tasks::Task;
use crate::world::World;

const LOG: crate::logging::Logger = crate::logging::Logger::new("sdvbot.isle");

/// Gold left in the purse beside the golden parrot's price.
pub const PARROT_SPARE: i64 = 200_000;
/// A day on the island is planned before this hour only (hhmm).
const PLAN_BY: i64 = 1100;
/// The walnuts lying about are gathered until this hour; the parrots are paid after it, until the boat home.
const GATHER_UNTIL: i64 = 1600;
/// Slots made free before the boat is taken.
const ROOM: i64 = 8;
/// The island's fish the collection counts, and the water each is fished from: the blue discus of the river in the
/// north, the lionfish of the sea off the dock, the stingray of the pirates' cave.
pub const FISH: [(&str, &str); 3] = [("838", "IslandNorth"), ("837", "IslandSouth"), ("836", "IslandSouthEastCave")];
/// The rod is out for one of them so many minutes from its first cast.
const FISH_MINUTES: i64 = 150;
/// Leo, and his hut (he is met by walking in once its parrot is paid), and the hour his visit is given up.
const LEO: &str = "Leo";
const HUT: &str = "IslandHut";
const LEO_UNTIL: i64 = 1400;
/// With the walnuts and parrots done, the island is gone to on these days of the month (the desert has the even ones).
const EVERY: i64 = 2;
/// The volcano is climbed until this hour, and its job cut off (wherever the farmer then is) at that one.
const CLIMB_UNTIL: i64 = 1600;
const CLIMB_CUT: i64 = 2300;
/// The Adventurer's Guild's list the volcano's sprites are on.
const SPRITES: &str = "FlameSpirits";
/// Farm totems made for the way home when fewer than so many are by (a piece of hardwood, a jar of honey and twenty
/// fiber each), and the honey kept by for them.
const TOTEMS: i64 = 2;
pub const TOTEM_HONEY: i64 = 4;

/// Ginger gathered until so many are by, on a round that ends at this hour.
const GINGER_WANTED: i64 = 6;
const FORAGE_UNTIL: i64 = 1330;
/// The island's counters are shopped at until this hour.
const SHOP_UNTIL: i64 = 1500;
/// What the island's trader takes in kind: bone fragments, cinder shards, dragon's teeth, magma caps, mussels.
const BONE: &str = "881";
const SHARD: &str = "848";
const TOOTH: &str = "852";
const CAP: &str = "851";

/// What is wanted of the resort's bar: Gus's recipe for the island's curry, and a pale ale for the shipping
/// collection (the valley's own comes of hops and a keg).
fn bar(w: &World, progress: &Progress) -> Option<Stall> {
    let recipe = !progress.known_cooking.iter().any(|r| r == "Tropical Curry");
    let ale = progress.shipped.is_missing("303");
    let built = progress.island.perches.iter().any(|p| p.name == "Resort" && !p.idle);
    (built && (recipe || ale) && w.player.money >= 5000).then(|| Stall::new("shop at the resort's bar", "IslandSouth", At::Spot("bar"), if ale { vec![("(O)303".to_string(), 1)] } else { Vec::new() }, recipe))
}

/// What is wanted of the island's trader, with what is taken along to pay for it: taro tubers (two bone
/// fragments each), pineapple seeds (a magma cap each) and a banana sapling (five dragon's teeth) for crops the
/// shipping collection lacks, and his two recipes (thirty bone fragments, fifty cinder shards).
fn trader(all: &World, progress: &Progress) -> Option<(Stall, Vec<(String, i64)>)> {
    if !progress.island.perches.iter().any(|p| p.name == "Trader" && !p.idle) {
        return None;
    }
    let (bones, shards, teeth, caps) = (all.count(BONE), all.count(SHARD), all.count(TOOTH), all.count(CAP));
    let knows = |r: &str| progress.known_cooking.iter().chain(progress.known_crafting.iter()).any(|k| k == r);
    let mut wants: Vec<(String, i64)> = Vec::new();
    let mut pay: Vec<(String, i64)> = Vec::new();
    let pudding = !knows("Banana Pudding") && bones >= 30;
    let soil = !knows("Deluxe Retaining Soil") && shards >= 50;
    if pudding {
        pay.push((BONE.to_string(), 30));
    }
    if soil {
        pay.push((SHARD.to_string(), 50));
    }
    // (the recipe first: what bone is left over goes on tubers)
    // (two tubers for the shipping collection out of the first bone there is, the recipe's thirty or no)
    let spare = bones - if pudding { 30 } else { 0 };
    if progress.shipped.is_missing("830") && all.count("831") == 0 && all.count("830") == 0 && spare >= 4 {
        wants.push(("(O)831".to_string(), 2));
        pay.push((BONE.to_string(), 4 + if pudding { 30 } else { 0 }));
    }
    if progress.shipped.is_missing("832") && all.count("833") == 0 && all.count("832") == 0 && caps >= 2 {
        // (one cap is the shipping collection's own)
        wants.push(("(O)833".to_string(), (caps - 1).min(6)));
        pay.push((CAP.to_string(), (caps - 1).min(6)));
    }
    if progress.shipped.is_missing("91") && all.count("69") == 0 && all.count("91") == 0 && teeth >= 5 {
        wants.push(("(O)69".to_string(), 1));
        pay.push((TOOTH.to_string(), 5));
    }
    if wants.is_empty() && !pudding && !soil {
        return None;
    }
    // (one entry a kind, the most asked of it)
    let mut carry: Vec<(String, i64)> = Vec::new();
    for (id, n) in pay {
        match carry.iter_mut().find(|(c, _)| *c == id) {
            Some((_, have)) => *have = (*have).max(n),
            None => carry.push((id, n)),
        }
    }
    Some((Stall::new("barter with the island's trader", "IslandNorth", At::Spot("trader"), wants, pudding || soil), carry))
}

/// Is the volcano still wanted: its sprites on the Guild's list, its dragon's teeth for the island's obelisk?
pub fn volcano_wanted(all: &World, progress: &Progress) -> bool {
    let sprites = progress.monsters.iter().any(|m| m.key == SPRITES && m.left() > 0);
    let obelisk = !progress.built.iter().any(|b| b == "Island Obelisk") && all.count("852") < 10;
    progress.has("willyBoatFixed") && all.weapon().is_some() && (sprites || obelisk)
}

/// What a day on the island would be for: (walnuts to gather, parrots that can be paid).
pub fn wanted(w: &World, progress: &Progress) -> (bool, bool) {
    let isle = &progress.island;
    let purse = w.player.purse.max(w.player.money);
    let missing = WALNUTS - isle.found;
    // (while the golden parrot is unpaid every walnut found is ten thousand gold saved, and the first one opens the hut)
    let gather = !isle.golden_parrot && missing > 0;
    let golden = !isle.golden_parrot && missing > 0 && purse >= missing * PARROT_GOLD + PARROT_SPARE;
    let pay = isle.perches.iter().any(|p| p.name != GOLDEN && p.idle && p.available && isle.walnuts >= p.nuts);
    (gather, golden || pay)
}

/// The day's trip to the island, if the boat sails and there is something to do there. `all`: with what the chests
/// hold (a gift for Leo is fetched before the boat).
pub fn trip(w: &World, all: &World, data: &GameData, progress: &Progress, keep: &crate::plan::keep::Keep) -> Option<Box<dyn Task>> {
    let clock = &w.clock;
    if !progress.has("willyBoatFixed") || clock.time >= PLAN_BY || w.player.money < FARE * 2 || crate::data::calendar::festival_at(clock, "Beach") || crate::data::calendar::big_festival(clock).is_some() {
        return None;
    }
    // (not on a day the Legend bites: a wet day of spring is the mountain lake's)
    if crate::plan::goals::legend_day(w, progress) {
        return None;
    }
    let (gather, pay) = wanted(w, progress);
    let isle = &progress.island;
    let built = |name: &str| isle.perches.iter().any(|p| p.name == name && !p.idle);
    // the island's fish never caught, and Leo short of his ten hearts: every other day
    let rod = w.tool(crate::world::Tool::FishingRod).is_some();
    let fish: Vec<(&str, &str)> = FISH.iter().copied().filter(|(id, place)| rod && progress.fish.is_missing(id) && (*place != "IslandNorth" || built("Hut"))).collect();
    // (once he has moved to the valley he is one of the villagers' round there: sent for on the island, the visit
    // walked off it by the dock to wherever he was, and the day's other jobs had "no route" back)
    let leo = progress.friend(LEO).filter(|f| !f.maxed() && built("Hut") && !progress.has("leoMoved"));
    let climb = built("Hut") && volcano_wanted(all, progress);
    let bar = bar(w, progress);
    let trader = trader(all, progress);
    let ginger = all.count(crate::tasks::forage::GINGER) < GINGER_WANTED && built("Turtle");
    let regular = clock.day % EVERY == 1 && (!fish.is_empty() || leo.is_some() || climb || bar.is_some() || trader.is_some() || ginger);
    if !gather && !pay && !regular {
        return None;
    }
    if clock.time <= 700 {
        crate::log_info!(LOG, "a day on the island: {} walnuts found, {} in hand, the golden parrot {}; parrots idle: {}; fish to catch {:?}; Leo {:?}", isle.found, isle.walnuts, if isle.golden_parrot { "paid" } else { "unpaid" }, isle.perches.iter().filter(|p| p.idle).map(|p| format!("{} {}{}", p.name, p.nuts, if p.available { "" } else { " (waits)" })).collect::<Vec<_>>().join(", "), fish, leo.map(|f| (f.points, f.met)));
    }
    let mut before: Vec<Box<dyn Task>> = vec![Box::new(Tidy::with_room(keep.clone(), ROOM))];
    let mut jobs: Vec<(Box<dyn Task>, i64)> = Vec::new();
    if gather {
        jobs.push((Box::new(Gather::new(GATHER_UNTIL)), GATHER_UNTIL));
    }
    // (the parrots after the gathering whatever the morning's count said: a walnut shaken out of a bush today pays
    // the hut's parrot today)
    if gather || pay {
        jobs.push((Box::new(Perches::new(LEAVE_BY, PARROT_SPARE)), LEAVE_BY));
    }
    if let Some(f) = leo {
        if !f.met {
            // (he shows himself to whoever walks into his hut)
            jobs.push((Box::new(crate::tasks::upkeep::Visit::new("call at the hut in the island's jungle", crate::tasks::GoTo::location(HUT))), LEO_UNTIL));
        }
        // a gift he loves or likes, out of the pack or the chests (never what something else waits for)
        let gift = Some(f)
            .filter(|f| f.giftable(false))
            .and_then(|_| best_gift(all, data, LEO, &|i| keep.keeps(i) && !keep.stock.iter().any(|s| s == i.bare_id()) && data.social.taste(LEO, &i.id, &data.objects) != Taste::Love || progress.museum.is_missing(&i.id) || keep.for_quest(i)))
            .map(|(i, _)| i.bare_id().to_string());
        if let Some(g) = &gift {
            before.push(Box::new(Fetch::optional(vec![(g.clone(), 1)])));
        }
        jobs.push((Box::new(Social::new(vec![Visit::new(LEO, gift)], LEO_UNTIL)), LEO_UNTIL));
    }
    for (id, place) in fish {
        let fishing = crate::tasks::fish::Fishing::new(place, LEAVE_BY).wanting(vec![id.to_string()]).lasting(FISH_MINUTES);
        jobs.push((Box::new(fishing), LEAVE_BY));
    }
    if let Some(bar) = bar {
        jobs.push((Box::new(bar), SHOP_UNTIL));
    }
    if let Some((trader, carry)) = trader {
        before.push(Box::new(Fetch::optional(carry)));
        jobs.push((Box::new(trader), SHOP_UNTIL));
    }
    // the island's ginger (for the shipping collection, the dwarf's ginger ale and the island's totem), while fewer
    // than a handful are by: a round of the west and the north, where it grows wild
    if all.count(crate::tasks::forage::GINGER) < GINGER_WANTED && built("Turtle") && w.tool(crate::world::Tool::Hoe).is_some() {
        jobs.push((Box::new(crate::tasks::forage::Forage::new(vec!["IslandWest".to_string(), "IslandNorth".to_string()], FORAGE_UNTIL)), FORAGE_UNTIL));
    }
    if climb {
        // (with the can full: lava is crossed a splash a tile)
        before.push(Box::new(Fill::new()));
        jobs.push((Box::new(Volcano::new(CLIMB_UNTIL)), CLIMB_CUT));
    }
    // a farm totem or two for the way home, when the honey for them is by
    let totems = all.count(FARM_TOTEM);
    let makings = [("709", 1), ("340", 1), ("771", 20)];
    let can_make = makings.iter().map(|(id, n)| all.count(id) / n).min().unwrap_or(0).min(TOTEMS - totems);
    if totems < TOTEMS && can_make > 0 && progress.known_crafting.iter().any(|r| r == "Warp Totem: Farm") {
        let needs = makings.iter().map(|(id, n)| (id.to_string(), n * can_make)).collect();
        before.push(crate::plan::milestones::fetching(needs, Box::new(crate::tasks::craft::Craft::new("Warp Totem: Farm", false, can_make))));
    } else if totems > 0 && w.count(FARM_TOTEM) == 0 {
        before.push(Box::new(Fetch::optional(vec![(FARM_TOTEM.to_string(), 1)])));
    }
    Some(Box::new(Trip::new(before, jobs)))
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn names(t: Option<Box<dyn Task>>) -> Option<String> {
        t.map(|t| t.name())
    }

    #[test]
    fn the_island_waits_for_the_boat_and_for_something_to_do() {
        let keep = crate::plan::keep::Keep::default();
        let data = GameData::default();
        let w = World::parse(&json!({"time": {"time": 610, "day": 4, "season": "summer"}, "player": {"money": 2_000_000}, "inventory": [{"slot": 0, "id": "(T)FishingRod", "type": "tool", "tool": "FishingRod"}]}));
        let none = Progress::parse(&json!({"flags": [], "island": {"found": 0}}));
        assert!(trip(&w, &w, &data, &none, &keep).is_none(), "no boat yet");
        let first = Progress::parse(&json!({"flags": ["willyBoatFixed"], "island": {"found": 0, "walnuts": 0, "perches": [{"name": "GoldenParrot", "place": "IslandNorth", "x": 14, "y": 14, "nuts": -1, "state": "Idle", "available": true}]}}));
        assert_eq!(wanted(&w, &first), (true, true));
        assert_eq!(names(trip(&w, &w, &data, &first, &keep)).as_deref(), Some("a day on the island"));
        // every walnut found and every parrot paid, on a day that is not the island's: nothing to go for
        let done = json!({"flags": ["willyBoatFixed"], "fish": {"missing": ["837"]}, "island": {"found": 130, "walnuts": 3, "golden_parrot": true, "perches": [{"name": "Hut", "nuts": 1, "state": "Complete", "available": true}]}});
        assert!(trip(&w, &w, &data, &Progress::parse(&done), &keep).is_none());
        // ... and on one that is, for the fish still to catch
        let odd = World::parse(&json!({"time": {"time": 610, "day": 5, "season": "summer"}, "player": {"money": 2_000_000}, "inventory": [{"slot": 0, "id": "(T)FishingRod", "type": "tool", "tool": "FishingRod"}]}));
        assert_eq!(names(trip(&odd, &odd, &data, &Progress::parse(&done), &keep)).as_deref(), Some("a day on the island"));
        // walnuts in hand and a parrot waiting for them: any day
        let pay = Progress::parse(&json!({"flags": ["willyBoatFixed"], "island": {"found": 130, "walnuts": 30, "golden_parrot": true, "perches": [{"name": "House", "nuts": 20, "state": "Idle", "available": true}]}}));
        assert_eq!(wanted(&w, &pay), (false, true));
    }
}
