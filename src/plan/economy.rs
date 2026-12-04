//! Gold for the gold clock and the obelisks: more machines turning the farm's spares into artisan goods (jam and
//! pickles, wine and juice sell for two to three times the crop). Once the milestones' two jars and kegs stand, more
//! preserves jars and kegs are made and set down, one a day while their materials are at hand, up to [`MOST`] each.
//! Also what is bought of Clint: ore to smelt at home ([`ore_to_buy`]) and the tools' upgrades (`upgrade_choice`).

use std::collections::HashSet;

use crate::data::perfection::Progress;
use crate::data::GameData;
use crate::plan::keep::Keep;
use crate::plan::milestones::{claimed, fetching, free_spot, from_chest, with_spoken, CUSHION, FULL_PACK_DAYS};
use crate::tasks::crabpot::{self, SetPot, TendPots, SITES};
use crate::tasks::craft::{Craft, Place};
use crate::tasks::shop::Shopping;
use crate::tasks::shop::Want;
use crate::tasks::upkeep::Tidy;
use crate::tasks::{plot, Memory, Sequence, Task};
use crate::world::map::{Grid, Tile};
use crate::world::{Pos, Storage, Tool, World};

/// The machines made beyond the first ones: (remembered as, recipe, item, at most). The dehydrator and the fish
/// smoker make the shipping collection's dried and smoked goods and what the raccoons ask for; a few of each do.
/// (Once the collections were done the farm's gold was all that was left to grow, and the machines are what grow it:
/// a starfruit is 950 gold raw, 1,580 dried, 2,170 in a jar and 3,150 in a keg. The kegs are as many as the oak
/// resin allows, the dehydrators as the fire quartz does; the crystalariums copy diamonds from the battery packs.)
const MORE: [(&str, &str, &str, usize); 6] = [
    ("jar", "Preserves Jar", "(BC)15", MOST),
    ("keg", "Keg", "(BC)12", MOST),
    ("dehydrator", "Dehydrator", "(BC)Dehydrator", DEHYDRATORS),
    ("crystalarium", "Crystalarium", "(BC)21", CRYSTALARIUMS),
    ("smoker", "Fish Smoker", "(BC)FishSmoker", 2),
    ("seedmaker", "Seed Maker", "(BC)25", SEED_MAKERS),
];
/// Of each, at most.
/// (Thirty: at twelve, a field of 260 tiles sent its melons and starfruit raw to the bin, a jar turning a melon's 250
/// gold into 550 and a starfruit's 750 into 1,550. A hundred and twenty once gold is all that is left to grow.)
pub const MOST: usize = 120;
/// Dehydrators at most: five fruit a day each, a day's thousand gold and more of starfruit or ancient fruit.
const DEHYDRATORS: usize = 60;
/// Crystalariums at most (a battery pack each), copying diamonds.
const CRYSTALARIUMS: usize = 60;
/// Seed makers at most: the ancient fruit's seeds, two a fruit, for the field's own ancient fruit.
const SEED_MAKERS: usize = 24;
/// Machines set up in one morning at most.
const MACHINES_A_DAY: usize = 8;

/// The names extra machines are remembered under: `jar_extra3`, `keg_extra3` ... (the first two of each are the
/// milestones' own).
fn key(kind: &str, n: usize) -> String {
    format!("{kind}_extra{n}")
}

/// Every extra machine remembered, with where it stands.
pub fn extra_machines(mem: &Memory) -> Vec<(String, Pos)> {
    let mut out = Vec::new();
    for (kind, _, _, _) in MORE {
        for n in 3..=MOST {
            let k = key(kind, n);
            if let Some(p) = mem.recall_tile(&k).as_ref() {
                out.push((k, *p));
            }
        }
    }
    out
}

/// What is always kept is kept up to so many, the rest sold: the island's fruit (the obelisk's ten bananas long
/// given), the monsters' leavings, the coffee beans (a few rows of them for the drink), sap. (A thousand bananas,
/// eleven hundred pieces of bug meat, a thousand of slime and seven hundred coffee beans filled the eight chests and the
/// pack, and the fruit salad's apricot could not be carried to the kitchen.)
/// (And the bars beyond what the machines and sprinklers still to be made take: seven hundred iridium bars, nine
/// hundred of gold and of iron lay in the chests, a million gold at the smith's prices.)
const HOARDS: [(&str, i64); 10] = [("91", 30), ("88", 60), ("90", 30), ("433", 60), ("92", 400), ("771", 400), ("337", 300), ("336", 400), ("335", 250), ("334", 250)];
/// The monsters' leavings (bug meat, slime, wings, essences) kept of each.
const LOOT_KEPT: i64 = 150;

