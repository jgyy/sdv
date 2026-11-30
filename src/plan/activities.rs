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
pub const HOUSE_WOOD: i64 = 450;
/// While the Mines are shallower than this, every other dry morning is worth a long dive: the elevator remembers only
/// every fifth floor, so short late visits never get any deeper.
pub const DIVE_FLOORS: i64 = 80;
pub const DIVE_VALUE: f64 = 1.6;
pub const DIVE_HOURS: f64 = 10.0;
/// How far down a trip for earth crystals walks.
pub const CRYSTAL_FLOOR: i64 = 20;
/// Mines floors with a pool, and the fish only found there.
pub const POOLS: [(i64, &[&str]); 3] = [(20, &["156", "158"]), (60, &["161"]), (100, &["162"])];
/// Villagers a round of visits is given to choose from.
pub const ROUND: usize = 16;
/// A fishing block while a fish with a narrow window is biting.
pub const FLEETING_FISH: f64 = 1.3;
/// How long a fishing block lasts.
pub const FISHING_MINUTES: i64 = 180;
/// A forage round while a bundle waits for the season's wild things.
pub const BUNDLE_FORAGE: f64 = 0.85;

#[derive(Clone, Debug, PartialEq)]
pub enum Kind {
    Fish(String),
    Mine { target: i64, want_ore: bool },
    Social(Vec<Visit>),
    Forage(Vec<String>),
    Lumber,
}

impl Kind {
    pub fn name(&self) -> &'static str {
        match self {
            Kind::Fish(_) => "fish",
            Kind::Mine { .. } => "mine",
            Kind::Social(_) => "social",
            Kind::Forage(_) => "forage",
            Kind::Lumber => "lumber",
        }
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct Activity {
    pub kind: Kind,
    /// Perfection points (and gold as points) an hour
    pub value: f64,
    /// how long a block of it lasts
    pub hours: f64,
    /// hours of the day it can run in (hhmm)
    pub from: i64,
    pub to: i64,
}

impl Activity {
    pub fn label(&self) -> String {
        match &self.kind {
            Kind::Fish(l) => format!("fish at {l}"),
            Kind::Mine { target, .. } => format!("mine to floor {target}"),
            Kind::Social(v) => format!("visit {} villagers", v.len()),
            Kind::Forage(r) => format!("forage {}", r.join("/")),
            Kind::Lumber => "clear the farm".to_string(),
        }
    }
}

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
    // ten floors past the deepest on a good day, five on an unlucky one
    let step = if world.clock.luck > 0.0 { 10 } else { 5 };
    ((deepest + step) / 5 * 5).clamp(5, 120)
}

