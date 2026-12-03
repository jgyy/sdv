//! The day's main activities and what an hour of each is worth, in Perfection points (gold counted at the
//! `gold_worth` knob). The day planner fills the hours between the morning chores and bedtime with the best of them.
//!
//! The values are rough on purpose: every part of Perfection has to be finished in the end, so they only decide the
//! order. Parts that can only be worked at a limited pace (two gifts a week per villager, fish that bite in one season)
//! are weighted up so their windows are not wasted.

use crate::data::bundles;
use crate::data::calendar;
use crate::data::perfection::{Breakdown, Progress};
use crate::data::social::Taste;
use crate::data::GameData;
use crate::learn::Knobs;
use crate::plan::keep::Keep;
use crate::tasks::social::{best_gift, Visit};
use crate::world::item::category;
use crate::world::{minutes_of, time_of, Season, Tool, World};

/// Gold that counts as one Perfection point at `gold_worth` 1 (early gold buys the upgrades everything else needs).
pub const GOLD_PER_POINT: f64 = 20_000.0;
/// Fishing spots the bot knows how to reach.
pub const FISHING_PLACES: [&str; 5] = ["Beach", "Town", "Mountain", "Forest", "Woods"];
/// Forage rounds: locations near each other.
pub const FORAGE_ROUND: [&str; 5] = ["Farm", "Forest", "Town", "Mountain", "Beach"];
/// Rate-limited parts count this many times their share.
pub const SCARCE: f64 = 3.0;
/// About how many hours the Mines take, all the way down.
pub const MINE_HOURS: f64 = 30.0;
/// The first bigger backpack at Pierre's.
pub const BACKPACK_PRICE: i64 = 2000;
/// Robin's first house upgrade.
pub const HOUSE_PRICE: i64 = 10_000;
/// Wood Robin asks for the first house upgrade.
pub const HOUSE_WOOD: i64 = 450;
/// While the Mines are shallower than this, every other dry morning is worth a long dive: the elevator remembers only
/// every fifth floor, so short late visits never get any deeper.
pub const DIVE_FLOORS: i64 = 80;
/// The floor iron ore begins on.
pub const IRON_FLOORS: i64 = 40;
/// What an hour of a long dive in the Mines is worth.
pub const DIVE_VALUE: f64 = 1.6;
/// Hours a long dive in the Mines takes.
pub const DIVE_HOURS: f64 = 10.0;
/// How far down a trip for earth crystals walks.
pub const CRYSTAL_FLOOR: i64 = 20;
/// Dwarf Scroll I, and the floor the walk down for it ends at.
const SCROLL_ONE: &str = "96";
/// The floor the walk down for Dwarf Scroll I ends at.
const SCROLL_FLOOR: i64 = 40;
/// What an hour of the walk down for Dwarf Scroll I is worth, beside the visits it gives.
const SCROLL_VALUE: f64 = 3.5;
/// Mines floors with a pool, and the fish only found there.
/// What a block at the hundredth floor's pool is worth while the fish smoker waits for its cave jelly: just under
/// a round of the ground for the museum.
const JELLY_VALUE: f64 = 2.9;
/// The pool the cave jelly is fished for in once the Mines are walked that deep (its floors, 80 to 119, give it).
const JELLY_FLOOR: i64 = 100;
/// Mines pools as (first floor, fish found there).
pub const POOLS: [(i64, &[&str]); 3] = [(20, &["156", "158"]), (60, &["161"]), (100, &["162"])];
/// Villagers a round of visits is given to choose from.
pub const ROUND: usize = 16;
/// A fishing block while a fish with a narrow window is biting.
pub const FLEETING_FISH: f64 = 1.3;
/// A fishing block where a fish an open bundle waits for can bite within it.
pub const BUNDLE_FISH: f64 = 4.4;
/// ... and the longest such a block lasts.
pub const BUNDLE_FISH_HOURS: f64 = 4.5;
/// How long a fishing block lasts.
pub const FISHING_MINUTES: i64 = 180;
/// A forage round while a bundle waits for the season's wild things.
pub const BUNDLE_FORAGE: f64 = 0.85;
/// A purse lighter than this is what everything waits on: seeds (the one thing that doubles gold in a week), a sword,
/// the bigger backpack, ore for sprinklers. Until it fills, the hours go to what pays at once: fishing the richest
/// water is worth this much an hour, and the round of visits (friendship has years; nothing else can start without
/// gold) is made only every third day.
pub const POOR: i64 = 10_000;
/// What an hour of fishing the richest water is worth while the purse is light.
pub const POOR_FISHING: f64 = 1.5;
/// While the purse is light, the round of visits is made every this many days.
pub const POOR_VISITS_EVERY: i64 = 3;
/// ... in the first two seasons only: after them the round is made daily, poor or not.
pub const POOR_VISITS_DAYS: i64 = 56;

/// The outdoor place a location belongs to (a shop or house stands in one), for "is the farmer there already".
pub fn region(location: &str) -> &str {
    match location {
        "Mine" | "AdventureGuild" | "ScienceHouse" | "Tent" | "Railroad" | "BathHouse_Entry" | "BathHouse_Pool" => "Mountain",
        "FishShop" | "ElliottHouse" => "Beach",
        "AnimalShop" | "WizardHouse" | "LeahHouse" | "Woods" => "Forest",
        "SeedShop" | "Saloon" | "Blacksmith" | "ArchaeologyHouse" | "CommunityCenter" | "JojaMart" | "Hospital" | "ManorHouse" | "SamHouse" | "HaleyHouse" | "JoshHouse" | "Trailer" => "Town",
        _ if location.starts_with("UndergroundMine") => "Mountain",
        other => other,
    }
}

/// Is gold what the farm is short of?
pub fn poor(world: &World) -> bool {
    world.player.money < POOR + seed_fund(&world.clock)
}

/// Gold not to be touched around the turn of a season: the next season's seeds. A hundred tiles of cranberries are
/// twenty-four thousand gold on the first of fall and pay it back three times over; the first ten thousand of a
/// summer's end went to the Vault, an axe and a crab pot the day they were reached.
pub fn seed_fund(clock: &crate::world::Clock) -> i64 {
    let (ending, begun) = (clock.days_left() <= 7, clock.day <= 2);
    match clock.season {
        Season::Summer if ending => 20_000,
        Season::Fall if begun => 20_000,
        Season::Winter if ending => 8_000,
        Season::Spring if begun || ending => 8_000,
        Season::Summer if begun => 8_000,
        _ => 0,
    }
}

/// A soak in the bathhouse: below this share of energy (or six tenths of health), what it is worth, and the day the
/// way to it opens (the third of the first summer).
pub const SPA_ENERGY: f64 = 0.35;
/// What an hour of a soak in the bathhouse is worth.
pub const SPA_VALUE: f64 = 2.2;
/// Day played from which the railroad (and so the way to the bathhouse) is open.
pub const RAILROAD_DAY: i64 = 31;

/// A meal at the Saloon: below this share of energy, what it is worth an hour, the gold left in the purse after it,
/// the most salads at a sitting, and what a salad costs and gives.
pub const MEAL_ENERGY: f64 = 0.25;
/// What an hour of a meal at the Saloon is worth.
pub const MEAL_VALUE: f64 = 2.0;
/// Gold left in the purse after a meal at the Saloon.
pub const MEAL_PURSE: i64 = 250;
/// Salads eaten at one sitting at the Saloon, at most.
pub const MEAL_MOST: i64 = 2;
/// What a salad costs at the Saloon, in gold.
pub const SALAD_COST: i64 = 220;
/// Energy a salad gives.
pub const SALAD_ENERGY: f64 = 113.0;
/// The salad.
pub const SALAD: &str = "(O)196";

/// A forage round while the bushes hang full (salmonberries in spring, blackberries in fall): food for the Mines for
/// the picking, a few days a year.
pub const BERRY_FORAGE: f64 = 2.0;

