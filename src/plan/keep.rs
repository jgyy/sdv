//! What to keep, ship, store or throw away. Kept: tools, seeds and fishing tackle, crafting materials, what an
//! incomplete bundle or the museum still wants, ingredients of recipes not yet cooked or crafted, loved gifts for
//! villagers not yet at their maximum, and a little food for the Mines. Everything else that sells goes in the shipping
//! bin, which is also how the shipping collection fills up. Junk (fences, paths, signs and torches made once for the
//! crafting collection, the trash that comes up on a fishing line) is thrown away, and when the backpack is crowded the
//! things needed least soon go to the storage chest.

use std::collections::HashMap;

use crate::data::bundles::{self, BundleState};
use crate::data::perfection::Progress;
use crate::data::social::Taste;
use crate::data::GameData;
use crate::world::item::{bare, category};
use crate::world::{Item, ItemKind, Season, Storage, Tool, World};

/// Categories never sold: they build, craft, fish or grow something.
pub const KEEP_CATEGORIES: [i64; 9] =
    [category::SEEDS, category::FERTILIZER, category::BAIT, category::TACKLE, category::METAL, category::BUILDING, category::CRAFTING, category::MONSTER_LOOT, category::EQUIPMENT];

/// Materials kept whatever their category: wood, stone, hardwood, fiber, coal, clay, sap, ores, bars, refined quartz,
/// battery packs, quartz, earth crystal, frozen tear, fire quartz, coral, clam, cactus fruit, coconut, banana and
/// dragon tooth (obelisks), sweet gem berry and rare seed (a stardrop), and crab pots waiting to be set (they have no
/// category of their own, and one went out with the shipping the day it was bought).
/// And Pierre's pantry goods, bought for dishes still to be cooked: two dishes may want one each.
pub const KEEP_IDS: [&str; 33] = [
    "245", "246", "247", "419", "423", "388", "390", "709", "771", "382", "330", "92", "378", "380", "384", "386", "334", "335", "336", "337", "338", "787", "80", "86", "84", "82",
    "393", "372", "90", "88", "417", "347", "710",
];

/// Made once for the crafting collection and good for nothing after: fences, gates, floors, paths, torches, signs,
/// music blocks, the campfire.
pub const JUNK_IDS: [&str; 24] = [
    "(O)322", "(O)323", "(O)324", "(O)298", "(O)325", "(O)93", "(O)328", "(O)401", "(O)329", "(O)331", "(O)333", "(O)293", "(O)840", "(O)841", "(O)405", "(O)407", "(O)409",
    "(O)411", "(O)415", "(O)463", "(O)464", "(BC)146", "(BC)37", "(BC)38",
];

/// Crafted once for the collection and never placed or used by the bot: braziers, the charcoal kiln, recycling machine,
/// cherry bomb.
const UNUSED_IDS: [&str; 6] = ["(BC)143", "(BC)144", "(BC)114", "(BC)20", "(BC)71", "(O)286"];
/// Fishing rods, worst first.
const ROD_IDS: [&str; 5] = ["(T)TrainingRod", "(T)BambooPole", "(T)FiberglassRod", "(T)IridiumRod", "(T)AdvancedIridiumRod"];
/// What a chest holds, and how full it may get before it is cleared out.
pub const CHEST_SLOTS: usize = 36;
pub const CHEST_CROWDED: usize = CHEST_SLOTS - 4;

/// Pierre's pantry goods, bought on purpose for a dish: they stay in the pack until it is cooked.
const PANTRY_IDS: [&str; 5] = ["245", "246", "247", "419", "423"];

/// Sweet gem berry and rare seed: not even a first one is shipped.
const STARDROP_IDS: [&str; 2] = ["417", "347"];

/// Acorn, maple seed, pine cone, mahogany seed.
pub const TREE_SEEDS: [&str; 4] = ["309", "310", "311", "292"];

