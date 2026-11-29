//! Turning what Perfection still needs into a day. The morning is fixed (mail, the Queen of Sauce, farm chores, machines,
//! seeds and planting, errands); after it the planner picks one activity block at a time, the best one an hour of play
//! can buy right now ([`activities`]), until it is time to ship, store and go to bed. Each block is planned from a fresh
//! look at the game, so a block that ends early or a full backpack changes the next choice.

pub mod activities;
pub mod farming;
pub mod keep;
pub mod milestones;

use std::collections::{HashMap, HashSet};

use crate::data::calendar;
use crate::data::perfection::Progress;
use crate::data::GameData;
use crate::learn::Knobs;
use crate::tasks::craft::Machines;
use crate::tasks::farm::Chores;
use crate::tasks::fish::Fishing;
use crate::tasks::forage::{Forage, Lumber};
use crate::tasks::mine::Mining;
use crate::tasks::shop::Shopping;
use crate::tasks::social::Social;
use crate::tasks::upkeep::{Mailbox, Ship, Sleep, Store, WatchTv};
use crate::tasks::{plot, Memory, Sequence, Task};
use crate::world::{minutes_of, time_of, Grid, World};
use activities::{Activity, Kind};
use keep::Keep;

/// No new activity starts after this (hhmm): the walk home and bed come first.
pub const LAST_START: i64 = 2200;
/// Activities end by this, wherever the bot is.
pub const HOME_TIME: i64 = 2300;
/// The morning's chores are cut off here, done or not.
pub const CHORES_BY: i64 = 1200;
/// A second block of the same activity in a day is worth this much of the first, a third this squared ...
pub const REPEAT: f64 = 0.6;

/// What the planner reads.
pub struct Inputs<'a> {
    pub world: &'a World,
    pub data: &'a GameData,
    pub progress: &'a Progress,
    pub knobs: &'a Knobs,
}

/// The day's plan so far: which activities ran (for diminishing returns), which found nothing left to do, and
/// whether the evening has begun.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct DayLog {
    pub day: i64,
    pub blocks: HashMap<String, i64>,
    pub exhausted: HashSet<String>,
    pub evening: bool,
}

/// A block that ends this soon (game minutes) found nothing to do: it is not tried again today.
pub const EMPTY_BLOCK: i64 = 10;

/// The morning: mail, TV, chores, machines, seeds, errands.
pub fn morning(i: &Inputs, mem: &mut Memory, farm: Option<&Grid>) -> Vec<Box<dyn Task>> {
    let w = i.world;
    let mut out: Vec<Box<dyn Task>> = Vec::new();
    let keep = Keep::build(w, i.data, i.progress);
    if w.player.has("mail_waiting") {
        out.push(Box::new(Mailbox::new()));
    }
    if calendar::queen_of_sauce(&w.clock) && i.progress.known_cooking.len() < i.progress.cooking.total() as usize {
        out.push(Box::new(WatchTv::new()));
    }
    // the plot: as big as the money and the watering allow
    if let Some(farm) = farm {
        let sprinklers = !mem.recall("sprinklers").is_null();
        let target = farming::plot_target(w, i.knobs, sprinklers);
        farming::ensure_plot(mem, farm, target);
    }
    out.push(Box::new(Chores::new(CHORES_BY)));
    let keep_for_machines = keep.clone();
    out.push(Box::new(Machines::new("Farm", Box::new(move |item| keep_for_machines.keeps(item)))));
    // seeds for the empty plot tiles, then plant them
    let plot_tiles = plot::from_json(mem.recall("plot"));
    if w.clock.season != crate::world::Season::Winter {
        let free = farming::free_tiles(w, &plot_tiles);
        let wants = farming::seeds_to_buy(w, i.data, i.progress, i.knobs, "SeedShop", free);
        if !wants.is_empty() {
            if let Some(shop) = Shopping::new("SeedShop", wants) {
                if shop.shop.open_at(&crate::world::Clock { time: shop.shop.open.max(w.clock.time), ..w.clock.clone() }) {
                    // buying and planting go together (and wait together for the shop to open)
                    out.push(Box::new(Sequence { label: "buy and plant seeds".to_string(), tasks: vec![Box::new(shop), Box::new(Chores::new(1500))] }));
                }
            }
        }
    }
    out.extend(milestones::errands(w, i.data, i.progress, &keep, mem, farm));
    out
}

/// The task an activity runs as, until `until`.
pub fn activity_task(a: &Activity, until: i64, w: &World) -> Box<dyn Task> {
    match &a.kind {
        Kind::Fish(place) => Box::new(Fishing::new(place, until)),
        Kind::Mine { target, want_ore } => Box::new(Mining::new(until, *target, *want_ore)),
        Kind::Social(visits) => Box::new(Social::new(visits.clone(), until)),
        Kind::Forage(round) => Box::new(Forage::new(round.clone(), until)),
        Kind::Lumber => Box::new(Lumber::new("Farm", until, if w.player.energy() > 0.5 { 0.3 } else { 0.15 })),
    }
}