/// The bathhouse is not set off for after this (hhmm).
const SPA_LATEST: i64 = 1630;

/// The kinds of way a block of the day can be spent.
#[derive(Clone, Debug, PartialEq)]
pub enum Kind {
    /// fishing at a place
    Fish(String),
    /// down to `target`, the elevator taking the farmer to `lift` first when given (else as deep as it goes)
    Mine {
        /// the floor the trip aims for
        target: i64,
        /// the ore in sight is gathered on the way
        want_ore: bool,
        /// the floor the elevator takes the farmer to first
        lift: Option<i64>,
    },
    /// a round of visits to these villagers
    Social(Vec<Visit>),
    /// foraging for these items
    Forage(Vec<String>),
    /// clearing the farm of wood and stone
    Lumber,
    /// a soak in the bathhouse's pool: energy and health back
    Spa,
    /// a meal at the Saloon: so many salads bought and eaten, for the energy
    Meal(i64),
    /// a day in the desert: Sandy's gift, her seeds, the pond's fish wanted
    /// `skull`: a look into the Skull Cavern (the Skull Key's quest is done by walking in)
    /// `dive`: a mine floor to dive to in the Skull Cavern (Qi's challenge asks for its 25th, floor 145)
    Desert {
        /// the gift for Sandy, if any
        gift: Option<String>,
        /// the seeds wanted from the Oasis
        seeds: Vec<String>,
        /// the pond's fish is wanted
        fish: bool,
        /// a look into the Skull Cavern is made
        skull: bool,
        /// the Skull Cavern floor to dive to, if any
        dive: Option<i64>,
    },
}

impl Kind {
    /// Where the activity is done, when it is one place: the walk there is counted against it.
    pub fn place(&self) -> Option<&str> {
        match self {
            Kind::Fish(place) if place.starts_with("UndergroundMine") => Some("Mine"),
            Kind::Fish(place) => Some(place),
            Kind::Mine { .. } => Some("Mine"),
            Kind::Lumber => Some("Farm"),
            Kind::Spa => Some("BathHouse_Entry"),
            Kind::Meal(_) => Some("Saloon"),
            _ => None,
        }
    }

    /// The short word for this kind of activity, as logged.
    pub fn name(&self) -> &'static str {
        match self {
            Kind::Fish(_) => "fish",
            Kind::Mine { .. } => "mine",
            Kind::Social(_) => "social",
            Kind::Forage(_) => "forage",
            Kind::Lumber => "lumber",
            Kind::Spa => "spa",
            Kind::Meal(_) => "meal",
            Kind::Desert { .. } => "desert",
        }
    }
}

/// A block of the day the planner can pick: what it is, what it is worth and when it can run.
#[derive(Clone, Debug, PartialEq)]
pub struct Activity {
    /// what the block does
    pub kind: Kind,
    /// Perfection points (and gold as points) an hour
    pub value: f64,
    /// how long a block of it lasts
    pub hours: f64,
    /// hours of the day it can run in (hhmm)
    pub from: i64,
    /// hhmm the block must be over
    pub to: i64,
}

impl Activity {
    /// The activity as it reads in the log and as a block's label.
    pub fn label(&self) -> String {
        match &self.kind {
            Kind::Fish(l) => format!("fish at {l}"),
            Kind::Mine { target, lift: Some(lift), .. } => format!("hunt on floors {lift}-{target}"),
            Kind::Mine { target, .. } => format!("mine to floor {target}"),
            Kind::Social(v) => format!("visit {} villagers", v.len()),
            Kind::Forage(r) => format!("forage {}", r.join("/")),
            Kind::Lumber => "clear the farm".to_string(),
            Kind::Spa => "soak in the bathhouse".to_string(),
            Kind::Meal(n) => format!("a meal of {n} at the Saloon"),
            Kind::Desert { .. } => "a day in the desert".to_string(),
        }
    }
}

/// Gold as points, by the gold worth knob.
fn gold(g: f64, knobs: &Knobs) -> f64 {
    g / GOLD_PER_POINT * knobs.get("gold_worth")
}

/// Can the Mines be entered? (The landslide clears on the fifth day.)
pub fn mines_open(world: &World, progress: &Progress) -> bool {
    progress.has("landslideDone") || world.clock.days_played >= 5
}

/// The deepest floor worth going for today.
pub fn mine_target(world: &World) -> i64 {
    let deepest = world.player.deepest_mine.min(120);
    // fifteen floors past the deepest on a good day, ten on an unlucky one (the trip ends anyway when tired, hurt or
    // late, and the elevator keeps every fifth floor: aimed five floors on, a trip from 29 stopped at 30 at noon)
    let step = if world.clock.luck > 0.0 { 15 } else { 10 };
    ((deepest + step) / 5 * 5).clamp(5, 120)
}

/// What an hour's hunt in the Mines is worth (before the `mine_bias` knob).
pub const HUNT_VALUE: f64 = 1.2;
/// The purple mushroom: on the Mines' floors from 81 down only.
const PURPLE_MUSHROOM: &str = "422";
/// What each piece the museum lacks that the lava floors give adds to a hunt there (at most four of them).
const LAVA_FIND_VALUE: f64 = 0.5;

/// Iron bars (with the ore for more, five to a bar) below which a trip to the iron floors is worth making, and what
/// an hour of it is worth: ahead of fishing and visits, behind a quest.
pub const IRON_STOCK: i64 = 8;
/// What an hour of the trip to the iron floors is worth.
pub const IRON_VALUE: f64 = 2.4;
/// Stone and coal below which the same trip is worth making, and what it is worth every other day (ahead of a round
/// of visits with every gift in hand).
pub const STONE_STOCK: i64 = 400;
/// Coal below which the trip to the Mines for materials is worth making.
pub const COAL_STOCK: i64 = 20;
/// What an hour of the trip for stone and coal is worth, every other day.
pub const MATERIALS_VALUE: f64 = 7.0;

/// Mines floors where each slayer goal's monsters keep, and about how many of them a floor gives: (goal, first floor,
/// last floor, kills a floor). Skeletons come at the farmer in numbers; duggies hide in the dirt and are seldom hit.
/// (Slimes are everywhere.)
pub const HAUNTS: [(&str, i64, i64, f64); 7] =
    [("Skeletons", 71, 79, 4.0), ("Duggy", 6, 29, 0.5), ("Crabs", 1, 29, 1.0), ("Insects", 1, 29, 3.0), ("Bats", 31, 79, 2.0), ("DustSpirits", 41, 79, 4.0), ("Shadows", 81, 119, 2.0)];

/// The floors to hunt on: those of the slayer goal soonest finished at the rate its monsters are met (and that the
/// elevator reaches), as (the floor the elevator goes to, the floor the trip ends on).
pub fn hunt(world: &World, progress: &Progress) -> Option<(i64, i64)> {
    // (the lava floors first while the museum lacks what they give: see `LAVA_FINDS`; and while the raccoons ask for
    // what is made of purple mushrooms, which grow on those floors only, and too few are by)
    let purple = crate::tasks::home::raccoon::wants(&progress.extra).iter().any(|(id, n)| {
        let need = match id.split_once(':') {
            Some((kind, of)) if of == PURPLE_MUSHROOM => n * crate::tasks::home::raccoon::inputs_per(kind),
            None if id == PURPLE_MUSHROOM => *n,
            _ => 0,
        };
        need > world.count_one_quality(PURPLE_MUSHROOM)
    });
    if world.player.deepest_mine >= 120 && (purple || progress.museum.missing.iter().any(|id| LAVA_FINDS.contains(&crate::world::item::bare(id)))) {
        return Some((80, 120));
    }
    let left = |key: &str| progress.monsters.iter().find(|m| m.key == key).map_or(0, |m| m.left());
    let floors = |(k, _, _, rate): &(&str, i64, i64, f64)| left(k) as f64 / rate;
    let (_, first, last, _) = HAUNTS.iter().filter(|(k, first, _, _)| *first <= world.player.deepest_mine && left(k) > 0).min_by(|a, b| floors(a).total_cmp(&floors(b)))?;
    Some((first / 5 * 5, ((last + 5) / 5 * 5).min(120)))
}

