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

/// Backpack slots the animal round wants free: a kind of produce each (eggs, wool, feet, milk, truffles ...).
const ANIMAL_ROOM: i64 = 12;

/// Robin's animal buildings in the order wanted: (type, gold, wood, stone, an upgrade of one standing).
const HOUSES: [(&str, i64, i64, i64, bool); 6] = [
    ("Coop", COOP_GOLD, COOP_WOOD, COOP_STONE, false),
    ("Barn", BARN_GOLD, BARN_WOOD, BARN_STONE, false),
    ("Big Coop", 10_000, 400, 150, true),
    ("Big Barn", 12_000, 450, 200, true),
    ("Deluxe Coop", 20_000, 500, 200, true),
    ("Deluxe Barn", 25_000, 550, 300, true),
];
/// The animals wanted: (kind, the smallest building that takes it, how many, price).
const HERD: [(&str, &str, usize, i64); 8] = [
    ("White Chicken", "Coop", 4, CHICKEN_PRICE),
    ("White Cow", "Barn", 4, COW_PRICE),
    ("Brown Chicken", "Big Coop", 2, CHICKEN_PRICE),
    ("Duck", "Big Coop", 2, 2400),
    ("Goat", "Big Barn", 2, 8000),
    ("Rabbit", "Deluxe Coop", 2, 16_000),
    ("Sheep", "Deluxe Barn", 2, 16_000),
    ("Pig", "Deluxe Barn", 2, 32_000),
];

/// Is a building of type `have` at least a `want` (the same kind, as big or bigger)?
pub fn at_least(have: &str, want: &str) -> bool {
    let tier = |t: &str| if t.starts_with("Deluxe ") { 3 } else if t.starts_with("Big ") { 2 } else { 1 };
    let family = |t: &str| t.rsplit(' ').next().unwrap_or(t).to_string();
    family(have) == family(want) && tier(have) >= tier(want)
}

/// The animal building to save wood and gold for next.
pub fn next_housing(progress: &Progress) -> Option<(&'static str, i64, i64, i64)> {
    next_house(progress).map(|h| (h.0, h.1, h.2, h.3))
}

fn next_house(progress: &Progress) -> Option<(&'static str, i64, i64, i64, bool)> {
    HOUSES.iter().copied().find(|h| !progress.housing.iter().any(|b| at_least(&b.kind, h.0)))
}

/// The coops and barns, their animals and the daily round.
pub fn livestock(world: &World, progress: &Progress, storage: Option<&Storage>, keep: Keep, purse: i64, out: &mut Vec<Box<dyn Task>>) {
    // (what buildings, animals and their tools may cost: the purse less what is being saved; the hay is bought out of
    // the whole purse)
    let money = purse;
    if progress.housing.iter().any(|b| b.blocked) {
        out.extend(AtCounter::new("Carpenter", "have Robin move a building off a doorstep", "move_building", serde_json::json!({}), 1).map(|s| Box::new(s) as Box<dyn Task>));
    }
    if let Some((kind, gold, wood, stone, upgrade)) = next_house(progress) {
        let needs = vec![("388".to_string(), wood), ("390".to_string(), stone)];
        if money >= gold + CUSHION && world.player.house_upgrade_days < 0 && from_chest(world, storage, &needs).is_some() {
            let action = if upgrade { "upgrade_building" } else { "build" };
            if let Some(order) = AtCounter::new("Carpenter", &format!("have Robin build a {}", kind.to_lowercase()), action, serde_json::json!({"building": kind}), 1).map(|o| o.costing(gold)) {
                // (the wood and stone want slots)
                let trip = fetching(needs, Box::new(order));
                out.push(Box::new(Sequence { label: trip.name(), tasks: vec![Box::new(Tidy::new(keep.clone(), false)), trip] }));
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
        let round = Box::new(TendAnimals::new(homes.collect(), doors));
        // hay for the trough, as far as there is any
        let hay = world.with_stored(storage).count(HAY).min(animals);
        // (hay or no hay, they are petted and their eggs picked up; room for the eggs comes first: an egg left lying
        // in a one-tile doorway shuts the farmer in)
        let mut tasks: Vec<Box<dyn Task>> = vec![Box::new(Tidy::with_room(keep.clone(), ANIMAL_ROOM))];
        if hay > 0 {
            tasks.push(Box::new(Fetch::optional(vec![("178".to_string(), hay)])));
        }
        tasks.push(round);
        out.push(Box::new(Sequence { label: "tend the animals".to_string(), tasks }));
        // winter, or a store of hay run out: more from Marnie
        if world.clock.season == crate::world::Season::Winter && hay < animals && world.player.money >= CUSHION {
            // (first thing: the round of a full barn ends past Marnie's hours)
            if let Some(shop) = Shopping::new("AnimalShop", vec![Want::id(HAY, animals * 5, 50 * animals * 5)]) {
                out.insert(0, Box::new(shop));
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
        let wanted = (most.saturating_sub(have) as i64).min(purse / price);
        if housed && wanted > 0 {
            let label = format!("buy animals ({kind})");
            out.extend(AtCounter::new("AnimalShop", &label, "buy_animal", serde_json::json!({"type": kind}), wanted).map(|s| Box::new(s.costing(price)) as Box<dyn Task>));
            break;
        }
    }
}