/// Every activity worth considering today, best value first.
pub fn candidates(world: &World, data: &GameData, progress: &Progress, knobs: &Knobs, keep: &Keep) -> Vec<Activity> {
    let b: Breakdown = progress.breakdown();
    let per = |name: &str| b.part(name).map_or(0.0, |p| p.per_unit());
    let mut out = Vec::new();
    let level = world.player.skills;
    // fishing: new fish biting there today, plus the catch's gold
    if world.tool(Tool::FishingRod).is_some() {
        // fish that can bite while a block from now lasts (a night fish is no reason to go in the morning)
        let until = time_of((minutes_of(world.clock.time) + FISHING_MINUTES).min(minutes_of(2600)));
        let wanted = data.fish.today_by_location(&progress.fish.missing, &world.clock, level.fishing, until);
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
            out.push(Activity { kind: Kind::Fish(place.to_string()), value: v, hours: 3.0, from: 600, to: 2400 });
        }
    }
    // the pools on some Mines floors hold fish found nowhere else
    if world.tool(Tool::FishingRod).is_some() && world.clock.time <= 2000 {
        for (floor, fish) in POOLS {
            let new = fish.iter().filter(|id| progress.fish.is_missing(id)).count() as f64;
            if world.player.deepest_mine >= floor && new > 0.0 {
                let v = new * 0.5 * per("fish") * SCARCE * knobs.get("fish_bias");
                out.push(Activity { kind: Kind::Fish(format!("UndergroundMine{floor}")), value: v, hours: 3.0, from: 600, to: 2400 });
            }
        }
    }
    // mining: deeper floors (the stardrop on 100, the Skull Key on 120), ore, monsters, two skills
    let fit = world.player.health * 10 >= world.player.max_health * 6;
    // (not from the evening on: the walk there would take what is left of the day)
    if mines_open(world, progress) && world.tool(Tool::Pickaxe).is_some() && fit && world.clock.time <= 1800 {
        // the way down is long: the stardrop and the Skull Key share their worth over its hours, and the ore on the way
        // pays for the upgrades and sprinklers everything else needs
        let deep = if world.player.deepest_mine < 120 { per("stardrops") / MINE_HOURS + 0.2 } else { 0.0 };
        // the slayer goals take thousands of kills between them: an hour moves them only a little
        let monsters = progress.monsters_left().count() as f64 * per("monsters") * 0.005;
        let skills = (if level.mining < 10 { 1.0 } else { 0.0 } + if level.combat < 10 { 1.0 } else { 0.0 }) * per("farmer_level") * 0.5;
        let museum = (progress.museum.missing.len() as f64).min(10.0) * 0.002;
        let v = (deep + monsters + skills + museum + gold(250.0 + 60.0 * level.mining as f64, knobs)) * knobs.get("mine_bias");
        let dive = world.player.deepest_mine < DIVE_FLOORS && world.clock.time <= 1300 && world.clock.day % 2 == 0 && !world.clock.weather.wet();
        let (v, hours) = if dive { (v.max(DIVE_VALUE), DIVE_HOURS) } else { (v, 4.0) };
        out.push(Activity { kind: Kind::Mine { target: mine_target(world), want_ore: world.player.deepest_mine >= 5 }, value: v, hours, from: 600, to: 2200 });
    }
    // earth crystals and quartz lie on the upper floors: a short trip while a recipe wants one and none is by
    let crystal = progress.crafting.is_missing("Mayonnaise Machine") && world.count("86") == 0 && world.count("(BC)24") == 0;
    // (every fourth day: crystals come by chance, and the rest of the farm cannot wait on them)
    if crystal && world.clock.day % 4 == 0 && mines_open(world, progress) && world.player.deepest_mine >= 20 && world.tool(Tool::Pickaxe).is_some() && world.clock.time <= 2000 {
        out.push(Activity { kind: Kind::Mine { target: CRYSTAL_FLOOR, want_ore: false }, value: per("shipped") + 0.7, hours: 3.0, from: 600, to: 2300 });
    }
    // the stardrop in the chest on floor 100, if the elevator already goes there
    if mines_open(world, progress) && world.player.deepest_mine >= 100 && !progress.stardrop("CF_Mines") && world.tool(Tool::Pickaxe).is_some() && world.clock.time <= 2000 {
        out.push(Activity { kind: Kind::Mine { target: 100, want_ore: false }, value: per("stardrops") + 1.0, hours: 3.0, from: 600, to: 2300 });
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
        out.push(Activity { kind: Kind::Social(visits.into_iter().map(|(v, _)| v).collect()), value: v, hours: 3.5, from: 900, to: 2000 });
    }
    // foraging: the season's wild items the collection or a bundle still wants
    let forage_wanted = progress.shipped.missing.iter().filter(|id| data.objects.category(id) == category::FORAGE).count() as f64;
    let v = forage_wanted.min(6.0) * 0.1 * per("shipped") * SCARCE + gold(150.0, knobs) + if level.foraging < 10 { per("farmer_level") * 0.3 } else { 0.0 };
    // an open bundle waiting for this season's wild things: worth a round while they are about
    let v = if bundle_forage(world, data, progress) { v.max(BUNDLE_FORAGE) } else { v };
    let mut round: Vec<String> = FORAGE_ROUND.iter().filter(|l| !calendar::festival_at(&world.clock, l)).map(|s| s.to_string()).collect();
    // the Secret Woods' mushrooms and ferns, once the way is open
    if progress.has("beenToWoods") {
        round.insert(round.len().min(2), "Woods".to_string());
    }
    out.push(Activity { kind: Kind::Forage(round), value: v, hours: 1.5, from: 600, to: 2000 });
    // clearing the farm: wood and stone for chests, the house, the boat
    let wood = world.count("388");
    let stone = world.count("390");
    // the first house upgrade (the kitchen, and so every cooked dish) takes 450 wood: worth going for once the gold
    // is near. The wood is also what the coop and barn take, so it is worth more than the kitchen alone.
    let house = if world.player.house == 0 && world.player.house_upgrade_days <= 0 && world.player.money >= HOUSE_PRICE / 2 && wood < HOUSE_WOOD {
        per("cooking") * 6.0
    } else {
        0.0
    };
    // a coop opens the eggs: a shipped egg, and the many dishes made with them
    let wants_coop = crate::plan::milestones::next_housing(progress).is_some_and(|(_, gold, needed, _)| world.player.money >= gold && wood < needed);
    let coop = if wants_coop { per("cooking") * 8.0 } else { 0.0 };
    // a copper axe and little hardwood: the farm's stumps are worth going for
    let hardwood = if world.tool(Tool::Axe).is_some_and(|a| a.level >= 1) && world.count("709") < 20 { per("crafting") * 3.0 } else { 0.0 };
    let need = house + coop + hardwood + if wood < HOUSE_WOOD || stone < 200 { 0.06 } else { 0.01 };
    // (the coop's hundreds of wood want long blocks: the walk to the trees takes a good part of a short one)
    let (hours, to) = if wants_coop { (4.0, 2200) } else { (1.5, 1900) };
    out.push(Activity { kind: Kind::Lumber, value: need + if level.foraging < 10 { per("farmer_level") * 0.3 } else { 0.0 }, hours, from: 600, to });
    out.sort_by(|a, b| b.value.total_cmp(&a.value));
    out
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
        "Dwarf" => world.player.has("dwarvish") && mines_open(world, progress),
        "Kent" => world.clock.year >= 2,
        "Wizard" => progress.center.can_read || progress.has("wizardJunimoNote"),
        // on Ginger Island
        "Leo" => false,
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