/// Every activity worth considering today, best value first.
pub fn candidates(world: &World, data: &GameData, progress: &Progress, knobs: &Knobs, keep: &Keep) -> Vec<Activity> {
    let b: Breakdown = progress.breakdown();
    let per = |name: &str| b.part(name).map_or(0.0, |p| p.per_unit());
    let mut out = Vec::new();
    let level = world.player.skills;
    // fish an open bundle waits for, none of it at hand: its water in its hours is worth a block ahead of a hunt or a
    // round of visits (a red snapper bites on a day of rain, a pufferfish on a summer's sunny afternoon; left to the
    // worth of "a new fish", neither was fished for in a year and a half)
    let center = &progress.center;
    let bundle_fish: Vec<String> = if center.unlocked && center.can_read && !center.joja && !center.complete {
        bundles::wanted_items(&bundles::states(&data.bundles, &center.bundles)).into_keys().filter(|id| data.fish.get(id).is_some() && world.count(id) == 0).collect()
    } else {
        Vec::new()
    };
    // fishing: new fish biting there today, plus the catch's gold
    if world.tool(Tool::FishingRod).is_some() {
        // fish that can bite while a block from now lasts (a night fish is no reason to go in the morning)
        let until = time_of((minutes_of(world.clock.time) + FISHING_MINUTES).min(minutes_of(2600)));
        // (and the fish a quest asks for, until one is at hand)
        let mut targets = progress.fish.missing.clone();
        targets.extend(progress.quests.kept().into_iter().filter(|(id, n)| data.fish.get(id).is_some() && world.count(id) < *n).map(|(id, _)| id));
        targets.extend(bundle_fish.iter().cloned());
        // (and the fish a dish known and never cooked is made of: the carp surprise's three carp were never fished
        // for, a carp being no new fish)
        let dish_fish = progress
            .cooking
            .missing
            .iter()
            .filter(|n| progress.known_cooking.contains(n))
            .filter_map(|n| data.recipes.get(n, true))
            .flat_map(|r| r.ingredients.iter().filter(|(id, n)| data.fish.get(id).is_some() && world.count(id) < *n).map(|(id, _)| id.clone()).collect::<Vec<_>>());
        targets.extend(dish_fish);
        // (and the fish the raccoons' request and the next two ask for, short of what they want)
        for (id, n) in crate::tasks::home::raccoon::wants(&progress.extra).into_iter().chain(crate::tasks::home::raccoon::upcoming(&progress.extra, 2)) {
            let fish = id.split_once(':').map_or(id.as_str(), |(_, of)| of).to_string();
            if data.fish.get(&fish).is_some() && world.count(&fish) < n && !targets.contains(&fish) {
                targets.push(fish);
            }
        }
        // (and a squid for the fish pond that makes its ink, while none keeps one: squid bite only on winter nights)
        if crate::plan::herd::ponds_wanted(progress).0 && !progress.fish_ponds.iter().any(|p| p.fish == "(O)151") && world.count("151") == 0 {
            targets.push("151".to_string());
        }
        let wanted = data.fish.today_by_location(&targets, &world.clock, level.fishing, until);
        // what each water pays: the mean price of what bites there now
        let pay = |place: &str| -> f64 {
            let prices: Vec<i64> = data.fish.0.values().filter(|f| !f.legendary && !f.trap && f.bites(place, &world.clock, level.fishing)).map(|f| data.objects.price(&f.id)).collect();
            prices.iter().sum::<i64>() as f64 / prices.len().max(1) as f64
        };
        let richest = FISHING_PLACES.iter().map(|p| pay(p)).fold(1.0, f64::max);
        for place in FISHING_PLACES {
            if place == "Woods" && !progress.has("beenToWoods") || calendar::festival_at(&world.clock, place) {
                continue;
            }
            let new = wanted.get(place).map_or(0, |f| f.len()) as f64;
            let rain = if world.clock.weather.wet() { 1.2 } else { 1.0 };
            let skill = if level.fishing < 10 { per("farmer_level") * 0.5 } else { 0.0 };
            // fish pay at once: while the first backpack is still to be bought, that counts for a lot
            let saving = if world.player.backpack <= 12 && world.player.money < BACKPACK_PRICE { 0.5 } else { 0.0 };
            let v = (new.min(3.0) * 0.5 * per("fish") * SCARCE + gold(300.0 + 80.0 * level.fishing as f64, knobs) + skill + saving) * rain * knobs.get("fish_bias");
            // a missing fish with a narrow window, biting right now, is not left for another year
            let now = wanted.get(place).is_some_and(|f| f.iter().any(|id| data.fish.get(id).is_some_and(|f| f.fleeting() && f.bites(place, &world.clock, level.fishing))));
            let v = if now { v.max(FLEETING_FISH) } else { v };
            // a bundle's fish biting here now, or within the hour: the block lasts as long as it bites
            let soon = minutes_of(world.clock.time) + 60;
            let bites_until = wanted
                .get(place)
                .into_iter()
                .flatten()
                .filter(|id| bundle_fish.contains(id))
                .filter_map(|id| data.fish.get(id))
                .filter_map(|f| f.next_window(world.clock.time))
                .filter(|(from, _)| minutes_of(*from) <= soon)
                .map(|(_, to)| to)
                .max();
            if let Some(end) = bites_until {
                let hours = ((minutes_of(end) - minutes_of(world.clock.time)) as f64 / 60.0).clamp(1.0, BUNDLE_FISH_HOURS);
                out.push(Activity { kind: Kind::Fish(place.to_string()), value: v.max(BUNDLE_FISH), hours, from: 600, to: end.min(2400) });
                continue;
            }
            // short of gold: the richest water is fished for what it pays (the water at hand counts for a quarter
            // more: the walk to another is half an hour of the block)
            let near = if region(&world.player.location) == place { 1.25 } else { 1.0 };
            let v = if poor(world) { v.max(POOR_FISHING * (pay(place) / richest * near).min(1.25)) } else { v };
            out.push(Activity { kind: Kind::Fish(place.to_string()), value: v, hours: 3.0, from: 600, to: 2400 });
        }
    }
    // the pools on some Mines floors hold fish found nowhere else
    if world.tool(Tool::FishingRod).is_some() && world.clock.time <= 2000 {
        for (floor, fish) in POOLS {
            let for_bundle = fish.iter().any(|id| bundle_fish.iter().any(|b| b == id));
            let new = fish.iter().filter(|id| progress.fish.is_missing(id)).count() as f64 + if for_bundle { 1.0 } else { 0.0 };
            if world.player.deepest_mine >= floor && new > 0.0 {
                let v = new * 0.5 * per("fish") * SCARCE * knobs.get("fish_bias");
                let v = if for_bundle { v.max(BUNDLE_FISH) } else { v };
                out.push(Activity { kind: Kind::Fish(format!("UndergroundMine{floor}")), value: v, hours: 3.0, from: 600, to: 2400 });
            }
        }
    }
    // a cave jelly for the fish smoker (its recipe known and never made: the smoker's fish is one of the bin's last
    // things): out of the pool on the Mines' hundredth floor, where one bite in a dozen is the jelly. Once every pool's
    // fish was caught nothing ever fished there again
    // (any pool of the Mines gives it, a tenth of the bites: the twentieth floor's is the nearest. And the raccoons'
    // smoked fish wants a smoker too: their first request waited on one)
    let smoked = crate::tasks::home::raccoon::wants(&progress.extra).iter().any(|(id, _)| id.starts_with("SmokedFish"));
    let smoker = (progress.crafting.missing.iter().any(|r| r == "Fish Smoker") || smoked) && progress.known_crafting.iter().any(|r| r == "Fish Smoker");
    // (the game's own rule, MineShaft.getFish: on floors 80 to 119 a catch that is not the lava eel is the jelly one
    // time in twenty, luck adding to it; the twentieth floor's pool gave none in twenty-eight bites. So the hundredth
    // floor's pool once the Mines are walked that deep, the twentieth's until then)
    if smoker && world.count("CaveJelly") == 0 && world.tool(Tool::FishingRod).is_some() && world.player.deepest_mine >= 20 && world.clock.time <= 1800 {
        let floor = if world.player.deepest_mine >= JELLY_FLOOR { JELLY_FLOOR } else { 20 };
        out.push(Activity { kind: Kind::Fish(format!("UndergroundMine{floor}")), value: JELLY_VALUE, hours: 3.0, from: 600, to: 2400 });
    }
    // mining: deeper floors (the stardrop on 100, the Skull Key on 120), ore, monsters, two skills
    let fit = world.player.health * 10 >= world.player.max_health * 6;
    // (not from the evening on: the walk there would take what is left of the day)
    // (a hunt may begin as late as seven once the Mines are walked: the cart takes the farmer there from town and home
    // to the bus stop, and the round of visits, which wants the daylight, goes before it)
    let latest = if world.player.deepest_mine >= 120 { 1900 } else { 1800 };
    // (a day of the walk down for the dwarf's scroll is the day's mining: offered beside it, the deep hunt was worth
    // more by the gold it reckons, and the walk for the scroll never came)
    let scroll_day = progress.museum.is_missing(SCROLL_ONE)
        && world.count(SCROLL_ONE) == 0
        && world.clock.day % 3 == 1
        && mines_open(world, progress)
        && world.player.deepest_mine >= SCROLL_FLOOR
        && world.tool(Tool::Hoe).is_some()
        && world.tool(Tool::Pickaxe).is_some()
        && world.clock.time <= 1500;
    if mines_open(world, progress) && world.tool(Tool::Pickaxe).is_some() && fit && world.clock.time <= latest && !scroll_day {
        // the way down is long: the stardrop and the Skull Key share their worth over its hours, and the ore on the way
        // pays for the upgrades and sprinklers everything else needs
        let deep = if world.player.deepest_mine < 120 { per("stardrops") / MINE_HOURS + 0.2 } else { 0.0 };
        // the slayer goals take thousands of kills between them: an hour moves them only a little
        let monsters = progress.monsters_left().count() as f64 * per("monsters") * 0.005;
        let skills = (if level.mining < 10 { 1.0 } else { 0.0 } + if level.combat < 10 { 1.0 } else { 0.0 }) * per("farmer_level") * 0.5;
        let museum = (progress.museum.missing.len() as f64).min(10.0) * 0.002;
        let v = (deep + monsters + skills + museum + gold(250.0 + 60.0 * level.mining as f64, knobs)) * knobs.get("mine_bias");
        // (every dry day until the iron floors: iron is the sprinklers', the steel tools' and the furnaces' bar)
        let dive = world.player.deepest_mine < DIVE_FLOORS && world.clock.time <= 1300 && (world.clock.day % 2 == 0 || world.player.deepest_mine < IRON_FLOORS) && !world.clock.weather.wet();
        let (v, hours) = if dive { (v.max(DIVE_VALUE), DIVE_HOURS) } else { (v, 4.0) };
        // the Mines all walked: a trip is a hunt on the floors of the slayer goal nearest done
        // (each slayer goal finished is a twelfth of a tenth of Perfection, and the fights level combat, whose levels
        // count and teach recipes: a hunt is worth more than the formula above gives it)
        let (kind, v, hours) = match hunt(world, progress).filter(|_| world.player.deepest_mine >= 120) {
            // (and the lava floors' finds for the museum count beside the slayer goals: see `LAVA_FINDS`)
            Some((lift, end)) => {
                let finds = progress.museum.missing.iter().filter(|id| LAVA_FINDS.contains(&crate::world::item::bare(id))).count() as f64;
                let museum = if lift >= 80 { finds.min(4.0) * LAVA_FIND_VALUE } else { 0.0 };
                (Kind::Mine { target: end, want_ore: true, lift: Some(lift) }, v.max(HUNT_VALUE * knobs.get("mine_bias")) + museum, 4.0)
            }
            None => (Kind::Mine { target: mine_target(world), want_ore: world.player.deepest_mine >= 5, lift: None }, v, hours),
        };
        out.push(Activity { kind, value: v, hours, from: 600, to: 2200 });
    }
    // iron for the field: every sprinkler takes a bar, the steel tools five each, and floors 60 to 80 give ten ore an
    // hour (a board quest for ten was filled on floors 61 and 62 in one). A trip while little is by, begun at a
    // different stop of the elevator each day.
    let iron = world.count("335") + world.count("380") / 5;
    // (and for stone and coal, which the same floors give: staircases and jars had the stone down to forty-four, with
    // no bar of iron on the farm and no trip made in three weeks, the hours going to visits. Every other day such a
    // trip goes ahead of the round of visits, while any of the three is short)
    let short = iron < IRON_STOCK || world.count("390") < STONE_STOCK || world.count("382") < COAL_STOCK;
    if mines_open(world, progress) && world.tool(Tool::Pickaxe).is_some() && fit && world.player.deepest_mine >= 80 && short && world.clock.time <= 1700 {
        let lift = 45 + 5 * (world.clock.days_played % 6);
        let value = if world.clock.day % 2 == 0 { MATERIALS_VALUE } else { IRON_VALUE };
        out.push(Activity { kind: Kind::Mine { target: 80, want_ore: true, lift: Some(lift) }, value: value * knobs.get("mine_bias").max(1.0), hours: 4.5, from: 600, to: 2200 });
    }
    // earth crystals and quartz lie on the upper floors: a short trip while a recipe wants one and none is by
    let crystal = progress.crafting.is_missing("Mayonnaise Machine") && world.count("86") == 0 && world.count("(BC)24") == 0;
    // (every fourth day: crystals come by chance, and the rest of the farm cannot wait on them)
    if crystal && world.clock.day % 4 == 0 && mines_open(world, progress) && world.player.deepest_mine >= 20 && world.tool(Tool::Pickaxe).is_some() && world.clock.time <= 2000 {
        out.push(Activity { kind: Kind::Mine { target: CRYSTAL_FLOOR, want_ore: false, lift: Some(5) }, value: per("shipped") + 0.7, hours: 3.0, from: 600, to: 2300 });
    }
    // the first of the dwarf's scrolls: only the Mines' ground gives it (a hoed tile in some six hundred), and the
    // upper floors are mostly ground. A walk down from the fifth to the fortieth, the floor beside the way hoed, every
    // third day while the museum lacks it: the translation guide it completes is the Dwarf's friendship (nothing given
    // him counts before), his shop (a book of "Well-read", two recipes) and a power
    if scroll_day {
        // (worth nearly a quest's block: at a hunt's worth, then an iron trip's, the deep hunt took the day's mining
        // ahead of it every time, and it was never walked)
        out.push(Activity { kind: Kind::Mine { target: SCROLL_FLOOR, want_ore: false, lift: Some(5) }, value: per("friends") + SCROLL_VALUE, hours: 4.0, from: 600, to: 2200 });
    }
    // the stardrop in the chest on floor 100, if the elevator already goes there
    if mines_open(world, progress) && world.player.deepest_mine >= 100 && !progress.stardrop("CF_Mines") && world.tool(Tool::Pickaxe).is_some() && world.clock.time <= 2000 {
        out.push(Activity { kind: Kind::Mine { target: 100, want_ore: false, lift: None }, value: per("stardrops") + 1.0, hours: 3.0, from: 600, to: 2300 });
    }
    // visiting villagers: talks and gifts that land today
    // more candidates than a round can see: the nearest are seen first, and many are behind shut doors
    let visits = plan_visits(world, data, progress, keep, ROUND);
    // (a round begun later than five is mostly walking: people go home and their doors shut)
    if !visits.is_empty() && world.clock.time <= 1700 {
        let mut points = 0.0;
        for (v, gain) in visits.iter().take(8) {
            let max = progress.friend(&v.npc).map_or(2500, |f| f.max.max(1)) as f64;
            points += gain / max;
        }
        let villagers = progress.friends.iter().filter(|f| f.perfection).count().max(1) as f64;
        let v = points * 11.0 / villagers * SCARCE * knobs.get("social_bias") / 2.0;
        // (a round of a dozen and more villagers walks for four hours and more, planned the shortest way round)
        let hours = if visits.len() >= 10 { 5.0 } else { 3.5 };
        out.push(Activity { kind: Kind::Social(visits.into_iter().map(|(v, _)| v).collect()), value: v, hours, from: 900, to: 2000 });
    }
    // foraging: the season's wild items the collection or a bundle still wants
    let forage_wanted = progress.shipped.missing.iter().filter(|id| data.objects.category(id) == category::FORAGE).count() as f64;
    let v = forage_wanted.min(6.0) * 0.1 * per("shipped") * SCARCE + gold(150.0, knobs) + if level.foraging < 10 { per("farmer_level") * 0.3 } else { 0.0 };
    // an open bundle waiting for this season's wild things: worth a round while they are about
    let v = if bundle_forage(world, data, progress) { v.max(BUNDLE_FORAGE) } else { v };
    let berries = matches!((world.clock.season, world.clock.day), (Season::Spring, 15..=18) | (Season::Fall, 8..=11));
    let v = if berries { v.max(BERRY_FORAGE) } else { v };
    // while the museum lacks things that lie in the ground (its last sixteen all do: bones, dolls, a rusty cog),
    // a long round a day of the places their spots come up in, every worm dug
    // (only for what the ground gives: the artifacts, not the dwarf's scrolls and gadget nor the minerals, which come
    // of monsters and geodes. With eight missing and one of them to be dug, the round was worth 3.0 and walked every
    // day, while the Mines' lava floors, which give six of the eight, saw a hunt a month)
    let diggable = diggable_missing(data, progress);
    let digging = diggable > 0 && world.tool(Tool::Hoe).is_some();
    // (only once the museum is down to its last things: with ninety-odd missing, minerals and geodes from the Mines fill
    // it far sooner, and a dig round worth 3.0 every day of the first year left the Mines at floor 29 into fall)
    let late = progress.museum.missing.len() <= MUSEUM_LATE;
    let dig_value = if late { (MUSEUM_FORAGE * diggable.min(3) as f64 / 3.0).max(MUSEUM_EARLY) } else { MUSEUM_EARLY };
    let v = if digging { v.max(dig_value) } else { v };
    let mut round: Vec<String> = FORAGE_ROUND.iter().filter(|l| !calendar::festival_at(&world.clock, l)).map(|s| s.to_string()).collect();
    // the Secret Woods' mushrooms and ferns, once the way is open
    if progress.has("beenToWoods") {
        round.insert(round.len().min(2), "Woods".to_string());
    }
    out.push(Activity { kind: Kind::Forage(round), value: v, hours: if digging { 3.0 } else { 1.5 }, from: 600, to: 2000 });
    // clearing the farm: wood and stone for chests, the house, the boat
    let wood = world.count("388");
    let stone = world.count("390");
    // the first house upgrade (the kitchen, and so every cooked dish) takes 450 wood: worth going for once the gold
    // is near. The wood is also what the coop and barn take, so it is worth more than the kitchen alone.
    let house = if world.player.house == 0 && world.player.house_upgrade_days <= 0 && world.player.money >= HOUSE_PRICE / 2 && wood < HOUSE_WOOD { per("cooking") * 6.0 } else { 0.0 };
    // a coop opens the eggs: a shipped egg, and the many dishes made with them
    let wants_coop = crate::plan::herd::next_housing(progress).is_some_and(|(_, gold, needed, _)| world.player.money >= gold && wood < needed);
    let coop = if wants_coop { per("cooking") * 8.0 } else { 0.0 };
    // a copper axe and little hardwood: the farm's stumps are worth going for
    let hardwood = if world.tool(Tool::Axe).is_some_and(|a| a.level >= 1) && world.count("709") < 20 { per("crafting") * 3.0 } else { 0.0 };
    let need = house + coop + hardwood + if wood < HOUSE_WOOD || stone < 200 { 0.06 } else { 0.01 };
    // (the coop's hundreds of wood want long blocks: the walk to the trees takes a good part of a short one)
    // (a block on the farm's debris may run into the evening: the farmer is home by then)
    let (hours, to) = if wants_coop { (4.0, 2200) } else { (1.5, 2100) };
    out.push(Activity { kind: Kind::Lumber, value: need + if level.foraging < 10 { per("farmer_level") * 0.3 } else { 0.0 }, hours, from: 600, to });
    // worn out or hurt with day left: a soak in the bathhouse (the railroad's landslide clears on the third of the
    // first summer) gives it all back for the walk there, and the Mines are next door
    let spent = world.player.energy() < SPA_ENERGY || world.player.health * 10 < world.player.max_health * 6;
    // (not late in the day: the walk there and back is two hours and more from the valley's far ends. A soak at six
    // in the evening was followed by a walk to the beach that left ten minutes to fish, and a full bar of energy
    // went to bed)
    if spent && world.clock.days_played >= RAILROAD_DAY && world.clock.time <= SPA_LATEST && !calendar::festival_at(&world.clock, "Mountain") {
        out.push(Activity { kind: Kind::Spa, value: SPA_VALUE, hours: 3.0, from: 600, to: 2200 });
    }
    // the day's strength spent with hours of it left: a meal at the Saloon. A salad is 113 points of energy for 220g,
    // and fifteen casts of the rod (or two floors of the Mines) come of it: the gold is back by night threefold
    let short = world.player.max_stamina - world.player.stamina;
    let helpings = ((short / SALAD_ENERGY) as i64).min((world.player.money - MEAL_PURSE) / SALAD_COST).min(MEAL_MOST);
    // (not on a day the Saloon keeps shut: the evening of the Moonlight Jellies it was walked to from the Forest)
    let serves = calendar::shop("Saloon").is_some_and(|s| s.opens_today(&world.clock));
    if world.player.energy() < MEAL_ENERGY && helpings >= 1 && (1100..=2100).contains(&world.clock.time) && !calendar::festival_at(&world.clock, "Town") && serves {
        out.push(Activity { kind: Kind::Meal(helpings), value: MEAL_VALUE, hours: 2.0, from: 1100, to: 2300 });
    }
    crate::plan::quests::boost(&mut out, world, data, progress);
    out.sort_by(|a, b| b.value.total_cmp(&a.value));
    out
}

