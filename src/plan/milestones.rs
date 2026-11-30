//! Errands that move the game along: the story steps that unlock things (the Community Center, the Wizard, a fishing
//! rod), donations, purchases (backpacks, rods, tool upgrades, the house, recipes, Krobus's stardrop), crafting and
//! cooking each recipe once, and the chest, furnace and scarecrow the farm needs.

use std::collections::HashSet;

use crate::data::bundles::{self, BundleState};
use crate::data::calendar;
use crate::data::perfection::Progress;
use crate::data::recipes::Recipe;
use crate::data::GameData;
use crate::tasks::crabpot::{self, SetPot, TendPots, SITES};
use crate::tasks::craft::{Craft, Place};
use crate::tasks::donate::{area_number, Bundles, FirstNote, Geodes, Museum, GEODES, GEODE_PRICE};
use crate::tasks::livestock::{AtCounter, TendAnimals, BARN_GOLD, BARN_STONE, BARN_WOOD, CHICKEN_PRICE, COOP_GOLD, COOP_STONE, COOP_WOOD, COW_PRICE, HAY, PAIL, PAIL_PRICE, SHEARS, SHEARS_PRICE};
use crate::tasks::shop::{Collect, Service, Shopping, Want};
use crate::tasks::tapper::{SetTapper, TAPPER};
use crate::tasks::forage::{Lumber, OpenWoods};
use crate::tasks::upkeep::{shortfall, Fetch, Tidy, Visit};
use crate::plan::keep::{Keep, CHEST_CROWDED};
use crate::tasks::{plot, GoTo, Memory, Sequence, Task, Waits};
use crate::world::item::category;
use crate::world::map::{distance, Tile};
use crate::world::{Grid, Pos, Storage, Tool, World};

/// Gold kept back after any purchase (seeds and the unexpected).
pub const CUSHION: i64 = 1500;
/// Gold kept back after the first backpack: it pays for itself at once.
pub const BACKPACK_CUSHION: i64 = 200;
/// Geodes in stock that make a trip to Clint worth it.
pub const GEODE_TRIP: i64 = 3;

/// The price of a bigger backpack, when it is time to buy one (other shopping leaves that much alone).
pub fn backpack_due(world: &World) -> Option<i64> {
    let (money, size) = (world.player.money, world.player.backpack);
    match size {
        1..=12 => (money >= 2000 + BACKPACK_CUSHION).then_some(2000),
        24 => (money >= 10000 + 5000).then_some(10000),
        _ => None,
    }
}
/// Gift shopping: at least this many villagers short of their best with gifts due, this much gold in hand; most bought
/// at once, and what a salad costs at the Saloon.
pub const GIFT_SHOP_FRIENDS: i64 = 4;
pub const GIFT_SHOP_MONEY: i64 = 15_000;
pub const GIFT_SHOP_MOST: i64 = 12;
pub const SALAD_PRICE: i64 = 220;
/// Most recipes crafted or cooked in one morning (each is a short trip at most).
pub const RECIPES_A_DAY: usize = 6;

/// The sword to buy at the Adventurer's Guild: the Claymore once the Mines are past floor 45, while only a starting
/// sword is carried.
pub fn sword_to_buy(world: &World) -> Option<(&'static str, i64)> {
    const PRICE: i64 = 2000;
    // the bottom of the Mines reached: Marlon sells the Lava Katana, twice the Claymore's blow (the slayer goals
    // take thousands of them)
    const KATANA: i64 = 25_000;
    let blow = world.weapon().map_or(0, |w| w.damage);
    if world.player.deepest_mine >= 120 && blow < KATANA_DAMAGE && world.player.money >= KATANA + CUSHION * 10 {
        return Some(("Lava Katana", KATANA));
    }
    let starter = world.weapon().is_some_and(|w| w.name == "Rusty Sword" || w.name == "Silver Saber");
    (starter && world.player.deepest_mine >= 45 && world.player.money >= PRICE + CUSHION * 2).then_some(("Claymore", PRICE))
}

/// The Lava Katana's mean blow: a carried weapon this good is not replaced.
pub const KATANA_DAMAGE: i64 = 55;

/// Pierre's fruit saplings: (sapling, fruit, price).
const ORCHARD: [(&str, &str, i64); 6] = [("628", "638", 3400), ("629", "634", 2000), ("630", "635", 4000), ("631", "636", 6000), ("632", "637", 6000), ("633", "613", 4000)];
/// Gold to have before the orchard is planted.
const ORCHARD_MONEY: i64 = 40_000;

/// A tile for a fruit tree: open ground off the plot and the paths, nothing growing or standing within two tiles.
pub fn orchard_spot(farm: &Grid, near: Pos, avoid: &HashSet<Pos>) -> Option<Pos> {
    let clear = plot::keep_clear(farm);
    // (the tree and the eight around it on ground that can be dug; grass on it is cut before planting)
    let open = |p: Pos| {
        (-2..=2).all(|dx| (-2..=2).all(|dy| farm.passable(p.0 + dx, p.1 + dy) && !avoid.contains(&(p.0 + dx, p.1 + dy))))
            && (-1..=1).all(|dx| (-1..=1).all(|dy| matches!(farm.at(p.0 + dx, p.1 + dy), Tile::Soil | Tile::Floor) && farm.diggable(p.0 + dx, p.1 + dy)))
    };
    let mut spots: Vec<Pos> = (0..farm.h)
        .flat_map(|y| (0..farm.w).map(move |x| (x, y)))
        // (the game plants a tree only in ground that can be dug)
        .filter(|p| !clear.contains(p) && open(*p))
        .collect();
    spots.sort_by_key(|p| distance(*p, near));
    spots.first().copied()
}