/// How many of an item always kept are kept at most, if there is a limit.
pub fn hoard_cap(item: &crate::world::Item) -> Option<i64> {
    let id = item.bare_id();
    HOARDS.iter().find(|(h, _)| *h == id).map(|(_, n)| *n).or_else(|| (item.category == crate::world::item::category::MONSTER_LOOT).then_some(LOOT_KEPT))
}

/// Furnaces kept at most: one smelts two bars a day (it is fed morning and evening), and a field of sprinklers wants
/// bars by the dozen.
pub const FURNACES: usize = 10;
/// Loads of ore waiting (five of a kind) for each furnace standing before another is worth its copper.
const BACKLOG: i64 = 2;

/// Memory key of the nth extra furnace.
fn furnace_key(n: usize) -> String {
    format!("furnace_extra{n}")
}

/// Furnaces standing, as remembered.
pub fn furnaces(mem: &Memory) -> usize {
    usize::from(!mem.recall("furnace").is_null()) + (2..=FURNACES).filter(|n| !mem.recall(&furnace_key(*n)).is_null()).count()
}

/// Another furnace, while ore piles up faster than those standing smelt it (or one is lying in a chest).
fn more_furnaces(
    world: &World,
    data: &GameData,
    progress: &Progress,
    storage: Option<&Storage>,
    mem: &mut Memory,
    farm: &Grid,
    taken: &HashSet<Pos>,
    spoken: &mut Vec<(String, i64)>,
) -> Option<Box<dyn Task>> {
    const ITEM: &str = "(BC)13";
    for n in 2..=FURNACES {
        let k = furnace_key(n);
        if mem.recall_tile(&k).as_ref().is_some_and(|p| farm.at(p.0, p.1) != Tile::Object) {
            mem.forget(&k);
        }
    }
    let standing = furnaces(mem);
    if mem.recall("furnace").is_null() || standing >= FURNACES || !progress.known_crafting.iter().any(|r| r == "Furnace") {
        return None;
    }
    let all = world.with_stored(storage);
    let loads: i64 = ["378", "380", "384", "386"].iter().map(|ore| all.count(ore) / 5).sum();
    let spare = all.count(ITEM) > 0;
    let needs = data.recipes.get("Furnace", false).map(|r| r.ingredients.clone()).unwrap_or_default();
    // (made only out of ore beyond what waits to be smelted: the furnace itself takes twenty copper ore)
    let worth = loads >= BACKLOG * standing as i64 + 4 && !needs.is_empty() && from_chest(world, storage, &crate::plan::milestones::claimed(&needs, spoken)).is_some();
    if !spare && !worth {
        return None;
    }
    let n = (2..=FURNACES).find(|n| mem.recall(&furnace_key(*n)).is_null())?;
    let home = farm.spot("bin").unwrap_or((farm.w / 2, farm.h / 2));
    let at = free_spot(farm, home, taken)?;
    let mut steps: Vec<Box<dyn Task>> = vec![Box::new(Tidy::new(Keep::build(world, data, progress, storage.is_some()), false))];
    let mut place = Place::new(ITEM, "Farm", at);
    place.remember = Some(furnace_key(n));
    if spare {
        steps.push(fetching(vec![(ITEM.to_string(), 1)], Box::new(place)));
    } else {
        *spoken = crate::plan::milestones::with_spoken(&needs, spoken);
        steps.push(fetching(needs, Box::new(Craft::new("Furnace", false, 1))));
        steps.push(Box::new(place));
    }
    crate::log_info!(crate::logging::Logger::new("sdvbot.economy"), "another Furnace ({standing} so far, {loads} loads of ore waiting) at {at:?}");
    Some(Box::new(Sequence { label: "set up another Furnace".to_string(), tasks: steps }))
}

/// The eight rarecrows (the Fair's, Spirit's Eve's, the casino's, the Festival of Ice's, the Flower Dance's, the
/// Dwarf's and the museum's two): all eight together bring the Deluxe Scarecrow's recipe.
pub const RARECROWS: [&str; 8] = ["(BC)110", "(BC)113", "(BC)126", "(BC)136", "(BC)137", "(BC)138", "(BC)139", "(BC)140"];