/// What a day in the desert is worth while something there is still wanted.
pub const DESERT_VALUE: f64 = 3.0;

/// A day in the desert (the bus runs once the Vault is done): Sandy, the Oasis seeds, coconuts and cactus fruit,
/// sandfish and scorpion carp. Every third day while any of it is still wanted; planned as the morning's main errand.
/// Qi's challenge floor (the Skull Cavern's 25th), and the least weapon damage a dive goes with.
pub const QI_FLOOR: i64 = 145;
/// The least weapon damage a dive into the Skull Cavern goes with.
pub const DIVE_DAMAGE: i64 = 30;
/// Staircases taken on a dive at most; and by a farm with gold to spare, which buys their stone at Robin's.
pub const DIVE_STAIRCASES: i64 = 8;
/// Staircases taken on a dive at most by a farm with gold to spare.
pub const DIVE_STAIRCASES_RICH: i64 = 25;
/// Gold a farm has before it counts as rich enough to buy staircases for a dive.
pub const DIVE_RICH: i64 = 400_000;
/// ... and while the Cryptic Note asks for the cavern's hundredth floor: twenty-five reached its thirty-seventh at
/// best, a floor a quarter of an hour without one; with this many most of the way down is a staircase a floor.
pub const CRYPTIC_STAIRCASES: i64 = 105;

