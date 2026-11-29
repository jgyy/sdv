//! What to keep and what to sell. Kept: tools, seeds and fishing tackle, crafting materials, what an incomplete bundle
//! or the museum still wants, ingredients of recipes not yet cooked or crafted, loved gifts for villagers not yet at
//! their maximum, and a little food for the Mines. Everything else that sells goes in the shipping bin, which is also
//! how the shipping collection fills up.

use std::collections::HashMap;

use crate::data::bundles::{self, BundleState};
use crate::data::perfection::Progress;
use crate::data::social::Taste;
use crate::data::GameData;
use crate::world::item::{bare, category};
use crate::world::{Item, ItemKind, World};

/// Categories never sold: they build, craft, fish or grow something.
pub const KEEP_CATEGORIES: [i64; 9] =
    [category::SEEDS, category::FERTILIZER, category::BAIT, category::TACKLE, category::METAL, category::BUILDING, category::CRAFTING, category::MONSTER_LOOT, category::EQUIPMENT];

/// Materials kept whatever their category: wood, stone, hardwood, fiber, coal, clay, sap, ores, bars, refined quartz,
/// battery packs, quartz, earth crystal, frozen tear, fire quartz, coral, clam, cactus fruit, coconut, banana and
/// dragon tooth (obelisks), sweet gem berry and rare seed (a stardrop).
pub const KEEP_IDS: [&str; 27] = [
    "388", "390", "709", "771", "382", "330", "92", "378", "380", "384", "386", "334", "335", "336", "337", "338", "787", "80", "86", "84", "82",
    "393", "372", "90", "88", "417", "347",
];

/// Food kept for the Mines.
pub const FOOD: i64 = 10;
/// Loved gifts kept of each kind.
pub const GIFTS: i64 = 3;

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Keep {
    /// bare id -> how many to keep
    pub counts: HashMap<String, i64>,
}

impl Keep {
    pub fn build(world: &World, data: &GameData, progress: &Progress) -> Keep {
        let mut counts: HashMap<String, i64> = HashMap::new();
        let mut want = |id: &str, n: i64| {
            let e = counts.entry(bare(id).to_string()).or_insert(0);
            *e = (*e).max(n);
        };
        // bundles
        let states: Vec<BundleState> = bundles::states(&data.bundles, &progress.center.bundles);
        if !progress.center.joja && !progress.center.complete {
            for (id, (n, _, _)) in bundles::wanted_items(&states) {
                want(&id, n);
            }
        }
        // the museum
        for id in &progress.museum.missing {
            want(id, 1);
        }
        // recipes known but not yet made
        for name in progress.cooking.missing.iter().filter(|n| progress.known_cooking.contains(n)) {
            if let Some(r) = data.recipes.get(name, true) {
                for (id, n) in &r.ingredients {
                    if !id.starts_with('-') {
                        want(id, *n);
                    }
                }
            }
        }
        for name in progress.crafting.missing.iter().filter(|n| progress.known_crafting.contains(n)) {
            if let Some(r) = data.recipes.get(name, false) {
                for (id, n) in &r.ingredients {
                    if !id.starts_with('-') {
                        want(id, *n);
                    }
                }
            }
        }
        // loved gifts for those not yet at their maximum
        let unmaxed: Vec<&str> = progress.friends_to_max().map(|f| f.name.as_str()).collect();
        for item in world.items() {
            if item.kind == ItemKind::Object && unmaxed.iter().any(|npc| data.social.taste(npc, &item.id, &data.objects) == Taste::Love) {
                want(&item.id, GIFTS);
            }
        }
        // food for the Mines (once they are open): the most energy per gold
        let mines_open = progress.has("landslideDone") || world.clock.days_played >= 5;
        let mut edible: Vec<&Item> = world.items().filter(|i| i.edibility > 0 && i.kind == ItemKind::Object && i.category != category::SEEDS).collect();
        edible.sort_by_key(|i| -(i.edibility * 100 / i.price.max(1)));
        let mut left = if mines_open { FOOD } else { 0 };
        for i in edible {
            if left <= 0 {
                break;
            }
            let n = i.stack.min(left);
            want(&i.id, n);
            left -= n;
        }
        Keep { counts }
    }

