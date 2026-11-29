//! The day's main activities and what an hour of each is worth, in Perfection points (gold counted at the
//! `gold_worth` knob). The day planner fills the hours between the morning chores and bedtime with the best of them.
//!
//! The values are rough on purpose: every part of Perfection has to be finished in the end, so they only decide the
//! order. Parts that can only be worked at a limited pace (two gifts a week per villager, fish that bite in one season)
//! are weighted up so their windows are not wasted.

use crate::data::calendar;
use crate::data::perfection::{Breakdown, Progress};
use crate::data::social::Taste;
use crate::data::GameData;
use crate::learn::Knobs;
use crate::plan::keep::Keep;
use crate::tasks::social::{best_gift, Visit};
use crate::world::item::category;
use crate::world::{Tool, World};

/// Gold that counts as one Perfection point at `gold_worth` 1 (early gold buys the upgrades everything else needs).
pub const GOLD_PER_POINT: f64 = 20_000.0;
/// Fishing spots the bot knows how to reach.
pub const FISHING_PLACES: [&str; 5] = ["Beach", "Town", "Mountain", "Forest", "Woods"];
/// Forage rounds: locations near each other.
pub const FORAGE_ROUND: [&str; 5] = ["Farm", "Forest", "Town", "Mountain", "Beach"];
/// Rate-limited parts count this many times their share.
pub const SCARCE: f64 = 3.0;

#[derive(Clone, Debug, PartialEq)]
pub enum Kind {
    Fish(String),
    Mine { target: i64, want_ore: bool },
    Social(Vec<Visit>),
    Forage(Vec<String>),
    Lumber,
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
        let wanted = data.fish.today_by_location(&progress.fish.missing, &world.clock, level.fishing);
        for place in FISHING_PLACES {
            if place == "Woods" && !progress.has("beenToWoods") {
                continue;
            }
            let new = wanted.get(place).map_or(0, |f| f.len()) as f64;
            let rain = if world.clock.weather.wet() { 1.2 } else { 1.0 };
            let skill = if level.fishing < 10 { per("farmer_level") * 0.5 } else { 0.0 };
            let v = (new.min(3.0) * 0.5 * per("fish") * SCARCE + gold(300.0 + 80.0 * level.fishing as f64, knobs) + skill) * rain * knobs.get("fish_bias");
            out.push(Activity { kind: Kind::Fish(place.to_string()), value: v, hours: 3.0, from: 600, to: 2400 });
        }
    }
    // mining: deeper floors (the stardrop on 100, the Skull Key on 120), ore, monsters, two skills
    if mines_open(world, progress) && world.tool(Tool::Pickaxe).is_some() {
        let deep = if world.player.deepest_mine < 120 { per("stardrops") * 2.0 + 0.05 } else { 0.0 };
        let monsters = progress.monsters_left().count() as f64 * per("monsters") * 0.2;
        let skills = (if level.mining < 10 { 1.0 } else { 0.0 } + if level.combat < 10 { 1.0 } else { 0.0 }) * per("farmer_level") * 0.5;
        let museum = (progress.museum.missing.len() as f64).min(10.0) * 0.002;
        let v = (deep + monsters + skills + museum + gold(250.0 + 60.0 * level.mining as f64, knobs)) * knobs.get("mine_bias");
        out.push(Activity { kind: Kind::Mine { target: mine_target(world), want_ore: world.player.deepest_mine >= 5 }, value: v, hours: 4.0, from: 600, to: 2200 });
    }
    // visiting villagers: talks and gifts that land today
    let visits = plan_visits(world, data, progress, keep, 8);
    if !visits.is_empty() {
        let mut points = 0.0;
        for (v, gain) in &visits {
            let max = progress.friend(&v.npc).map_or(2500, |f| f.max.max(1)) as f64;
            points += gain / max;
        }
        let villagers = progress.friends.iter().filter(|f| f.perfection).count().max(1) as f64;
        let v = points * 11.0 / villagers * SCARCE * knobs.get("social_bias") / 2.0;
        out.push(Activity { kind: Kind::Social(visits.into_iter().map(|(v, _)| v).collect()), value: v, hours: 2.0, from: 900, to: 2000 });
    }
    // foraging: the season's wild items the collection or a bundle still wants
    let forage_wanted = progress.shipped.missing.iter().filter(|id| data.objects.category(id) == category::FORAGE).count() as f64;
    let v = forage_wanted.min(6.0) * 0.1 * per("shipped") * SCARCE + gold(150.0, knobs) + if level.foraging < 10 { per("farmer_level") * 0.3 } else { 0.0 };
    let round: Vec<String> = FORAGE_ROUND.iter().filter(|l| !calendar::festival_at(&world.clock, l)).map(|s| s.to_string()).collect();
    out.push(Activity { kind: Kind::Forage(round), value: v, hours: 1.5, from: 600, to: 2000 });
    // clearing the farm: wood and stone for chests, the house, the boat
    let wood = world.count("388");
    let stone = world.count("390");
    let need = if wood < 450 || stone < 200 { 0.06 } else { 0.01 };
    out.push(Activity { kind: Kind::Lumber, value: need + if level.foraging < 10 { per("farmer_level") * 0.3 } else { 0.0 }, hours: 1.5, from: 600, to: 1900 });
    out.sort_by(|a, b| b.value.total_cmp(&a.value));
    out
}

/// Villagers to visit today and the friendship points each visit would give, best first.
pub fn plan_visits(world: &World, data: &GameData, progress: &Progress, keep: &Keep, most: usize) -> Vec<(Visit, f64)> {
    let mut out: Vec<(Visit, f64)> = Vec::new();
    let mut promised: std::collections::HashMap<String, i64> = std::collections::HashMap::new();
    let mut friends: Vec<_> = progress.friends_to_max().filter(|f| f.met || f.points == 0).collect();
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
                keep.keeps(i) && data.social.taste(&f.name, &i.id, &data.objects) != Taste::Love || promised.get(i.bare_id()).copied().unwrap_or(0) >= i.stack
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
            "player": {"money": 1000, "deepest_mine": 12},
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