/// Staircases a dive takes at most.
pub fn dive_staircases(world: &World, progress: &Progress) -> i64 {
    if world.player.money < DIVE_RICH {
        DIVE_STAIRCASES
    } else if progress.quests.has(crate::data::quests::CRYPTIC_NOTE) {
        CRYPTIC_STAIRCASES
    } else {
        DIVE_STAIRCASES_RICH
    }
}
/// Beyond Qi's challenge the cavern is dived for what only it gives: iridium (the anchor of Willy's boat, the best
/// sprinklers) while fewer than so many bars' worth are at hand, and three of the Guild's lists. How deep such a dive
/// aims (a floor of the Mines' count: the hundredth of the cavern).
pub const DEEP_FLOOR: i64 = 220;
/// Iridium bars' worth wanted before the cavern is no longer dived for it.
const IRIDIUM_WANTED: i64 = 30;
/// The Guild's monster lists whose targets are found in the Skull Cavern.
const CAVERN_LISTS: [&str; 3] = ["Mummies", "Serpents", "Dinos"];

/// Is there a reason to dive the Skull Cavern beyond Qi's challenge? (While the museum lacks anything: the cavern's
/// stones give the omni geodes the desert's trader takes for artifact troves, and its prehistoric floors the
/// dinosaur egg.)
pub fn cavern_wanted(all: &World, progress: &Progress) -> bool {
    let lists = progress.monsters.iter().any(|m| CAVERN_LISTS.contains(&m.key.as_str()) && m.killed < m.count);
    // ("Cryptic Note", the secret note's quest: the Skull Cavern's hundredth floor, DEEP_FLOOR)
    let cryptic = progress.quests.has(crate::data::quests::CRYPTIC_NOTE);
    let dino_egg = progress.shipped.is_missing(crate::tasks::mine::DINO_MAYO) && all.count(crate::tasks::mine::DINO_EGG) == 0;
    all.player.has("skull_key")
        && all.weapon().is_some_and(|w| w.damage >= DIVE_DAMAGE)
        // (and the dinosaur egg for the bin's dinosaur mayonnaise: a pepper rex of the cavern leaves one in ten)
        && (lists || cryptic || all.count("337") + all.count("386") / 5 < IRIDIUM_WANTED || !progress.museum.missing.is_empty() || dino_egg)
}

