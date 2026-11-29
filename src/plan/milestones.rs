//! Errands that move the game along: the story steps that unlock things (the Community Center, the Wizard, a fishing
//! rod), donations, purchases (backpacks, rods, tool upgrades, the house, recipes, Krobus's stardrop), crafting and
//! cooking each recipe once, and the chest, furnace and scarecrow the farm needs.

use std::collections::HashSet;

use crate::data::bundles::{self, BundleState};
use crate::data::calendar;
use crate::data::perfection::Progress;
use crate::data::GameData;
use crate::plan::keep::Keep;
use crate::tasks::craft::{Craft, Place};
use crate::tasks::donate::{area_number, Bundles, Museum};
use crate::tasks::shop::{Service, Shopping, Want};
use crate::tasks::upkeep::Visit;
use crate::tasks::{plot, GoTo, Memory, Sequence, Task};
use crate::world::map::{distance, Tile};
use crate::world::{Grid, Pos, Tool, World};

/// Gold kept back after any purchase (seeds and the unexpected).
pub const CUSHION: i64 = 1500;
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
            if let Some(a) = area_number(&s.bundle.area) {
                if !areas.contains(&a) {
                    areas.push(a);
                }
            }
        }
    }
    areas
}

/// Today's errands, in the order to run them.
pub fn errands(world: &World, data: &GameData, progress: &Progress, keep: &Keep, mem: &mut Memory, farm: Option<&Grid>) -> Vec<Box<dyn Task>> {
    let mut out: Vec<Box<dyn Task>> = Vec::new();
    let money = world.player.money;
    let clock = &world.clock;
    // the story
    if progress.has("ccDoorUnlock") && !progress.center.unlocked && clock.time < 1700 && !calendar::festival_at(clock, "Town") {
        out.push(Box::new(Visit::new("open the Community Center", GoTo::location("CommunityCenter"))));
    }
    if progress.has("wizardJunimoNote") && !progress.center.can_read {
        out.push(Box::new(Visit::new("see the Wizard", GoTo::location("WizardHouse"))));
    }
    if world.tool(Tool::FishingRod).is_none() {
        if mem.recall("willy").is_null() && clock.days_played >= 2 {
            mem.note("willy", serde_json::json!(clock.days_played));
            out.push(Box::new(Visit::new("meet Willy at the beach", GoTo::location("Beach"))));
        } else if money >= 500 + CUSHION / 2 {
            if let Some(s) = Shopping::new("FishShop", vec![Want::named("Bamboo Pole", 1, 600)]) {
                out.push(Box::new(s));
            }
        }
    }
    // donations
    if world.items().any(|i| progress.museum.is_missing(&i.id)) {
        out.push(Box::new(Museum::new()));
    }
    let areas = bundle_areas(world, data, progress);
    if !areas.is_empty() {
        out.push(Box::new(Bundles::new(areas)));
    }
    // purchases
    if world.player.backpack <= 12 && money >= 2000 + CUSHION {
        out.extend(Shopping::new("SeedShop", vec![Want::named("Large Pack", 1, 2000)]).map(|s| Box::new(s) as Box<dyn Task>));
    } else if world.player.backpack == 24 && money >= 10000 + 5000 {
        out.extend(Shopping::new("SeedShop", vec![Want::named("Deluxe Pack", 1, 10000)]).map(|s| Box::new(s) as Box<dyn Task>));
    }
    if let Some(rod) = world.tool(Tool::FishingRod) {
        let fishing = world.player.skills.fishing;
        let want = if fishing >= 6 && !rod.name.contains("Iridium") && money >= 7500 + 5000 {
            Some(("Iridium Rod", 7500))
        } else if fishing >= 2 && (rod.name.contains("Bamboo") || rod.name.contains("Training")) && money >= 1800 + CUSHION {
            Some(("Fiberglass Rod", 1800))
        } else {
            None
        };
        if let Some((name, price)) = want {
            out.extend(Shopping::new("FishShop", vec![Want::named(name, 1, price)]).map(|s| Box::new(s) as Box<dyn Task>));
        }
    }
    if let Some((name, gold, _)) = upgrade_choice(world) {
        out.extend(Shopping::new("ClintUpgrade", vec![Want::named(&name, 1, gold)]).map(|s| Box::new(s) as Box<dyn Task>));
    }
    if progress.known_cooking.len() < progress.cooking.total() as usize && money >= 3000 && clock.weekday() != 7 {
        out.extend(Shopping::new("Saloon", vec![Want::recipes((money - CUSHION) / 3)]).map(|s| Box::new(s) as Box<dyn Task>));
    }
    if world.player.has("rusty_key") && !progress.stardrop("CF_Sewer") && money >= 20000 + 5000 {
        out.extend(Shopping::new("ShadowShop", vec![Want::named("Stardrop", 1, 20000)]).map(|s| Box::new(s) as Box<dyn Task>));
    }
    if world.player.house == 0 && world.player.house_upgrade_days <= 0 && money >= 10000 + CUSHION && world.count("388") >= 450 {
        out.extend(Service::new("Carpenter", "have Robin upgrade the house", &["Upgrade", "Yes"]).map(|s| Box::new(s) as Box<dyn Task>));
    }
    // each recipe once
    let mut made = 0;
    for name in progress.crafting.missing.iter().filter(|n| progress.known_crafting.contains(n)) {
        if made >= RECIPES_A_DAY {
            break;
        }
        if data.recipes.get(name, false).is_some_and(|r| r.makeable(world)) {
            out.push(Box::new(Craft::new(name, false, 1)));
            made += 1;
        }
    }
    if world.player.house >= 1 {
        for name in progress.cooking.missing.iter().filter(|n| progress.known_cooking.contains(n)) {
            if made >= RECIPES_A_DAY {
                break;
            }
            if data.recipes.get(name, true).is_some_and(|r| r.makeable(world)) {
                out.push(Box::new(Craft::new(name, true, 1)));
                made += 1;
            }
        }
    }
    // the farm's chest, furnace and scarecrow
    if let Some(farm) = farm {
        let plot_tiles: HashSet<Pos> = plot::from_json(mem.recall("plot")).into_iter().collect();
        let home = farm.spot("bin").unwrap_or((farm.w / 2, farm.h / 2));
        let mut taken = plot_tiles.clone();
        for key in ["chest", "furnace", "scarecrow"] {
            if let Some(p) = plot::from_json(&serde_json::json!([mem.recall(key)])).first() {
                taken.insert(*p);
            }
        }
        let mut build = |key: &str, recipe: &str, id: &str, near: Pos, out: &mut Vec<Box<dyn Task>>| {
            if !mem.recall(key).is_null() || !progress.known_crafting.iter().any(|r| r == recipe) {
                return;
            }
            let have = world.count(id) > 0;
            let makeable = data.recipes.get(recipe, false).is_some_and(|r| r.makeable(world));
            if !have && !makeable {
                return;
            }
            let Some(at) = free_spot(farm, near, &taken) else { return };
            taken.insert(at);
            mem.note(key, serde_json::json!([at.0, at.1]));
            let mut steps: Vec<Box<dyn Task>> = Vec::new();
            if !have {
                steps.push(Box::new(Craft::new(recipe, false, 1)));
            }
            steps.push(Box::new(Place::new(id, "Farm", at)));
            out.push(Box::new(Sequence { label: format!("set up a {recipe}"), tasks: steps }));
        };
        build("chest", "Chest", "(BC)130", home, &mut out);
        build("furnace", "Furnace", "(BC)13", home, &mut out);
        if plot_tiles.len() >= 15 {
            let centre = plot_tiles.iter().fold((0, 0), |a, p| (a.0 + p.0, a.1 + p.1));
            let centre = (centre.0 / plot_tiles.len() as i64, centre.1 / plot_tiles.len() as i64);
            build("scarecrow", "Scarecrow", "(BC)8", centre, &mut out);
        }
    }
    let _ = keep;
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::data::bundles::BundleSet;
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