/// Villagers to visit today and the friendship points each visit would give, best first.
pub fn plan_visits(world: &World, data: &GameData, progress: &Progress, keep: &Keep, most: usize) -> Vec<(Visit, f64)> {
    let mut out: Vec<(Visit, f64)> = Vec::new();
    let mut promised: std::collections::HashMap<String, i64> = std::collections::HashMap::new();
    let mut friends: Vec<_> = progress.friends_to_max().filter(|f| (f.met || f.points == 0) && reachable(&f.name, world, progress)).collect();
    // birthdays first, then those furthest from their maximum
    let birthday = |name: &str| data.social.villager(name).and_then(|v| v.birthday) == Some((world.clock.season, world.clock.day));
    friends.sort_by_key(|f| (!birthday(&f.name), f.points));
    for f in friends {
        if out.len() >= most {
            break;
        }
        let bday = birthday(&f.name);
        let talk = if f.talked_today { 0.0 } else { 20.0 };
        let gift = if f.giftable(bday) {
            best_gift(world, data, &f.name, &|i| {
                // keep what is kept, and what was already promised to someone else today
                keep.keeps(i) && !keep.stock.iter().any(|s| s == i.bare_id()) && data.social.taste(&f.name, &i.id, &data.objects) != Taste::Love
                    // what the museum still wants is not a present, however much it is loved
                    || progress.museum.is_missing(&i.id)
                    || promised.get(i.bare_id()).copied().unwrap_or(0) >= i.stack
            })
        } else {
            None
        };
        let gift_points = gift.map_or(0.0, |(_, t)| t.points() as f64 * if bday { 8.0 } else { 1.0 });
        if talk + gift_points <= 0.0 {
            continue;
        }
        if let Some((item, _)) = gift {
            *promised.entry(item.bare_id().to_string()).or_insert(0) += 1;
        }
        out.push((Visit { npc: f.name.clone(), gift: gift.map(|(i, _)| i.bare_id().to_string()) }, talk + gift_points));
    }
    out.sort_by(|a, b| b.1.total_cmp(&a.1));
    out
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
        assert!(kinds.iter().any(|k| k == "mine to floor 15"));
        assert!(kinds.iter().any(|k| k.starts_with("visit 1")));
        assert!(acts.windows(2).all(|w| w[0].value >= w[1].value));
        // her birthday and a loved gift: the visit gives 20 + 80 x 8
        let visits = plan_visits(&world(), &data, &progress, &keep, 5);
        assert_eq!(visits[0].0, Visit { npc: "Abigail".to_string(), gift: Some("66".to_string()) });
        assert_eq!(visits[0].1, 660.0);
    }

    #[test]
    fn the_mines_wait_for_the_landslide() {
        let mut w = world();
        w.clock.days_played = 3;
        assert!(!mines_open(&w, &Progress::default()));
        w.clock.days_played = 5;
        assert!(mines_open(&w, &Progress::default()));
        assert_eq!(mine_target(&w), 15);
    }
}