/// How many dives' worth of stone is bought at Robin's for the cavern's staircases: one while Perfection is short, none
/// past it. (For the Cryptic Note alone, every dive begins again at the cavern's first floor and took seventy
/// staircases to reach its sixty-ninth: six thousand stone, 600,000 gold, a try, four tries in a season.)
pub fn stone_scale(_w: &World, progress: &Progress) -> i64 {
    i64::from(progress.game_percent < 1.0)
}

/// The day in the desert as an activity, when a reason to go is open.
pub fn desert_trip(world: &World, data: &GameData, progress: &Progress, keep: &Keep) -> Option<Activity> {
    use crate::tasks::bus::{BUS_FROM, OASIS_SEEDS, TICKET};
    // (one day in three, the day after the island's: with the island on odd days and the desert on even ones no day
    // was left for the town, and Pierre's flour, Clint's geodes, the museum, the cart and the ground's artifact spots
    // all waited for an evening that came after their doors had shut)
    let cavern = cavern_wanted(world, progress);
    // (not in winter while the museum waits: the day goes on the ground's artifact spots, at their thickest then)
    if world.clock.season == crate::world::Season::Winter && !progress.museum.missing.is_empty() && progress.monsters_left().next().is_none() {
        return None;
    }
    if !progress.has("ccVault")
        || world.clock.day % 3 != 2
        || world.player.money < TICKET + 2000
        || calendar::festival_at(&world.clock, "BusStop")
        || calendar::festival_at(&world.clock, "Desert")
        || crate::plan::goals::legend_day(world, progress)
    {
        return None;
    }
    let sandy = progress.friend("Sandy").is_some_and(|f| !f.maxed());
    // (a quest's crop: Kent's starfruit)
    // (and the ten beets Mr. Qi's hunt puts in the mayor's fridge: his quest names no item, and no beet seed was
    // ever bought for it)
    let fridge = |crop: &str| crop == "284" && progress.has("TH_Railroad") && !progress.has("TH_MayorFridge") && world.count("284") < 10;
    let quest_wants = |crop: &str| progress.quests.kept().iter().any(|(id, _)| id == crop) || fridge(crop);
    let skull = progress.quests.has(crate::data::quests::SKULL_KEY) && world.player.has("skull_key");
    // Qi's challenge: the Skull Cavern's 25th floor (healthy and with a weapon that bites)
    let dive = (progress.quests.has(crate::data::quests::QI_CHALLENGE) && world.player.has("skull_key") && world.weapon().is_some_and(|w| w.damage >= crate::plan::activities::DIVE_DAMAGE))
        .then_some(QI_FLOOR);
    let dive = dive.or(cavern.then_some(DEEP_FLOOR));
    // (Sandy's seeds also for a crop still short of the fifteen shipped that "Polyculture" counts)
    let poly = |crop: &str| progress.crops_shipped.get(crop).is_some_and(|n| *n < crate::plan::goals::honours::POLYCULTURE);
    // (only a crop that can still ripen this season: planted tomorrow at the earliest)
    let ripens = |crop: &str| data.crops.by_harvest(crop).is_some_and(|c| c.days_available(world.clock.season, world.clock.day + 1) > c.grow_days_with(0.0));
    let seeds: Vec<String> = OASIS_SEEDS
        .iter()
        // (and the starfruit for the Junimo huts' makings, nine each: in any season once the island's field takes them,
        // where every crop grows all year)
        .filter(|(_, crop, season)| {
            let island = progress.island.perches.iter().any(|p| p.name == "Turtle" && !p.idle);
            let huts = *crop == crate::plan::life::junimo::STARFRUIT
                && crate::plan::life::junimo::starfruit_short(world, progress) > world.count("486")
                && (island || *season == world.clock.season && ripens(crop));
            huts || *season == world.clock.season && (progress.shipped.is_missing(crop) || quest_wants(crop) || poly(crop)) && (world.count(crop) == 0 || fridge(crop)) && ripens(crop)
        })
        .map(|(seed, _, _)| seed.to_string())
        .collect();
    let forage = ["88", "90"].iter().any(|id| progress.shipped.is_missing(id));
    // (and for the Center's bundles: the Fish Tank's specialty bundle waited a season for a sandfish, the one caught
    // for the collection long since shipped)
    let bundle_wants = {
        let states = crate::data::bundles::states(&data.bundles, &progress.center.bundles);
        let wanted = crate::data::bundles::wanted_items(&states);
        ["164", "165"].iter().any(|id| wanted.contains_key(*id))
    };
    let fish = (["164", "165"].iter().any(|id| progress.fish.is_missing(id)) || bundle_wants && world.count("164") == 0) && world.tool(Tool::FishingRod).is_some();
    // (and the rose of Birdie's keepsake, which Sandy takes for the next thing in its chain)
    let rose = world.count(crate::plan::goals::isle::ROSE) > 0;
    if !sandy && seeds.is_empty() && !forage && !fish && !skull && dive.is_none() && !rose {
        return None;
    }
    let gift = if sandy {
        best_gift(world, data, "Sandy", &|i| {
            keep.keeps(i) && !keep.stock.iter().any(|s| s == i.bare_id()) && data.social.taste("Sandy", &i.id, &data.objects) != Taste::Love
                || progress.museum.is_missing(&i.id)
                || keep.for_quest(i)
                || keep.raccoons_want(i)
                || crate::plan::goals::kitchen::unmade_takes(data, progress, i.bare_id())
        })
        .map(|(i, _)| i.bare_id().to_string())
    } else {
        None
    };
    Some(Activity { kind: Kind::Desert { gift, seeds, fish, skull, dive }, value: DESERT_VALUE, hours: 8.0, from: BUS_FROM, to: 2000 })
}

