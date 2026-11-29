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
use crate::tasks::shop::{Service, Shopping, Want};
use crate::tasks::tapper::{SetTapper, TAPPER};
use crate::tasks::upkeep::{shortfall, Fetch, Tidy, Visit};
use crate::plan::keep::Keep;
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
/// Most recipes crafted or cooked in one morning (each is a short trip at most).
pub const RECIPES_A_DAY: usize = 6;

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
    let order = [(Tool::Pickaxe, true), (Tool::Axe, world.tool(Tool::Axe).is_some_and(|a| a.level < 2)), (Tool::WateringCan, quiet), (Tool::Hoe, quiet), (Tool::Axe, true)];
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
            && farm.neighbours(p).filter(|n| farm.passable(n.0, n.1)).count() == 4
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
fn fetching(needs: Vec<(String, i64)>, task: Box<dyn Task>) -> Box<dyn Task> {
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
            out.push(Box::new(s));
        }
    }
    if !pots.is_empty() {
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
        out.push(fetching(vec![("710".to_string(), 1)], Box::new(SetPot::new(site))));
    }
    if have > 0 || spare == 0 {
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

/// Preserves jars kept on the farm, by the names their places are remembered under.
pub const JARS: [&str; 3] = ["preserves_jar", "preserves_jar2", "preserves_jar3"];
/// What the bot sets down on the farm and remembers.
const BUILT: [&str; 6] = ["chest", "furnace", "scarecrow", JARS[0], JARS[1], JARS[2]];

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
        out.extend(Geodes::new().map(|g| fetching(geodes, Box::new(g))));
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
        out.push(fetching(needs, Box::new(Bundles::new(areas))));
    }
    // purchases: room to carry things comes first
    if backpack_due(world).is_some() {
        out.extend(Service::new("Backpack", "buy a bigger backpack", &["Purchase"]).map(|s| Box::new(s) as Box<dyn Task>));
    }
    // bait for a rod that takes it
    if let Some(on_rod) = world.tool(Tool::FishingRod).and_then(|r| r.bait) {
        let carried: i64 = world.items().filter(|i| i.category == category::BAIT).map(|i| i.stack).sum();
        if on_rod + carried < 20 && money >= 1000 {
            out.extend(Shopping::new("FishShop", vec![Want::id("(O)685", 50, 300)]).map(|s| Box::new(s) as Box<dyn Task>));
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
    if let Some((name, gold, bar)) = upgrade_choice(&all) {
        let needs = vec![(bar.to_string(), 5)];
        if from_chest(world, storage, &needs).is_some() {
            out.extend(Shopping::new("ClintUpgrade", vec![Want::named(&name, 1, gold)]).map(|s| fetching(needs, Box::new(s))));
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
    // the farm's chest, furnace and scarecrow first (they want materials the other recipes would use up)
    if let Some(farm) = farm {
        // a day lost to a crash or restart takes what was set down in it: forget what is not standing
        for key in BUILT {
            if let Some(p) = plot::from_json(&serde_json::json!([mem.recall(key)])).first() {
                if farm.at(p.0, p.1) != Tile::Object {
                    mem.forget(key);
                }
            }
        }
        let plot_tiles: HashSet<Pos> = plot::from_json(mem.recall("plot")).into_iter().collect();
        let home = farm.spot("bin").unwrap_or((farm.w / 2, farm.h / 2));
        let mut taken = plot_tiles.clone();
        for key in BUILT {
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
        build("furnace", "Furnace", "(BC)13", home, &mut out);
        // jelly and pickles for the shipping collection, from whatever fruit and vegetables are to spare
        // (one a day: the next one is planned once this one stands)
        if let Some(key) = JARS.iter().find(|key| mem.recall(key).is_null()).copied() {
            build(key, "Preserves Jar", "(BC)15", home, &mut out);
        }
        if plot_tiles.len() >= 15 {
            let centre = plot_tiles.iter().fold((0, 0), |a, p| (a.0 + p.0, a.1 + p.1));
            let centre = (centre.0 / plot_tiles.len() as i64, centre.1 / plot_tiles.len() as i64);
            build("scarecrow", "Scarecrow", "(BC)8", centre, &mut out);
        }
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
                out.push(fetching(r.ingredients.clone(), Box::new(Sequence { label: "set a tapper on a tree".to_string(), tasks: vec![craft, set] })));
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
        let Some(r) = data.recipes.get(name, false).filter(|r| !(chest_due && spends("388", r)) && !(furnace_due && name != "Furnace" && spends("390", r)) && !no_room(r)) else { continue };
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
        for name in progress.cooking.missing.iter().filter(|n| progress.known_cooking.contains(n)) {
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
                let mut front: Vec<Box<dyn Task>> = vec![Box::new(shop)];
                front.extend(dishes.into_iter().map(|task| Box::new(Waits { at, task }) as Box<dyn Task>));
                out.splice(0..0, front);
            }
            None => out.extend(dishes),
        }
    }
    out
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
        let chest = Storage { at: (1, 1), items: vec![Item::parse(&json!({"id": "(O)388", "type": "object", "stack": 100})).unwrap()] };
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
