//! The journal first: every open quest the farm can answer today becomes one of the morning's errands, ahead of the
//! rest. Deliveries (and lost items found and carried back) go in one round of visits; a lost item still lying where
//! it was lost is picked up; a crafting quest is crafted; the story's event quests are walked into at their hour; and
//! the rewards of finished quests are claimed from the journal.

use crate::data::perfection::Progress;
use crate::data::quests::{Ask, CARRY_IN};
use crate::data::GameData;
use crate::plan::keep::Keep;
use crate::plan::milestones::{fetching, from_chest};
use crate::tasks::craft::Craft;
use crate::tasks::quest::{CarryIn, ClaimRewards, PickUp};
use crate::tasks::social::{Social, Visit};
use crate::tasks::upkeep::{Fetch, Tidy};
use crate::tasks::{Sequence, Task};
use crate::world::{Storage, World};

/// The day's rounds of deliveries: (from, until).
pub const DELIVERY_ROUNDS: [(i64, i64); 2] = [(900, 1300), (1300, 2200)];
/// Lost items lying in a shop are picked up while it is open.
const SHOPS: [(&str, i64, i64); 1] = [("AnimalShop", 900, 1600)];

/// The day's quest errands, in the order they should go first.
pub fn errands(world: &World, data: &GameData, progress: &Progress, storage: Option<&Storage>) -> Vec<Box<dyn Task>> {
    let log = &progress.quests;
    let all = world.with_stored(storage);
    let keep = || Keep::build(world, data, progress, storage.is_some());
    let mut out: Vec<Box<dyn Task>> = Vec::new();
    if log.unclaimed() > 0 {
        out.push(Box::new(ClaimRewards::default()));
    }
    let mut visits: Vec<Visit> = Vec::new();
    let mut needs: Vec<(String, i64)> = Vec::new();
    let unreachable = |npc: &str| progress.unreachable.iter().any(|u| u == npc);
    for q in log.open() {
        if let Some((item, n)) = q.wants() {
            // two quests for one villager (Robin's axe and her hardwood): one visit each, in turn
            if all.count(item) >= n && !q.target.is_empty() && !unreachable(&q.target) {
                visits.push(Visit::quest(&q.target, Some(item.to_string()), &q.id));
                needs.push((item.to_string(), n));
            }
            continue;
        }
        match q.ask {
            Ask::Lost if !q.found && !q.location.is_empty() => {
                let Some(item) = q.item.as_deref() else { continue };
                let pick = PickUp::new(&q.id, item, &q.location, q.at);
                match SHOPS.iter().find(|(l, ..)| *l == q.location) {
                    Some((_, from, to)) if world.clock.time < *to => out.push(Box::new(crate::tasks::quest::Between { from: *from, to: *to, task: Box::new(pick) })),
                    Some(_) => {}
                    None => out.push(Box::new(pick)),
                }
            }
            Ask::Craft => {
                let Some(item) = q.item.as_deref() else { continue };
                let Some(r) = data.recipes.making(item).filter(|r| !r.cooking && progress.known_crafting.contains(&r.name)) else { continue };
                if from_chest(world, storage, &r.ingredients).is_some() {
                    let tidy = Box::new(Tidy::new(keep(), false));
                    out.push(Box::new(Sequence { label: format!("craft a {} (quest {})", r.name, q.id), tasks: vec![tidy, fetching(r.ingredients.clone(), Box::new(Craft::new(&r.name, false, 1)))] }));
                }
            }
            Ask::Basic => {
                if let Some((_, item, place, from, to, outside)) = CARRY_IN.iter().find(|(id, ..)| *id == q.id) {
                    if all.count(item) >= 1 && world.clock.time < *to {
                        // (the item fetched in the morning, so the walk in at the hour starts from wherever the day is)
                        if world.count(item) == 0 {
                            out.push(Box::new(Fetch::optional(vec![(item.to_string(), 1)])));
                        }
                        out.push(Box::new(CarryIn::new(&q.id, item, place, *from, *to, outside)));
                    }
                }
            }
            _ => {}
        }
    }
    // the board's notice of the day, when it asks for something at hand: taken on the first round, and delivered
    let mut daily = false;
    if let Some(d) = log.daily.as_ref().filter(|d| d.ask == Ask::Deliver && !d.target.is_empty() && !unreachable(&d.target)) {
        if let Some(item) = d.item.as_deref().filter(|i| all.count(i) >= d.count) {
            crate::log_info!(crate::logging::Logger::new("sdvbot.quests"), "the board asks for {} x{} for {}: taken", item, d.count, d.target);
            visits.push(Visit::quest(&d.target, Some(item.to_string()), &d.id));
            needs.push((item.to_string(), d.count));
            daily = true;
        }
    }
    // special orders: each delivery an active one still wants, and an order from the board whose deliveries are all at hand
    let mut take_order: Option<String> = None;
    for o in &log.orders {
        for (n, ob) in o.objectives.iter().enumerate().filter(|(_, ob)| ob.kind == "DeliverObjective" && !ob.complete && !ob.target.is_empty()) {
            let left = (ob.count - ob.done).max(1);
            if let Some(id) = ob.tags.iter().filter_map(|t| tag_item(data, t)).find(|id| all.count(id) >= left) {
                visits.push(Visit::quest(&ob.target, Some(id.clone()), &crate::data::quests::order_visit_id(&o.key, n)));
                needs.push((id, left));
            }
        }
    }
    if log.orders.is_empty() {
        for (key, target, items) in DELIVER_ORDERS {
            if log.available_orders.iter().any(|k| k == key) && items.iter().all(|id| all.count(id) >= 1) {
                crate::log_info!(crate::logging::Logger::new("sdvbot.quests"), "the board's {key} order can be done with what is at hand: taken");
                for (n, id) in items.iter().enumerate() {
                    visits.push(Visit::quest(target, Some(id.to_string()), &crate::data::quests::order_visit_id(key, n)));
                    needs.push((id.to_string(), 1));
                }
                take_order = Some(key.to_string());
                break;
            }
        }
    }
    out.extend(community_center(world, data, progress, storage));
    // dishes a quest asks for (Pierre's sashimi), cooked from what is at hand
    for (id, n) in log.kept() {
        if all.count(&id) < n {
            out.extend(cook(world, data, progress, storage, &id));
        }
    }
    if !visits.is_empty() {
        let names: Vec<&str> = visits.iter().map(|v| v.npc.as_str()).collect();
        crate::log_info!(crate::logging::Logger::new("sdvbot.quests"), "deliveries today: {}", names.join(", "));
        // two rounds: who cannot be got to in the morning (the Saloon opens at noon, a house stays locked) is tried
        // again in the afternoon; a visit whose quest the first round finished is passed over at once
        for (from, to) in DELIVERY_ROUNDS {
            if world.clock.time >= to {
                continue;
            }
            let mut tasks: Vec<Box<dyn Task>> = vec![Box::new(Tidy::new(keep(), false)), Box::new(Fetch::optional(needs.clone()))];
            if daily {
                daily = false;
                tasks.push(Box::new(crate::tasks::quest::AcceptDaily::default()));
            }
            if let Some(key) = take_order.take() {
                tasks.push(Box::new(crate::tasks::quest::AcceptOrder::new(&key)));
            }
            tasks.push(Box::new(Social::new(visits.clone(), to)));
            let round = Box::new(Sequence { label: "deliver the quest items".to_string(), tasks });
            out.push(Box::new(crate::tasks::quest::Between { from, to, task: round }));
        }
    }
    out
}