/// Can the player walk up to this villager at all yet?
pub fn reachable(name: &str, world: &World, progress: &Progress) -> bool {
    if progress.unreachable.iter().any(|n| n == name) {
        return false;
    }
    match name {
        "Krobus" => world.player.has("rusty_key"),
        // in the desert: the bus is not taken yet
        "Sandy" => false,
        // (without the translation guide a talk is gibberish, but a gift still counts)
        "Dwarf" => mines_open(world, progress),
        "Kent" => world.clock.year >= 2,
        "Wizard" => progress.center.can_read || progress.has("wizardJunimoNote"),
        // on Ginger Island, until he moves into the tree house on the mountain
        "Leo" => progress.has("leoMoved"),
        _ => true,
    }
}

/// Does an unfinished bundle that can be filled want something growing wild this season (and not carried yet)?
fn bundle_forage(world: &World, data: &GameData, progress: &Progress) -> bool {
    if !progress.center.can_read || progress.center.joja || progress.center.complete {
        return false;
    }
    let in_season: &[&str] = match world.clock.season {
        Season::Spring => &["16", "18", "20", "22"],
        Season::Summer => &["396", "398", "402"],
        Season::Fall => &["404", "406", "408", "410"],
        Season::Winter => &["412", "414", "416", "418"],
    };
    let wanted = bundles::wanted_items(&bundles::states(&data.bundles, &progress.center.bundles));
    in_season.iter().any(|id| wanted.contains_key(*id) && world.count(id) == 0)
}

/// What a round of foraging is worth while the museum still lacks what artifact spots give: under a hunt for the
/// Guild's lists, over a day's fishing.
const MUSEUM_FORAGE: f64 = 3.0;
/// The museum's missing pieces that an artifact spot above ground may give (artifacts, not the dwarf's scrolls and
/// gadget nor the minerals).
pub fn diggable_missing(data: &GameData, progress: &Progress) -> usize {
    progress.museum.missing.iter().map(|id| crate::world::item::bare(id)).filter(|id| !NOT_DUG.contains(id) && data.objects.category(id) == 0).count()
}

/// Museum pieces no dig spot above ground gives: the dwarf's scrolls (monsters' drops) and his gadget (the Mines'
/// ground, magma geodes and troves).
const NOT_DUG: [&str; 5] = ["96", "97", "98", "99", "122"];
/// Museum pieces only the Mines' lava floors give (their monsters' third scroll; their magma geodes' minerals): while
/// any is missing, a hunt goes to those floors. (Not the fourth scroll, which any monster drops, nor the gadget, which
/// omni geodes and troves hold too: kept to the lava floors for them, the dust sprites' goal of floors 41 to 79, and
/// their frozen geodes' kyanite, never had a hunt.)
const LAVA_FINDS: [&str; 4] = ["98", "540", "562", "578"];
/// The museum's missing things at or below which the dig round is worth [`MUSEUM_FORAGE`]; above it, this much.
const MUSEUM_LATE: usize = 20;
/// What a round of foraging is worth for the museum before the dig round is late.
const MUSEUM_EARLY: f64 = 0.9;

/// The villagers still short of their hearts at most this many (and reachable): a round of visits to them is the
/// day's errand, not a block.
const FEW_FRIENDS: usize = 6;
/// The hour the errand's round of visits ends by.
const FRIENDS_UNTIL: i64 = 2000;

/// The last few villagers short of their hearts, visited every day as an errand with their gifts. (As a block the
/// round lost the day to the desert and the island: twenty-one rounds in two hundred and forty-five days, and four
/// of the last five lost two points a day untalked to while two loved gifts a week would have filled them.)
/// `world` is what is carried, `all` that and what the chests hold (the gifts are chosen from all of it, and fetched).
pub fn friends_round(world: &World, all: &World, data: &GameData, progress: &Progress, storage: Option<&crate::world::Storage>, keep: &Keep) -> Option<Box<dyn crate::tasks::Task>> {
    let short: Vec<&str> = progress.friends_to_max().filter(|f| f.met && reachable(&f.name, world, progress) && (f.name != "Dwarf" || world.player.has("dwarvish"))).map(|f| f.name.as_str()).collect();
    // (nor on a big festival's day: the valley's doors stay locked all that day, "It's locked..." at Sebastian's
    // and the Wizard's, and the round was dropped)
    if short.is_empty() || short.len() > FEW_FRIENDS || world.clock.time >= 1700 || calendar::big_festival(&world.clock).is_some() {
        return None;
    }
    // (what is kept is counted over the chests too, as for the blocks' rounds: a gift is not what a recipe waits for there)
    let gift_keep = Keep::build(all, data, progress, storage.is_some());
    let visits: Vec<Visit> = plan_visits(all, data, progress, &gift_keep, ROUND).into_iter().filter(|(v, _)| short.contains(&v.npc.as_str())).map(|(v, _)| v).collect();
    if visits.is_empty() {
        return None;
    }
    let a = Activity { kind: Kind::Social(visits.clone()), value: 1.0, hours: 3.0, from: 900, to: FRIENDS_UNTIL };
    let task: Box<dyn crate::tasks::Task> = Box::new(crate::tasks::social::Social::new(visits, FRIENDS_UNTIL));
    Some(super::with_gifts(&a, world, storage, keep, task))
}

