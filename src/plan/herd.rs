//! The farm's animals: Robin's coops and barns (built, then made bigger), the herd bought from Marnie for each, the pail
//! and shears, hay for the winter, and the daily round of the buildings (petting, produce, the doors).

use crate::data::perfection::Progress;
use crate::plan::keep::Keep;
use crate::plan::milestones::{fetching, from_chest, CUSHION};
use crate::tasks::livestock::*;
use crate::tasks::shop::{Shopping, Want};
use crate::tasks::upkeep::{Fetch, Tidy};
use crate::tasks::{Sequence, Task};
use crate::world::{Storage, World};

/// Days of hay bought at a time, and the days' worth left in store when more is bought.
const HAY_DAYS: i64 = 20;
/// Days of hay left in store at or below which more is bought.
const HAY_DAYS_LEFT: i64 = 3;

/// Backpack slots the animal round wants free: a kind of produce each (eggs, wool, feet, milk, truffles ...).
const ANIMAL_ROOM: i64 = 12;
/// The purse from which an auto-grabber is bought.
const GRABBER_PURSE: i64 = 300_000;
/// An auto-petter's price at Joja's, and the purse from which one is bought.
const PETTER_PRICE: i64 = 50_000;
/// Gold in the purse from which an auto-petter is bought.
const PETTER_PURSE: i64 = 300_000;
/// Silos kept (two hundred and forty hay each), and what Robin asks for one beside its materials.
const SILOS: i64 = 3;
/// What Robin asks in gold for a silo.
const SILO_GOLD: i64 = 100;
/// Fish ponds kept at most: one for a squid (its ink: the shipping collection's and two dishes'), one for any fish
/// (its roe, aged in a jar: the collection's), and one more when a pond keeps a fish that makes neither.
const PONDS: usize = 3;
/// Fish a pond keeps without making roe (`Data/FishPondData`): the crab pot's catches (shells, seaweed and the like
/// instead: a mussel pond stood two years without one roe, and the aged roe with it), the jellies, the squids (ink),
/// and the sturgeon (its roe ages into caviar, not aged roe).
const ROELESS: [&str; 16] = ["715", "716", "717", "718", "719", "720", "721", "722", "723", "372", "SeaJelly", "RiverJelly", "CaveJelly", "151", "799", "698"];
/// What Robin asks in gold for a fish pond.
const POND_GOLD: i64 = 5_000;
/// A squid, as a thing carried.
const SQUID: &str = "(O)151";
/// The dearest fish put into the roe pond.
const POND_FISH_PRICE: i64 = 150;

/// A fish that makes roe in a pond, cheap enough to give one (a carried fish, any quality).
pub fn makes_roe(item: &crate::world::Item) -> bool {
    item.category == crate::world::item::category::FISH && item.price > 0 && item.price <= POND_FISH_PRICE && !ROELESS.contains(&item.bare_id())
}

/// Does a pond keep a fish that makes roe?
pub fn roe_pond(progress: &Progress) -> bool {
    progress.fish_ponds.iter().any(|p| !p.fish.is_empty() && !ROELESS.contains(&crate::world::item::bare(&p.fish)))
}

/// Are fish ponds still wanted: (for a squid's ink, for a fish's roe)?
pub fn ponds_wanted(progress: &Progress) -> (bool, bool) {
    let ink = progress.shipped.is_missing("814") || progress.cooking.missing.iter().any(|d| d == "Seafoam Pudding" || d == "Squid Ink Ravioli");
    (ink, progress.shipped.is_missing("447"))
}

