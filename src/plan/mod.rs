//! Turning what Perfection still needs into a day. The morning is fixed (mail, the Queen of Sauce, farm chores, machines,
//! seeds and planting, errands); after it the planner picks one activity block at a time, the best one an hour of play
//! can buy right now ([`activities`]), until it is time to ship, store and go to bed. Each block is planned from a fresh
//! look at the game, so a block that ends early or a full backpack changes the next choice.

pub mod activities;
pub mod economy;
pub mod farming;
pub mod herd;
pub mod irrigation;
pub mod keep;
pub mod milestones;
pub mod quests;
pub mod speed;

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
use crate::tasks::social::Social;
use crate::tasks::upkeep::{Fetch, Mailbox, Sleep, Tidy, WatchTv};
use crate::tasks::{Memory, Sequence, Task};
use crate::world::{minutes_of, time_of, Grid, Storage, Tool, World};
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
    /// the farm's chest, as it was this morning
    pub storage: Option<&'a Storage>,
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
    /// no storage chest yet: wood for one is worth going for
    pub want_chest: bool,
    /// a scarecrow is known but not up: crows eat the crops until the fiber for it is in
    pub want_scarecrow: bool,
    /// a furnace is known but not up: no bars until its ore and stone are in
    pub want_furnace: bool,
    /// the last block picked
    pub last: String,
    /// times making room has left the backpack full
    pub stayed_full: i64,
    /// blocks run today by kind
    pub kinds: HashMap<&'static str, i64>,
    /// the farm's debris: (when first counted, this morning)
    pub junk: (i64, i64),
}

/// The morning's clearing of a cluttered farm ends by then (hhmm).
pub const CLEAN_MORNING_UNTIL: i64 = 1000;
/// The farm is cleared until no more than this share of the debris first counted is left.
pub const CLEAN_TO: f64 = 0.4;
/// What a block of clearing the farm is worth while it is cluttered: ahead of most else (the second block of the day
/// is worth `REPEAT` of it).
pub const CLEAN_VALUE: f64 = 3.0;

/// The farm's debris: weeds, stones, twigs, and the big stumps, logs and boulders (four tiles each).
pub fn farm_junk(farm: &Grid) -> i64 {
    use crate::world::map::Tile;
    let mut n = 0;
    let mut clumps = 0;
    for y in 0..farm.h {
        for x in 0..farm.w {
            match farm.at(x, y) {
                Tile::Weed | Tile::Stone | Tile::Twig => n += 1,
                Tile::Clump => clumps += 1,
                _ => {}
            }
        }
    }
    n + clumps / 4
}

impl DayLog {
    /// Is the farm still cluttered (more than [`CLEAN_TO`] of its first count left)?
    pub fn cluttered(&self) -> bool {
        self.junk.0 > 0 && self.junk.1 as f64 > self.junk.0 as f64 * CLEAN_TO
    }
}

/// A block that ends this soon (game minutes) found nothing to do: it is not tried again today.
pub const EMPTY_BLOCK: i64 = 10;
/// The block that makes room in a full backpack.
pub const TIDY: &str = "make room";
/// Wood a storage chest takes, and what gathering it is worth while there is none (the backpack fills up without one).
pub const CHEST_WOOD: i64 = 50;
pub const CHEST_VALUE: f64 = 2.5;
/// The fiber a scarecrow takes, and what clearing the farm for it is worth while there is none.
pub const SCARECROW_FIBER: i64 = 20;
pub const SCARECROW_VALUE: f64 = 1.1;
/// The stone a furnace takes (clearing the farm for it is worth as much as for a scarecrow).
pub const FURNACE_STONE: i64 = 25;
/// What the day's first round of visits is worth at least.
pub const SOCIAL_DAILY: f64 = 1.8;
/// Slots a round of visits wants free for its gifts.
pub const GIFT_SLOTS: usize = 8;
/// What the bot remembers placing that wants tending (besides the processing machines).
pub const MACHINE_KEYS: [&str; 2] = ["furnace", crate::tasks::tapper::KEY];

