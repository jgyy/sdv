//! Gold for the gold clock and the obelisks: more machines turning the farm's spares into artisan goods (jam and
//! pickles, wine and juice sell for two to three times the crop). Once the milestones' two jars and kegs stand, more
//! preserves jars and kegs are made and set down, one a day while their materials are at hand, up to [`MOST`] each.

use std::collections::HashSet;

use crate::data::perfection::Progress;
use crate::data::GameData;
use crate::plan::keep::Keep;
use crate::plan::milestones::{fetching, free_spot, from_chest};
use crate::tasks::craft::{Craft, Place};
use crate::tasks::upkeep::Tidy;
use crate::tasks::{plot, Memory, Sequence, Task};
use crate::world::map::{Grid, Tile};
use crate::world::{Pos, Storage, World};

/// The machines made beyond the first ones: (remembered as, recipe, item).
const MORE: [(&str, &str, &str); 2] = [("jar", "Preserves Jar", "(BC)15"), ("keg", "Keg", "(BC)12")];
/// Of each, at most.
pub const MOST: usize = 12;

/// The names extra machines are remembered under: `jar_extra3`, `keg_extra3` ... (the first two of each are the
/// milestones' own).
fn key(kind: &str, n: usize) -> String {
    format!("{kind}_extra{n}")
}

/// Every extra machine remembered, with where it stands.
pub fn extra_machines(mem: &Memory) -> Vec<(String, Pos)> {
    let mut out = Vec::new();
    for (kind, _, _) in MORE {
        for n in 3..=MOST {
            let k = key(kind, n);
            if let Some(p) = plot::from_json(&serde_json::json!([mem.recall(&k)])).first() {
                out.push((k, *p));
            }
        }
    }
    out
}

/// Recipes the other shops sell (the Saloon's and Robin's are looked at by the milestones): (shop, recipes there).
const RECIPE_SHOPS: [(&str, &[&str]); 2] = [("SeedShop", &["Dehydrator", "Grass Starter"]), ("FishShop", &["Fish Smoker"])];
/// Gold kept back when buying them.
const RECIPE_MONEY: i64 = 20_000;

/// A look at a shop's recipes, once a week (Tuesdays), while it sells one not known yet and the gold is there.
fn recipes(world: &World, progress: &Progress) -> Vec<Box<dyn Task>> {
    if world.clock.weekday() != 2 || world.player.money < RECIPE_MONEY {
        return Vec::new();
    }
    RECIPE_SHOPS
        .iter()
        .filter(|(_, names)| names.iter().any(|n| !progress.known_crafting.iter().any(|k| k == n)))
        .filter_map(|(shop, _)| crate::tasks::shop::Shopping::new(shop, vec![crate::tasks::shop::Want::recipes(world.player.money - RECIPE_MONEY)]))
        .map(|s| Box::new(s) as Box<dyn Task>)
        .collect()
}

/// Recipes to buy, and one more preserves jar or keg today, when the milestones' machines all stand and its
/// materials are at hand.
pub fn errands(world: &World, data: &GameData, progress: &Progress, storage: Option<&Storage>, mem: &mut Memory, farm: Option<&Grid>) -> Vec<Box<dyn Task>> {
    let mut out = recipes(world, progress);
    out.extend(more_machines(world, data, progress, storage, mem, farm));
    out
}

fn more_machines(world: &World, data: &GameData, progress: &Progress, storage: Option<&Storage>, mem: &mut Memory, farm: Option<&Grid>) -> Vec<Box<dyn Task>> {
    let Some(farm) = farm else { return Vec::new() };
    // a machine lost to a crash or a restart is forgotten
    for (k, p) in extra_machines(mem) {
        if farm.at(p.0, p.1) != Tile::Object {
            mem.forget(&k);
        }
    }
    // (the milestones' second jar and keg first: more come after them)
    if ["preserves_jar2", "keg2"].iter().any(|k| mem.recall(k).is_null()) {
        return Vec::new();
    }
    let home = farm.spot("bin").unwrap_or((farm.w / 2, farm.h / 2));
    let mut taken: HashSet<Pos> = plot::from_json(mem.recall("plot")).into_iter().collect();
    taken.extend(plot::from_json(mem.recall(crate::tasks::craft::BAD_SPOTS)));
    taken.extend(extra_machines(mem).into_iter().map(|(_, p)| p));
    // the kind there are fewer of first
    let mut kinds: Vec<(usize, &str, &str, &str)> = MORE.iter().map(|(k, r, id)| ((3..=MOST).filter(|n| !mem.recall(&key(k, *n)).is_null()).count(), *k, *r, *id)).collect();
    kinds.sort();
    for (have, kind, recipe, id) in kinds {
        if have >= MOST - 2 || !progress.known_crafting.iter().any(|r| r == recipe) {
            continue;
        }
        let Some(n) = (3..=MOST).find(|n| mem.recall(&key(kind, *n)).is_null()) else { continue };
        let carried = world.count(id) > 0;
        let needs = data.recipes.get(recipe, false).map(|r| r.ingredients.clone()).unwrap_or_default();
        if !carried && (needs.is_empty() || from_chest(world, storage, &needs).is_none()) {
            continue;
        }
        let Some(at) = free_spot(farm, home, &taken) else { return Vec::new() };
        let mut steps: Vec<Box<dyn Task>> = vec![Box::new(Tidy::new(Keep::build(world, data, progress, storage.is_some()), false))];
        if !carried {
            steps.push(fetching(needs, Box::new(Craft::new(recipe, false, 1))));
        }
        let mut place = Place::new(id, "Farm", at);
        place.remember = Some(key(kind, n));
        steps.push(Box::new(place));
        crate::log_info!(crate::logging::Logger::new("sdvbot.economy"), "another {recipe} ({} so far) at {at:?}", have + 2);
        return vec![Box::new(Sequence { label: format!("set up another {recipe}"), tasks: steps })];
    }
    Vec::new()
}