/// The fish ponds: built at Robin's while their ink or roe is wanted (no other source gave either: the Mines' squid
/// kids dropped their ink into the lava), stocked with a squid and with the cheapest fish at hand that makes roe, and
/// emptied of what they make.
fn ponds(world: &World, progress: &Progress, storage: Option<&Storage>, keep: &Keep, money: i64, out: &mut Vec<Box<dyn Task>>) {
    use crate::tasks::home::ponds::{PondJob, TendPonds};
    let all = world.with_stored(storage);
    let (ink, roe) = ponds_wanted(progress);
    // (a pond counts for what its fish makes: one keeping mussels is no roe pond, and another is built beside it)
    let bare = |p: &crate::data::perfection::FishPond| crate::world::item::bare(&p.fish).to_string();
    let empty = progress.fish_ponds.iter().filter(|p| p.fish.is_empty()).count();
    let ink_pond = progress.fish_ponds.iter().any(|p| p.fish == SQUID);
    let roe_pond = roe_pond(progress);
    let short = usize::from(ink && !ink_pond) + usize::from(roe && !roe_pond);
    // (and one whose fish make nothing wanted is as good as empty: it is emptied below)
    let useless = |p: &crate::data::perfection::FishPond| !p.fish.is_empty() && ROELESS.contains(&bare(p).as_str()) && !(ink && p.fish == SQUID);
    let spare = empty + progress.fish_ponds.iter().filter(|p| useless(p)).count();
    if short > spare && progress.fish_ponds.len() < PONDS && money >= POND_GOLD + CUSHION && world.player.house_upgrade_days < 0 {
        let needs = vec![("390".to_string(), 200), ("152".to_string(), 5), ("153".to_string(), 5)];
        if from_chest(world, storage, &needs).is_some() {
            if let Some(order) = AtCounter::new("Carpenter", "have Robin build a fish pond", "build", serde_json::json!({"building": "Fish Pond"}), 1).map(|o| o.costing(POND_GOLD)) {
                let trip = fetching(needs, Box::new(order));
                out.push(crate::tasks::town::Pressing::boxed(Box::new(Sequence { label: trip.name(), tasks: vec![Box::new(Tidy::new(keep.clone(), false)), trip] }), ROBIN_BY));
            }
        }
    }
    // (the one put by for it first: held back from the bin for the pond, it is not "held for others")
    let put_by = keep.pond_fish.as_deref().and_then(|id| all.items().find(|i| i.bare_id() == id)).map(|i| i.id.clone());
    let cheap_fish =
        put_by.or_else(|| all.items().filter(|i| makes_roe(i) && !keep.for_quest(i) && keep.held_for_others(i.bare_id()) < all.count(i.bare_id())).min_by_key(|i| i.price).map(|i| i.id.clone()));
    let mut squid_given = ink_pond;
    // (one roe pond: the next empty one waits for a squid, which bites on winter nights only)
    let mut roe_given = roe_pond || !roe;
    let mut jobs: Vec<PondJob> = Vec::new();
    for p in progress.fish_ponds.iter().filter(|p| p.days_left == 0) {
        // (a pond whose fish make nothing wanted, with no empty one beside it: emptied and given the roe fish. The
        // mussels put in as "the cheapest fish" made shells and seaweed for two years, and no roe)
        let (stock, empty_first) = if p.fish.is_empty() {
            if ink && !squid_given && all.count(SQUID) > 0 {
                squid_given = true;
                (Some(SQUID.to_string()), false)
            } else if !roe_given && cheap_fish.is_some() {
                roe_given = true;
                (cheap_fish.clone(), false)
            } else {
                (None, false)
            }
        } else if useless(p) && empty == 0 && !roe_given && cheap_fish.is_some() {
            roe_given = true;
            (cheap_fish.clone(), true)
        } else {
            (None, false)
        };
        if !p.output.is_empty() || stock.is_some() {
            jobs.push(PondJob { at: (p.x, p.y), stock, empty: empty_first });
        }
    }
    if !jobs.is_empty() && world.clock.time < 2200 {
        let fetch: Vec<(String, i64)> = jobs.iter().filter_map(|j| j.stock.clone()).filter(|id| world.count(id) == 0).map(|id| (crate::world::item::bare(&id).to_string(), 1)).collect();
        let tasks: Vec<Box<dyn Task>> = vec![Box::new(Tidy::with_room(keep.clone(), 2)), Box::new(Fetch::optional(fetch)), Box::new(TendPonds::new(jobs))];
        out.push(Box::new(Sequence { label: "tend the fish ponds".to_string(), tasks }));
    }
}

/// Robin's animal buildings in the order wanted: (type, gold, wood, stone, an upgrade of one standing). The barn
/// is made deluxe before the coop: pigs live there, and a truffle a pig a day is what the farm's gold comes from.
const HOUSES: [(&str, i64, i64, i64, bool); 6] = [
    ("Coop", COOP_GOLD, COOP_WOOD, COOP_STONE, false),
    ("Barn", BARN_GOLD, BARN_WOOD, BARN_STONE, false),
    ("Big Coop", 10_000, 400, 150, true),
    ("Big Barn", 12_000, 450, 200, true),
    ("Deluxe Barn", 25_000, 550, 300, true),
    ("Deluxe Coop", 20_000, 500, 200, true),
];
/// The animals wanted: (kind, the smallest building that takes it, how many, Marnie's price). (The prices stood at
/// double for the dearer kinds: a goat was not bought with less than eight thousand gold to spare.)
const HERD: [(&str, &str, usize, i64); 8] = [
    ("White Chicken", "Coop", 4, CHICKEN_PRICE),
    ("White Cow", "Barn", 4, COW_PRICE),
    ("Brown Chicken", "Big Coop", 2, CHICKEN_PRICE),
    ("Duck", "Big Coop", 2, 1200),
    ("Goat", "Big Barn", 2, 4000),
    ("Pig", "Deluxe Barn", 5, 16_000),
    ("Sheep", "Deluxe Barn", 1, 8000),
    ("Rabbit", "Deluxe Coop", 2, 8000),
];

