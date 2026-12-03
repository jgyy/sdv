//! Moving faster. The farmer always runs (the bridge sets every walk at a run); on top of that a drink buff (coffee,
//! triple shot espresso) and a food buff (spicy eel, pepper poppers, crab cakes) each add one to the speed, about a
//! fifth faster each, and the two stack. A drink is kept on while out and about; coffee is bought at the Saloon once
//! the farm can afford it.

use crate::plan::milestones::CUSHION;
use crate::tasks::shop::{Shopping, Want};
use crate::tasks::upkeep::Tidy;
use crate::tasks::{Sequence, Task};
use crate::world::{ItemKind, Storage, World};

/// Triple shot espresso, coffee: the drink buff's +1 speed.
pub const DRINKS: [&str; 2] = ["253", "395"];
/// Spicy eel, pepper poppers, crab cakes: a food buff with +1 speed.
pub const FOODS: [&str; 3] = ["226", "215", "732"];
/// Coffee kept by, and bought this many at a time.
/// (Sixty: at twelve the Saloon was walked to every day for them, an hour of the day there and back.)
pub const COFFEE_STOCK: i64 = 60;
/// Gold one coffee costs at the Saloon.
const COFFEE_PRICE: i64 = 300;
/// Gold the farm should have before coffee is bought (it is a convenience, not an investment).
pub const COFFEE_MONEY: i64 = 40_000;

/// The slot of a drink or dish to take now for its speed, and what it is for. Not while walking, fishing or eating, nor
/// at night; a buff of the same kind already on is not replaced.
pub fn boost(w: &World) -> Option<(i64, &'static str)> {
    let p = &w.player;
    // (never in the saddle: a drink taken on horseback begins and does not end, and the farmer sat frozen on the farm
    // through freeing after freeing, each followed by the next cup)
    if !w.free() || p.walking || p.eating || p.riding || !w.fishing.phase.is_empty() || !(600..2200).contains(&w.clock.time) {
        return None;
    }
    let mine = |ids: &[&str]| w.items().filter(|i| i.kind == ItemKind::Object && ids.contains(&i.bare_id())).min_by_key(|i| i.price).map(|i| i.slot);
    if !p.buffs.iter().any(|b| b == "drink") {
        if let Some(slot) = mine(&DRINKS) {
            return Some((slot, "drink"));
        }
    }
    if !p.buffs.iter().any(|b| b == "food") {
        // (a first one goes to the shipping collection; a spare is eaten)
        if let Some(slot) = w.items().filter(|i| FOODS.contains(&i.bare_id()) && i.stack >= 2).map(|i| i.slot).next() {
            return Some((slot, "food"));
        }
    }
    None
}

/// [`boost`] as the step that takes it.
pub fn boost_step(w: &World) -> Option<crate::tasks::Step> {
    let (slot, why) = boost(w)?;
    let name = w.inventory.get(slot as usize).and_then(|i| i.as_ref()).map_or_else(String::new, |i| i.name.clone());
    crate::log_info!(crate::logging::Logger::new("sdvbot.speed"), "taking {name} for speed ({why} buff)");
    Some(crate::tasks::Step::act("eat", serde_json::json!({"slot": slot})))
}

/// A stable (Robin builds it): a horse runs nearly twice as fast as the farmer.
pub const STABLE_GOLD: i64 = 10_000;
/// Hardwood Robin asks for the stable.
pub const STABLE_HARDWOOD: i64 = 100;
/// Iron bars Robin asks for the stable.
pub const STABLE_BARS: i64 = 5;

/// Hardwood to gather: the stable's, until it stands.
pub fn hardwood_wanted(progress: &crate::data::perfection::Progress) -> i64 {
    // (and what the two big things ask for: Willy's boat, once he has shown its hull, and the house's second
    // enlargement; with thirty in the chest the Woods' stumps were left standing for three seasons)
    let boat = if progress.has("willyBackRoomInvitation") && !progress.has("willyBoatFixed") { crate::plan::goals::BOAT_HARDWOOD } else { 0 };
    let house = if progress.house == 1 { crate::plan::goals::honours::NURSERY_HARDWOOD } else { 0 };
    // (the raccoons' stump's hundred are put by before their tree falls: "Good Neighbors" is nine weekly requests from
    // the day they move in, and the day waits on nothing else)
    let stump = if !progress.has("raccoonMovedIn") { crate::plan::goals::STUMP_HARDWOOD } else { 0 };
    // (and the ostrich incubator's fifty, while it is unmade: the field office hands its recipe out last)
    let incubator = if progress.crafting.is_missing("Ostrich Incubator") { 60 } else { 0 };
    (boat + stump + house + if progress.stable.is_none() { STABLE_HARDWOOD + 10 } else { 30 }).max(incubator)
}