/// Rarecrows remembered as set down on the farm and no longer there, forgotten (seen from the farm itself): the
/// Rarecrow Society's letter, the deluxe scarecrow's recipe, wants all eight to exist, and a furnace stood on the
/// tile where the fifth had been remembered for years, so the Flower Dance's booth never sold another.
pub fn forget_lost_rarecrows(world: &World, mem: &mut Memory) {
    if world.player.location != "Farm" || !world.here.farm {
        return;
    }
    for id in RARECROWS {
        let key = format!("rarecrow_{}", crate::world::item::bare(id));
        let Some(at) = mem.recall_tile(&key) else { continue };
        if !world.here.objects.iter().any(|o| o.id == id) && world.count(id) == 0 {
            crate::log_info!(crate::logging::Logger::new("sdvbot.plan"), "the rarecrow {id} remembered at {at:?} is gone: to be had again");
            mem.forget(&key);
            mem.save();
        }
    }
}

/// A rarecrow won or bought is set down on the farm: it scares crows like any other, and it is not lost out of a
/// crowded chest.
fn rarecrow(world: &World, storage: Option<&Storage>, mem: &Memory, farm: Option<&Grid>) -> Option<Box<dyn Task>> {
    let farm = farm?;
    let all = world.with_stored(storage);
    let id = RARECROWS.iter().find(|id| all.count(id) > 0)?;
    let mut taken: HashSet<Pos> = plot::from_json(mem.recall("plot")).into_iter().collect();
    taken.extend(plot::from_json(mem.recall(crate::tasks::craft::BAD_SPOTS)));
    taken.extend(extra_machines(mem).into_iter().map(|(_, p)| p));
    taken.extend(crate::plan::goals::orchard::grounds(mem));
    for make in crate::plan::irrigation::MAKES {
        for b in make.placed(mem) {
            taken.extend(make.watered(b));
            taken.insert(b);
        }
    }
    let home = farm.spot("bin").unwrap_or((farm.w / 2, farm.h / 2));
    let at = free_spot(farm, (home.0, home.1 + 6), &taken)?;
    let mut place = Place::new(id, "Farm", at);
    place.remember = Some(format!("rarecrow_{}", crate::world::item::bare(id)));
    Some(Box::new(Sequence { label: "set up a Rarecrow".to_string(), tasks: vec![fetching(vec![(id.to_string(), 1)], Box::new(place))] }))
}

/// Recipes the other shops sell (the Saloon's and Robin's are looked at by the milestones): (shop, recipes there).
/// (And the Dwarf's in the Mines, once his speech is understood, and Krobus's in the sewer.)
const RECIPE_SHOPS: [(&str, &[&str]); 4] =
    [("SeedShop", &["Dehydrator", "Grass Starter"]), ("FishShop", &["Fish Smoker"]), ("Dwarf", &["Weathered Floor", "Big Stone Chest"]), ("ShadowShop", &["Crystal Floor", "Wicked Statue"])];
/// Gold kept back when buying them.
const RECIPE_MONEY: i64 = 20_000;

/// A look at a shop's recipes, once a week (Tuesdays), while it sells one not known yet and the gold is there.
fn recipes(world: &World, progress: &Progress) -> Vec<Box<dyn Task>> {
    if world.clock.weekday() != 2 || world.player.money < RECIPE_MONEY {
        return Vec::new();
    }
    RECIPE_SHOPS
        .iter()
        // (the Dwarf sells the big stone chest's recipe only to one who knows the stone chest's, Robin's order's)
        .filter(|(_, names)| names.iter().any(|n| !progress.known_crafting.iter().any(|k| k == n) && (*n != "Big Stone Chest" || progress.known_crafting.iter().any(|k| k == "Stone Chest"))))
        .filter(|(shop, _)| match *shop {
            "Dwarf" => world.player.has("dwarvish"),
            "ShadowShop" => world.player.has("rusty_key"),
            _ => true,
        })
        .filter_map(|(shop, _)| crate::tasks::shop::Shopping::new(shop, vec![crate::tasks::shop::Want::recipes(world.player.money - RECIPE_MONEY)]))
        .map(|s| Box::new(s) as Box<dyn Task>)
        .collect()
}

/// Recipes to buy, and one more preserves jar or keg today, when the milestones' machines all stand and its
/// materials are at hand.
/// `spoken`: what the morning's other errands will use up already; what is planned here is added to it.
pub fn errands(world: &World, data: &GameData, progress: &Progress, storage: Option<&Storage>, mem: &mut Memory, farm: Option<&Grid>, spoken: &mut Vec<(String, i64)>) -> Vec<Box<dyn Task>> {
    let mut out = recipes(world, progress);
    out.extend(rarecrow(world, storage, mem, farm));
    out.extend(wood_stock(world, storage));
    out.extend(more_machines(world, data, progress, storage, mem, farm, spoken));
    // (the ancient fruit first: it stands into the fall and bears every week; the starfruit fills what is left)
    out.extend(crate::plan::farming::ancient_field(world, storage, mem, crate::plan::money::on(progress)));
    out.extend(crate::plan::farming::starfruit_field(world, storage, mem));
    out
}