/// The morning: mail, TV, chores, machines, seeds, errands.
pub fn morning(i: &Inputs, mem: &mut Memory, farm: Option<&Grid>) -> Vec<Box<dyn Task>> {
    let w = i.world;
    let mut out: Vec<Box<dyn Task>> = Vec::new();
    let mut keep = Keep::build(w, i.data, i.progress, i.storage.is_some());
    keep.discount(i.storage);
    if w.free_slots() < keep::ROOM {
        out.push(Box::new(Tidy::new(keep.clone(), false)));
    }
    if w.player.has("mail_waiting") {
        out.push(Box::new(Mailbox::new()));
    }
    if calendar::queen_of_sauce(&w.clock) && i.progress.known_cooking.len() < i.progress.cooking.total() as usize {
        out.push(Box::new(WatchTv::new()));
    }
    // the farm's debris, counted every morning against the first count
    if let Some(farm) = farm {
        let junk = farm_junk(farm);
        if mem.recall("farm_junk_start").is_null() {
            mem.note("farm_junk_start", serde_json::json!(junk));
        }
        mem.note("farm_junk", serde_json::json!(junk));
    }
    // the plot: as big as the money and the watering allow
    if let Some(farm) = farm {
        // (the tiles the sprinklers water come first and on top: the hand-watered part stays as big as before)
        let fed = irrigation::reconcile(mem, farm);
        let target = fed + farming::plot_target(w, i.knobs, false) + if w.player.money >= farming::RICH { farming::sample_tiles(w, i.data, i.progress) } else { 0 };
        farming::ensure_plot(mem, farm, target);
    }
    out.push(Box::new(Chores::new(CHORES_BY)));
    // a cluttered farm: the morning on it after the chores goes on clearing (the farmer is there anyway)
    let junk = (mem.recall("farm_junk_start").as_i64().unwrap_or(0), mem.recall("farm_junk").as_i64().unwrap_or(0));
    if (DayLog { junk, ..DayLog::default() }).cluttered() && w.clock.time < CLEAN_MORNING_UNTIL {
        out.push(Box::new(Lumber::clean("Farm", CLEAN_MORNING_UNTIL, 0.5)));
    }
    // a lost fishing rod is bought again before any seeds
    let mut spent = 0;
    if let Some(rod) = milestones::rod_to_buy(w, i.progress) {
        spent = milestones::ROD_PRICE;
        out.push(Box::new(rod));
    }
    out.extend(tend_machines(i, mem, &keep));
    // seeds for the empty plot tiles, then plant them (once the chores have seen which are empty)
    if w.clock.season != crate::world::Season::Winter {
        let open_today = |s: &farming::SeedRun| s.not_before().is_some_and(|t| crate::data::calendar::shop("SeedShop").is_some_and(|p| p.open_at(&crate::world::Clock { time: t.max(w.clock.time), ..w.clock.clone() })));
        // money set aside for a rod to be bought again is not spent on seeds
        if let Some(run) = farming::SeedRun::new(keep.clone()).filter(|r| open_today(r) && w.player.money > spent) {
            out.push(Box::new(run));
        }
    }
    out.extend(milestones::errands(w, i.data, i.progress, i.storage, mem, farm));
    out.retain(|t| !t.shut_today(&w.clock));
    out
}

/// The task an activity runs as, until `until`.
pub fn activity_task(a: &Activity, until: i64, w: &World) -> Box<dyn Task> {
    match &a.kind {
        Kind::Fish(place) => Box::new(Fishing::new(place, until)),
        Kind::Mine { target, want_ore, lift } => {
            let mut mining = Mining::new(until, *target, *want_ore);
            // (the trip for crystals walks down the upper floors; a hunt starts where its monsters do)
            mining.lift_to = *lift;
            Box::new(mining)
        }
        Kind::Social(visits) => Box::new(Social::new(visits.clone(), until)),
        Kind::Desert { gift, seeds, fish, skull, dive } => {
            let wants = seeds.iter().map(|s| crate::tasks::shop::Want::named(s, crate::tasks::bus::SEED_SAMPLE, 3000)).collect();
            Box::new(crate::tasks::bus::DesertTrip::new(None, gift.clone(), wants, until.max(crate::tasks::bus::TRIP_UNTIL), *fish).skull(*skull).dive(*dive, 0))
        }
        Kind::Forage(round) => Box::new(Forage::new(round.clone(), until)),
        Kind::Lumber => {
            // while the house needs wood, it comes from the wild woods: the farm's swings go to weeds and stones
            let place = if w.player.house == 0 && w.count("388") < activities::HOUSE_WOOD { "Forest" } else { "Farm" };
            let mut lumber = Lumber::new(place, until, if w.player.energy() > 0.5 { 0.3 } else { 0.15 });
            // a coop or the house wants wood by the hundred: with stone enough in hand, only trees are cut
            lumber.wood_only = w.count("388") < crate::tasks::livestock::BARN_WOOD && w.count("390") >= crate::tasks::livestock::BARN_STONE;
            Box::new(lumber)
        }
    }
}