/// The board's orders done by deliveries alone: (key, to whom, the items, one each). Emily's five gems.
const DELIVER_ORDERS: [(&str, &str, &[&str]); 1] = [("Emily", "Emily", &["64", "68", "60", "70", "66"])];

/// The object a context tag like `item_ruby` names, by its name.
fn tag_item(data: &GameData, tag: &str) -> Option<String> {
    let name = tag.trim().strip_prefix("item_")?;
    let norm = |n: &str| n.to_lowercase().replace(' ', "_").replace('\'', "");
    data.objects.0.values().find(|o| norm(&o.name) == name).map(|o| o.id.clone())
}

/// One dish that makes `item`, when its recipe is known and its ingredients are at hand (the kitchen is the house's).
fn cook(world: &World, data: &GameData, progress: &Progress, storage: Option<&Storage>, item: &str) -> Option<Box<dyn Task>> {
    if world.player.house < 1 {
        return None;
    }
    let r = data.recipes.making(item).filter(|r| r.cooking && progress.known_cooking.contains(&r.name))?;
    let label = format!("cook {} for a quest or bundle", r.name);
    let tidy = Box::new(Tidy::new(Keep::build(world, data, progress, storage.is_some()), false));
    let dish = fetching(r.ingredients.clone(), Box::new(Craft::new(&r.name, true, 1)));
    if from_chest(world, storage, &r.ingredients).is_some() {
        return Some(Box::new(Sequence { label, tasks: vec![tidy, dish] }));
    }
    // short only of what Pierre sells (rice, flour, sugar): bought first
    let (wants, cost) = crate::plan::milestones::pantry_run(world, storage, &r.ingredients)?;
    if wants.is_empty() || cost > world.player.money - crate::plan::milestones::CUSHION {
        return None;
    }
    let shop = crate::tasks::shop::Shopping::new("SeedShop", wants)?;
    Some(Box::new(Sequence { label, tasks: vec![tidy, Box::new(shop), dish] }))
}