/// Wood kept in stock once the farm is rich, bought at Robin's when short: every machine, chest and tapper is made of
/// it. (With thirteen wood left, the chests that would have emptied the pack could not be made, nor a jar or a keg,
/// and the morning's crystalariums failed for want of room, seven of eight.)
const WOOD_STOCK: i64 = 1_200;
/// Wood bought at the most at once.
const WOOD_BUY: i64 = 999;
/// Gold a farm has before wood is bought for stock.
const WOOD_RICH: i64 = 1_000_000;

/// Wood bought at Robin's for the stock, once rich.
fn wood_stock(world: &World, storage: Option<&Storage>) -> Option<Box<dyn Task>> {
    let short = (WOOD_STOCK - world.with_stored(storage).count("388")).min(WOOD_BUY);
    if world.player.money < WOOD_RICH || short < WOOD_STOCK / 4 {
        return None;
    }
    let price = if world.clock.year >= 2 { 50 } else { 10 };
    Shopping::new("Carpenter", vec![Want::id("(O)388", short, short * price)]).map(|s| Box::new(s) as Box<dyn Task>)
}

/// Plans for more machines on the farm, placed on free tiles.
fn more_machines(world: &World, data: &GameData, progress: &Progress, storage: Option<&Storage>, mem: &mut Memory, farm: Option<&Grid>, spoken: &mut Vec<(String, i64)>) -> Vec<Box<dyn Task>> {
    let Some(farm) = farm else { return Vec::new() };
    // a machine lost to a crash or a restart is forgotten
    for (k, p) in extra_machines(mem) {
        if farm.at(p.0, p.1) != Tile::Object {
            mem.forget(&k);
        }
    }
    let home = farm.spot("bin").unwrap_or((farm.w / 2, farm.h / 2));
    let mut taken: HashSet<Pos> = plot::from_json(mem.recall("plot")).into_iter().collect();
    taken.extend(plot::from_json(mem.recall(crate::tasks::craft::BAD_SPOTS)));
    taken.extend(extra_machines(mem).into_iter().map(|(_, p)| p));
    taken.extend(crate::plan::goals::orchard::grounds(mem));
    // (and the blocks the sprinklers water)
    for make in crate::plan::irrigation::MAKES {
        for b in make.placed(mem) {
            taken.extend(make.watered(b));
            taken.insert(b);
        }
    }
    if let Some(furnace) = more_furnaces(world, data, progress, storage, mem, farm, &taken, spoken) {
        return vec![furnace];
    }
    // (the milestones' second jar and keg first: more of each come after its own second. Kegs and jars waited on
    // each other: with no oak resin for the second keg, not a jar more was made in years, and the raccoons' coconut
    // jelly found both jars busy)
    let second = |kind: &str| match kind {
        "jar" => !mem.recall("preserves_jar2").is_null(),
        "keg" => !mem.recall("keg2").is_null(),
        _ => true,
    };
    // the kind there are fewer of first
    let mut kinds: Vec<(usize, &str, &str, &str, usize)> = MORE.iter().map(|(k, r, id, most)| ((3..=MOST).filter(|n| !mem.recall(&key(k, *n)).is_null()).count(), *k, *r, *id, *most)).collect();
    kinds.sort();
    // (several a morning, the kind there are fewest of first: one a day, a farm of eighteen million gold had seven
    // kegs and three dehydrators after nine years)
    let mut out: Vec<Box<dyn Task>> = Vec::new();
    let mut made: Vec<String> = Vec::new();
    for (have, kind, recipe, id, most) in kinds.into_iter().flat_map(|k| std::iter::repeat_n(k, MACHINES_A_DAY)) {
        if out.len() >= MACHINES_A_DAY {
            break;
        }
        let have = have + made.iter().filter(|m| *m == kind).count();
        // (the jars and kegs count the milestones' first two besides; the others are all made here)
        let cap = if most == MOST { MOST - 2 } else { most };
        if have >= cap || !second(kind) || !progress.known_crafting.iter().any(|r| r == recipe) {
            continue;
        }
        let Some(n) = (3..=MOST).find(|n| mem.recall(&key(kind, *n)).is_null() && !made.contains(&key(kind, *n))) else { continue };
        let carried = world.count(id) > made.iter().filter(|m| m.starts_with(&format!("{kind}_"))).count() as i64;
        let needs = data.recipes.get(recipe, false).map(|r| r.ingredients.clone()).unwrap_or_default();
        if !carried && (needs.is_empty() || from_chest(world, storage, &crate::plan::milestones::claimed(&needs, spoken)).is_none()) {
            continue;
        }
        let Some(at) = free_spot(farm, home, &taken) else { break };
        // (the spot and its ring are spoken for: the next machine of the morning stands a tile further on)
        taken.extend((-1..=1).flat_map(|dx| (-1..=1).map(move |dy| (at.0 + dx, at.1 + dy))));
        // (room for each of its materials and the machine itself: with the pack full, a crystalarium's battery pack and
        // iridium bars stayed in the chest, "0 of the 1", morning after morning)
        let mut steps: Vec<Box<dyn Task>> = vec![Box::new(Tidy::with_room(Keep::build(world, data, progress, storage.is_some()), needs.len() as i64 + 1))];
        if !carried {
            *spoken = crate::plan::milestones::with_spoken(&needs, spoken);
            steps.push(fetching(needs, Box::new(Craft::new(recipe, false, 1))));
        }
        let mut place = Place::new(id, "Farm", at);
        place.remember = Some(key(kind, n));
        steps.push(Box::new(place));
        crate::log_info!(crate::logging::Logger::new("sdvbot.economy"), "another {recipe} ({} so far) at {at:?}", have + 2);
        made.push(key(kind, n));
        out.push(Box::new(Sequence { label: format!("set up another {recipe}"), tasks: steps }));
    }
    out
}

