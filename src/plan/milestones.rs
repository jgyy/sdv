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
use crate::tasks::donate::{area_number, Bundles, FirstNote, Geodes, Museum, GEODE_PRICE};
use crate::tasks::shop::{Collect, Service, Shopping, Want};
use crate::tasks::tapper::{SetTapper, TAPPER};
use crate::tasks::forage::{Lumber, OpenWoods};
use crate::tasks::upkeep::{shortfall, Fetch, Tidy, Visit};
use crate::plan::keep::{Keep, CHEST_CROWDED};
use crate::tasks::{plot, GoTo, Memory, Sequence, Task};
use crate::world::item::category;
use crate::world::map::{distance, Tile};
use crate::world::{Grid, Pos, Storage, Tool, World};

pub use crate::plan::economy::{next_upgrade, ore_to_buy, pickaxe_short, upgrade_choice, RICH_FOR_ORE};
pub use crate::plan::goals::kitchen::{cooking_menu, pantry_run};
pub use crate::plan::economy::{boots_to_buy, sword_to_buy};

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
        // (as soon as it can be paid: a pack of twenty-four is full by noon every day, and each "make room" from town
        // is a walk home and back)
        24 => (money >= 10000 + CUSHION).then_some(10000),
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

/// Pierre's fruit saplings: (sapling, fruit, price).
pub(crate) const ORCHARD: [(&str, &str, i64); 6] = [("628", "638", 3400), ("629", "634", 2000), ("630", "635", 4000), ("631", "636", 6000), ("632", "637", 6000), ("633", "613", 4000)];
/// Gold left over beside a sapling's price when it is bought. (Forty thousand were once waited for before the first:
/// none was planted in a year, and the Artisan, Fodder and Enchanter's bundles wait on the fruit.)
pub(crate) const ORCHARD_SPARE: i64 = 2500;
/// Noted when the orchard is to be planted afresh (its trees were felled as if they were wild, which they were not:
/// the farmer's own trees are never cleared, and the six are put back).
pub const ORCHARD_AGAIN: &str = "orchard_again";

/// Gold beyond a dear tool step and what is being saved before the step is taken: the day's ore comes out of the
/// same purse. (With 37,450 gold the ore, a gold tool and the Vault's 25,000 were all planned for one morning; the
/// Vault came last and found 18,200. A purse shared by every plan of the day is what this stands in for.)
const UPGRADE_MARGIN: i64 = 10_000;

pub use crate::plan::goals::orchard::{orchard_spot, plant_one as orchard};

/// Staircases kept in the pack for the Mines, the stone one takes, and the stone left alone for everything else.
const STAIRS_CARRIED: i64 = 4;
const STAIR_STONE: i64 = 99;
const STONE_KEPT: i64 = 60;

/// How far from where it is wanted a spot for a chest or a machine is looked for (steps along the rows and columns).
const SPOT_REACH: i64 = 40;