/// A round of visits whose gifts wait in the chest fetches them first.
fn with_gifts(a: &Activity, w: &World, storage: Option<&Storage>, keep: &Keep, task: Box<dyn Task>) -> Box<dyn Task> {
    let (Kind::Social(visits), Some(storage)) = (&a.kind, storage) else { return task };
    let mut needs: Vec<(String, i64)> = Vec::new();
    for gift in visits.iter().filter_map(|v| v.gift.as_ref()) {
        match needs.iter_mut().find(|(id, _)| id == gift) {
            Some((_, n)) => *n += 1,
            None => needs.push((gift.clone(), 1)),
        }
    }
    needs.retain(|(id, n)| w.count(id) < *n && storage.items.iter().any(|i| i.is(id)));
    let chosen = visits.iter().filter(|v| v.gift.is_some()).count();
    crate::log_info!(crate::logging::Logger::new("sdvbot.social"), "gifts: {chosen} of {} visits have one; to fetch {needs:?}, {} slots free", visits.len(), w.free_slots());
    if needs.is_empty() {
        return task;
    }
    // each kind of gift wants a slot: room is made first when the pack has too few
    let mut tasks: Vec<Box<dyn Task>> = Vec::new();
    if (w.free_slots().max(0) as usize) < needs.len().min(GIFT_SLOTS) {
        tasks.push(Box::new(Tidy::new(keep.clone(), false)));
    }
    for need in needs.into_iter().take(GIFT_SLOTS) {
        tasks.push(Box::new(Fetch::optional(vec![need])));
    }
    tasks.push(task);
    Box::new(Sequence { label: tasks.last().map_or_else(String::new, |t| t.name()), tasks })
}

/// What to take from the chest to smelt a bar: five of the best ore there is enough of, and a coal.
fn smelting(w: &World, storage: Option<&Storage>, smelting_quest: bool) -> Vec<(String, i64)> {
    // copper first while the axe waits for its bars, or the journal's smelting quest is open (copper is what it asks for)
    let all = w.with_stored(storage);
    let copper = smelting_quest || all.count("334") < 5 && all.tool(Tool::Axe).is_some_and(|a| a.level == 0);
    let order = if copper { ["378", "386", "384", "380"] } else { ["386", "384", "380", "378"] };
    for ore in order {
        let needs = vec![(ore.to_string(), 5), ("382".to_string(), 1)];
        if milestones::from_chest(w, storage, &needs).is_some_and(|take| !take.is_empty()) {
            return needs;
        }
    }
    // and a quartz (a fire quartz gives three), for the refined quartz several recipes want
    for quartz in ["82", "80"] {
        let needs = vec![(quartz.to_string(), 1), ("382".to_string(), 1)];
        if all.count("338") < 5 && milestones::from_chest(w, storage, &needs).is_some_and(|take| !take.is_empty()) {
            return needs;
        }
    }
    Vec::new()
}