// What Clint sells and does: ore to smelt at home, and the tools' upgrades.

/// Bars kept in stock for machines and recipes: (bar, ore, ore price in the first year, from the second, bars).
const BAR_STOCK: [(&str, &str, i64, i64, i64); 3] = [("334", "378", 75, 150, 3), ("335", "380", 150, 250, 5), ("336", "384", 400, 750, 3)];
/// Coal kept by when there is money for it.
const COAL_STOCK: i64 = 25;
/// Gold to spare before ore is bought for stock.
pub const RICH_FOR_ORE: i64 = 20_000;

/// What to buy at Clint's: ore (and coal) to smelt at home. For the first copper axe; for the sprinklers the field
/// grows by (`field`: copper, iron and gold bars wanted for today's); and, once there is money to spare, a small
/// stock of bars for the machines and recipes that want them.
pub fn ore_to_buy(all: &World, field: (i64, i64, i64)) -> Vec<Want> {
    // (Clint's prices go up after the first year: a budget at the old price buys nothing)
    let later = all.clock.year >= 2;
    let coal_price: i64 = if later { 250 } else { 150 };
    // (the bars the next step of the axe or the pickaxe takes are bought for whatever the purse: the farm's stumps,
    // logs and boulders wait on them)
    let tool = tool_bars(all).map(|(bar, _)| bar);
    let money = all.player.money;
    let mut wants = Vec::new();
    let mut coal = 0;
    let mut cost = 0;
    for (bar, ore, first, second, stock) in BAR_STOCK {
        let price = if later { second } else { first };
        let stock = if tool == Some(bar) { 5 } else { stock };
        // (from the second year the field's ore is dug, not bought: at Clint's new prices a quality sprinkler's
        // iron and gold are five thousand gold, fifty days of the watering it saves, and the Mines' floors are all
        // open by then. Seventeen thousand gold of ore were bought on one spring morning)
        let for_field = match bar {
            _ if later => 0,
            "334" => field.0,
            "335" => field.1,
            _ => field.2,
        };
        // (the stock only with gold to spare; the axe's bars and the field's whatever the purse)
        let stock = if tool == Some(bar) || money >= RICH_FOR_ORE { stock } else { 0 } + for_field;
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
    // (the field's ore was counted against the purse already, with its own gold kept back: `irrigation::bars_wanted`)
    if money < cost + if field == (0, 0, 0) { crate::plan::milestones::CUSHION * 2 } else { 0 } {
        return Vec::new();
    }
    wants
}

/// The bars the farm's clearing waits on: five for the next step of the axe (the big stumps want copper, the logs
/// steel) or of the pickaxe (the boulders want steel), while no tool is at Clint's. Sprinklers and recipes leave
/// them be: every iron bar smelted went into the field the morning it cooled, and five were never by for the axe.
pub fn tool_bars(all: &World) -> Option<(&'static str, i64)> {
    if all.player.upgrading.is_some() {
        return None;
    }
    // (both of steel: the axe of gold next, six blows to a tree for steel's nine)
    let next = [Tool::Axe, Tool::Pickaxe]
        .into_iter()
        .find_map(|t| all.tool(t).filter(|i| i.level < 2).and_then(|i| next_upgrade(t, i.level)))
        .or_else(|| all.tool(Tool::Axe).filter(|i| i.level < 3).and_then(|i| next_upgrade(Tool::Axe, i.level)))?;
    Some((next.2, 5))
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

/// Gold still short of the copper pickaxe once the Mines' stones call for it and its bars are at hand: from floor 40
/// the first pickaxe takes three blows to a stone, from 80 four, and a day's strength buys three or four floors.
pub fn pickaxe_short(all: &World) -> Option<i64> {
    let first = all.tool(Tool::Pickaxe).is_some_and(|p| p.level == 0);
    let sowing = all.clock.season != crate::world::Season::Winter && (all.clock.days_left() <= 4 || all.clock.day <= 3);
    if !first || all.player.upgrading.is_some() || all.player.deepest_mine < 40 || sowing || all.count("334") < 5 {
        return None;
    }
    Some(2000 + crate::plan::milestones::CUSHION / 5 - all.player.money).filter(|short| *short > 0)
}

/// The tool to have upgraded now, if any: the pickaxe first (deeper floors, faster ore), the axe when the Secret Woods
/// log needs steel, the watering can and hoe only when Clint keeping them two days costs no crops.
#[cfg(test)]
pub fn upgrade_choice(world: &World) -> Option<(String, i64, &'static str)> {
    upgrade_soon(world, 0)
}

/// `upgrade_choice`, counting `coming` more bars: those the furnaces were filled for last evening, which are
/// taken out on the morning's round before the walk to Clint's. (Planned at dawn by the bars in the chests alone,
/// the steel axe waited a day with three iron bars lying finished in the furnaces.)
pub fn upgrade_soon(world: &World, coming: i64) -> Option<(String, i64, &'static str)> {
    // (no iridium bar goes into a tool while Willy's anchor and the Wizard's obelisks wait for forty of them)
    upgrade_any(world, coming).filter(|(_, _, bar)| *bar != "337" || world.count("337") >= 5 + IRIDIUM_HELD)
}

/// Iridium bars spoken for by the boat's anchor (5) and the obelisks (10, 5, 20).
pub const IRIDIUM_HELD: i64 = 40;

/// The next tool upgrade to buy, as (tool, gold, kind), if one can be started now.
fn upgrade_any(world: &World, coming: i64) -> Option<(String, i64, &'static str)> {
    if world.player.upgrading.is_some() {
        return None;
    }
    let quiet = world.clock.season == crate::world::Season::Winter || world.clock.days_left() <= 2;
    // short of gold around the turn of a season, the seeds come first: what goes into the ground in a season's first
    // days pays for every upgrade after
    let sowing = world.clock.season != crate::world::Season::Winter && (world.clock.days_left() <= 4 || world.clock.day <= 3);
    if crate::plan::activities::poor(world) && sowing {
        return None;
    }
    // (from floor 40 the Mines' stones take the first pickaxe three blows each, six points of energy a stone: there the
    // pickaxe comes before all, and for less gold kept back)
    // (while the Mines still have floors to reach: once at their bottom the pickaxe waits its turn behind the axe)
    let frost = (40..120).contains(&world.player.deepest_mine) && world.tool(Tool::Pickaxe).is_some_and(|p| p.level < 2);
    // the axe's first step before all: a farm of trees is cleared with it (twelve blows a tree for the first axe's
    // fifteen), and it breaks the big stumps; then the pickaxe for the Mines' stones, the axe again (steel: the logs,
    // nine blows a tree), and the rest
    let axe = |below: i64| world.tool(Tool::Axe).is_some_and(|a| a.level < below);
    // (and the pan, last: every tool at its best is part of "equip everything")
    let order = [
        (Tool::Axe, axe(1)),
        (Tool::Pickaxe, frost),
        (Tool::Axe, axe(2)),
        (Tool::Pickaxe, true),
        (Tool::Axe, axe(3)),
        (Tool::WateringCan, quiet),
        (Tool::Hoe, quiet),
        (Tool::Axe, true),
        (Tool::Pan, quiet),
    ];
    for (tool, now) in order {
        // (short of gold, only the pickaxe and the axe: the tools the Mines and the farm's clearing wait on)
        let clearing = matches!(tool, Tool::Pickaxe | Tool::Axe);
        if !now || (!clearing && crate::plan::activities::poor(world)) {
            continue;
        }
        let Some(item) = world.tool(tool) else { continue };
        if let Some((name, gold, bar)) = next_upgrade(tool, item.level) {
            // (the first steps of the two cost little and pay at once: less gold is kept back for them)
            let kept = if clearing && item.level < 2 { crate::plan::milestones::CUSHION / 5 } else { crate::plan::milestones::CUSHION };
            // (bars still in the furnaces count only for the tool the furnaces are filled for)
            let coming = if tool_bars(world).is_some_and(|(b, _)| b == bar) { coming } else { 0 };
            if world.count(bar) + coming >= 5 && world.player.money >= gold + kept {
                return Some((name, gold, bar));
            }
        }
    }
    None
}

// What the Adventurer's Guild sells: swords and boots, by how deep the Mines have been walked.

/// Marlon's swords worth their gold: (the Mines floor that puts it on his shelf, name, price, its mean blow, gold kept
/// back). The starting sword's blows of three take seven to a slime, and every one of the slime's lands meanwhile:
/// the Silver Saber as soon as floor 20 is reached pays for itself in food not eaten and floors not turned back on.
/// (And the Obsidian Edge from floor 90: the Claymore's slow blows took fifteen to a tiger slime of the volcano, and
/// a floor of it lasted past its cut of an hour and a half while the farmer was worn down between meals.)
const SWORDS: [(i64, &str, i64, i64, i64); 4] =
    [(20, "Silver Saber", 750, 11, 500), (45, "Claymore", 2000, 26, 1000), (90, "Obsidian Edge", 9_000, 37, 3_000), (120, "Lava Katana", 25_000, 59, crate::plan::milestones::CUSHION * 10)];

/// The sword to buy at the Adventurer's Guild: the best on sale that hits clearly harder than the one carried.
pub fn sword_to_buy(world: &World) -> Option<(&'static str, i64)> {
    let blow = world.weapon().map_or(0, |w| w.damage);
    let (_, name, price, ..) = SWORDS.iter().rev().find(|(floor, _, price, damage, kept)| world.player.deepest_mine >= *floor && *damage >= blow + 4 && world.player.money >= price + kept)?;
    Some((name, *price))
}

/// Marlon's boots worth their gold: (the Mines floor that puts them on his shelf, name, price, what wearing them is
/// worth, gold kept back). The Mines' chests give better ones away on floors 50, 80 and 110.
const BOOTS: [(i64, &str, i64, i64, i64); 2] = [(10, "Leather Boots", 500, 2, 1500), (40, "Combat Boots", 1250, 3, 3000)];

/// The boots to buy at the Adventurer's Guild: the best on sale better than the pair worn.
pub fn boots_to_buy(world: &World) -> Option<(&'static str, i64)> {
    let (_, name, price, ..) = BOOTS.iter().rev().find(|(floor, _, price, worth, kept)| world.player.deepest_mine >= *floor && *worth > world.player.worn && world.player.money >= price + kept)?;
    Some((name, *price))
}

/// Slots freed before the machines' inputs are fetched.
pub const MACHINE_ROOM: i64 = 6;
/// What each processing machine takes, in the order tried: (the name it is remembered under, inputs).
const FED: [(&str, &[&str]); 4] = [("cheese_press", &["184", "186", "436", "438"]), ("mayonnaise", &["176", "180", "174", "182", "442", "305", "107"]), ("loom", &["440"]), ("oil_maker", &["430"])];

/// One stored input for each standing machine that has none in the backpack.
pub fn machine_inputs(w: &World, storage: Option<&Storage>, mem: &Memory) -> Vec<(String, i64)> {
    let Some(storage) = storage else { return Vec::new() };
    FED.iter()
        .filter(|(key, inputs)| !mem.recall(key).is_null() && inputs.iter().all(|id| w.count(id) == 0))
        .filter_map(|(_, inputs)| inputs.iter().find(|id| storage.items.iter().any(|i| i.is(id))))
        .map(|id| (id.to_string(), 1))
        .collect()
}

// Crab pots: set along the shores, emptied and baited each day, more made or bought as the purse allows.

/// Most crab pots kept.
pub const POTS: usize = SITES.len();
/// And while short of gold.
const POOR_POTS: usize = 3;

/// The crab pots' errands: walk the pots set already, set the ones in hand, and come by more (made, or bought).
pub fn crab_pots(world: &World, data: &GameData, progress: &Progress, storage: Option<&Storage>, mem: &Memory, spoken: &mut Vec<(String, i64)>, out: &mut Vec<Box<dyn Task>>) {
    let pots = crabpot::placed(mem.recall(crabpot::KEY));
    let all = world.with_stored(storage);
    let bait = all.count(crabpot::BAIT);
    // bait for a few days of every pot
    // (one walk to Willy's for bait, not two: the rod's fifty and the pots' forty were bought two hours apart)
    // (and while the raccoons ask for one: five periwinkles stood a season in their request, with the pots untended)
    let raccoons = crabpot::CATCH.iter().any(|id| crate::tasks::home::raccoon::reserved(&progress.extra, id, 1) > all.count(id));
    let catch_wanted = crabpot::CATCH.iter().any(|id| progress.fish.is_missing(id)) || crate::plan::goals::kitchen::shellfish_wanted(&all, data, progress) || raccoons;
    if !pots.is_empty() && catch_wanted && bait < pots.len() as i64 * 2 && world.player.money >= 500 && !out.iter().any(|t| t.name().contains(crabpot::BAIT)) {
        // (a fortnight's worth when the purse allows: forty at a time were a walk to the beach every other day)
        let (n, budget) = if world.player.money >= 4000 { (300, 1600) } else { (40, 250) };
        if let Some(s) = Shopping::new("FishShop", vec![Want::id(crabpot::BAIT, n, budget)]) {
            let tidy = Box::new(Tidy::new(Keep::build(world, data, progress, storage.is_some()), false));
            out.push(Box::new(Sequence { label: s.name(), tasks: vec![tidy, Box::new(s)] }));
        }
    }
    // (the round takes much of a morning and a pot holds its catch: every other day while their catch is still wanted
    // for the collection, every fourth once it is only gold)
    // (once it is only gold, not at all: three shores are three hours' walking for eight catches worth a hundred gold
    // each, less than an hour with the rod; a trash-collecting order off the board is what brings the round back)
    let wanted = catch_wanted || progress.quests.kept().iter().any(|(id, _)| ["168", "169", "170", "171", "172"].contains(&id.as_str()));
    if !pots.is_empty() && wanted && world.clock.day % 2 == 1 {
        // (a round for each shore: the forest's pond is a step from the farm and an hour from the beach, and walked as
        // one round the pots took beach, forest and the way back to town, 360 steps of it for the one pot)
        let mut shores: Vec<String> = pots.iter().map(|(l, _)| l.clone()).collect();
        shores.sort();
        shores.dedup();
        for shore in shores {
            let here: Vec<(String, Pos)> = pots.iter().filter(|(l, _)| *l == shore).cloned().collect();
            // (room first: a catch that does not fit in the pack stays in its pot, and the round tries it again and again)
            let tidy = Box::new(Tidy::new(Keep::build(world, data, progress, storage.is_some()), false));
            let round = fetching(vec![("685".to_string(), here.len() as i64)], Box::new(TendPots::new(here)));
            out.push(Box::new(Sequence { label: format!("tend the crab pots at {shore}"), tasks: vec![tidy, round] }));
        }
    }
    // (short of gold, three: two in the sea and one in fresh water catch every kind in time, and a pot pays its
    // fifteen hundred back in a month, where a sprinkler's iron does in a week)
    let most = if crate::plan::activities::poor(world) { POOR_POTS } else { POTS };
    let spare = (most - pots.len().min(most)) as i64;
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
    // (made at home only with gold to spare: a pot takes three iron bars, three sprinklers' worth)
    // (and not out of bars spoken for: a pot made in the morning took three of the five iron bars the steel axe was
    // carried to Clint's with that afternoon, and he would not take the axe)
    match recipe.filter(|r| !crate::plan::activities::poor(world) && from_chest(world, storage, &claimed(&r.ingredients, spoken)).is_some()) {
        Some(r) => {
            *spoken = with_spoken(&r.ingredients, spoken);
            out.push(fetching(r.ingredients.clone(), Box::new(Craft::new("Crab Pot", false, 1))))
        }
        None if world.player.skills.fishing >= 3 && world.player.money >= POT_PRICE + CUSHION * 2 => {
            if let Some(s) = Shopping::new("FishShop", vec![Want::id(crabpot::CRAB_POT, 1, POT_PRICE)]) {
                out.push(Box::new(s));
            }
        }
        None => {}
    }
}

/// What a crab pot costs at Willy's.
const POT_PRICE: i64 = 1500;