/// The stable, once its gold, hardwood and iron are at hand; coffee from the Saloon when the stock runs low and the
/// gold is there.
pub fn errands(world: &World, progress: &crate::data::perfection::Progress, storage: Option<&Storage>, keep: crate::plan::keep::Keep) -> Vec<Box<dyn Task>> {
    let all = world.with_stored(storage);
    let mut out: Vec<Box<dyn Task>> = Vec::new();
    // (not out of the raccoons' stump's hundred hardwood: the stable is a convenience, the stump an achievement)
    let reserve = if !progress.has("raccoonMovedIn") { crate::plan::goals::STUMP_HARDWOOD } else { 0 };
    if progress.stable.is_none() && world.player.money >= STABLE_GOLD + CUSHION && world.player.house_upgrade_days < 0 && all.count("709") >= STABLE_HARDWOOD + reserve {
        let needs = vec![("709".to_string(), STABLE_HARDWOOD), ("335".to_string(), STABLE_BARS)];
        if crate::plan::milestones::from_chest(world, storage, &needs).is_some() {
            if let Some(order) = crate::tasks::livestock::AtCounter::new("Carpenter", "have Robin build a stable", "build", serde_json::json!({"building": "Stable"}), 1) {
                let trip = crate::plan::milestones::fetching(needs, Box::new(order));
                out.push(Box::new(Sequence { label: trip.name(), tasks: vec![Box::new(Tidy::new(keep.clone(), false)), trip] }));
            }
        }
    }
    // a few drinks carried for the day (they are only taken from the pack)
    let carried: i64 = DRINKS.iter().map(|id| world.count(id)).sum();
    let stored: i64 = DRINKS.iter().map(|id| all.count(id)).sum::<i64>() - carried;
    if carried < CARRIED && stored > 0 {
        let id = DRINKS.iter().copied().max_by_key(|id| all.count(id) - world.count(id)).unwrap_or("395");
        out.push(Box::new(crate::tasks::upkeep::Fetch::optional(vec![(id.to_string(), CARRIED)])));
    }
    out.extend(coffee(world, &all, keep));
    out
}

/// Drinks carried for a day out.
const CARRIED: i64 = 4;

/// Buy coffee at the Saloon when the stock of drinks runs low and gold is plentiful.
fn coffee(world: &World, all: &World, keep: crate::plan::keep::Keep) -> Vec<Box<dyn Task>> {
    let have: i64 = DRINKS.iter().map(|id| all.count(id)).sum();
    if have >= COFFEE_STOCK / 3 || world.player.money < COFFEE_MONEY + CUSHION {
        return Vec::new();
    }
    let n = COFFEE_STOCK - have;
    let Some(shop) = Shopping::new("Saloon", vec![Want::id("(O)395", n, n * COFFEE_PRICE)]) else { return Vec::new() };
    vec![Box::new(Sequence { label: shop.name(), tasks: vec![Box::new(Tidy::new(keep, false)), Box::new(shop)] })]
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn coffee_when_no_drink_is_on() {
        let w = |buffs: serde_json::Value| {
            World::parse(&json!({"ready": true, "time": {"time": 900}, "player": {"can_move": true, "buffs": buffs}, "inventory": [
                {"slot": 3, "id": "(O)395", "type": "object", "stack": 4, "price": 150},
                {"slot": 5, "id": "(O)226", "type": "object", "stack": 1, "price": 175}
            ]}))
        };
        assert_eq!(boost(&w(json!([]))), Some((3, "drink")));
        assert_eq!(boost(&w(json!(["drink"]))), None, "the one spicy eel is shipped first");
    }
}