/// A free tile near `near` for a chest or a machine: open ground, off the plot and the farm's paths, with room to walk
/// around it.
pub fn free_spot(farm: &Grid, near: Pos, avoid: &HashSet<Pos>) -> Option<Pos> {
    let clear = plot::keep_clear(farm);
    let mut seen = HashSet::from([near]);
    let mut queue = std::collections::VecDeque::from([near]);
    while let Some(p) = queue.pop_front() {
        // (grass too: `Place` cuts it first. A farm still under its grass had no floor near the bin, and no chest was
        // set up in a year)
        if distance(p, near) >= 2
            && matches!(farm.at(p.0, p.1), Tile::Floor | Tile::Soil | Tile::Grass)
            && !avoid.contains(&p)
            && !clear.contains(&p)
            // (all eight around it open: things set cornerwise leave pockets to be shut in)
            && (-1..=1).all(|dx| (-1..=1).all(|dy| farm.passable(p.0 + dx, p.1 + dy)))
        {
            return Some(p);
        }
        for n in farm.neighbours(p) {
            // (forty tiles: within twenty-five of the bin every open spot had been taken by the second summer, and a
            // fifth chest, a bee house and a smoker were "set up" nowhere, day after day, without a word)
            if farm.passable(n.0, n.1) && seen.insert(n) && distance(n, near) < SPOT_REACH {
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
                // (the Vault's bundles pay nothing back until all four are in: not while short of gold, when the
                // same 2,500 buys three sprinklers' iron)
                !crate::plan::activities::poor(world) && world.player.money >= it.count + CUSHION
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
/// And while short of gold.
const POOR_POTS: usize = 3;

/// Walk the pots set already, set the ones in hand, and come by more (made, or bought from Willy).
/// Days a fetch that found no room in the pack keeps its item (and the recipes and pots that need it) set aside.
const FULL_PACK_DAYS: i64 = 10;

fn crab_pots(world: &World, data: &GameData, progress: &Progress, storage: Option<&Storage>, mem: &Memory, spoken: &mut Vec<(String, i64)>, out: &mut Vec<Box<dyn Task>>) {
    let pots = crabpot::placed(mem.recall(crabpot::KEY));
    let all = world.with_stored(storage);
    let bait = all.count(crabpot::BAIT);
    // bait for a few days of every pot
    // (one walk to Willy's for bait, not two: the rod's fifty and the pots' forty were bought two hours apart)
    let catch_wanted = crabpot::CATCH.iter().any(|id| progress.fish.is_missing(id)) || crate::plan::goals::kitchen::shellfish_wanted(&all, data, progress);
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

/// The processing machines set up on the farm: (the name its place is remembered under, recipe, what it makes).
pub const MACHINES: [(&str, &str, &str); 15] = [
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
    // raisins, dried fruit and mushrooms; smoked fish (their recipes are bought from Pierre and Willy)
    ("dehydrator", "Dehydrator", "(BC)Dehydrator"),
    ("fish_smoker", "Fish Smoker", "(BC)FishSmoker"),
    // a storm's lightning into battery packs (six recipes are made with one, and one is to be shipped)
    ("lightning_rod", "Lightning Rod", "(BC)9"),
    ("lightning_rod2", "Lightning Rod", "(BC)9"),
    ("crystalarium", "Crystalarium", "(BC)21"),
    ("crystalarium2", "Crystalarium", "(BC)21"),
];

/// Slots made free before the geodes are taken to Clint (he breaks none into a pack with fewer than two).
const GEODE_ROOM: i64 = 10;
/// Stone never made into staircases for a dive in the Skull Cavern.
const DIVE_STONE_KEPT: i64 = 500;

/// The chests after the first.
const CHESTS: [&str; 8] = ["chest2", "chest3", "chest4", "chest5", "chest6", "chest7", "chest8", "chest9"];
/// Free slots in all the chests together below which more are built, and how many a day.
const CHESTS_FREE: usize = 45;
const CHESTS_A_DAY: usize = 2;

/// The scarecrows: the first, and those added as the field grows out of its sight. A scarecrow keeps the crows off
/// the crops less than nine tiles from it.
const SCARECROWS: [&str; 12] =
    ["scarecrow", "scarecrow2", "scarecrow3", "scarecrow4", "scarecrow5", "scarecrow6", "scarecrow7", "scarecrow8", "scarecrow9", "scarecrow10", "scarecrow11", "scarecrow12"];
const SCARECROW_SIGHT: i64 = 9;
/// Plot tiles out of every scarecrow's sight before another is worth its wood.
const UNWATCHED: usize = 8;

/// Where the bot remembers setting something down.
fn built_keys() -> impl Iterator<Item = &'static str> {
    ["chest", "furnace"].into_iter().chain(SCARECROWS).chain(CHESTS).chain(MACHINES.iter().map(|m| m.0))
}

/// What a crab pot costs at Willy's.
const POT_PRICE: i64 = 1500;

/// Today's errands, in the order to run them.
pub fn errands(world: &World, data: &GameData, progress: &Progress, storage: Option<&Storage>, mem: &mut Memory, farm: Option<&Grid>) -> Vec<Box<dyn Task>> {
    let mut out: Vec<Box<dyn Task>> = Vec::new();
    let real = world.player.money;
    // what is carried and what is stored
    let all = world.with_stored(storage);
    let clock = &world.clock;
    // saving for the kitchen: once the wood for the house's first upgrade lies by, its ten thousand gold are kept
    // out of the purse that pots, animals, recipes and the dearer tools are bought from (cooking is a tenth of
    // Perfection and waits on nothing else; the purse reached eleven thousand twice and went on other things)
    let kitchen = if world.player.house == 0 && world.player.house_upgrade_days <= 0 && all.count("388") >= 450 { 10_000 + CUSHION } else { 0 };
    // and saving for the bus: the Vault's next bundle (the desert, the Skull Cavern and the journal's "Skull Key"
    // wait on its four; twenty thousand gold were on hand on six winter mornings and went on a coop, ore and salads)
    let center = &progress.center;
    let vault = if center.unlocked && center.can_read && !center.joja && !center.complete {
        bundles::states(&data.bundles, &center.bundles).iter().filter(|s| !s.complete() && s.bundle.area == "Vault").flat_map(|s| s.wanted()).filter(|it| it.is_gold()).map(|it| it.count).min()
    } else {
        None
    };
    let fund = kitchen.max(vault.map_or(0, |gold| gold + CUSHION)).max(real - crate::plan::life::spendable(progress, real));
    if fund > kitchen && clock.time <= 700 {
        crate::log_info!(crate::logging::Logger::new("sdvbot.plan"), "saving {fund} gold for {} ({real} on hand)", if vault.is_some() { "the Vault's next bundle" } else { "Joja's next purchase or the theater" });
    }
    let money = (real - fund).max(0);
    let mut thrifty = world.clone();
    thrifty.player.money = money;
    let thrifty = &thrifty;
    // the journal's quests come first
    out.extend(crate::plan::quests::errands(world, data, progress, storage));
    out.extend(crate::plan::speed::errands(world, progress, storage, Keep::build(world, data, progress, storage.is_some())));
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
    let geodes = crate::tasks::donate::to_crack(&all, progress);
    let count: i64 = geodes.iter().map(|(_, n)| n).sum();
    if (count >= GEODE_TRIP && !progress.museum.missing.is_empty() || all.count("791") > 0 && (progress.has("fossilWanted820") || crate::plan::goals::panel::pines_short(&all, progress) > 0)) && money >= count * GEODE_PRICE + CUSHION {
        out.extend(Geodes::new().map(|g| {
            // (geodes and what comes out of them want slots)
            let tidy = Box::new(Tidy::with_room(Keep::build(world, data, progress, storage.is_some()), GEODE_ROOM));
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
        // (only what the boards visited take: fish for a tank whose note is not up yet rode along to the Crafts Room
        // and back, ten kinds of it, and crowded the pack for the day)
        let open = |s: &&BundleState| !s.complete() && area_number(&s.bundle.area).is_some_and(|a| areas.contains(&a));
        let needs: Vec<(String, i64)> = states.iter().filter(open).flat_map(|s| s.wanted()).filter(|it| !it.is_gold()).map(|it| (it.id.clone(), it.count)).collect();
        // (what is fetched for the boards wants slots)
        let tidy = Box::new(Tidy::new(Keep::build(world, data, progress, storage.is_some()), false));
        // (taken out of the chest when the errand begins at home, as it does in the morning; begun in town it goes
        // with what is carried, or not at all: the walk home for ten hardwood and on to the boards was two hours
        // and twenty minutes of an afternoon)
        let boards = Box::new(Bundles::new(areas));
        let trip = Box::new(Sequence { label: boards.name(), tasks: vec![Box::new(crate::tasks::upkeep::Fetch::at_home(needs).best()), boards] });
        // (begun by noon: left to the end of a town day's errands, five gold pumpkins lay in the chest for a week of
        // evenings that ran out before the boards were reached)
        out.push(crate::tasks::town::Pressing::new(Box::new(Sequence { label: trip.name(), tasks: vec![tidy, trip] }), 1200));
    }
    // purchases: room to carry things comes first
    if backpack_due(world).is_some() {
        out.extend(Service::new("Backpack", "buy a bigger backpack", &["Purchase"]).map(|s| Box::new(s.costing(backpack_due(world).unwrap_or(0))) as Box<dyn Task>));
    }
    // bait for a rod that takes it
    if let Some(on_rod) = world.tool(Tool::FishingRod).and_then(|r| r.bait) {
        let carried: i64 = world.items().filter(|i| i.category == category::BAIT).map(|i| i.stack).sum();
        // (bait halves the wait for a bite and costs five gold apiece: bought on the lightest purse)
        if on_rod + carried < 20 && real >= 400 {
            let tidy = Box::new(Tidy::new(Keep::build(world, data, progress, storage.is_some()), false));
            // (a week's worth at a time once the purse allows: fifty a day were a walk to the beach and back every
            // morning, an hour and twenty minutes of it)
            let (n, budget) = if real >= 5000 { (300, 1600) } else { (50, 300) };
            out.extend(Shopping::new("FishShop", vec![Want::id("(O)685", n, budget)]).map(|s| Box::new(Sequence { label: s.name(), tasks: vec![tidy, Box::new(s)] }) as Box<dyn Task>));
        }
    }
    if let Some(rod) = world.tool(Tool::FishingRod) {
        let fishing = world.player.skills.fishing;
        // (not out of the purse of a season's first days: that goes into the ground, where it comes back threefold)
        let sowing = clock.season != crate::world::Season::Winter && clock.day <= 5;
        let want = if fishing >= 6 && !rod.name.contains("Iridium") && money >= 7500 + if sowing { 20_000 } else { 5000 } {
            Some(("Iridium Rod", 7500))
        // the Fiberglass Rod takes bait, which about doubles the catch: it pays for itself in days
        // (out of the whole purse, like seeds and bait: Joja's fund kept a level-ten fisher on the bamboo pole)
        } else if fishing >= 2 && (rod.name.contains("Bamboo") || rod.name.contains("Training")) && real - backpack_due(world).unwrap_or(0) >= 1800 + BACKPACK_CUSHION {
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
    // staircases for the Mines while they are not walked to the bottom: ninety-nine stone each, and the way down to
    // the next floor the elevator knows when the farmer is hurt with nothing to eat
    let stairs = all.count(crate::tasks::mine::STAIRCASE);
    if crate::plan::activities::mines_open(world, progress) && world.player.deepest_mine < 120 && progress.known_crafting.iter().any(|r| r == "Staircase") {
        // (with a quest at the bottom every stone goes into them: three floors a trip are fought, the elevator stops
        // every fifth, and two staircases are the difference between a trip that keeps its floors and one that does not)
        let kept = if crate::plan::quests::digging(progress) { 0 } else { STONE_KEPT };
        let n = ((all.count("390") - kept) / STAIR_STONE).min(STAIRS_CARRIED - stairs);
        if n > 0 {
            let tidy = Box::new(Tidy::new(Keep::build(world, data, progress, storage.is_some()), false));
            out.push(Box::new(Sequence { label: format!("craft Staircase x{n}"), tasks: vec![tidy, fetching(vec![("390".to_string(), STAIR_STONE * n)], Box::new(Craft::new("Staircase", false, n)))] }));
        }
        // (and those lying in a chest come along)
        if world.count(crate::tasks::mine::STAIRCASE) < stairs {
            out.push(Box::new(Fetch::optional(vec![(crate::tasks::mine::STAIRCASE.to_string(), STAIRS_CARRIED)])));
        }
    }
    // a real sword for the deeper floors, in place of the one Marlon gave away
    if let Some((name, price)) = sword_to_buy(world) {
        // (a slot for it first: one, not a day's worth of room. With the Guild next door and a pack two slots short of
        // "roomy", the farmer walked home and back for the sword)
        let tidy = Box::new(Tidy::with_room(Keep::build(world, data, progress, storage.is_some()), 1));
        out.extend(Shopping::new("AdventureShop", vec![Want::named(name, 1, price)]).map(|s| Box::new(Sequence { label: s.name(), tasks: vec![tidy, Box::new(s)] }) as Box<dyn Task>));
    }
    // boots from Marlon while the pair worn is worse: every point of defence is a point off every blow taken
    if let Some((name, price)) = boots_to_buy(world) {
        let tidy = Box::new(Tidy::with_room(Keep::build(world, data, progress, storage.is_some()), 1));
        out.extend(Shopping::new("AdventureShop", vec![Want::named(name, 1, price)]).map(|s| Box::new(Sequence { label: s.name(), tasks: vec![tidy, Box::new(s)] }) as Box<dyn Task>));
    }
    // the Secret Woods: a steel axe opens the way, and the stumps in there grow back every day
    if world.tool(Tool::Axe).is_some_and(|a| a.level >= 2) && !progress.has("beenToWoods") {
        out.push(Box::new(OpenWoods::default()));
    }
    if world.tool(Tool::Axe).is_some_and(|a| a.level >= 1) && progress.has("beenToWoods") && all.count("709") < crate::plan::speed::hardwood_wanted(progress) {
        // (thirty blows for twelve hardwood: begun on whatever strength the morning's clearing left. Held to two
        // fifths of a full bar, it was "done" with nothing cut every day)
        // (and until the evening: the woods lie by the farm's south gate, on the way home from anywhere, and by four
        // the errand had been "too late" for its six o'clock two days running)
        out.push(Box::new(Lumber::hardwood("Woods", 2130, 0.08)));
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
    // an upgraded tool waits at Clint's until it is asked for (with a slot free to take it in)
    if world.player.upgrading.as_ref().is_some_and(|(_, days)| *days <= 0) {
        let tidy = Box::new(Tidy::new(Keep::build(world, data, progress, storage.is_some()), false));
        out.extend(Collect::new().map(|c| Box::new(Sequence { label: c.name(), tasks: vec![tidy, Box::new(c)] }) as Box<dyn Task>));
    }
    // short of bars: ore (and coal) from Clint, smelted at home (out of what is not put by, but in the growing months)
    let buying = if crate::plan::life::ore_past_fund(progress, clock, real) || fund == 0 { all.clone() } else { thrifty.with_stored(storage) };
    let wants = ore_to_buy(&buying, crate::plan::irrigation::bars_wanted(&buying, progress, mem));
    if !wants.is_empty() {
        // (no tidying first: from Clint's door that is a walk home and back, an hour and fifty minutes of it seen)
        out.extend(Shopping::new("Blacksmith", wants).map(|s| Box::new(s) as Box<dyn Task>));
    }
    // (with the bars the furnaces were filled for last evening: one each, as many as stand, when the ore for them was by)
    let ore = |bar: &str| match bar {
        "334" => "378",
        "335" => "380",
        _ => "384",
    };
    let cooking = crate::plan::economy::tool_bars(&all).map_or(0, |(bar, _)| (crate::plan::economy::furnaces(mem) as i64).min(all.count(ore(bar)) / 5 + 3));
    // (a tool's dearer steps wait for the kitchen too)
    if let Some((name, gold, bar)) = crate::plan::economy::upgrade_soon(&all, cooking).filter(|(_, gold, _)| fund == 0 || *gold < 10_000 || real >= gold + fund + UPGRADE_MARGIN) {
        let needs = vec![(bar.to_string(), 5)];
        let at_hand = vec![(bar.to_string(), (5 - cooking).max(0))];
        if from_chest(world, storage, &at_hand).is_some() {
            // (the pickaxe is two days gone: an ore the board asks for today is dug first, and Clint's counter is walked
            // to in the afternoon)
            let digging = name.ends_with("Pickaxe") && progress.quests.open().any(|q| q.ask == crate::data::quests::Ask::Gather && !q.ready() && q.item.as_deref().is_some_and(|i| ["378", "380", "384", "382"].contains(&i)));
            let upgrade = Shopping::new("ClintUpgrade", vec![Want::named(&name, 1, gold)]).map(|s| fetching(needs, Box::new(s)));
            match upgrade {
                Some(task) if digging && world.clock.time < 1400 => out.push(Box::new(crate::tasks::quest::Between { from: 1400, to: 1600, task })),
                Some(task) => out.push(task),
                None => {}
            }
        }
    }
    // a day in the desert, every third day while anything there is wanted
    if let Some(trip) = crate::plan::activities::desert_trip(&all, data, progress, &Keep::build(&all, data, progress, storage.is_some())) {
        if let crate::plan::activities::Kind::Desert { gift, seeds, fish, skull, dive } = trip.kind {
            // (five of a crop the collection lacks; eighteen of one "Polyculture" still counts short)
            let short = !crate::plan::goals::honours::crops_short(progress).is_empty();
            let wants = seeds.iter().map(|s| crate::plan::life::junimo::seed_want(s, short, &all, progress)).collect();
            // (a dive's day wants slots: three for the staircases' stone, the bombs' makings, and all the cavern gives)
            let tidy = Box::new(Tidy::with_room(Keep::build(world, data, progress, storage.is_some()), if dive.is_some() { crate::tasks::bus::DIVE_ROOM } else { crate::plan::keep::ROOM }));
            // (out of the stone beyond what buildings and machines take: two dives' staircases, eight hundred stone
            // each, left forty-four stone on a farm whose next coop asks for two hundred)
            let most = crate::plan::activities::dive_staircases(world, progress);
            let stairs = ((all.count("390") - DIVE_STONE_KEPT).max(0) / 99).min(most) - all.count(crate::tasks::mine::STAIRCASE);
            let (carry, craft, recipe, ore) = if dive.is_some() { crate::plan::goals::bombs_for_dive(&all, progress) } else { (0, 0, "", "") };
            out.push(Box::new(crate::tasks::bus::DesertTrip::new(Some(tidy), if all.count(crate::plan::goals::isle::ROSE) > 0 { Some(crate::plan::goals::isle::ROSE.to_string()) } else { gift }, wants, crate::tasks::bus::TRIP_UNTIL, fish).skull(skull).dive(dive, stairs.max(0)).bombs(carry, craft, recipe, ore).dragon(crate::plan::goals::story::dragon_due(&all, progress)).sword(crate::plan::goals::story::sword_due(&all, progress)).trader(&all, progress).casino(progress.has("TH_LumberPile") && all.count(crate::tasks::bus::CASINO_RARECROW) == 0 && mem.recall("rarecrow_126").is_null() && world.player.money >= crate::tasks::bus::CASINO_GOLD * 3).dig_first(["124", "125"].iter().any(|id| progress.museum.is_missing(id)))));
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
    if world.player.house == 0 && world.player.house_upgrade_days <= 0 && real >= 10000 + CUSHION {
        let needs = vec![("388".to_string(), 450)];
        if from_chest(world, storage, &needs).is_some() {
            out.extend(Service::new("Carpenter", "have Robin upgrade the house", &["Upgrade", "Yes"]).map(|s| fetching(needs, Box::new(s.costing(10_000)))));
        }
    }
    crate::plan::herd::livestock(world, progress, storage, mem, Keep::build(world, data, progress, storage.is_some()), money, &mut out);
    if let Some(farm) = farm {
        orchard(world, progress, mem, farm, Keep::build(world, data, progress, storage.is_some()), fund, &mut out);
    }
    // what the things planned so far will use up: two of them cannot count on the same wood (a second chest and a
    // preserves jar were planned of one fifty, and the jar's craft failed "32 of the 50")
    let mut spoken: Vec<(String, i64)> = Vec::new();
    // (and what an open bundle waits for: the fall's one wild plum, found at last, went into a packet of wild seeds
    // "made once for the collection" the same morning, and the walk to the Crafts Room's board put in nothing)
    // (a common material only once the whole of a slot's count is at hand: a slot takes its ninety-nine wood at once,
    // and forty-seven held "for" the Construction bundle starved every recipe for a season)
    if progress.center.unlocked && progress.center.can_read && !progress.center.joja && !progress.center.complete {
        let common = ["388", "390", "709", "771", "330", "92", "382", "378", "380", "384", "386"];
        spoken.extend(bundles::wanted_items(&bundles::states(&data.bundles, &progress.center.bundles)).into_iter().filter(|(id, (n, _, _))| !common.contains(&id.as_str()) || all.count(id) >= *n).map(|(id, (n, _, _))| (id, n)));
    }
    // (and the bars the next step of the axe or the pickaxe takes)
    spoken.extend(crate::plan::economy::tool_bars(&all).map(|(bar, n)| (bar.to_string(), n)));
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
        taken.extend(plot::from_json(mem.recall(crate::tasks::craft::BAD_SPOTS)).into_iter().chain(crate::plan::goals::orchard::grounds(mem)));
        for key in built_keys() {
            if let Some(p) = plot::from_json(&serde_json::json!([mem.recall(key)])).first() {
                taken.insert(*p);
            }
        }
        let mut claims: Vec<String> = Vec::new();
        let mut build = |key: &str, recipe: &str, id: &str, near: Pos, out: &mut Vec<Box<dyn Task>>| -> bool {
            if !mem.recall(key).is_null() || !progress.known_crafting.iter().any(|r| r == recipe) {
                return false;
            }
            // (one lying in a chest is fetched and set up: a bee house made for the collection sat there all spring)
            // (each one lying by is set up once: of two chests planned on one that was stored, the second "had" it too)
            let claimed = claims.iter().filter(|c| c.as_str() == id).count() as i64;
            let carried = world.count(id) > claimed;
            let have = carried || all.count(id) > claimed;
            // (the first chest before anything else is promised the wood: the Construction bundle's twice ninety-nine
            // held every log for a year, and with no chest nothing else could be done either)
            let first = key == "chest";
            let promised = if first { Vec::new() } else { spoken.clone() };
            let needs = data.recipes.get(recipe, false).filter(|r| from_chest(world, storage, &self::claimed(&r.ingredients, &promised)).is_some()).map(|r| r.ingredients.clone());
            if !have && needs.is_none() {
                return false;
            }
            let Some(at) = free_spot(farm, near, &taken) else {
                crate::log_info!(crate::logging::Logger::new("sdvbot.plan"), "no free spot for a {recipe} near {near:?}");
                return false;
            };
            taken.insert(at);
            if have {
                claims.push(id.to_string());
            }
            let mut steps: Vec<Box<dyn Task>> = Vec::new();
            if !have {
                let needs = needs.unwrap_or_default();
                spoken = with_spoken(&needs, &spoken);
                // the morning's harvest may have filled the last slot: ship first
                steps.push(Box::new(Tidy::new(Keep::build(world, data, progress, storage.is_some()), false)));
                steps.push(fetching(needs, Box::new(Craft::new(recipe, false, 1))));
            } else if !carried {
                steps.push(Box::new(Tidy::new(Keep::build(world, data, progress, storage.is_some()), false)));
                steps.push(Box::new(Fetch::new(vec![(id.to_string(), 1)])));
            }
            let mut place = Place::new(id, "Farm", at);
            place.remember = Some(key.to_string());
            steps.push(Box::new(place));
            out.push(Box::new(Sequence { label: format!("set up a {recipe}"), tasks: steps }));
            true
        };
        build("chest", "Chest", "(BC)130", home, &mut out);
        // more chests once those standing have little room left between them (nine at most; two a day). (Asked for
        // only when every chest was all but full, four chests stood at thirty-two to thirty-five of thirty-six for
        // weeks under a pack that could not be emptied: Marnie's hay, Clint's ore and the morning's harvest were all
        // refused "no room")
        let free: usize = storage.map_or(0, |s| s.chests.iter().map(|c| crate::plan::keep::CHEST_SLOTS.saturating_sub(s.used(*c))).sum());
        if !mem.recall("chest").is_null() && storage.is_some_and(|s| s.chests.len() < CHESTS.len() + 1) && free < CHESTS_FREE {
            let keys: Vec<&str> = CHESTS.iter().filter(|key| mem.recall(key).is_null()).copied().take(CHESTS_A_DAY).collect();
            for key in keys {
                build(key, "Chest", "(BC)130", home, &mut out);
            }
        }
        // ... and the wood for it bought from Robin when there is none at hand: a full chest under a full pack stops
        // nearly everything, and fifty wood cost less than the hour it takes to cut
        let crowded = !mem.recall("chest").is_null() && storage.is_some_and(|s| s.chests.iter().all(|c| s.used(*c) >= CHEST_CROWDED - 2));
        // (and the first chest's: with none, a full pack had no slot for wood and a year went by with nothing crafted)
        let no_chest = mem.recall("chest").is_null() && storage.is_none_or(|s| s.chests.is_empty());
        let short = crate::plan::CHEST_WOOD - all.count("388");
        let price = if clock.year >= 2 { 50 } else { 10 };
        if no_chest && clock.time <= 700 {
            crate::log_info!(crate::logging::Logger::new("sdvbot.plan"), "no chest yet: wood {} of {}, purse {real}, chests lying by {}", all.count("388"), crate::plan::CHEST_WOOD, all.count("(BC)130"));
        }
        if (crowded || no_chest) && short > 0 && all.count("(BC)130") == 0 && real >= short * price + 300 {
            out.extend(Shopping::new("Carpenter", vec![Want::id("(O)388", short, short * price)]).map(|s| Box::new(s) as Box<dyn Task>));
        }
        build("furnace", "Furnace", "(BC)13", home, &mut out);
        // machines that turn spares into goods for the shipping collection: jelly and pickles, mayonnaise, honey, wine
        // and juice, cheese. One a day: the first the materials are at hand for.
        for (key, recipe, id) in MACHINES {
            if build(key, recipe, id, home, &mut out) {
                break;
            }
        }
        if plot_tiles.len() >= 15 {
            // (one more where the plot has grown out of sight of those standing: in the middle of the tiles no
            // scarecrow watches, where the crows take a crop a day)
            let standing: Vec<Pos> = SCARECROWS.iter().filter_map(|k| plot::from_json(&serde_json::json!([mem.recall(k)])).first().copied()).collect();
            let seen = |p: &Pos| standing.iter().any(|s| (s.0 - p.0).pow(2) + (s.1 - p.1).pow(2) < SCARECROW_SIGHT * SCARECROW_SIGHT);
            let bare: Vec<Pos> = plot_tiles.iter().copied().filter(|p| !seen(p)).collect();
            if let Some(key) = SCARECROWS.iter().find(|k| mem.recall(k).is_null()).filter(|_| bare.len() >= UNWATCHED || standing.is_empty()) {
                let centre = bare.iter().fold((0, 0), |a, p| (a.0 + p.0, a.1 + p.1));
                let centre = (centre.0 / bare.len().max(1) as i64, centre.1 / bare.len().max(1) as i64);
                build(key, "Scarecrow", "(BC)8", centre, &mut out);
            }
        }
    }
    // the sprinkled field: sprinklers set in the next blocks while the bars (and quartz) for them are at hand
    if let Some(farm) = farm {
        crate::plan::irrigation::errand(world, data, progress, storage, mem, farm, &mut spoken, &mut out);
    }
    // a tapper on one tree of each kind (those whose trees are gone forgotten first)
    crate::tasks::tapper::forget_lost(world, mem);
    if crate::tasks::tapper::tapped(mem).len() < crate::tasks::tapper::SPECIES.len() && progress.known_crafting.iter().any(|r| r == "Tapper") && crate::tasks::tapper::ready(mem, world.clock.days_played) {
        let set = Box::new(SetTapper::new());
        if world.count(TAPPER) > 0 {
            out.push(set);
        } else if let Some(r) = data.recipes.get("Tapper", false) {
            if all.count(TAPPER) > 0 {
                out.push(fetching(vec![(TAPPER.to_string(), 1)], set));
            } else if from_chest(world, storage, &claimed(&r.ingredients, &spoken)).is_some() {
                spoken = with_spoken(&r.ingredients, &spoken);
                let craft = Box::new(Craft::new("Tapper", false, 1));
                let made = fetching(r.ingredients.clone(), Box::new(Sequence { label: "set a tapper on a tree".to_string(), tasks: vec![craft, set] }));
                let tidy = Box::new(Tidy::new(Keep::build(world, data, progress, storage.is_some()), false));
                out.push(Box::new(Sequence { label: "set a tapper on a tree".to_string(), tasks: vec![tidy, made] }));
            }
        }
    }
    crab_pots(thrifty, data, progress, storage, mem, &mut spoken, &mut out);
    // (the ore for sprinklers out of what is not being saved, once what is saved is nearly together: sixteen thousand
    // gold of ore were bought on the morning the Vault's twenty-five thousand were at hand)
    let buyer = if real * 10 >= fund * 7 && !crate::plan::life::ore_past_fund(progress, clock, real) { thrifty } else { world };
    out.extend(crate::plan::economy::errands(buyer, data, progress, storage, mem, farm, &mut spoken));
    // (what is made needs somewhere to go)
    let with_room = |task: Box<dyn Task>| -> Box<dyn Task> {
        let tidy = Box::new(Tidy::new(Keep::build(world, data, progress, storage.is_some()), false));
        Box::new(Sequence { label: task.name(), tasks: vec![tidy, task] })
    };
    // each recipe once (the chest's wood is left alone until it is made)
    let chest_due = mem.recall("chest").is_null() && !out.iter().any(|t| t.name() == "set up a Chest");
    // (and the furnace's stone: bars are what the tools and sprinklers are made of)
    let furnace_due = mem.recall("furnace").is_null() && progress.known_crafting.iter().any(|r| r == "Furnace");
    // (and the house's wood: the kitchen, and with it cooking and a wedding, waits on 450 wood that the collection's
    // fences, signs and machines spent as fast as it came in: 223 at hand in spring, 31 by fall)
    let house_wood = if world.player.house == 0 && world.player.house_upgrade_days <= 0 { crate::plan::activities::HOUSE_WOOD } else { 0 };
    let wood_spare = all.count("388") - house_wood;
    let mut made = 0;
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
        let wood_of = |r: &crate::data::recipes::Recipe| r.ingredients.iter().filter(|(id, _)| crate::world::item::bare(id) == "388").map(|(_, n)| *n).sum::<i64>();
        let Some(r) = data.recipes.get(name, false).filter(|r| !(axe_due && spends("334", r)) && !(chest_due && spends("388", r)) && !(furnace_due && name != "Furnace" && spends("390", r)) && !(house_wood > 0 && wood_of(r) > wood_spare) && !no_room(r)) else { continue };
        if from_chest(world, storage, &claimed(&r.ingredients, &spoken)).is_some() {
            out.push(with_room(fetching(r.ingredients.clone(), Box::new(Craft::new(name, false, 1)))));
            spoken = with_spoken(&r.ingredients, &spoken);
            made += 1;
        }
    }
    if world.player.house >= 1 {
        let mut cooked = 0;
        // gold left for pantry goods (out of the whole purse: a dish's flour is a hundred gold, and cooking is a
        // tenth of Perfection; saving for the Vault it waited with everything else)
        let mut purse = real - CUSHION;
        let mut pantry: Vec<Want> = Vec::new();
        let pierre_shut = calendar::shop("SeedShop").is_none_or(|s| !s.opens_today(clock));
        let mut dishes: Vec<Box<dyn Task>> = Vec::new();
        let menu = cooking_menu(data, progress, &all);
        if clock.time <= 700 {
            let why: Vec<String> = menu.iter().take(8).map(|name| match data.recipes.get(name, true) {
                None => format!("{name}: no recipe"),
                Some(r) if no_room(r) => format!("{name}: no room"),
                Some(r) => match pantry_run(world, storage, &claimed(&r.ingredients, &spoken)) {
                    None => format!("{name}: short of {:?}", r.missing(&all)),
                    Some((_, cost)) => format!("{name}: can be made ({cost}g at Pierre's)"),
                },
            }).collect();
            crate::log_info!(crate::logging::Logger::new("sdvbot.plan"), "cooking: {} dishes known and never made, purse {purse}: {}", menu.len(), why.join("; "));
        }
        for name in &menu {
            if cooked >= RECIPES_A_DAY {
                break;
            }
            let Some(r) = data.recipes.get(name, true).filter(|r| !no_room(r)) else { continue };
            let wanted = with_spoken(&r.ingredients, &spoken);
            let Some((wants, _)) = pantry_run(world, storage, &claimed(&r.ingredients, &spoken)) else { continue };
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
            // (and is cooked tomorrow, with the morning's round at home: cooked the day its flour was bought, it was
            // a walk home from town in the afternoon and out again, an hour and a half of the day)
            let bought_first = !wants.is_empty();
            for w in wants {
                match pantry.iter_mut().find(|p| p.id == w.id) {
                    Some(p) => {
                        p.count += w.count;
                        p.budget += w.budget;
                    }
                    None => pantry.push(w),
                }
            }
            if !bought_first {
                dishes.push(with_room(fetching(r.ingredients.clone(), Box::new(Craft::new(name, true, 1)))));
            }
            spoken = wanted;
            purse -= cost;
            cooked += 1;
        }
        // one trip to Pierre's for what tomorrow's dishes are made with; today's are cooked before the farm is left
        if let Some(shop) = Shopping::new("SeedShop", pantry).filter(|s| !s.wants.is_empty()) {
            // (room for what is bought first: a full pack has the shop refuse the flour)
            let tidy = Box::new(Tidy::new(Keep::build(world, data, progress, storage.is_some()), false));
            out.push(Box::new(Sequence { label: shop.name(), tasks: vec![tidy, Box::new(shop)] }));
        }
        out.splice(0..0, dishes);
    }
    out
}

/// `needs` on top of what is already spoken for.
/// `needs`, each with what is already spoken for of that same thing on top: what must be at hand for `needs` to be met
/// (only its own things count: with the whole ledger asked for, one bundle's want of a wine no one had failed every
/// recipe, and nothing was crafted for a season).
pub(crate) fn claimed(needs: &[(String, i64)], spoken: &[(String, i64)]) -> Vec<(String, i64)> {
    needs.iter().map(|(id, n)| (id.clone(), n + spoken.iter().filter(|(s, _)| s == id).map(|(_, m)| *m).sum::<i64>())).collect()
}

/// The ledger with `needs` added (what the next plan must leave alone).
pub(crate) fn with_spoken(needs: &[(String, i64)], spoken: &[(String, i64)]) -> Vec<(String, i64)> {
    let mut out = spoken.to_vec();
    for (id, n) in needs {
        match out.iter_mut().find(|(o, _)| o == id) {
            Some((_, m)) => *m += n,
            None => out.push((id.clone(), *n)),
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::data::bundles::BundleSet;
    use crate::plan::herd::{at_least, next_housing};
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
        // a farm of trees to fell: the axe's first step before the pickaxe's second (once the sowing days are over)
        let felling = World::parse(&json!({"time": {"day": 10, "season": "fall"}, "player": {"money": 7796, "deepest_mine": 120}, "inventory": [
            {"slot": 0, "id": "(T)Pickaxe", "type": "tool", "tool": "Pickaxe", "level": 1},
            {"slot": 1, "id": "(T)Axe", "type": "tool", "tool": "Axe", "level": 0},
            {"slot": 2, "id": "(O)334", "type": "object", "stack": 6}
        ]}));
        assert_eq!(upgrade_choice(&felling).unwrap().0, "Copper Axe");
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
        let w = |deepest: i64, name: &str, damage: i64| World::parse(&json!({"player": {"money": 20000, "deepest_mine": deepest}, "inventory": [{"slot": 0, "id": "(W)0", "name": name, "type": "weapon", "tool": "MeleeWeapon", "damage": damage}]}));
        assert_eq!(sword_to_buy(&w(50, "Rusty Sword", 3)), Some(("Claymore", 2000)));
        assert_eq!(sword_to_buy(&w(30, "Rusty Sword", 3)), Some(("Silver Saber", 750)));
        assert_eq!(sword_to_buy(&w(30, "Silver Saber", 11)), None);
        assert_eq!(sword_to_buy(&w(15, "Rusty Sword", 3)), None, "not on Marlon's shelf yet");
        assert_eq!(sword_to_buy(&w(90, "Obsidian Edge", 37)), None);
        // boots: none worn, a floor-10 purse of two thousand buys the leather pair; a game that does not say what is worn buys none
        let mut barefoot = w(15, "Rusty Sword", 3);
        barefoot.player.worn = -1;
        assert_eq!(boots_to_buy(&barefoot), Some(("Leather Boots", 500)));
        barefoot.player.deepest_mine = 45;
        assert_eq!(boots_to_buy(&barefoot), Some(("Combat Boots", 1250)));
        barefoot.player.worn = 6;
        assert_eq!(boots_to_buy(&barefoot), None);
        assert_eq!(boots_to_buy(&w(45, "Rusty Sword", 3)), None);
    }

    #[test]
    fn copper_for_the_axe() {
        let w = World::parse(&json!({"player": {"money": 19000}, "inventory": [
            {"slot": 0, "id": "(T)Axe", "type": "tool", "tool": "Axe"},
            {"slot": 1, "id": "(O)334", "type": "object", "stack": 3},
            {"slot": 2, "id": "(O)382", "type": "object", "stack": 9}
        ]}));
        assert_eq!(ore_to_buy(&w, (0, 0, 0))[0], Want::id("(O)378", 10, 750));
        let mut later = w.clone();
        later.clock.year = 2;
        assert_eq!(ore_to_buy(&later, (0, 0, 0))[0], Want::id("(O)378", 10, 1500), "Clint's second-year price");
        // two sprinklers' bars on top: the copper for them too, and their iron, though the purse is small
        let wants = ore_to_buy(&w, (2, 2, 0));
        assert_eq!(wants[0], Want::id("(O)378", 20, 1500));
        assert_eq!(wants[1], Want::id("(O)380", 10, 1500));
        assert_eq!(wants.len(), 2, "coal enough is carried");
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
        assert_eq!(bundle_areas(&w, &data, &p), vec![0], "short of gold the Vault waits");
        let rich = World::parse(&json!({"time": {"day": 10, "season": "spring"}, "player": {"money": 15000}, "inventory": [{"slot": 0, "id": "(O)24", "type": "object", "stack": 1}]}));
        assert_eq!(bundle_areas(&rich, &data, &p), vec![0, 4]);
        p.center.can_read = false;
        assert!(bundle_areas(&w, &data, &p).is_empty());
    }
}

#[cfg(test)]
mod chest_tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn a_spot_is_found_on_a_farm_still_under_grass() {
        let g = Grid::from_rows("Farm", &["##########", "#gggggggg#", "#gggggggg#", "#gggggggg#", "#gggggggg#", "##########"]);
        assert!(free_spot(&g, (2, 2), &std::collections::HashSet::new()).is_some());
    }

    #[test]
    fn the_first_chest_s_wood_is_bought_when_there_is_no_chest() {
        let w = World::parse(&json!({"time": {"time": 700, "day": 11, "season": "spring", "year": 2}, "player": {"money": 13000, "location": "Farm", "backpack": 36}, "inventory": [{"slot": 0, "id": "(T)Axe", "type": "tool", "tool": "Axe"}]}));
        let progress = Progress::parse(&json!({"crafting": {"done": [], "missing": ["Chest"], "known": ["Chest"]}}));
        let data = GameData::default();
        let mut mem = Memory::default();
        let g = Grid::from_rows("Farm", &["##########", "#........#", "#........#", "#........#", "#........#", "##########"]);
        let names: Vec<String> = errands(&w, &data, &progress, None, &mut mem, Some(&g)).iter().map(|t| t.name()).collect();
        assert!(names.iter().any(|n| n.starts_with("shop at Carpenter")), "{names:?}");
        let shut: Vec<String> = errands(&w, &data, &progress, None, &mut mem, Some(&g)).iter().filter(|t| t.shut_today(&w.clock)).map(|t| t.name()).collect();
        assert!(shut.is_empty(), "shut today: {shut:?}");
    }
}