/// Villagers to visit today and the friendship points each visit would give, best first.
pub fn plan_visits(world: &World, data: &GameData, progress: &Progress, keep: &Keep, most: usize) -> Vec<(Visit, f64)> {
    let mut out: Vec<(Visit, f64)> = Vec::new();
    let mut promised: std::collections::HashMap<String, i64> = std::collections::HashMap::new();
    let mut friends: Vec<_> = progress.friends_to_max().filter(|f| (f.met || f.points == 0) && reachable(&f.name, world, progress)).collect();
    // birthdays first, then those furthest from their maximum
    let birthday = |name: &str| data.social.villager(name).and_then(|v| v.birthday) == Some((world.clock.season, world.clock.day));
    // (and the one courted before the rest: first to the best gift, and never left out of a long round)
    let dear = crate::plan::goals::sweetheart(progress);
    friends.sort_by_key(|f| (!birthday(&f.name), dear.as_deref() != Some(f.name.as_str()), f.points));
    friends.truncate(most);
    let gift_for = |f: &crate::data::perfection::Friend, bday: bool, promised: &std::collections::HashMap<String, i64>| {
        best_gift(world, data, &f.name, &|i| {
            // keep what is kept (but not what there is more of than is kept: three hot peppers put by for those
            // who love them kept ninety others from everyone who merely likes them), and what was already
            // promised to someone else today
            let spare = world.count(i.bare_id()) - keep.counts.get(i.bare_id()).copied().unwrap_or(0) - promised.get(i.bare_id()).copied().unwrap_or(0);
            !keep.stock.iter().any(|s| s == i.bare_id())
                    // (a material always kept goes only to one who loves it; what is counted for a dish, a bundle or a
                    // quest goes to nobody while there is none spare, loved or not: the one tomato three dishes waited
                    // for went to someone who loves tomatoes)
                    && (Keep::always(i) && data.social.taste(&f.name, &i.id, &data.objects) != Taste::Love || keep.counts.get(i.bare_id()).is_some_and(|n| *n > 0) && spare <= 0)
                // what the museum still wants is not a present, however much it is loved
                || progress.museum.is_missing(&i.id)
                // (and the rare things everyone loves wait for a birthday)
                || !bday && crate::tasks::social::BIRTHDAY_GIFTS.contains(&i.bare_id())
                // (nor the bars, ores and building materials the recipes are made of, loved or not)
                || crate::plan::keep::KEEP_IDS.contains(&i.bare_id())
                || keep.for_quest(i)
                // (nor the gold-starred of a crop a bundle wants starred: four of six such pumpkins went as presents)
                || keep.starred.get(i.bare_id()).is_some_and(|quality| i.quality >= *quality)
                || promised.get(i.bare_id()).copied().unwrap_or(0) >= world.count(i.bare_id())
                // (nor what the raccoons' request waits for, nor what a dish still to cook does)
                || keep.raccoons_want(i)
                || crate::plan::goals::kitchen::unmade_takes(data, progress, i.bare_id())
        })
    };
    // what is loved goes to those who love it first: handed out in the order of the round, three hot peppers went to
    // four villagers who like them, and the mayor, who loves them, was given a salad
    let mut gifts: Vec<Option<(String, Taste)>> = vec![None; friends.len()];
    for loved in [true, false] {
        for (n, f) in friends.iter().enumerate() {
            let bday = birthday(&f.name);
            // (nothing given to the Dwarf counts until his tongue is understood: the game drops the friendship of a
            // speaker of dwarvish for one without the translation guide, and omni geodes went to him for years)
            if gifts[n].is_some() || !f.giftable(bday) || f.name == "Dwarf" && !world.player.has("dwarvish") {
                continue;
            }
            if let Some((item, taste)) = gift_for(f, bday, &promised).filter(|(_, taste)| !loved || *taste == Taste::Love) {
                *promised.entry(item.bare_id().to_string()).or_insert(0) += 1;
                gifts[n] = Some((item.bare_id().to_string(), taste));
            }
        }
    }
    for (f, gift) in friends.iter().zip(gifts) {
        let bday = birthday(&f.name);
        // (the Dwarf's talk is gibberish without the translation guide, but a first one is what meets him: no gift counts
        // before that)
        let talk = if f.talked_today || (f.name == "Dwarf" && f.met && !world.player.has("dwarvish")) { 0.0 } else { 20.0 };
        let gift_points = gift.as_ref().map_or(0.0, |(_, t)| t.points() as f64 * if bday { 8.0 } else { 1.0 });
        if talk + gift_points <= 0.0 {
            continue;
        }
        out.push((Visit::new(&f.name, gift.map(|(id, _)| id)), talk + gift_points));
    }
    out.sort_by(|a, b| b.1.total_cmp(&a.1));
    out
}

/// Salads carried down the Mines while a quest waits at their bottom, and the gold kept beside their price.
pub const PROVISIONS: i64 = 3;
/// Gold kept in the purse after buying salads for a trip.
const PROVISIONS_SPARE: i64 = 800;
/// The same bought on the way to an afternoon's trip (what is left over is the next morning's).
pub const PROVISIONS_BY_DAY: i64 = 6;

/// The Saloon's salads for tomorrow's trip down the Mines (fifty points of health each, and 113 of energy): from
/// floor 80 a trip ended "hurt, with nothing to eat" after three floors, twice a day. Bought in the evening, on the
/// way home from wherever the day ended (the Saloon opens at noon, after the trip has begun).
pub fn provisions(i: &crate::plan::Inputs, most: i64) -> Option<Box<dyn crate::tasks::Task>> {
    let w = i.world;
    let all = w.with_stored(i.storage);
    // (from floor 80: above it the trips end tired, not hurt)
    let deep = crate::plan::quests::digging(i.progress) && w.player.deepest_mine >= 80 && (w.tool(Tool::Pickaxe).is_some() || w.player.upgrading.is_some());
    // (as many as the purse buys with its gold kept back, when not all)
    let short = (most - all.count(SALAD)).min((w.player.money - PROVISIONS_SPARE) / SALAD_COST);
    let home = most == PROVISIONS && matches!(w.player.location.as_str(), "Farm" | "FarmHouse");
    if !deep || short <= 0 || home || w.clock.time >= 2230 || crate::data::calendar::festival_at(&w.clock, "Town") {
        return None;
    }
    crate::tasks::shop::Shopping::new("Saloon", vec![crate::tasks::shop::Want::id(SALAD, short, short * SALAD_COST)]).map(|s| Box::new(s) as Box<dyn crate::tasks::Task>)
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn world() -> World {
        World::parse(&json!({
            "time": {"time": 900, "day": 5, "season": "spring", "days_played": 5},
            "player": {"money": 1000, "deepest_mine": 12, "health": 100},
            "inventory": [
                {"slot": 0, "id": "(T)Pickaxe", "type": "tool", "tool": "Pickaxe"},
                {"slot": 1, "id": "(T)FishingRod", "type": "tool", "tool": "FishingRod"},
                {"slot": 2, "id": "(O)66", "name": "Amethyst", "type": "object", "category": -2, "price": 100}
            ]
        }))
    }

    #[test]
    fn every_activity_is_considered() {
        let mut data = GameData::default();
        data.social = crate::data::social::Social::parse(&json!({"Abigail": {"birth_season": "spring", "birth_day": 5}}), &json!({"Abigail": "/66/"}));
        let progress = Progress::parse(&json!({
            "fish": {"missing": ["128"]},
            "friends": [{"name": "Abigail", "points": 0, "max": 2000, "perfection": true, "met": true}],
            "monsters": [{"key": "Slimes", "killed": 0, "count": 1000}]
        }));
        let keep = Keep::default();
        let acts = candidates(&world(), &data, &progress, &Knobs::default(), &keep);
        let kinds: Vec<String> = acts.iter().map(|a| a.label()).collect();
        assert!(kinds.iter().any(|k| k.starts_with("fish at Beach")));
        assert!(kinds.iter().any(|k| k == "mine to floor 20"));
        assert!(kinds.iter().any(|k| k.starts_with("visit 1")));
        assert!(acts.windows(2).all(|w| w[0].value >= w[1].value));
        // her birthday and a loved gift: the visit gives 20 + 80 x 8
        let visits = plan_visits(&world(), &data, &progress, &keep, 5);
        assert_eq!(visits[0].0, Visit::new("Abigail", Some("66".to_string())));
        assert_eq!(visits[0].1, 660.0);
    }

    #[test]
    fn the_mines_wait_for_the_landslide() {
        let mut w = world();
        w.clock.days_played = 3;
        assert!(!mines_open(&w, &Progress::default()));
        w.clock.days_played = 5;
        assert!(mines_open(&w, &Progress::default()));
        assert_eq!(mine_target(&w), 20);
    }

    #[test]
    fn hunts_go_where_the_nearest_goal_lives() {
        let mut w = world();
        w.player.deepest_mine = 120;
        let p = Progress::parse(&json!({"monsters": [
            {"key": "Skeletons", "killed": 10, "count": 50}, {"key": "Duggy", "killed": 0, "count": 30}, {"key": "Slimes", "killed": 0, "count": 1000}
        ]}));
        assert_eq!(hunt(&w, &p), Some((70, 80)), "forty skeletons, met four a floor, beat thirty hiding duggies");
        w.player.deepest_mine = 30;
        assert_eq!(hunt(&w, &p), Some((5, 30)), "the skeletons' floors not reached yet");
        w.player.deepest_mine = 3;
        assert_eq!(hunt(&w, &p), None, "no duggy floor reached yet");
        // the museum lacking a magma geode's mineral: the lava floors, whatever goal is nearest done
        let lava = Progress::parse(&json!({"monsters": [{"key": "Skeletons", "killed": 10, "count": 50}], "museum": {"done": [], "missing": ["540"]}}));
        w.player.deepest_mine = 120;
        assert_eq!(hunt(&w, &lava), Some((80, 120)));
    }
}