/// Hay Marnie sells, for the fodder bundle.
const HAY: &str = "178";
const HAY_PRICE: i64 = 50;

/// The Community Center: an area whose bundles are all done but never restored is restored; what a bundle wants that
/// a shop sells (hay) is bought, and a dish one wants (a maki roll for the chef's) is cooked.
fn community_center(world: &World, data: &GameData, progress: &Progress, storage: Option<&Storage>) -> Vec<Box<dyn Task>> {
    let mut out: Vec<Box<dyn Task>> = Vec::new();
    let c = &progress.center;
    if c.joja || c.complete || !c.can_read {
        return out;
    }
    let states = crate::data::bundles::states(&data.bundles, &c.bundles);
    // (areas 0..5 by the game's numbering; the Joja Mart's is not one of them)
    let finished = |area: usize| {
        let name = crate::tasks::donate::AREAS[area];
        let mine: Vec<_> = states.iter().filter(|s| s.bundle.area == name).collect();
        !mine.is_empty() && mine.iter().all(|s| s.complete())
    };
    if (0..6).any(|a| finished(a) && !c.areas.get(a).copied().unwrap_or(true)) {
        out.push(Box::new(crate::tasks::quest::RestoreArea::default()));
    }
    let wanted = crate::data::bundles::wanted_items(&states.into_iter().filter(|s| s.bundle.area != "Abandoned Joja Mart").collect::<Vec<_>>());
    let all = world.with_stored(storage);
    if let Some((n, _, _)) = wanted.get(HAY) {
        let short = n - all.count(HAY);
        if short > 0 && world.player.money >= short * HAY_PRICE + crate::plan::milestones::CUSHION {
            if let Some(shop) = crate::tasks::shop::Shopping::new("AnimalShop", vec![crate::tasks::shop::Want::id(&format!("(O){HAY}"), short, short * HAY_PRICE)]) {
                out.push(Box::new(shop));
            }
        }
    }
    for (id, (n, _, _)) in &wanted {
        if all.count(id) < *n && data.recipes.making(id).is_some_and(|r| r.cooking) {
            out.extend(cook(world, data, progress, storage, id));
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn what_is_at_hand_is_delivered() {
        let progress = Progress::parse(&json!({"quests": {"quests": [
            {"id": "108", "type": "ItemDeliveryQuest", "item": "(O)276", "count": 1, "target": "Caroline"},
            {"id": "101", "type": "ItemDeliveryQuest", "item": "(O)190", "count": 1, "target": "Jodi"},
            {"id": "25", "type": "Quest", "completed": true, "reward": 100}
        ]}}));
        let w = World::parse(&json!({"time": {"time": 700}, "inventory": [{"slot": 0, "id": "(O)276", "type": "object", "stack": 1}]}));
        let names: Vec<String> = errands(&w, &GameData::default(), &progress, None).iter().map(|t| t.name()).collect();
        assert_eq!(names, vec!["claim the quest rewards", "deliver the quest items", "deliver the quest items"], "a morning round and an afternoon one");
    }
}