/// Is a building of type `have` at least a `want` (the same kind, as big or bigger)?
pub fn at_least(have: &str, want: &str) -> bool {
    let tier = |t: &str| {
        if t.starts_with("Deluxe ") {
            3
        } else if t.starts_with("Big ") {
            2
        } else {
            1
        }
    };
    let family = |t: &str| t.rsplit(' ').next().unwrap_or(t).to_string();
    family(have) == family(want) && tier(have) >= tier(want)
}

/// The animal building to save wood and gold for next.
pub fn next_housing(progress: &Progress) -> Option<(&'static str, i64, i64, i64)> {
    next_house(progress).map(|h| (h.0, h.1, h.2, h.3))
}

/// The next animal building to make, as (type, gold, wood, stone, an upgrade of one standing).
fn next_house(progress: &Progress) -> Option<(&'static str, i64, i64, i64, bool)> {
    if let Some(next) = HOUSES.iter().copied().find(|h| !progress.housing.iter().any(|b| at_least(&b.kind, h.0))) {
        return Some(next);
    }
    // every kind stands: more barns, for pigs (a pig's truffle a day is worth more than anything else the farm does
    // with an hour). A barn begun is made deluxe before another is; another is built once every barn is full.
    let barns: Vec<&crate::data::perfection::Housing> = progress.housing.iter().filter(|b| b.kind.ends_with("Barn")).collect();
    if barns.iter().any(|b| b.kind == "Barn") {
        return HOUSES.iter().copied().find(|h| h.0 == "Big Barn");
    }
    if barns.iter().any(|b| b.kind == "Big Barn") {
        return HOUSES.iter().copied().find(|h| h.0 == "Deluxe Barn");
    }
    let full = barns.iter().all(|b| b.days_left <= 0 && b.capacity > 0 && b.animals >= b.capacity);
    (full && barns.len() < PIG_BARNS).then(|| HOUSES[1])
}

/// Robin's counter is set out for by this hour (hhmm).
const ROBIN_BY: i64 = 1000;
/// Barns kept in all.
const PIG_BARNS: usize = 3;
/// What Robin asks for wood and stone from the second year on (five times the first year's), and the gold kept by
/// beside a building's price and its materials when they are bought.
const WOOD_PRICE: i64 = 50;
/// What Robin asks for a stone from the second year on, in gold.
const STONE_PRICE: i64 = 100;
/// Gold kept in the purse beside a building's price and its materials.
const MATERIALS_SPARE: i64 = 15_000;

