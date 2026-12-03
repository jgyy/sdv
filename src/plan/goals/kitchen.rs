//! The kitchen's planning: which dishes to cook next, and what Pierre's shelves add to a dish's ingredients.

use crate::data::perfection::Progress;
use crate::data::recipes::Recipe;
use crate::data::GameData;
use crate::tasks::shop::Want;
use crate::world::{Season, Storage, World};

/// Wild things a bundle or a recipe never made may wait for, the season they are found in and the places walked for
/// them.
pub const WILD: [(&str, Season, &[&str]); 4] = [
    ("406", Season::Fall, &["BusStop", "Town", "Mountain", "Forest", "Backwoods"]),
    ("392", Season::Winter, &["Beach"]),
    ("414", Season::Winter, &["BusStop", "Town", "Mountain", "Forest"]),
    ("257", Season::Spring, &["Woods", "Forest"]),
];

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

/// Is a crab pot's catch what a dish known and never cooked still waits for (a lobster, a shrimp, a periwinkle),
/// with none at hand? (The pots' round ends once every kind of their catch has been caught for the collection; with
/// it ended, four dishes waited on shellfish for years.)
pub fn shellfish_wanted(all: &World, data: &GameData, progress: &Progress) -> bool {
    progress
        .cooking
        .missing
        .iter()
        .filter(|n| progress.known_cooking.contains(n))
        .filter_map(|n| data.recipes.get(n, true))
        .flat_map(|r| r.ingredients.iter())
        .any(|(id, _)| crate::tasks::crabpot::CATCH.contains(&id.as_str()) && all.count(id) == 0)
}

/// Does a recipe known and never made take this (bare id)? (The life elixir's morel grows wild in the spring woods
/// alone: the forage round looks for it as it does for a bundle's.)
pub fn unmade_takes(data: &GameData, progress: &Progress, id: &str) -> bool {
    let takes = |names: &[String], known: &[String], cooking: bool| {
        names.iter().filter(|n| known.contains(n)).filter_map(|n| data.recipes.get(n, cooking)).any(|r| r.ingredients.iter().any(|(i, _)| crate::world::item::bare(i) == id))
    };
    takes(&progress.crafting.missing, &progress.known_crafting, false) || takes(&progress.cooking.missing, &progress.known_cooking, true)
}

/// What the recipes known and never made take (bare ids): never fed to a machine nor given away, however much of it
/// there is (two takers each sure of a spare one, a jar and a gift to Penny, took the fruit salad's last apricot).
pub fn unmade_ingredients(data: &GameData, progress: &Progress) -> Vec<String> {
    let takes = |names: &[String], known: &[String], cooking: bool| -> Vec<String> {
        names.iter().filter(|n| known.contains(n)).filter_map(|n| data.recipes.get(n, cooking)).flat_map(|r| r.ingredients.iter().map(|(i, _)| crate::world::item::bare(i).to_string())).collect()
    };
    let mut out = takes(&progress.crafting.missing, &progress.known_crafting, false);
    out.extend(takes(&progress.cooking.missing, &progress.known_cooking, true));
    out.retain(|id| !id.starts_with('-'));
    out
}

/// Packets of each of the fruit salad's seeds bought off the Night Market's magic boat.
const SALAD_SEEDS: i64 = 5;
/// Gold a packet of the fruit salad's seeds may cost there.
const SALAD_SEED_PRICE: i64 = 1_000;

/// The Night Market's magic boat on its second night (winter 16) sells summer's seeds: the fruit salad's melon and
/// blueberry, bought while the dish is still to cook and grown on the island's field in any season.
pub fn boat_seeds(all: &World, data: &GameData, progress: &Progress) -> Option<Box<dyn crate::tasks::Task>> {
    if all.clock.season != Season::Winter || all.clock.day != 16 {
        return None;
    }
    let seeds: Vec<Want> = crate::tasks::town::glass::SALAD_BEDS
        .iter()
        .filter(|b| unmade_takes(data, progress, b.crop) && all.count(b.crop) == 0 && all.count(b.seed) == 0)
        .map(|b| Want::id(b.seed, SALAD_SEEDS, SALAD_SEEDS * SALAD_SEED_PRICE))
        .collect();
    if seeds.is_empty() {
        return None;
    }
    crate::tasks::shop::Shopping::new("MagicBoat", seeds).map(|s| Box::new(s) as Box<dyn crate::tasks::Task>)
}