/// The next activity block from now, ending by `cap` (hhmm) if given (an errand waits then), or `None` when it is
/// time for the evening.
pub fn next_block(i: &Inputs, log: &mut DayLog, cap: Option<i64>) -> Option<(Box<dyn Task>, String)> {
    let w = i.world;
    if w.clock.time >= LAST_START || log.evening {
        return None;
    }
    let mut keep = Keep::build(w, i.data, i.progress, i.storage.is_some());
    keep.discount(i.storage);
    // with no room and nothing that can be done about it, only what carries nothing home is left
    let hopeless = w.free_slots() == 0 && log.stayed_full >= 2;
    // the walk to the bin costs hours: only when there is no room at all, or almost none and much to be rid of
    let crowded = w.free_slots() == 0 || (w.free_slots() == 1 && keep.sell(w).len() + keep.trash(w).len() >= 2);
    if crowded && log.last != TIDY && !hopeless && (!log.exhausted.contains(TIDY) || w.free_slots() == 0) {
        log.last = TIDY.to_string();
        return Some((Box::new(Tidy::new(keep, false)), TIDY.to_string()));
    }
    let room_keep = keep.clone();
    let tired = w.player.energy() < 0.2;
    let mut best: Option<(f64, Activity)> = None;
    // wood in the chest counts: what is gathered for the house need not all be carried
    let all = w.with_stored(i.storage);
    // (not discounted by what the chest holds: a gift is not chosen from what a recipe or bundle waits for there)
    let gift_keep = Keep::build(&all, i.data, i.progress, i.storage.is_some());
    for a in activities::candidates(&all, i.data, i.progress, i.knobs, &gift_keep) {
        if w.clock.time < a.from - 100 || w.clock.time >= a.to {
            continue;
        }
        // tired: only what costs no energy
        if tired && !matches!(a.kind, Kind::Social(_) | Kind::Forage(_)) {
            continue;
        }
        if hopeless && !matches!(a.kind, Kind::Social(_)) {
            continue;
        }
        if log.exhausted.contains(&a.label()) {
            continue;
        }
        // another block of the same kind (fishing anywhere, mining any floor) is worth less than a first
        let repeats = log.kinds.get(a.kind.name()).copied().unwrap_or(0);
        let chest_wood = log.want_chest && a.kind == Kind::Lumber && w.count("388") < CHEST_WOOD;
        // friendship grows only so much a day (a talk, two gifts a week): a day without a round of visits is lost
        let visits = repeats == 0 && matches!(a.kind, Kind::Social(_));
        let short = (log.want_scarecrow && all.count("771") < SCARECROW_FIBER) || (log.want_furnace && all.count("390") < FURNACE_STONE);
        let materials = short && a.kind == Kind::Lumber && repeats == 0;
        // a cluttered farm: a block a day goes to clearing it
        let clean = log.cluttered() && a.kind == Kind::Lumber && repeats < 2;
        let floor = if clean {
            CLEAN_VALUE
        } else if chest_wood {
            CHEST_VALUE
        } else if materials {
            SCARECROW_VALUE
        } else if visits {
            SOCIAL_DAILY * i.knobs.get("social_bias")
        } else {
            0.0
        };
        let v = a.value.max(floor) * REPEAT.powi(repeats as i32);
        if best.as_ref().is_none_or(|(b, _)| v > *b) {
            best = Some((v, a));
        }
    }
    let (_, a) = best?;
    let end = minutes_of(cap.unwrap_or(HOME_TIME).min(HOME_TIME));
    let until = time_of((minutes_of(w.clock.time) + (a.hours * 60.0) as i64).min(minutes_of(a.to)).min(end));
    *log.blocks.entry(a.label()).or_insert(0) += 1;
    *log.kinds.entry(a.kind.name()).or_insert(0) += 1;
    let label = a.label();
    log.last = label.clone();
    let task = if a.kind == Kind::Lumber && log.cluttered() {
        crate::log_info!(crate::logging::Logger::new("sdvbot"), "the farm is cluttered: {} of {} pieces of debris left", log.junk.1, log.junk.0);
        Box::new(Lumber::clean("Farm", until, if w.player.energy() > 0.5 { 0.25 } else { 0.12 }))
    } else {
        activity_task(&a, until, &all)
    };
    Some((with_gifts(&a, w, i.storage, &room_keep, task), label))
}

/// The machines' round, once there is a machine to tend; ore waiting in the chest goes into the furnace with a lump
/// of coal.
fn tend_machines(i: &Inputs, mem: &Memory, keep: &Keep) -> Option<Box<dyn Task>> {
    if MACHINE_KEYS.iter().chain(milestones::MACHINES.iter().map(|m| &m.0)).all(|k| mem.recall(k).is_null()) {
        return None;
    }
    let keep = keep.clone();
    // (a stack beyond what is kept by goes into a machine: one kept egg does not hold back the other nine)
    let machines = Box::new(Machines::new("Farm", Box::new(move |item| Keep::always(item) || keep.counts.get(item.bare_id()).is_some_and(|n| *n >= item.stack))));
    let mut tasks: Vec<Box<dyn Task>> = Vec::new();
    let needs = smelting(i.world, i.storage, i.progress.quests.has(crate::data::quests::SMELTING));
    if !needs.is_empty() {
        tasks.push(Box::new(Fetch::new(needs)));
    }
    // the machines load only what is carried: one of each spare input waiting in the chests comes along
    for (id, n) in machine_inputs(i.world, i.storage, mem) {
        tasks.push(Box::new(Fetch::optional(vec![(id, n)])));
    }
    if tasks.is_empty() {
        return Some(machines);
    }
    tasks.push(machines);
    Some(Box::new(Sequence { label: "tend the machines".to_string(), tasks }))
}

/// What each processing machine takes, in the order tried: (the name it is remembered under, inputs).
const FED: [(&str, &[&str]); 4] = [("cheese_press", &["184", "186", "436", "438"]), ("mayonnaise", &["176", "180", "174", "182", "442"]), ("loom", &["440"]), ("oil_maker", &["430"])];

/// One stored input for each standing machine that has none in the backpack.
fn machine_inputs(w: &World, storage: Option<&Storage>, mem: &Memory) -> Vec<(String, i64)> {
    let Some(storage) = storage else { return Vec::new() };
    FED.iter()
        .filter(|(key, inputs)| !mem.recall(key).is_null() && inputs.iter().all(|id| w.count(id) == 0))
        .filter_map(|(_, inputs)| inputs.iter().find(|id| storage.items.iter().any(|i| i.is(id))))
        .map(|id| (id.to_string(), 1))
        .collect()
}