/// The coops and barns, their animals and the daily round.
pub fn livestock(world: &World, progress: &Progress, storage: Option<&Storage>, mem: &crate::tasks::Memory, keep: Keep, purse: i64, out: &mut Vec<Box<dyn Task>>) {
    // (what buildings, animals and their tools may cost: the purse less what is being saved; the hay is bought out of
    // the whole purse)
    let money = purse;
    if progress.housing.iter().any(|b| b.blocked) {
        out.extend(AtCounter::new("Carpenter", "have Robin move a building off a doorstep", "move_building", serde_json::json!({}), 1).map(|s| Box::new(s) as Box<dyn Task>));
    }
    if let Some((kind, gold, wood, stone, upgrade)) = next_house(progress) {
        let needs = vec![("388".to_string(), wood), ("390".to_string(), stone)];
        // short of its wood or stone with gold to spare: bought at Robin's counter today, built tomorrow. (A coop
        // waited on two hundred stone, forty-four of it in the chests, with a hundred thousand gold in the purse.)
        let all = world.with_stored(storage);
        let (short_wood, short_stone) = ((wood - all.count("388")).max(0), (stone - all.count("390")).max(0));
        let cost = short_wood * WOOD_PRICE + short_stone * STONE_PRICE;
        if cost > 0 && money >= gold + cost + MATERIALS_SPARE && world.player.house_upgrade_days < 0 {
            let wants: Vec<Want> =
                [("(O)388", short_wood, WOOD_PRICE), ("(O)390", short_stone, STONE_PRICE)].into_iter().filter(|(_, n, _)| *n > 0).map(|(id, n, price)| Want::id(id, n, n * price)).collect();
            if let Some(shop) = Shopping::new("Carpenter", wants) {
                // (begun by ten: left to its turn among the day's errands, Robin had gone from her counter twice
                // running when it came)
                out.push(crate::tasks::town::Pressing::boxed(Box::new(Sequence { label: shop.name(), tasks: vec![Box::new(Tidy::with_room(keep.clone(), 3)), Box::new(shop)] }), ROBIN_BY));
            }
        }
        if money >= gold + CUSHION && world.player.house_upgrade_days < 0 && from_chest(world, storage, &needs).is_some() {
            let action = if upgrade { "upgrade_building" } else { "build" };
            if let Some(order) = AtCounter::new("Carpenter", &format!("have Robin build a {}", kind.to_lowercase()), action, serde_json::json!({"building": kind}), 1).map(|o| o.costing(gold)) {
                // (the wood and stone want slots)
                let trip = fetching(needs, Box::new(order));
                out.push(crate::tasks::town::Pressing::boxed(
                    Box::new(Sequence { label: trip.name(), tasks: vec![Box::new(crate::tasks::town::Afford(gold)), Box::new(Tidy::new(keep.clone(), false)), trip] }),
                    ROBIN_BY,
                ));
            }
        }
    }
    let ready: Vec<_> = progress.housing.iter().filter(|b| b.days_left <= 0 && (b.kind.ends_with("Coop") || b.kind.ends_with("Barn"))).collect();
    if ready.is_empty() {
        return;
    }
    let held = |kind: &str| ready.iter().filter(|b| b.kind.ends_with(kind)).map(|b| b.animals).sum::<i64>();
    let animals = held("Coop") + held("Barn");
    let pail = world.count(PAIL) > 0;
    let sheep = progress.animals.iter().any(|a| a.ends_with("Sheep"));
    if animals > 0 {
        let doors = !world.clock.weather.wet() && world.clock.season != crate::world::Season::Winter;
        // (and last the farm itself: animals left out overnight wander from open doors before the round comes by)
        let homes = ready.iter().map(|b| b.location.clone()).chain(doors.then(|| "Farm".to_string()));
        let mut round = Box::new(TendAnimals::new(homes.collect(), doors));
        // (on the island's day without the petting: forty-six animals petted took until nine, the chores until noon,
        // and the volcano had four hours of the day left. Their friendship is full, and a day in three unpetted
        // leaves it so)
        round.quick = world.clock.day % 3 == 1 && world.clock.day > crate::plan::farming::SOWING_DAYS && progress.has("willyBoatFixed");
        // hay for the trough, as far as there is any
        let hay = world.with_stored(storage).count(HAY).min(animals);
        // (hay or no hay, they are petted and their eggs picked up; room for the eggs comes first: an egg left lying
        // in a one-tile doorway shuts the farmer in)
        let mut tasks: Vec<Box<dyn Task>> = vec![Box::new(Tidy::with_room(keep.clone(), ANIMAL_ROOM))];
        // an auto-grabber for each building that has none: one lying by is taken along and set down on the round, and
        // with none by one is bought of Marnie when the purse is fat (twenty-five thousand each; the round of
        // forty-six animals by hand is two and a half hours of every day)
        let bare = ready.iter().filter(|b| mem.recall(&crate::tasks::livestock::grabber_key(&b.location)).is_null()).count();
        let grabbers = world.with_stored(storage).count(crate::tasks::livestock::GRABBER);
        if bare > 0 && grabbers > 0 {
            tasks.push(Box::new(Fetch::optional(vec![(crate::tasks::livestock::GRABBER.to_string(), 1)])));
        } else if bare > 0 && world.player.money >= GRABBER_PURSE {
            if let Some(shop) = Shopping::new("AnimalShop", vec![Want::id(crate::tasks::livestock::GRABBER, 1, 60_000)]) {
                out.push(Box::new(shop));
            }
        }
        // an auto-petter for each that has none (Joja's, fifty thousand each, once the warehouse is open): petting the
        // forty-six animals by hand took the round until nine, and on the island's days they went unpetted
        let unpetted = ready.iter().filter(|b| mem.recall(&petter_key(&b.location)).is_null()).count() as i64;
        let petters = world.with_stored(storage).count(PETTER);
        if unpetted > 0 && petters > 0 {
            tasks.push(Box::new(Fetch::optional(vec![(PETTER.to_string(), petters.min(unpetted))])));
        } else if unpetted > 0 && world.player.money >= PETTER_PURSE + unpetted * PETTER_PRICE && progress.extra.joja.warehouse_event {
            if let Some(shop) = Shopping::new("Joja", vec![Want::id(PETTER, unpetted, unpetted * PETTER_PRICE)]) {
                out.push(Box::new(shop));
            }
        }
        if hay > 0 {
            tasks.push(Box::new(Fetch::optional(vec![("178".to_string(), hay)])));
        }
        tasks.push(round);
        out.push(Box::new(Sequence { label: "tend the animals".to_string(), tasks }));
        // the store of hay run out: more from Marnie, in any season. (Bought in winter only, on a farm cleared of
        // its last blade of grass: from spring to fall the troughs stood empty, the animals went hungry, and a
        // hungry animal gives nothing. A week's worth: Marnie's counter is shut two days of seven)
        // (what the silos hold counts: the deluxe buildings fill their own troughs from them)
        let stored = world.with_stored(storage).count(HAY) + progress.silo_hay;
        if stored < animals * HAY_DAYS_LEFT && world.player.money >= CUSHION {
            // (first thing: the round of a full barn ends past Marnie's hours)
            let n = animals * HAY_DAYS - stored;
            if let Some(shop) = Shopping::new("AnimalShop", vec![Want::id(HAY, n, 50 * n)]) {
                out.insert(0, Box::new(shop));
            }
        }
    }
    // silos: the grass the evening's scythe cuts goes into them as hay, and from them the deluxe buildings fill their own
    // troughs every night (with none, the cut grass gave nothing and Marnie's hay was bought by the hundred)
    let silos = progress.built.iter().filter(|b| *b == "Silo").count() as i64;
    if animals > 0 && silos < SILOS && money >= SILO_GOLD + CUSHION && world.player.house_upgrade_days < 0 {
        let needs = vec![("390".to_string(), 100), ("330".to_string(), 10), ("334".to_string(), 5)];
        if from_chest(world, storage, &needs).is_some() {
            if let Some(order) = AtCounter::new("Carpenter", "have Robin build a silo", "build", serde_json::json!({"building": "Silo"}), 1).map(|o| o.costing(SILO_GOLD)) {
                let trip = fetching(needs, Box::new(order));
                out.push(crate::tasks::town::Pressing::boxed(Box::new(Sequence { label: trip.name(), tasks: vec![Box::new(Tidy::new(keep.clone(), false)), trip] }), ROBIN_BY));
            }
        }
    }
    // (ahead of everything: Marnie leaves her counter around midday)
    for (needed, tool, price) in [(held("Barn") > 0 && !pail, "Milk Pail", PAIL_PRICE), (sheep && world.count(SHEARS) == 0, "Shears", SHEARS_PRICE)] {
        if needed && money >= price + CUSHION {
            if let Some(shop) = Shopping::new("AnimalShop", vec![Want::named(tool, 1, price)]) {
                out.insert(0, Box::new(shop));
            }
        }
    }
    // one kind of animal at a time: the first still short that has a roof ready for it
    let purse = money - CUSHION * 4;
    for (kind, home, most, price) in HERD {
        let have = progress.animals.iter().filter(|a| a.as_str() == kind).count();
        let housed = ready.iter().any(|b| at_least(&b.kind, home));
        // (of pigs as many as the deluxe barns have room for: every free stall is a truffle a day)
        let room: i64 = ready.iter().filter(|b| at_least(&b.kind, home)).map(|b| (b.capacity - b.animals).max(0)).sum();
        let most = if kind == "Pig" { have + room.max(0) as usize } else { most };
        let wanted = (most.saturating_sub(have) as i64).min(purse / price).min(room.max(0));
        if housed && wanted > 0 {
            let label = format!("buy animals ({kind})");
            out.extend(AtCounter::new("AnimalShop", &label, "buy_animal", serde_json::json!({"type": kind}), wanted).map(|s| Box::new(s.costing(price)) as Box<dyn Task>));
            break;
        }
    }
    ponds(world, progress, storage, &keep, money, out);
}
