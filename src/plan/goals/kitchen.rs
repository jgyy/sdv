//! The kitchen's planning: which dishes to cook next, and what Pierre's shelves add to a dish's ingredients.

use crate::data::perfection::Progress;
use crate::data::recipes::Recipe;
use crate::data::GameData;
use crate::tasks::shop::Want;
use crate::world::{Storage, World};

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