/// One fruit tree a day while there is money: each bears something the shipping collection lacks.
fn orchard(world: &World, progress: &Progress, mem: &Memory, farm: &Grid, keep: Keep, out: &mut Vec<Box<dyn Task>>) {
    let next = ORCHARD.iter().find(|(sapling, fruit, _)| progress.shipped.is_missing(fruit) && mem.recall(&format!("orchard_{sapling}")).is_null());
    let Some(&(sapling, _, price)) = next else { return };
    let id = format!("(O){sapling}");
    let held = world.count(&id) > 0;
    if !held && world.player.money < ORCHARD_MONEY {
        return;
    }
    let mut taken: HashSet<Pos> = plot::from_json(mem.recall("plot")).into_iter().collect();
    taken.extend(plot::from_json(mem.recall(crate::tasks::craft::BAD_SPOTS)));
    let home = farm.spot("bin").unwrap_or((farm.w / 2, farm.h / 2));
    let Some(at) = orchard_spot(farm, home, &taken) else { return };
    let mut plant = Place::new(&id, "Farm", at);
    plant.sapling = true;
    plant.remember = Some(format!("orchard_{sapling}"));
    let mut tasks: Vec<Box<dyn Task>> = Vec::new();
    if !held {
        let Some(shop) = Shopping::new("SeedShop", vec![Want::id(&id, 1, price)]) else { return };
        // (the sapling wants a slot)
        tasks.push(Box::new(Tidy::new(keep, false)));
        tasks.push(Box::new(shop));
    }
    tasks.push(Box::new(plant));
    out.push(Box::new(Sequence { label: "plant a fruit tree".to_string(), tasks }));
}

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
fn at_least(have: &str, want: &str) -> bool {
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
fn livestock(world: &World, progress: &Progress, storage: Option<&Storage>, keep: Keep, out: &mut Vec<Box<dyn Task>>) {
    let money = world.player.money;
    if progress.housing.iter().any(|b| b.blocked) {
        out.extend(AtCounter::new("Carpenter", "have Robin move a building off a doorstep", "move_building", serde_json::json!({}), 1).map(|s| Box::new(s) as Box<dyn Task>));
    }
    if let Some((kind, gold, wood, stone, upgrade)) = next_house(progress) {
        let needs = vec![("388".to_string(), wood), ("390".to_string(), stone)];
        if money >= gold + CUSHION && world.player.house_upgrade_days < 0 && from_chest(world, storage, &needs).is_some() {
            let action = if upgrade { "upgrade_building" } else { "build" };
            if let Some(order) = AtCounter::new("Carpenter", &format!("have Robin build a {}", kind.to_lowercase()), action, serde_json::json!({"building": kind}), 1) {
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
        let round = Box::new(TendAnimals::new(ready.iter().map(|b| b.location.clone()).collect(), doors));
        // hay for the trough, as far as there is any
        let hay = world.with_stored(storage).count(HAY).min(animals);
        // (hay or no hay, they are petted and their eggs picked up; room for the eggs comes first: an egg left lying
        // in a one-tile doorway shuts the farmer in)
        let mut tasks: Vec<Box<dyn Task>> = vec![Box::new(Tidy::new(keep.clone(), false))];
        if hay > 0 {
            tasks.push(Box::new(Fetch::optional(vec![("178".to_string(), hay)])));
        }
        tasks.push(round);
        out.push(Box::new(Sequence { label: "tend the animals".to_string(), tasks }));
        // winter, or a store of hay run out: more from Marnie
        if world.clock.season == crate::world::Season::Winter && hay < animals && money >= CUSHION {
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
            out.extend(AtCounter::new("AnimalShop", &label, "buy_animal", serde_json::json!({"type": kind}), wanted).map(|s| Box::new(s) as Box<dyn Task>));
            break;
        }
    }
}

/// Bars kept in stock for machines and recipes: (bar, ore, ore price in the first year, from the second, bars).
const BAR_STOCK: [(&str, &str, i64, i64, i64); 3] = [("334", "378", 75, 150, 3), ("335", "380", 150, 250, 5), ("336", "384", 400, 750, 3)];
/// Coal kept by when there is money for it.
const COAL_STOCK: i64 = 10;
/// Gold to spare before ore is bought for stock.
pub const RICH_FOR_ORE: i64 = 20_000;

/// What to buy at Clint's: ore (and coal) to smelt at home. For the first copper axe, and, once there is money to
/// spare, a small stock of bars for the machines and recipes that want them.
pub fn ore_to_buy(all: &World) -> Vec<Want> {
    // (Clint's prices go up after the first year: a budget at the old price buys nothing)
    let later = all.clock.year >= 2;
    let coal_price: i64 = if later { 250 } else { 150 };
    let axe = all.player.upgrading.is_none() && all.tool(Tool::Axe).is_some_and(|a| a.level == 0);
    let money = all.player.money;
    let mut wants = Vec::new();
    let mut coal = 0;
    let mut cost = 0;
    for (bar, ore, first, second, stock) in BAR_STOCK {
        let price = if later { second } else { first };
        let stock = if bar == "334" && axe { 5 } else { stock };
        if !(axe && bar == "334") && money < RICH_FOR_ORE {
            continue;
        }
        let short = stock - all.count(bar);
        if short <= 0 {
            continue;
        }
        coal += short;
        let n = (short * 5 - all.count(ore)).max(0);
        if n > 0 {
            cost += n * price;
            wants.push(Want::id(&format!("(O){ore}"), n, n * price));
        }
    }
    // and coal by for the machines and recipes that burn it (a preserves jar and a bee house take eight)
    let coal = if money >= RICH_FOR_ORE { coal + COAL_STOCK } else { coal };
    let coal = (coal - all.count("382")).max(0);
    if coal > 0 {
        cost += coal * coal_price;
        wants.push(Want::id("(O)382", coal, coal * coal_price));
    }
    if money < cost + CUSHION * 2 {
        return Vec::new();
    }
    wants
}

/// A tool's next upgrade: (shop name, gold, bar id).
pub fn next_upgrade(tool: Tool, level: i64) -> Option<(String, i64, &'static str)> {
    let (tier, gold, bar) = match level {
        0 => ("Copper", 2000, "334"),
        1 => ("Steel", 5000, "335"),
        2 => ("Gold", 10000, "336"),
        3 => ("Iridium", 25000, "337"),
        _ => return None,
    };
    Some((format!("{tier} {}", tool.name()), gold, bar))
}

/// The tool to have upgraded now, if any: the pickaxe first (deeper floors, faster ore), the axe when the Secret Woods
/// log needs steel, the watering can and hoe only when Clint keeping them two days costs no crops.
pub fn upgrade_choice(world: &World) -> Option<(String, i64, &'static str)> {
    if world.player.upgrading.is_some() {
        return None;
    }
    let quiet = world.clock.season == crate::world::Season::Winter || world.clock.days_left() <= 2;
    // (a copper axe first: it breaks the farm's big stumps, and hardwood is what many recipes want)
    let order = [(Tool::Axe, world.tool(Tool::Axe).is_some_and(|a| a.level == 0)), (Tool::Pickaxe, true), (Tool::Axe, world.tool(Tool::Axe).is_some_and(|a| a.level < 2)), (Tool::WateringCan, quiet), (Tool::Hoe, quiet), (Tool::Axe, true)];
    for (tool, now) in order {
        if !now {
            continue;
        }
        let Some(item) = world.tool(tool) else { continue };
        if let Some((name, gold, bar)) = next_upgrade(tool, item.level) {
            if world.count(bar) >= 5 && world.player.money >= gold + CUSHION {
                return Some((name, gold, bar));
            }
        }
    }
    None
}

/// A free tile near `near` for a chest or a machine: open ground, off the plot and the farm's paths, with room to walk
/// around it.
pub fn free_spot(farm: &Grid, near: Pos, avoid: &HashSet<Pos>) -> Option<Pos> {
    let clear = plot::keep_clear(farm);
    let mut seen = HashSet::from([near]);
    let mut queue = std::collections::VecDeque::from([near]);
    while let Some(p) = queue.pop_front() {
        if distance(p, near) >= 2
            && matches!(farm.at(p.0, p.1), Tile::Floor | Tile::Soil)
            && !avoid.contains(&p)
            && !clear.contains(&p)
            // (all eight around it open: things set cornerwise leave pockets to be shut in)
            && (-1..=1).all(|dx| (-1..=1).all(|dy| farm.passable(p.0 + dx, p.1 + dy)))
        {
            return Some(p);
        }
        for n in farm.neighbours(p) {
            if farm.passable(n.0, n.1) && seen.insert(n) && distance(n, near) < 25 {
                queue.push_back(n);
            }
        }
    }
    None
}

/// Areas of the Community Center that something carried (or the gold on hand) can go into.
pub fn bundle_areas(world: &World, data: &GameData, progress: &Progress) -> Vec<usize> {
    if !progress.center.unlocked || !progress.center.can_read || progress.center.joja || progress.center.complete {
        return Vec::new();
    }
    let states: Vec<BundleState> = bundles::states(&data.bundles, &progress.center.bundles);
    let mut areas: Vec<usize> = Vec::new();
    for s in states.iter().filter(|s| !s.complete()) {
        let can = s.wanted().iter().any(|it| {
            if it.is_gold() {
                world.player.money >= it.count + CUSHION
            } else {
                world.count_quality(&it.id, it.quality) >= it.count
            }
        });
        if can {
            if let Some(a) = area_number(&s.bundle.area).filter(|&a| progress.center.notes.get(a).copied().unwrap_or(true)) {
                if !areas.contains(&a) {
                    areas.push(a);
                }
            }
        }
    }
    areas
}

/// What the Bamboo Pole costs at Willy's.
pub const ROD_PRICE: i64 = 500;

/// A rod to buy because the one Willy gave is gone: worth more than seeds, since fish pay at once.
pub fn rod_to_buy(world: &World, progress: &Progress) -> Option<Shopping> {
    if world.tool(Tool::FishingRod).is_some() || !progress.has("rodGiven") || world.player.money < ROD_PRICE {
        return None;
    }
    Shopping::new("FishShop", vec![Want::named("Bamboo Pole", 1, ROD_PRICE)])
}

/// What must come out of the chest for `needs` (bare id or negative category, count) to be in hand: nothing when it is
/// carried already, `None` when carried and stored together do not cover it.
pub fn from_chest(world: &World, storage: Option<&Storage>, needs: &[(String, i64)]) -> Option<Vec<(String, i64)>> {
    let take = storage.map_or_else(Vec::new, |s| shortfall(world, s, needs));
    let all = world.with_stored(storage);
    needs.iter().all(|(id, n)| Recipe::have(&all, id) >= *n).then_some(take)
}

/// `task`, with a trip to the chest first for whatever of `needs` is not carried by then.
pub fn fetching(needs: Vec<(String, i64)>, task: Box<dyn Task>) -> Box<dyn Task> {
    Box::new(Sequence { label: task.name(), tasks: vec![Box::new(Fetch::new(needs)), task] })
}

/// Most crab pots kept.
pub const POTS: usize = SITES.len();

/// Walk the pots set already, set the ones in hand, and come by more (made, or bought from Willy).
/// Days a fetch that found no room in the pack keeps its item (and the recipes and pots that need it) set aside.
const FULL_PACK_DAYS: i64 = 10;

fn crab_pots(world: &World, data: &GameData, progress: &Progress, storage: Option<&Storage>, mem: &Memory, out: &mut Vec<Box<dyn Task>>) {
    let pots = crabpot::placed(mem.recall(crabpot::KEY));
    let all = world.with_stored(storage);
    let bait = all.count(crabpot::BAIT);
    // bait for a few days of every pot
    if !pots.is_empty() && bait < pots.len() as i64 * 2 && world.player.money >= 500 {
        if let Some(s) = Shopping::new("FishShop", vec![Want::id(crabpot::BAIT, 40, 250)]) {
            let tidy = Box::new(Tidy::new(Keep::build(world, data, progress, storage.is_some()), false));
            out.push(Box::new(Sequence { label: s.name(), tasks: vec![tidy, Box::new(s)] }));
        }
    }
    // (the round takes much of a morning and a pot holds its catch: every other day while their catch is still wanted
    // for the collection, every fourth once it is only gold)
    let every = if crabpot::CATCH.iter().any(|id| progress.fish.is_missing(id)) { 2 } else { 4 };
    if !pots.is_empty() && world.clock.day % every == 1 {
        out.push(fetching(vec![("685".to_string(), pots.len() as i64)], Box::new(TendPots::new(pots.clone()))));
    }
    let spare = (POTS - pots.len().min(POTS)) as i64;
    // a full pack takes no pot it does not already carry: none is planned, rather than fetched and refused every morning
    let room = world.free_slots() > 0 || world.count(crabpot::CRAB_POT) > 0;
    // the sites whose shore took no pot lately are left out of the rota
    let dry = crabpot::dry(mem, world.clock.days_played);
    let usable: Vec<&str> = SITES.iter().copied().filter(|s| !dry.iter().any(|d| d == s)).collect();
    // and not while a fetch of one found no room in the pack lately
    let no_room = mem.recall("no_room").get(crabpot::CRAB_POT.trim_start_matches("(O)")).and_then(|d| d.as_i64()).is_some_and(|d| world.clock.days_played - d < FULL_PACK_DAYS);
    let have = if room && !no_room && !usable.is_empty() { all.count(crabpot::CRAB_POT).min(spare) } else { 0 };
    for n in 0..have {
        let site = usable[(pots.len() as i64 + n) as usize % usable.len()];
        // (the morning's harvest may have filled the pack)
        let tidy = Box::new(Tidy::new(Keep::build(world, data, progress, storage.is_some()), false));
        let set = fetching(vec![("710".to_string(), 1)], Box::new(SetPot::new(site)));
        out.push(Box::new(Sequence { label: set.name(), tasks: vec![tidy, set] }));
    }
    // a pot in hand that could not be set today is no reason to come by another
    if have > 0 || spare == 0 || all.count(crabpot::CRAB_POT) > 0 {
        return;
    }
    // one more a day
    let recipe = data.recipes.get("Crab Pot", false).filter(|_| progress.known_crafting.iter().any(|r| r == "Crab Pot"));
    match recipe.filter(|r| from_chest(world, storage, &r.ingredients).is_some()) {
        Some(r) => out.push(fetching(r.ingredients.clone(), Box::new(Craft::new("Crab Pot", false, 1)))),
        None if world.player.skills.fishing >= 3 && world.player.money >= POT_PRICE + CUSHION * 2 => {
            if let Some(s) = Shopping::new("FishShop", vec![Want::id(crabpot::CRAB_POT, 1, POT_PRICE)]) {
                out.push(Box::new(s));
            }
        }
        None => {}
    }
}

/// The processing machines set up on the farm: (the name its place is remembered under, recipe, what it makes).
pub const MACHINES: [(&str, &str, &str); 9] = [
    ("mayonnaise", "Mayonnaise Machine", "(BC)24"),
    // wool into cloth, truffles into oil
    ("loom", "Loom", "(BC)17"),
    ("oil_maker", "Oil Maker", "(BC)19"),
    ("preserves_jar", "Preserves Jar", "(BC)15"),
    ("bee_house", "Bee House", "(BC)10"),
    ("keg", "Keg", "(BC)12"),
    ("cheese_press", "Cheese Press", "(BC)16"),
    ("preserves_jar2", "Preserves Jar", "(BC)15"),
    ("keg2", "Keg", "(BC)12"),
];

/// The chests after the first.
const CHESTS: [&str; 8] = ["chest2", "chest3", "chest4", "chest5", "chest6", "chest7", "chest8", "chest9"];

/// Where the bot remembers setting something down.
fn built_keys() -> impl Iterator<Item = &'static str> {
    ["chest", "furnace", "scarecrow"].into_iter().chain(CHESTS).chain(MACHINES.iter().map(|m| m.0))
}

/// What a crab pot costs at Willy's.
const POT_PRICE: i64 = 1500;

/// Today's errands, in the order to run them.
pub fn errands(world: &World, data: &GameData, progress: &Progress, storage: Option<&Storage>, mem: &mut Memory, farm: Option<&Grid>) -> Vec<Box<dyn Task>> {
    let mut out: Vec<Box<dyn Task>> = Vec::new();
    let money = world.player.money;
    // what is carried and what is stored
    let all = world.with_stored(storage);
    let clock = &world.clock;
    // the story
    if progress.has("ccDoorUnlock") && !progress.center.unlocked && clock.time < 1700 && !calendar::festival_at(clock, "Town") {
        out.push(Box::new(Visit::new("open the Community Center", GoTo::location("CommunityCenter"))));
    }
    if progress.has("ccIntroSeen") && !progress.has("wizardJunimoNote") && !progress.center.can_read && !progress.center.joja && !calendar::festival_at(clock, "Town") {
        out.push(Box::new(FirstNote::new()));
    }
    if progress.has("wizardJunimoNote") && !progress.center.can_read {
        out.push(Box::new(Visit::new("see the Wizard", GoTo::location("WizardHouse"))));
    }
    // Willy hands over his old rod the first time the player comes to the beach in the daytime, from day 2
    if world.tool(Tool::FishingRod).is_none() && !progress.has("rodGiven") && clock.days_played >= 2 && clock.time < 1700 && !calendar::festival_at(clock, "Beach") {
        out.push(Box::new(Visit::new("meet Willy at the beach", GoTo::location("Beach"))));
    }
    // donations
    // a few geodes in stock: Clint breaks them, and the museum takes what is inside
    let geodes: Vec<(String, i64)> = GEODES.iter().map(|id| (id.to_string(), all.count(id))).filter(|(_, n)| *n > 0).collect();
    let count: i64 = geodes.iter().map(|(_, n)| n).sum();
    if count >= GEODE_TRIP && !progress.museum.missing.is_empty() && money >= count * GEODE_PRICE + CUSHION {
        out.extend(Geodes::new().map(|g| {
            // (geodes and what comes out of them want slots)
            let tidy = Box::new(Tidy::new(Keep::build(world, data, progress, storage.is_some()), false));
            let trip = fetching(geodes, Box::new(g));
            Box::new(Sequence { label: trip.name(), tasks: vec![tidy, trip] }) as Box<dyn Task>
        }));
    }
    if all.items().any(|i| progress.museum.is_missing(&i.id)) {
        let needs: Vec<(String, i64)> = storage.iter().flat_map(|s| &s.items).filter(|i| progress.museum.is_missing(&i.id)).map(|i| (i.bare_id().to_string(), 1)).collect();
        out.push(fetching(needs, Box::new(Museum::new())));
    }
    // an area whose board could not be reached lately is passed over
    let dry = crate::tasks::donate::dry_areas(mem, world.clock.days_played);
    let areas: Vec<usize> = bundle_areas(&all, data, progress).into_iter().filter(|a| !dry.iter().any(|d| crate::tasks::donate::AREAS.get(*a).is_some_and(|n| n == d))).collect();
    if !areas.is_empty() {
        let states = bundles::states(&data.bundles, &progress.center.bundles);
        let needs: Vec<(String, i64)> = states.iter().flat_map(|s| s.wanted()).filter(|it| !it.is_gold()).map(|it| (it.id.clone(), it.count)).collect();
        // (what is fetched for the boards wants slots)
        let tidy = Box::new(Tidy::new(Keep::build(world, data, progress, storage.is_some()), false));
        let trip = fetching(needs, Box::new(Bundles::new(areas)));
        out.push(Box::new(Sequence { label: trip.name(), tasks: vec![tidy, trip] }));
    }
    // purchases: room to carry things comes first
    if backpack_due(world).is_some() {
        out.extend(Service::new("Backpack", "buy a bigger backpack", &["Purchase"]).map(|s| Box::new(s) as Box<dyn Task>));
    }
    // bait for a rod that takes it
    if let Some(on_rod) = world.tool(Tool::FishingRod).and_then(|r| r.bait) {
        let carried: i64 = world.items().filter(|i| i.category == category::BAIT).map(|i| i.stack).sum();
        if on_rod + carried < 20 && money >= 1000 {
            let tidy = Box::new(Tidy::new(Keep::build(world, data, progress, storage.is_some()), false));
            out.extend(Shopping::new("FishShop", vec![Want::id("(O)685", 50, 300)]).map(|s| Box::new(Sequence { label: s.name(), tasks: vec![tidy, Box::new(s)] }) as Box<dyn Task>));
        }
    }
    if let Some(rod) = world.tool(Tool::FishingRod) {
        let fishing = world.player.skills.fishing;
        let want = if fishing >= 6 && !rod.name.contains("Iridium") && money >= 7500 + 5000 {
            Some(("Iridium Rod", 7500))
        // the Fiberglass Rod takes bait, which about doubles the catch: it pays for itself in days
        } else if fishing >= 2 && (rod.name.contains("Bamboo") || rod.name.contains("Training")) && money - backpack_due(world).unwrap_or(0) >= 1800 + BACKPACK_CUSHION {
            Some(("Fiberglass Rod", 1800))
        } else {
            None
        };
        if let Some((name, price)) = want {
            out.extend(Shopping::new("FishShop", vec![Want::named(name, 1, price)]).map(|s| Box::new(s) as Box<dyn Task>));
        }
    }
    // the hardest-hitting weapon put away in a chest comes back into the pack (the monster hunts want it)
    if let Some(s) = storage {
        let carried = world.weapon().map_or(0, |w| w.damage);
        if let Some(best) = s.items.iter().filter(|i| i.tool == Some(Tool::Weapon) && !i.name.contains("Scythe") && i.damage > carried).max_by_key(|i| i.damage) {
            let tidy = Box::new(Tidy::new(Keep::build(world, data, progress, true), false));
            out.push(Box::new(Sequence { label: format!("fetch the {}", best.name), tasks: vec![tidy, Box::new(Fetch::new(vec![(best.id.clone(), 1)]))] }));
        }
    }
    // a real sword for the deeper floors, in place of the one Marlon gave away
    if let Some((name, price)) = sword_to_buy(world) {
        // (a slot for it first)
        let tidy = Box::new(Tidy::new(Keep::build(world, data, progress, storage.is_some()), false));
        out.extend(Shopping::new("AdventureShop", vec![Want::named(name, 1, price)]).map(|s| Box::new(Sequence { label: s.name(), tasks: vec![tidy, Box::new(s)] }) as Box<dyn Task>));
    }
    // the Secret Woods: a steel axe opens the way, and the stumps in there grow back every day
    if world.tool(Tool::Axe).is_some_and(|a| a.level >= 2) && !progress.has("beenToWoods") {
        out.push(Box::new(OpenWoods::default()));
    }
    if world.tool(Tool::Axe).is_some_and(|a| a.level >= 1) && progress.has("beenToWoods") && all.count("709") < 30 {
        out.push(Box::new(Lumber::new("Woods", 1500, 0.4)));
    }
    // fiber short with recipes waiting on it: a while with the scythe among the weeds
    // (only for a recipe whose other materials are all at hand: a tent kit waiting on cloth is no reason to cut weeds)
    let wants_fiber = |name: &String| {
        data.recipes.get(name, false).is_some_and(|r| {
            r.ingredients.iter().any(|(id, n)| id == "771" && all.count("771") < *n) && r.ingredients.iter().filter(|(id, _)| id != "771").all(|(id, n)| Recipe::have(&all, id) >= *n)
        })
    };
    if progress.crafting.missing.iter().any(|n| progress.known_crafting.contains(n) && wants_fiber(n)) {
        out.push(Box::new(Lumber::fiber("Farm", 1100, 0.5)));
    }
    // an upgraded tool waits at Clint's until it is asked for
    if world.player.upgrading.as_ref().is_some_and(|(_, days)| *days <= 0) {
        // (with a slot free to take it in)
        let tidy = Box::new(Tidy::new(Keep::build(world, data, progress, storage.is_some()), false));
        out.extend(Collect::new().map(|c| Box::new(Sequence { label: c.name(), tasks: vec![tidy, Box::new(c)] }) as Box<dyn Task>));
    }
    // short of bars: ore (and coal) from Clint, smelted at home
    let wants = ore_to_buy(&all);
    if !wants.is_empty() {
        out.extend(Shopping::new("Blacksmith", wants).map(|s| Box::new(s) as Box<dyn Task>));
    }
    if let Some((name, gold, bar)) = upgrade_choice(&all) {
        let needs = vec![(bar.to_string(), 5)];
        if from_chest(world, storage, &needs).is_some() {
            out.extend(Shopping::new("ClintUpgrade", vec![Want::named(&name, 1, gold)]).map(|s| fetching(needs, Box::new(s))));
        }
    }
    // a day in the desert, every third day while anything there is wanted
    if let Some(trip) = crate::plan::activities::desert_trip(&all, data, progress, &Keep::build(&all, data, progress, storage.is_some())) {
        if let crate::plan::activities::Kind::Desert { gift, seeds, fish } = trip.kind {
            let wants = seeds.iter().map(|s| Want::named(s, crate::tasks::bus::SEED_SAMPLE, 3000)).collect();
            let tidy = Box::new(Tidy::new(Keep::build(world, data, progress, storage.is_some()), false));
            out.push(Box::new(crate::tasks::bus::DesertTrip::new(Some(tidy), gift, wants, crate::tasks::bus::TRIP_UNTIL, fish)));
        }
    }
    // gifts: villagers short of their best want two a week each; when the stock of everyday gifts is short, the
    // Saloon's salad (liked by nearly everyone) makes it up
    let unmaxed = progress.friends_to_max().filter(|f| f.met && f.gifts_week < 2).count() as i64;
    if unmaxed >= GIFT_SHOP_FRIENDS && money >= GIFT_SHOP_MONEY {
        let keep_all = Keep::build(&all, data, progress, storage.is_some());
        let stocked: i64 = keep_all.stock.iter().map(|id| all.count(id)).sum();
        let short = (unmaxed - stocked).min(GIFT_SHOP_MOST);
        if short > 0 {
            let tidy = Box::new(Tidy::new(Keep::build(world, data, progress, storage.is_some()), false));
            out.extend(Shopping::new("Saloon", vec![Want::named("Salad", short, short * SALAD_PRICE)]).map(|s| Box::new(Sequence { label: s.name(), tasks: vec![tidy, Box::new(s)] }) as Box<dyn Task>));
        }
    }
    // (the Saloon's recipes hardly change: a look on Fridays)
    if progress.known_cooking.len() < progress.cooking.total() as usize && money >= 3000 && clock.weekday() == 5 {
        out.extend(Shopping::new("Saloon", vec![Want::recipes((money - CUSHION) / 3)]).map(|s| Box::new(s) as Box<dyn Task>));
    }
    // Robin's crafting recipes (floors, braziers, lamp posts): cheap, and each counts once made. A look every Monday.
    if progress.known_crafting.len() < progress.crafting.total() as usize && money >= 3000 && clock.weekday() == 1 {
        out.extend(Shopping::new("Carpenter", vec![Want::recipes((money - CUSHION) / 4)]).map(|s| Box::new(s) as Box<dyn Task>));
    }
    if world.player.has("rusty_key") && !progress.stardrop("CF_Sewer") && money >= 20000 + 5000 {
        out.extend(Shopping::new("ShadowShop", vec![Want::named("Stardrop", 1, 20000)]).map(|s| Box::new(s) as Box<dyn Task>));
    }
    if world.player.house == 0 && world.player.house_upgrade_days <= 0 && money >= 10000 + CUSHION {
        let needs = vec![("388".to_string(), 450)];
        if from_chest(world, storage, &needs).is_some() {
            out.extend(Service::new("Carpenter", "have Robin upgrade the house", &["Upgrade", "Yes"]).map(|s| fetching(needs, Box::new(s))));
        }
    }
    livestock(world, progress, storage, Keep::build(world, data, progress, storage.is_some()), &mut out);
    if let Some(farm) = farm {
        orchard(world, progress, mem, farm, Keep::build(world, data, progress, storage.is_some()), &mut out);
    }
    // the farm's chest, furnace and scarecrow first (they want materials the other recipes would use up)
    if let Some(farm) = farm {
        // a day lost to a crash or restart takes what was set down in it: forget what is not standing
        for key in built_keys() {
            if let Some(p) = plot::from_json(&serde_json::json!([mem.recall(key)])).first() {
                if farm.at(p.0, p.1) != Tile::Object {
                    mem.forget(key);
                }
            }
        }
        let plot_tiles: HashSet<Pos> = plot::from_json(mem.recall("plot")).into_iter().collect();
        let home = farm.spot("bin").unwrap_or((farm.w / 2, farm.h / 2));
        let mut taken = plot_tiles.clone();
        taken.extend(plot::from_json(mem.recall(crate::tasks::craft::BAD_SPOTS)));
        for key in built_keys() {
            if let Some(p) = plot::from_json(&serde_json::json!([mem.recall(key)])).first() {
                taken.insert(*p);
            }
        }
        let mut build = |key: &str, recipe: &str, id: &str, near: Pos, out: &mut Vec<Box<dyn Task>>| {
            if !mem.recall(key).is_null() || !progress.known_crafting.iter().any(|r| r == recipe) {
                return;
            }
            let have = world.count(id) > 0;
            let needs = data.recipes.get(recipe, false).filter(|r| from_chest(world, storage, &r.ingredients).is_some()).map(|r| r.ingredients.clone());
            if !have && needs.is_none() {
                return;
            }
            let Some(at) = free_spot(farm, near, &taken) else { return };
            taken.insert(at);
            let mut steps: Vec<Box<dyn Task>> = Vec::new();
            if !have {
                // the morning's harvest may have filled the last slot: ship first
                steps.push(Box::new(Tidy::new(Keep::build(world, data, progress, storage.is_some()), false)));
                steps.push(fetching(needs.unwrap_or_default(), Box::new(Craft::new(recipe, false, 1))));
            }
            let mut place = Place::new(id, "Farm", at);
            place.remember = Some(key.to_string());
            steps.push(Box::new(place));
            out.push(Box::new(Sequence { label: format!("set up a {recipe}"), tasks: steps }));
        };
        build("chest", "Chest", "(BC)130", home, &mut out);
        // another chest once those standing are all but full (nine at most)
        if !mem.recall("chest").is_null() && storage.is_some_and(|s| s.chests.len() < CHESTS.len() + 1 && s.chests.iter().all(|c| s.used(*c) >= CHEST_CROWDED - 2)) {
            if let Some(key) = CHESTS.iter().find(|key| mem.recall(key).is_null()).copied() {
                build(key, "Chest", "(BC)130", home, &mut out);
            }
        }
        build("furnace", "Furnace", "(BC)13", home, &mut out);
        // machines that turn spares into goods for the shipping collection: jelly and pickles, mayonnaise, honey, wine
        // and juice, cheese. One a day: the first the materials are at hand for.
        for (key, recipe, id) in MACHINES {
            if mem.recall(key).is_null() && (world.count(id) > 0 || data.recipes.get(recipe, false).is_some_and(|r| from_chest(world, storage, &r.ingredients).is_some())) {
                build(key, recipe, id, home, &mut out);
                break;
            }
        }
        if plot_tiles.len() >= 15 {
            let centre = plot_tiles.iter().fold((0, 0), |a, p| (a.0 + p.0, a.1 + p.1));
            let centre = (centre.0 / plot_tiles.len() as i64, centre.1 / plot_tiles.len() as i64);
            build("scarecrow", "Scarecrow", "(BC)8", centre, &mut out);
        }
    }
    // the sprinkled field: a quality sprinkler set in the next block while the bars and quartz for one are at hand
    if let Some(farm) = farm {
        crate::plan::irrigation::errand(world, data, progress, storage, mem, farm, &mut out);
    }
    // a tapper on one tree of each kind
    if crate::tasks::tapper::tapped(mem).len() < crate::tasks::tapper::SPECIES.len() && progress.known_crafting.iter().any(|r| r == "Tapper") {
        let set = Box::new(SetTapper::new());
        if world.count(TAPPER) > 0 {
            out.push(set);
        } else if let Some(r) = data.recipes.get("Tapper", false) {
            if all.count(TAPPER) > 0 {
                out.push(fetching(vec![(TAPPER.to_string(), 1)], set));
            } else if from_chest(world, storage, &r.ingredients).is_some() {
                let craft = Box::new(Craft::new("Tapper", false, 1));
                let made = fetching(r.ingredients.clone(), Box::new(Sequence { label: "set a tapper on a tree".to_string(), tasks: vec![craft, set] }));
                let tidy = Box::new(Tidy::new(Keep::build(world, data, progress, storage.is_some()), false));
                out.push(Box::new(Sequence { label: "set a tapper on a tree".to_string(), tasks: vec![tidy, made] }));
            }
        }
    }
    crab_pots(world, data, progress, storage, mem, &mut out);
    // (what is made needs somewhere to go)
    let with_room = |task: Box<dyn Task>| -> Box<dyn Task> {
        let tidy = Box::new(Tidy::new(Keep::build(world, data, progress, storage.is_some()), false));
        Box::new(Sequence { label: task.name(), tasks: vec![tidy, task] })
    };
    // each recipe once (the chest's wood is left alone until it is made)
    let chest_due = mem.recall("chest").is_null() && !out.iter().any(|t| t.name() == "set up a Chest");
    // (and the furnace's stone: bars are what the tools and sprinklers are made of)
    let furnace_due = mem.recall("furnace").is_null() && progress.known_crafting.iter().any(|r| r == "Furnace");
    let mut made = 0;
    // what the recipes planned so far will use up: two of them cannot count on the same bar
    let mut spoken: Vec<(String, i64)> = Vec::new();
    // ingredients a fetch found no room for lately (the pack is full): recipes that need them wait a few days
    let full: Vec<String> = mem.recall("no_room").as_object().map(|o| o.iter().filter(|(_, d)| world.clock.days_played - d.as_i64().unwrap_or(0) < FULL_PACK_DAYS).map(|(id, _)| id.clone()).collect()).unwrap_or_default();
    let no_room = |r: &crate::data::recipes::Recipe| r.ingredients.iter().any(|(id, _)| full.iter().any(|f| f == crate::world::item::bare(id)));
    // recipes that made no room in the pack lately (the craft itself found nothing free)
    let full_recipes: Vec<String> = mem.recall("no_room_recipes").as_object().map(|o| o.iter().filter(|(_, d)| world.clock.days_played - d.as_i64().unwrap_or(0) < FULL_PACK_DAYS).map(|(n, _)| n.clone()).collect()).unwrap_or_default();
    // (what is being set up today gets crafted by that)
    let set_up: Vec<String> = out.iter().filter_map(|t| t.name().strip_prefix("set up a ").map(str::to_string)).collect();
    for name in progress.crafting.missing.iter().filter(|n| progress.known_crafting.contains(n) && n.as_str() != "Chest" && !set_up.contains(n)) {
        if made >= RECIPES_A_DAY {
            break;
        }
        let spends = |what: &str, r: &crate::data::recipes::Recipe| r.ingredients.iter().any(|(id, _)| id == what);
        if full_recipes.iter().any(|n| n == name) {
            continue;
        }
        let axe_due = all.player.upgrading.is_none() && world.tool(Tool::Axe).is_some_and(|a| a.level == 0);
        let Some(r) = data.recipes.get(name, false).filter(|r| !(axe_due && spends("334", r)) && !(chest_due && spends("388", r)) && !(furnace_due && name != "Furnace" && spends("390", r)) && !no_room(r)) else { continue };
        if from_chest(world, storage, &with_spoken(&r.ingredients, &spoken)).is_some() {
            out.push(with_room(fetching(r.ingredients.clone(), Box::new(Craft::new(name, false, 1)))));
            spoken = with_spoken(&r.ingredients, &spoken);
            made += 1;
        }
    }
    if world.player.house >= 1 {
        let mut cooked = 0;
        // gold left for pantry goods
        let mut purse = money - CUSHION;
        let mut pantry: Vec<Want> = Vec::new();
        let pierre_shut = calendar::shop("SeedShop").is_none_or(|s| !s.opens_today(clock));
        let mut dishes: Vec<Box<dyn Task>> = Vec::new();
        for name in &cooking_menu(data, progress, &all) {
            if cooked >= RECIPES_A_DAY {
                break;
            }
            let Some(r) = data.recipes.get(name, true).filter(|r| !no_room(r)) else { continue };
            let wanted = with_spoken(&r.ingredients, &spoken);
            let Some((wants, _)) = pantry_run(world, storage, &wanted) else { continue };
            // what an earlier dish buys already is not bought twice
            let wants: Vec<Want> = wants
                .into_iter()
                .filter_map(|w| {
                    let bought: i64 = pantry.iter().filter(|p| p.id == w.id).map(|p| p.count).sum();
                    let count = w.count - bought;
                    (count > 0).then(|| Want { count, budget: w.budget / w.count * count, ..w })
                })
                .collect();
            let cost: i64 = wants.iter().map(|w| w.budget).sum();
            // a dish that needs the shop waits for a day it opens
            if cost > purse || (!wants.is_empty() && pierre_shut) {
                continue;
            }
            for w in wants {
                match pantry.iter_mut().find(|p| p.id == w.id) {
                    Some(p) => {
                        p.count += w.count;
                        p.budget += w.budget;
                    }
                    None => pantry.push(w),
                }
            }
            dishes.push(with_room(fetching(r.ingredients.clone(), Box::new(Craft::new(name, true, 1)))));
            spoken = wanted;
            purse -= cost;
            cooked += 1;
        }
        // one trip to Pierre's, early in the day, with the dishes held until it is done
        match Shopping::new("SeedShop", pantry).filter(|s| !s.wants.is_empty()) {
            Some(shop) => {
                let at = shop.not_before().unwrap_or(0);
                // (room for what is bought first: a full pack has the shop refuse the flour, and every dish after it fails)
                let tidy = Box::new(Tidy::new(Keep::build(world, data, progress, storage.is_some()), false));
                let mut front: Vec<Box<dyn Task>> = vec![Box::new(Sequence { label: shop.name(), tasks: vec![tidy, Box::new(shop)] })];
                front.extend(dishes.into_iter().map(|task| Box::new(Waits { at, task }) as Box<dyn Task>));
                out.splice(0..0, front);
            }
            None => out.extend(dishes),
        }
    }
    out
}

/// The dishes to cook, in order: each known one never cooked, and before it any known dish it is made with that is not
/// at hand (hashbrowns for a Dish o' the Sea: cooked again, though it counts already). The dish itself waits for a
/// later day, when the one it is made with is there.
pub fn cooking_menu(data: &GameData, progress: &Progress, all: &World) -> Vec<String> {
    let mut menu: Vec<String> = Vec::new();
    for name in progress.cooking.missing.iter().filter(|n| progress.known_cooking.contains(n)) {
        let Some(r) = data.recipes.get(name, true) else { continue };
        for (id, n) in &r.ingredients {
            let sub = data.recipes.making(id).filter(|s| s.cooking && s.name != *name && progress.known_cooking.contains(&s.name));
            if let Some(sub) = sub.filter(|_| Recipe::have(all, id) < *n) {
                if !menu.contains(&sub.name) {
                    menu.push(sub.name.clone());
                }
            }
        }
        if !menu.contains(name) {
            menu.push(name.clone());
        }
    }
    menu
}

/// `needs` on top of what is already spoken for.
fn with_spoken(needs: &[(String, i64)], spoken: &[(String, i64)]) -> Vec<(String, i64)> {
    let mut out = spoken.to_vec();
    for (id, n) in needs {
        match out.iter_mut().find(|(o, _)| o == id) {
            Some((_, m)) => *m += n,
            None => out.push((id.clone(), *n)),
        }
    }
    out
}

/// What Pierre sells all year that dishes are made with: (bare id, price).
const PANTRY: [(&str, i64); 5] = [("245", 100), ("246", 100), ("247", 200), ("419", 200), ("423", 200)];

/// What to buy at Pierre's for a dish and what it costs, when everything else it takes is carried or stored.
pub fn pantry_run(world: &World, storage: Option<&Storage>, ingredients: &[(String, i64)]) -> Option<(Vec<Want>, i64)> {
    let all = world.with_stored(storage);
    let mut wants = Vec::new();
    let mut cost = 0;
    for (id, n) in ingredients {
        let short = n - Recipe::have(&all, id);
        if short <= 0 {
            continue;
        }
        let (_, price) = PANTRY.iter().find(|(p, _)| p == id)?;
        wants.push(Want::id(&format!("(O){id}"), short, short * price));
        cost += short * price;
    }
    Some((wants, cost))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::data::bundles::BundleSet;
    use crate::world::Item;
    use serde_json::json;

    #[test]
    fn upgrades_in_order() {
        assert_eq!(next_upgrade(Tool::Pickaxe, 0), Some(("Copper Pickaxe".to_string(), 2000, "334")));
        assert_eq!(next_upgrade(Tool::WateringCan, 3).unwrap().0, "Iridium Watering Can");
        assert_eq!(next_upgrade(Tool::Axe, 4), None);
        let w = World::parse(&json!({"time": {"day": 10, "season": "spring"}, "player": {"money": 5000}, "inventory": [
            {"slot": 0, "id": "(T)Pickaxe", "type": "tool", "tool": "Pickaxe", "level": 0},
            {"slot": 1, "id": "(T)WateringCan", "type": "tool", "tool": "WateringCan", "level": 0},
            {"slot": 2, "id": "(O)334", "type": "object", "stack": 5}
        ]}));
        assert_eq!(upgrade_choice(&w).unwrap().0, "Copper Pickaxe");
        let mut busy = w.clone();
        busy.player.upgrading = Some(("Pickaxe".to_string(), 2));
        assert!(upgrade_choice(&busy).is_none());
    }

    #[test]
    fn a_spot_off_the_paths() {
        let g = Grid::from_rows("Farm", &["##########", "#........#", "#........#", "#........#", "#........#", "##########"]);
        let at = free_spot(&g, (2, 2), &HashSet::new()).unwrap();
        assert!(distance(at, (2, 2)) >= 2);
        assert!(g.neighbours(at).all(|n| g.passable(n.0, n.1)));
    }

    #[test]
    fn what_comes_out_of_the_chest() {
        let w = World::parse(&json!({"inventory": [{"slot": 0, "id": "(O)388", "type": "object", "stack": 20}]}));
        let chest = Storage { at: (1, 1), items: vec![Item::parse(&json!({"id": "(O)388", "type": "object", "stack": 100})).unwrap()], ..Default::default() };
        let need = |n| vec![("388".to_string(), n)];
        assert_eq!(from_chest(&w, Some(&chest), &need(15)), Some(vec![]));
        assert_eq!(from_chest(&w, Some(&chest), &need(50)), Some(vec![("(O)388".to_string(), 30)]));
        assert_eq!(from_chest(&w, Some(&chest), &need(150)), None);
        assert_eq!(from_chest(&w, None, &need(50)), None);
    }

    #[test]
    fn pantry_goods_are_bought_for_a_dish() {
        let w = World::parse(&json!({"inventory": [{"slot": 0, "id": "(O)192", "type": "object", "stack": 2}]}));
        let hashbrowns = vec![("192".to_string(), 1), ("247".to_string(), 1)];
        assert_eq!(pantry_run(&w, None, &hashbrowns), Some((vec![Want::id("(O)247", 1, 200)], 200)));
        let radish_salad = vec![("264".to_string(), 1), ("247".to_string(), 1)];
        assert_eq!(pantry_run(&w, None, &radish_salad), None, "no radish to be had");
    }

    #[test]
    fn a_better_sword_once_deep_enough() {
        let w = |deepest: i64, name: &str| World::parse(&json!({"player": {"money": 20000, "deepest_mine": deepest}, "inventory": [{"slot": 0, "id": "(W)0", "name": name, "type": "weapon"}]}));
        assert_eq!(sword_to_buy(&w(50, "Rusty Sword")), Some(("Claymore", 2000)));
        assert_eq!(sword_to_buy(&w(30, "Rusty Sword")), None);
        assert_eq!(sword_to_buy(&w(90, "Obsidian Edge")), None);
    }

    #[test]
    fn copper_for_the_axe() {
        let w = World::parse(&json!({"player": {"money": 19000}, "inventory": [
            {"slot": 0, "id": "(T)Axe", "type": "tool", "tool": "Axe"},
            {"slot": 1, "id": "(O)334", "type": "object", "stack": 3},
            {"slot": 2, "id": "(O)382", "type": "object", "stack": 9}
        ]}));
        assert_eq!(ore_to_buy(&w)[0], Want::id("(O)378", 10, 750));
        let mut later = w.clone();
        later.clock.year = 2;
        assert_eq!(ore_to_buy(&later)[0], Want::id("(O)378", 10, 1500), "Clint's second-year price");
    }

    #[test]
    fn fruit_trees_want_open_ground() {
        let g = Grid::from_rows("Farm", &["#########", "#,,,,,,,#", "#,,,,,,,#", "#,,,,,,,#", "#,,,,,,,#", "#,,,,,,,#", "#,,,,,,,#", "#########"]);
        let at = orchard_spot(&g, (1, 1), &HashSet::new()).unwrap();
        assert_eq!(at, (3, 3), "two tiles clear every way");
        assert!(orchard_spot(&g, (1, 1), &HashSet::from([(3, 3), (4, 3), (5, 3), (3, 4), (4, 4), (5, 4)])).is_none());
    }

    #[test]
    fn buildings_in_order() {
        let have = |kinds: &[&str]| Progress { housing: kinds.iter().map(|k| crate::data::perfection::Housing { kind: k.to_string(), ..Default::default() }).collect(), ..Progress::default() };
        assert_eq!(next_housing(&have(&["Coop", "Barn"])).map(|h| h.0), Some("Big Coop"));
        assert_eq!(next_housing(&have(&["Big Coop", "Barn"])).map(|h| h.0), Some("Big Barn"));
        assert_eq!(next_housing(&have(&["Deluxe Coop", "Deluxe Barn"])), None);
        assert!(at_least("Deluxe Coop", "Coop") && !at_least("Coop", "Big Coop") && !at_least("Big Barn", "Big Coop"));
    }

    #[test]
    fn dishes_made_with_dishes_cook_those_first() {
        let data = GameData {
            recipes: crate::data::recipes::Recipes::parse(
                &json!({"Dish O' The Sea": {"ingredients": [["131", 2], ["210", 1]], "yields": "242"}, "Hashbrowns": {"ingredients": [["192", 1], ["247", 1]], "yields": "210"}}),
                &json!({}),
            ),
            ..GameData::default()
        };
        let p = Progress::parse(&json!({"cooking": {"done": ["Hashbrowns"], "missing": ["Dish O' The Sea"], "known": ["Hashbrowns", "Dish O' The Sea"]}}));
        assert_eq!(cooking_menu(&data, &p, &World::default()), vec!["Hashbrowns".to_string(), "Dish O' The Sea".to_string()]);
        let held = World::parse(&json!({"inventory": [{"slot": 0, "id": "(O)210", "type": "object", "stack": 1}]}));
        assert_eq!(cooking_menu(&data, &p, &held), vec!["Dish O' The Sea".to_string()]);
    }

    #[test]
    fn two_recipes_cannot_count_on_one_bar() {
        let spoken = with_spoken(&[("335".to_string(), 1)], &[]);
        assert_eq!(with_spoken(&[("335".to_string(), 2)], &spoken), vec![("335".to_string(), 3)]);
    }

    #[test]
    fn bundles_that_can_be_filled() {
        let data = GameData {
            bundles: BundleSet::parse(&json!({"Pantry/0": "Spring Crops/O 465 20/24 1 0 188 1 0/0//Spring Crops", "Vault/23": "2,500g/O 220 3/-1 2500 2500/4/1"})),
            ..GameData::default()
        };
        let w = World::parse(&json!({"player": {"money": 5000}, "inventory": [{"slot": 0, "id": "(O)24", "type": "object", "stack": 1}]}));
        let mut p = Progress::parse(&json!({"cc": {"unlocked": true, "can_read": true}}));
        assert_eq!(bundle_areas(&w, &data, &p), vec![0, 4]);
        p.center.can_read = false;
        assert!(bundle_areas(&w, &data, &p).is_empty());
    }
}