    /// Is this item kept whatever (tools, materials, seeds)?
    pub fn always(item: &Item) -> bool {
        item.kind != ItemKind::Object || item.tool.is_some() || KEEP_CATEGORIES.contains(&item.category) || KEEP_IDS.contains(&item.bare_id()) || item.price <= 0
    }

    /// What to ship: (slot, how many), everything sellable beyond what is kept (a stack partly kept is split).
    pub fn sell(&self, world: &World) -> Vec<(i64, i64)> {
        let mut left = self.counts.clone();
        let mut out = Vec::new();
        for item in world.items() {
            if Keep::always(item) || !item.sellable() {
                continue;
            }
            let k = left.entry(item.bare_id().to_string()).or_insert(0);
            let kept = (*k).min(item.stack).max(0);
            *k -= kept;
            if item.stack > kept {
                out.push((item.slot, item.stack - kept));
            }
        }
        out
    }

    /// Is this item one to keep (as a whole stack)?
    pub fn keeps(&self, item: &Item) -> bool {
        Keep::always(item) || self.counts.get(item.bare_id()).is_some_and(|n| *n > 0)
    }

    /// Slots to put in the storage chest when the backpack is crowded: materials and kept items, not tools, seeds,
    /// food or fishing tackle (those are used away from home).
    pub fn store_slots(&self, world: &World) -> Vec<i64> {
        world
            .items()
            .filter(|i| i.kind == ItemKind::Object && i.tool.is_none())
            .filter(|i| !matches!(i.category, category::SEEDS | category::BAIT | category::TACKLE | category::FERTILIZER) && i.edibility <= 0)
            .filter(|i| self.keeps(i))
            .map(|i| i.slot)
            .collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::data::bundles::BundleSet;
    use serde_json::json;

    #[test]
    fn keeps_what_is_wanted_and_ships_the_rest() {
        let data = GameData { bundles: BundleSet::parse(&json!({"Pantry/0": "Spring Crops/O 465 20/24 1 0 188 1 0/0//Spring Crops"})), ..GameData::default() };
        let progress = Progress::parse(&json!({"museum": {"missing": ["(O)96"]}, "cc": {"bundles": {"0": [false, true]}}}));
        let w = World::parse(&json!({"inventory": [
            {"slot": 0, "id": "(T)Hoe", "type": "tool", "tool": "Hoe"},
            {"slot": 1, "id": "(O)24", "name": "Parsnip", "type": "object", "price": 35, "stack": 5, "category": -75},
            {"slot": 2, "id": "(O)188", "name": "Green Bean", "type": "object", "price": 40, "stack": 3, "category": -75},
            {"slot": 3, "id": "(O)96", "name": "Dwarf Scroll I", "type": "object", "price": 1, "category": 0},
            {"slot": 4, "id": "(O)388", "name": "Wood", "type": "object", "price": 2, "stack": 50, "category": -16},
            {"slot": 5, "id": "(O)24", "name": "Parsnip", "type": "object", "price": 35, "stack": 2, "category": -75}
        ]}));
        let keep = Keep::build(&w, &data, &progress);
        assert_eq!(keep.counts.get("24"), Some(&1), "the bundle wants one parsnip");
        assert!(!keep.counts.contains_key("188"), "that slot is filled");
        // one parsnip is kept for the bundle, the other six sold; the beans are sold
        assert_eq!(keep.sell(&w), vec![(1, 4), (2, 3), (5, 2)]);
        assert!(keep.keeps(w.items().find(|i| i.slot == 3).unwrap()), "the museum wants the scroll");
        assert!(keep.store_slots(&w).contains(&4));
    }
}