/// The evening: tend the machines again, ship (and store what crowds the backpack), bed.
pub fn evening(i: &Inputs, mem: &Memory) -> Vec<Box<dyn Task>> {
    let mut keep = Keep::build(i.world, i.data, i.progress, i.storage.is_some());
    let mut out: Vec<Box<dyn Task>> = Vec::new();
    // (a furnace emptied and refilled twice a day makes two bars)
    out.extend(tend_machines(i, mem, &keep));
    // a first one of each thing the chest holds goes out with the day's goods, for the shipping collection
    let mut samples = i.storage.map(|s| keep.samples(i.world, s)).unwrap_or_default();
    // and what the chest holds beyond any use goes with them
    if let Some(s) = i.storage {
        for (id, n) in keep.surplus(i.data, i.progress, i.world.clock.season, s) {
            match samples.iter_mut().find(|(o, _)| *o == id) {
                Some((_, m)) => *m = n,
                None => samples.push((id, n)),
            }
        }
    }
    samples.truncate(i.world.free_slots().max(0) as usize);
    if !samples.is_empty() {
        out.push(Box::new(Fetch::new(samples)));
    }
    keep.discount(i.storage);
    out.push(Box::new(Tidy::new(keep, true)));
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
        let i = Inputs { world: &w, storage: None, data: &data, progress: &progress, knobs: &knobs };
        let mut log = DayLog::default();
        let (task, label) = next_block(&i, &mut log, None).unwrap();
        assert!(!task.name().is_empty());
        assert_eq!(log.blocks.get(&label), Some(&1));
        let late = inputs_world(2210, 270.0);
        let i = Inputs { world: &late, storage: None, data: &data, progress: &progress, knobs: &knobs };
        assert!(next_block(&i, &mut log, None).is_none());
    }

    #[test]
    fn tired_means_no_mining() {
        let data = GameData::default();
        let progress = Progress::default();
        let knobs = Knobs::default();
        let w = inputs_world(1200, 20.0);
        let i = Inputs { world: &w, storage: None, data: &data, progress: &progress, knobs: &knobs };
        let mut log = DayLog::default();
        let (_, label) = next_block(&i, &mut log, None).unwrap();
        assert!(label.starts_with("forage") || label.starts_with("visit"), "{label}");
    }

    #[test]
    fn spare_milk_goes_to_the_press() {
        let milk = crate::world::Item::parse(&json!({"id": "(O)184", "type": "object", "stack": 3})).unwrap();
        let chest = Storage { at: (1, 1), items: vec![milk], ..Default::default() };
        let mut mem = Memory::load(None);
        assert!(machine_inputs(&World::default(), Some(&chest), &mem).is_empty(), "no press standing");
        mem.note("cheese_press", json!([1, 2]));
        assert_eq!(machine_inputs(&World::default(), Some(&chest), &mem), vec![("184".to_string(), 1)]);
    }

    #[test]
    fn what_waits_in_the_chest_is_fetched() {
        let w = World::parse(&json!({"player": {"backpack": 12}, "inventory": [{"slot": 0, "id": "(T)Hoe", "type": "tool", "tool": "Hoe"}]}));
        let stored = |id: &str, n: i64| crate::world::Item::parse(&json!({"id": id, "type": "object", "stack": n})).unwrap();
        let chest = Storage { at: (1, 1), items: vec![stored("(O)378", 12), stored("(O)382", 3), stored("(O)66", 2)], ..Default::default() };
        assert_eq!(smelting(&w, Some(&chest), false), vec![("378".to_string(), 5), ("382".to_string(), 1)]);
        assert!(smelting(&w, None, false).is_empty());
        let visits = vec![crate::tasks::social::Visit::new("Abigail", Some("66".to_string()))];
        let a = Activity { kind: Kind::Social(visits), value: 1.0, hours: 2.0, from: 900, to: 2000 };
        let task = with_gifts(&a, &w, Some(&chest), &Keep::default(), activity_task(&a, 1200, &w));
        assert_eq!(task.name(), "visit Abigail");
    }

    #[test]
    fn the_evening_ends_in_bed() {
        let data = GameData::default();
        let progress = Progress::default();
        let knobs = Knobs::default();
        let w = inputs_world(2300, 100.0);
        let i = Inputs { world: &w, storage: None, data: &data, progress: &progress, knobs: &knobs };
        let tasks = evening(&i, &Memory::load(None));
        assert_eq!(tasks.last().unwrap().name(), "go to bed");
    }
}