/// Food kept for the Mines.
pub const FOOD: i64 = 10;
/// Loved gifts kept of each kind.
pub const GIFTS: i64 = 3;
/// Cheap items many villagers like, kept by to give (so many in all, and of one kind), if worth no more than this.
const STOCK: i64 = 8;
const STOCK_KIND: i64 = 4;
const STOCK_PRICE: i64 = 100;
const STOCK_LIKERS: usize = 6;
/// Backpack slots a day of gathering wants free.
pub const ROOM: i64 = 4;
/// Below this priority an item is shipped rather than carried when there is no chest to put it in.
const SPARE: i64 = 40;

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Keep {
    /// bare id -> how many to keep
    pub counts: HashMap<String, i64>,
    /// the ones carried as food for the Mines
    pub food: Vec<String>,
    /// bare ids the shipping collection still wants
    pub unshipped: Vec<String>,
    /// bare ids kept only to be given away (a visit may give them; they are not shipped)
    pub stock: Vec<String>,
    /// bare ids of seeds that grow neither this season nor the next: the first to be put away or sold for room
    pub off_season: Vec<String>,
}

/// Thrown away: crafted junk and the trash fished up.
/// Items the game will not throw away (the trash can refuses them): never junk, so they are shipped or kept.
pub const CANNOT_TRASH: [&str; 1] = ["(O)463"];

pub fn junk(item: &Item) -> bool {
    if CANNOT_TRASH.contains(&item.id.as_str()) {
        return false;
    }
    JUNK_IDS.contains(&item.id.as_str()) || (item.kind == ItemKind::Object && item.category == category::JUNK) || item.id == "(BC)TextSign" || item.name == "Text Sign" || item.name == "Wood Sign"
}