/// The next activity block from now, ending by `cap` (hhmm) if given (an errand waits then), or `None` when it is
/// time for the evening.
pub fn next_block(i: &Inputs, log: &mut DayLog, cap: Option<i64>) -> Option<(Box<dyn Task>, String)> {
    let w = i.world;
    if w.clock.time >= LAST_START || log.evening {
        return None;
    }
    let keep = Keep::build(w, i.data, i.progress);
    let tired = w.player.energy() < 0.2;
    let mut best: Option<(f64, Activity)> = None;
    for a in activities::candidates(w, i.data, i.progress, i.knobs, &keep) {
        if w.clock.time < a.from - 100 || w.clock.time >= a.to {
            continue;
        }
        // tired: only what costs no energy
        if tired && !matches!(a.kind, Kind::Social(_) | Kind::Forage(_)) {
            continue;
        }
        if log.exhausted.contains(&a.label()) {
            continue;
        }
        let repeats = log.blocks.get(&a.label()).copied().unwrap_or(0);
        let v = a.value * REPEAT.powi(repeats as i32);
        if best.as_ref().is_none_or(|(b, _)| v > *b) {
            best = Some((v, a));
        }
    }
    let (_, a) = best?;
    let end = minutes_of(cap.unwrap_or(HOME_TIME).min(HOME_TIME));
    let until = time_of((minutes_of(w.clock.time) + (a.hours * 60.0) as i64).min(minutes_of(a.to)).min(end));
    *log.blocks.entry(a.label()).or_insert(0) += 1;
    let label = a.label();
    Some((activity_task(&a, until, w), label))
}

/// The evening: ship, store what crowds the backpack, tend the machines, bed.
pub fn evening(i: &Inputs, mem: &Memory) -> Vec<Box<dyn Task>> {
    let w = i.world;
    let keep = Keep::build(w, i.data, i.progress);
    let mut out: Vec<Box<dyn Task>> = Vec::new();
    let sell = keep.clone();
    out.push(Box::new(Ship::new(Box::new(move |w| sell.sell(w)))));
    if let Some(chest) = plot::from_json(&serde_json::json!([mem.recall("chest")])).first().copied() {
        if w.free_slots() < 6 {
            let store = keep.clone();
            out.push(Box::new(Store::new(chest, Box::new(move |w| store.store_slots(w)))));
        }
    }
    out.push(Box::new(Sleep::new()));
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn inputs_world(time: i64, stamina: f64) -> World {
        World::parse(&json!({
            "ready": true,
            "time": {"time": time, "day": 6, "season": "spring"},
            "player": {"location": "Farm", "stamina": stamina, "max_stamina": 270, "deepest_mine": 0},
            "inventory": [{"slot": 0, "id": "(T)Pickaxe", "type": "tool", "tool": "Pickaxe"}, {"slot": 1, "id": "(T)FishingRod", "type": "tool", "tool": "FishingRod"}]
        }))
    }

    #[test]
    fn blocks_until_the_evening() {
        let data = GameData::default();
        let progress = Progress::parse(&json!({"fish": {"missing": []}, "monsters": [{"key": "Slimes", "count": 1000}]}));
        let knobs = Knobs::default();
        let w = inputs_world(1200, 270.0);
        let i = Inputs { world: &w, data: &data, progress: &progress, knobs: &knobs };
        let mut log = DayLog::default();
        let (task, label) = next_block(&i, &mut log, None).unwrap();
        assert!(!task.name().is_empty());
        assert_eq!(log.blocks.get(&label), Some(&1));
        let late = inputs_world(2210, 270.0);
        let i = Inputs { world: &late, data: &data, progress: &progress, knobs: &knobs };
        assert!(next_block(&i, &mut log, None).is_none());
    }

    #[test]
    fn tired_means_no_mining() {
        let data = GameData::default();
        let progress = Progress::default();
        let knobs = Knobs::default();
        let w = inputs_world(1200, 20.0);
        let i = Inputs { world: &w, data: &data, progress: &progress, knobs: &knobs };
        let mut log = DayLog::default();
        let (_, label) = next_block(&i, &mut log, None).unwrap();
        assert!(label.starts_with("forage") || label.starts_with("visit"), "{label}");
    }

    #[test]
    fn the_evening_ends_in_bed() {
        let data = GameData::default();
        let progress = Progress::default();
        let knobs = Knobs::default();
        let w = inputs_world(2300, 100.0);
        let i = Inputs { world: &w, data: &data, progress: &progress, knobs: &knobs };
        let tasks = evening(&i, &Memory::default());
        assert_eq!(tasks.last().unwrap().name(), "go to bed");
    }
}