impl Keep {
    /// `chest`: there is somewhere to put things by, so even a small backpack's owner hoards for later.
    pub fn build(world: &World, data: &GameData, progress: &Progress, chest: bool) -> Keep {
        let mut counts: HashMap<String, i64> = HashMap::new();
        let mut want = |id: &str, n: i64| {
            let e = counts.entry(bare(id).to_string()).or_insert(0);
            *e = (*e).max(n);
        };
        // the first backpack's twelve slots are mostly tools: nothing is hoarded for later until it is bigger
        let tight = !chest && world.player.backpack > 0 && world.player.backpack <= 12;
        // bundles
        let states: Vec<BundleState> = bundles::states(&data.bundles, &progress.center.bundles);
        // (until the Wizard has taught the Junimos' writing nothing can go into a bundle)
        if !progress.center.joja && !progress.center.complete && (!tight || progress.center.can_read) {
            for (id, (n, _, _)) in bundles::wanted_items(&states) {
                want(&id, n);
            }
        }
        // the museum
        for id in &progress.museum.missing {
            want(id, 1);
        }
        // recipes known but not yet made
        for name in progress.cooking.missing.iter().filter(|n| !tight && progress.known_cooking.contains(n)) {
            if let Some(r) = data.recipes.get(name, true) {
                for (id, n) in &r.ingredients {
                    if !id.starts_with('-') {
                        want(id, *n);
                    }
                }
            }
        }
        for name in progress.crafting.missing.iter().filter(|n| !tight && progress.known_crafting.contains(n)) {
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
        for item in world.items().filter(|_| !tight) {
            if item.kind == ItemKind::Object && unmaxed.iter().any(|npc| data.social.taste(npc, &item.id, &data.objects) == Taste::Love) {
                want(&item.id, GIFTS);
            }
        }
        // food for the Mines (once they are open): the most energy per gold
        let mines_open = progress.has("landslideDone") || world.clock.days_played >= 5;
        let mut edible: Vec<&Item> = world.items().filter(|i| i.edibility > 0 && i.kind == ItemKind::Object && i.category != category::SEEDS).collect();
        edible.sort_by_key(|i| -(i.edibility * 100 / i.price.max(1)));
        let mut left = if mines_open { FOOD } else { 0 };
        let mut food = Vec::new();
        for i in edible {
            if left <= 0 {
                break;
            }
            let n = i.stack.min(left);
            want(&i.id, n);
            food.push(i.bare_id().to_string());
            left -= n;
            if tight {
                break;
            }
        }
        let unshipped: Vec<String> = progress.shipped.missing.iter().map(|id| bare(id).to_string()).collect();
        // a stock of everyday gifts (only with a chest to hold them)
        let mut stock = Vec::new();
        if chest && !unmaxed.is_empty() {
            let likers = |i: &Item| unmaxed.iter().filter(|npc| data.social.taste(npc, &i.id, &data.objects) >= Taste::Like).count();
            let mut liked: Vec<(usize, &Item)> = world
                .items()
                .filter(|i| i.sellable() && i.price <= STOCK_PRICE && !Keep::always(i) && !junk(i) && !counts.contains_key(i.bare_id()))
                .map(|i| (likers(i), i))
                .filter(|(n, _)| *n >= STOCK_LIKERS.min(unmaxed.len()))
                .collect();
            liked.sort_by_key(|(n, i)| (std::cmp::Reverse(*n), i.price, i.slot));
            let mut room = STOCK;
            for (_, i) in liked {
                let id = i.bare_id().to_string();
                // the first of its kind is still shipped
                let spare = i.stack - i64::from(unshipped.contains(&id));
                let n = spare.min(STOCK_KIND).min(room);
                if n <= 0 || stock.contains(&id) {
                    continue;
                }
                room -= n;
                counts.insert(id.clone(), n);
                stock.push(id);
            }
        }
        let season = world.clock.season;
        let off_season: Vec<String> = world
            .items()
            .filter(|i| i.is_seed() && data.crops.by_seed(i.bare_id()).is_some_and(|c| !c.grows_in(season) && !c.grows_in(season.next())))
            .map(|i| i.bare_id().to_string())
            .collect();
        Keep { counts, food, unshipped, stock, off_season }
    }

    /// What the chest holds need not be carried as well.
    pub fn discount(&mut self, storage: Option<&Storage>) {
        for item in storage.iter().flat_map(|s| &s.items).filter(|i| i.kind == ItemKind::Object) {
            if let Some(n) = self.counts.get_mut(item.bare_id()) {
                *n = (*n - item.stack).max(0);
            }
        }
    }

    /// Is this item kept whatever (tools, materials, seeds)?
    pub fn always(item: &Item) -> bool {
        item.kind != ItemKind::Object || item.tool.is_some() || KEEP_CATEGORIES.contains(&item.category) || KEEP_IDS.contains(&item.bare_id()) || item.price <= 0
            // geodes are broken at Clint's, not sold
            || crate::tasks::donate::GEODES.contains(&item.bare_id())
    }

    /// Is this an object the shipping collection still wants?
    fn first_of_its_kind(&self, id: &str) -> bool {
        id.starts_with("(O)") && self.unshipped.iter().any(|u| u == bare(id))
    }

    /// One each of what waits in the chest and was never shipped: (bare id, 1). One unit is nothing to what crafting
    /// wants of a material, and waiting for a spare would wait for ever.
    pub fn samples(&self, world: &World, storage: &Storage) -> Vec<(String, i64)> {
        let mut out: Vec<(String, i64)> = Vec::new();
        for item in storage.items.iter().filter(|i| i.sellable() && !junk(i) && self.first_of_its_kind(&i.id)) {
            let id = item.bare_id();
            if world.count(&item.id) == 0 && !STARDROP_IDS.contains(&id) && !out.iter().any(|(o, _)| o == id) {
                out.push((id.to_string(), 1));
            }
        }
        out
    }

    /// What the chest holds that nothing will want of it: spare produce, dishes, and seeds that grow neither this season
    /// nor the next. (bare id, how many), to be taken out and shipped. Ask before [`discount`](Self::discount).
    pub fn surplus(&self, data: &GameData, progress: &Progress, season: Season, storage: &Storage) -> Vec<(String, i64)> {
        let mut out: Vec<(String, i64)> = Vec::new();
        for item in storage.items.iter().filter(|i| i.kind == ItemKind::Object && i.sellable() && !junk(i)) {
            let id = item.bare_id();
            let stale = item.is_seed() && data.crops.by_seed(id).is_some_and(|c| !c.grows_in(season) && !c.grows_in(season.next()));
            // (a gift someone still to be befriended loves stays)
            let loved = || progress.friends_to_max().any(|f| data.social.taste(&f.name, &item.id, &data.objects) == Taste::Love);
            let unwanted = !Keep::always(item) && !self.counts.contains_key(id) && !loved();
            if (stale || unwanted) && !out.iter().any(|(o, _)| o == id) {
                out.push((id.to_string(), storage.items.iter().filter(|i| i.id == item.id).map(|i| i.stack).sum()));
            }
        }
        out
    }

    /// What to ship: (slot, how many), everything sellable beyond what is kept (a stack partly kept is split), and one
    /// of each material never shipped yet.
    pub fn sell(&self, world: &World) -> Vec<(i64, i64)> {
        let mut left = self.counts.clone();
        let mut out = Vec::new();
        let mut firsts: Vec<&str> = Vec::new();
        for item in world.items() {
            if junk(item) || !item.sellable() {
                continue;
            }
            if item.is_seed() && self.off_season.iter().any(|s| s == item.bare_id()) {
                out.push((item.slot, item.stack));
                continue;
            }
            if Keep::always(item) {
                let id = item.bare_id();
                if self.first_of_its_kind(&item.id) && !STARDROP_IDS.contains(&id) && !firsts.contains(&id) {
                    firsts.push(id);
                    out.push((item.slot, 1));
                }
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

    /// Slots to throw away.
    pub fn trash(&self, world: &World) -> Vec<i64> {
        world.items().filter(|i| junk(i)).map(|i| i.slot).collect()
    }

    /// Is this item one to keep (as a whole stack)?
    pub fn keeps(&self, item: &Item) -> bool {
        Keep::always(item) || self.counts.get(item.bare_id()).is_some_and(|n| *n > 0)
    }

    /// Chest slots to throw away when it is all but full: junk, things made once for the collection that the bot never
    /// uses, and rods a better one has replaced.
    pub fn chest_junk(world: &World, storage: &Storage) -> Vec<i64> {
        let rank = |id: &str| ROD_IDS.iter().position(|r| *r == id);
        let best = world.items().filter_map(|i| rank(&i.id)).max();
        storage
            .items
            .iter()
            .filter(|i| junk(i) || i.kind == ItemKind::Furniture || UNUSED_IDS.contains(&i.id.as_str()) || rank(&i.id).is_some_and(|r| best.is_some_and(|b| r <= b)))
            .map(|i| i.slot)
            .collect()
    }

    /// How much an item is wanted in the backpack (higher stays longer); `None` never leaves it.
    pub fn priority(&self, item: &Item) -> Option<i64> {
        if item.tool.is_some() || item.id.starts_with("(T)") || item.id.starts_with("(W)") {
            return None;
        }
        let wanted = item.kind == ItemKind::Object && self.counts.get(item.bare_id()).is_some_and(|n| *n > 0);
        Some(match item.category {
            category::SEEDS if self.off_season.iter().any(|s| s == item.bare_id()) => 25,
            // tree seeds are only ever a crafting material
            category::SEEDS if TREE_SEEDS.contains(&item.bare_id()) => 30,
            category::SEEDS => 90,
            category::BAIT => 85,
            category::TACKLE => 75,
            _ if item.kind != ItemKind::Object => 20,
            _ if self.food.iter().any(|f| f == item.bare_id()) || PANTRY_IDS.contains(&item.bare_id()) => 80,
            category::METAL => 50,
            _ if matches!(item.bare_id(), "388" | "709" | "382") => 45,
            // stone is everywhere on the farm: the first material to go
            _ if item.bare_id() == "390" => 39,
            category::FERTILIZER => 42,
            _ if wanted => 35,
            category::CRAFTING | category::BUILDING | category::MONSTER_LOOT => 30,
            _ => 10,
        })
    }

    /// Slots to put in the storage chest so that `room` slots are free: the least wanted first.
    pub fn store_slots(&self, world: &World, room: i64) -> Vec<i64> {
        let mut items: Vec<(i64, i64)> = world.items().filter(|i| !junk(i)).filter_map(|i| self.priority(i).filter(|p| *p < 75).map(|p| (p, i.slot))).collect();
        items.sort_unstable();
        let need = (room - world.free_slots()).max(0) as usize;
        let mut out: Vec<i64> = items.into_iter().take(need).map(|(_, s)| s).collect();
        // a rod left over from before a better one was bought goes in whatever
        let best = world.tool(Tool::FishingRod).map(|r| r.slot);
        out.extend(world.items().filter(|i| i.tool == Some(Tool::FishingRod) && Some(i.slot) != best).map(|i| i.slot));
        out
    }

    /// Without a chest: kept things needed least that could be sold instead, to leave `room` slots free.
    pub fn spare(&self, world: &World, room: i64) -> Vec<(i64, i64)> {
        // (without a chest, never the wood a chest is built from)
        let mut items: Vec<(i64, i64, i64)> = world
            .items()
            .filter(|i| i.sellable() && !junk(i) && !(i.bare_id() == "388" && i.stack < 100))
            .filter_map(|i| self.priority(i).map(|p| (p, i.slot, i.stack)))
            .collect();
        items.sort_unstable();
        let need = (room - world.free_slots()).max(0) as usize;
        let mut out: Vec<(i64, i64)> = items.iter().filter(|(p, _, _)| *p < SPARE).take(need).map(|(_, s, n)| (*s, *n)).collect();
        // a pack with no room at all stops every activity: then the least wanted goes, whatever it is (seeds aside)
        if out.is_empty() && world.free_slots() == 0 {
            out.extend(items.iter().find(|(p, _, _)| *p < 90).map(|(_, s, n)| (*s, *n)));
        }
        out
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
        let w = World::parse(&json!({"player": {"backpack": 24}, "inventory": [
            {"slot": 0, "id": "(T)Hoe", "type": "tool", "tool": "Hoe"},
            {"slot": 1, "id": "(O)24", "name": "Parsnip", "type": "object", "price": 35, "stack": 5, "category": -75},
            {"slot": 2, "id": "(O)188", "name": "Green Bean", "type": "object", "price": 40, "stack": 3, "category": -75},
            {"slot": 3, "id": "(O)96", "name": "Dwarf Scroll I", "type": "object", "price": 1, "category": 0},
            {"slot": 4, "id": "(O)388", "name": "Wood", "type": "object", "price": 2, "stack": 50, "category": -16},
            {"slot": 5, "id": "(O)24", "name": "Parsnip", "type": "object", "price": 35, "stack": 2, "category": -75}
        ]}));
        let keep = Keep::build(&w, &data, &progress, false);
        assert_eq!(keep.counts.get("24"), Some(&1), "the bundle wants one parsnip");
        assert!(!keep.counts.contains_key("188"), "that slot is filled");
        // one parsnip is kept for the bundle, the other six sold; the beans are sold
        assert_eq!(keep.sell(&w), vec![(1, 4), (2, 3), (5, 2)]);
        assert!(keep.keeps(w.items().find(|i| i.slot == 3).unwrap()), "the museum wants the scroll");
        assert_eq!(keep.trash(&w), Vec::<i64>::new());
        let stored = keep.store_slots(&w, 36);
        assert!(stored.contains(&4) && !stored.contains(&0), "materials go to the chest, tools never: {stored:?}");
    }

    #[test]
    fn a_few_liked_things_are_kept_to_give() {
        let data = GameData {
            objects: crate::data::Objects::parse(&json!({"24": {"name": "Parsnip", "category": -75, "price": 35}})),
            social: crate::data::social::Social::parse(&json!({"Abigail": {}}), &json!({"Universal_Like": "-75", "Abigail": ""})),
            ..GameData::default()
        };
        let progress = Progress::parse(&json!({"friends": [{"name": "Abigail", "perfection": true, "met": true}], "shipped": {"done": [], "missing": ["24"]}}));
        let w = World::parse(&json!({"player": {"backpack": 12}, "inventory": [{"slot": 0, "id": "(O)24", "name": "Parsnip", "type": "object", "price": 35, "stack": 9, "category": -75}]}));
        let keep = Keep::build(&w, &data, &progress, true);
        assert_eq!(keep.stock, vec!["24".to_string()]);
        assert_eq!(keep.sell(&w), vec![(0, 9 - STOCK_KIND)]);
        assert!(Keep::build(&w, &data, &progress, false).stock.is_empty(), "nowhere to put them by");
    }

    #[test]
    fn a_first_of_each_material_is_shipped() {
        let progress = Progress::parse(&json!({"shipped": {"done": [], "missing": ["388", "382"]}}));
        let w = World::parse(&json!({"player": {"backpack": 12}, "inventory": [
            {"slot": 0, "id": "(O)388", "name": "Wood", "type": "object", "price": 2, "stack": 9, "category": -16},
            {"slot": 1, "id": "(O)390", "name": "Stone", "type": "object", "price": 2, "stack": 9, "category": -16}
        ]}));
        let mut keep = Keep::build(&w, &GameData::default(), &progress, true);
        assert_eq!(keep.sell(&w), vec![(0, 1)], "one of the wood, no stone: that was shipped before");
        let coal = Item::parse(&json!({"id": "(O)382", "name": "Coal", "type": "object", "price": 15, "stack": 4, "category": -15})).unwrap();
        let chest = Storage { at: (1, 1), items: vec![coal] };
        assert_eq!(keep.samples(&w, &chest), vec![("382".to_string(), 1)]);
        keep.counts.insert("382".to_string(), 4);
        assert_eq!(keep.samples(&w, &chest), vec![("382".to_string(), 1)], "wanted or not, one goes");
    }

    #[test]
    fn a_crowded_chest_gives_up_what_is_never_used() {
        let item = |id: &str, kind: &str, slot: i64| Item::parse(&json!({"id": id, "type": kind, "slot": slot, "stack": 1})).unwrap();
        let chest = Storage {
            at: (1, 1),
            items: vec![item("(BC)20", "big", 0), item("(T)BambooPole", "tool", 1), item("(O)390", "object", 2), item("(BC)130", "big", 3), item("(T)FiberglassRod", "tool", 4)],
        };
        let w = World::parse(&json!({"inventory": [{"slot": 0, "id": "(T)IridiumRod", "type": "tool", "tool": "FishingRod"}]}));
        assert_eq!(Keep::chest_junk(&w, &chest), vec![0, 1, 4]);
        assert_eq!(Keep::chest_junk(&World::default(), &chest), vec![0], "no rod carried: the rods stay");
    }

    #[test]
    fn the_chest_gives_back_its_surplus() {
        let item = |id: &str, category: i64| Item::parse(&json!({"id": id, "type": "object", "stack": 3, "price": 50, "category": category})).unwrap();
        let chest = Storage { at: (1, 1), items: vec![item("(O)228", -7), item("(O)390", -16), item("(O)262", -75)] };
        let mut keep = Keep::default();
        keep.counts.insert("262".to_string(), 1);
        assert_eq!(keep.surplus(&GameData::default(), &Progress::default(), Season::Summer, &chest), vec![("228".to_string(), 3)], "stone and wanted wheat stay");
    }

    #[test]
    fn junk_is_thrown_away_and_a_crowded_pack_is_emptied() {
        let w = World::parse(&json!({"player": {"backpack": 5}, "inventory": [
            {"slot": 0, "id": "(W)47", "name": "Scythe", "type": "weapon"},
            {"slot": 1, "id": "(O)322", "name": "Wood Fence", "type": "object", "price": 1, "category": -8},
            {"slot": 2, "id": "(O)771", "name": "Fiber", "type": "object", "price": 1, "stack": 9, "category": -16},
            {"slot": 3, "id": "(O)388", "name": "Wood", "type": "object", "price": 2, "stack": 9, "category": -16},
            {"slot": 4, "id": "(O)472", "name": "Parsnip Seeds", "type": "object", "price": 10, "category": -74}
        ]}));
        let keep = Keep::default();
        assert_eq!(keep.trash(&w), vec![1]);
        assert!(keep.sell(&w).is_empty());
        assert_eq!(keep.store_slots(&w, 1), vec![2], "the least wanted first");
        assert_eq!(keep.spare(&w, 2), vec![(2, 9)], "wood is not sold off, fiber is");
    }
}
