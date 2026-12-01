//! Packing for the day's errands: standing by the chest in the morning, the farmer takes along what the errands still
//! waiting will each want out of it. An errand's own fetch then finds it in the pack, and the walk home between two
//! shops (an hour and a half for one crystal, seen) is not made.

use super::*;
use crate::tasks::upkeep::{shortfall, Fetch};
use crate::tasks::Sequence;

impl Bot {
    /// The fetch that packs for the errands waiting, when the farmer is on the farm and the chest holds something they
    /// want that there is room for.
    pub(super) fn pack(&mut self, world: &World) -> Option<Box<dyn Task>> {
        if self.daylog.evening || !matches!(world.player.location.as_str(), "Farm" | "FarmHouse") {
            return None;
        }
        // the journal's errands first: with room for only some, theirs are taken
        let mut needs: Vec<(String, i64)> = Vec::new();
        let waiting = || self.queue.iter().chain(self.later.iter());
        for task in waiting().filter(|t| t.for_quest()).chain(waiting().filter(|t| !t.for_quest())) {
            for (id, n) in task.wants() {
                if self.mem.given_up(&format!("packed:{id}")) {
                    continue;
                }
                // (the six rounds of a day's deliveries each ask for the same things: once is enough)
                match needs.iter_mut().find(|(i, _)| *i == id) {
                    Some((_, m)) => *m = (*m).max(n),
                    None => needs.push((id, n)),
                }
            }
        }
        if needs.is_empty() || self.look_in_chest().is_err() {
            return None;
        }
        let storage = self.storage.as_ref()?;
        // a slot for each kind not carried yet, and the room a day's gathering wants left free
        // (what an errand takes along leaves the pack again at its counter or its board: fewer slots are kept back
        // than for a day's gathering. With six kept back nothing was packed, and the bundles' things were walked
        // home for from the beach in the evening)
        let mut room = world.free_slots() - PACK_ROOM;
        let mut chosen: Vec<(String, i64)> = Vec::new();
        for (id, n) in needs {
            let take = shortfall(world, storage, &[(id.clone(), n)]);
            let slots = take.iter().filter(|(item, _)| world.count(item) == 0).count() as i64;
            if take.is_empty() || slots > room {
                continue;
            }
            room -= slots;
            chosen.push((id, n));
        }
        if chosen.is_empty() {
            return None;
        }
        // (once a day each: what could not be taken is left to its errand)
        for (id, _) in &chosen {
            self.mem.failed(&format!("packed:{id}"), 1);
        }
        Some(Box::new(Sequence { label: "pack for the day's errands".to_string(), tasks: vec![Box::new(Fetch::optional(chosen))] }))
    }
}

impl Bot {
    /// The queued errand to do next: of those that can start now, the one whose place is the fewest steps away
    /// (errands without a place are done where the farmer stands), unless one must start soon to be done before its
    /// shop shuts. Ties keep the planned order.
    pub(super) fn nearest_errand(&mut self, world: &World) -> Option<usize> {
        let now = world.clock.time;
        let here = world.player.location.clone();
        let pos = world.player.pos();
        let mut best: Option<(i64, usize)> = None;
        let mut costs: Vec<String> = Vec::new();
        let mut late: Vec<usize> = Vec::new();
        let mut best_steps = crate::nav::travel::NO_WAY;
        for (i, task) in self.queue.iter().enumerate() {
            if too_early(task.as_ref(), now) {
                continue;
            }
            // (one that depends on the errands before it waits for them all)
            if task.keeps_order() && i > 0 {
                continue;
            }
            // (priced for when the errand can start: a shop's door is shut before it opens, which is no reason to
            // count the shop as out of reach)
            let at = now.max(task.not_before().unwrap_or(now));
            // (to the very spot when the errand has one: the notice board, the order board and Pierre's door are all
            // "Town", and were walked board, far board, smithy, and back to the door beside the first board)
            let spot = task.spot();
            let steps = match task.place() {
                Some(place) if place != here || spot.is_some() => {
                    let goal = match spot {
                        Some(tile) => crate::nav::travel::Goal::tile(&place, tile, true),
                        None => crate::nav::travel::Goal::location(&place),
                    };
                    let way = self.maps.way(&mut *self.game.borrow_mut(), &here, pos, &goal, at, &|_| true).ok().flatten();
                    way.map_or(crate::nav::travel::NO_WAY, |w| w.steps)
                }
                _ => 0,
            };
            // (an errand whose things are still in the chest at home goes by the farm: priced by that walk, not by
            // the straight one. "Fill bundles", 157 steps from the beach, was two hours by way of the chest)
            let home = matches!(here.as_str(), "Farm" | "FarmHouse");
            let short = !home && task.place().is_some_and(|p| !matches!(p.as_str(), "Farm" | "FarmHouse")) && task.wants().iter().any(|(id, n)| world.count(id) < *n);
            let steps = if short && steps < crate::nav::travel::NO_WAY {
                let leg = |maps: &mut Maps, game: &mut dyn Game, from: &str, from_pos: Pos, to: &str| maps.way(game, from, from_pos, &crate::nav::travel::Goal::location(to), at, &|_| true).ok().flatten().map(|w| w.steps);
                let there = leg(&mut self.maps, &mut *self.game.borrow_mut(), &here, pos, "Farm");
                let back = task.place().and_then(|p| leg(&mut self.maps, &mut *self.game.borrow_mut(), "Farm", FARM_GATE, &p));
                there.zip(back).map_or(steps, |(a, b)| (a + b).max(steps))
            } else {
                steps
            };
            // (a shop that shuts within two hours of the walk there comes first; one with no way there never does)
            let walk = crate::nav::travel::minutes(steps);
            let urgent = steps < crate::nav::travel::NO_WAY && task.start_by().is_some_and(|d| crate::world::minutes_of(d) - crate::world::minutes_of(now) - walk < URGENT_MINUTES);
            // (the farm's chores come before all, then the journal's errands, then the rest by the walk)
            // (the seeds too: a day's planting lost is a day's growth lost, and a round of quest visits can take all day)
            // (and the machines beside the house: left for after a quest's walk to town, they cost a walk back)
            let farm = |n: String| FARM_FIRST.iter().any(|f| n.starts_with(f));
            // (and whatever else is done right here on the farm: crafting from the chest before a walk to town and back)
            // (and whatever is done in the house while the farmer is on the farm, or the other way: the gift box in
            // the farmhouse, twenty steps from the chest, was left for a quest's walk to town and never opened)
            let at_home = |p: &str| matches!(p, "Farm" | "FarmHouse");
            let home = at_home(&here) && (steps == 0 || task.place().is_some_and(|p| at_home(&p)));
            // (not the journal's rounds: a round of deliveries has no place of its own, and counted as "done right
            // here" it left for Robin's ahead of the machines and the coop, which were walked back for)
            // (the farm's own round only while the farmer is there: named first from anywhere, the television pulled
            // the farmer home from Clint's at two and out again to the beach)
            let round = farm(task.name()) && at_home(&here);
            let first = round || (home && !task.for_quest());
            // (a quest's errand goes ahead of others unless they are much the nearer: with the Guild thirty steps off, a
            // delivery in town was walked first, and then an hour back for the sword)
            let quest = task.for_quest() && steps < crate::nav::travel::NO_WAY;
            // (the wait at a door not yet open counts as walking: of two shops side by side, the one that opens at
            // eight is gone to before the one that opens at nine)
            let wait = task.not_before().map_or(0, |open| (crate::world::minutes_of(open) - crate::world::minutes_of(now) - walk).max(0));
            let cost = steps + (wait as f64 * crate::nav::travel::STEPS_PER_10_MIN / 10.0) as i64;
            // (of the urgent, a shop about to shut goes before a round that is merely due: the round comes again, the
            // shop's errand is lost for the day. A delivery round due since one o'clock was walked first, twice, while
            // Clint's counter shut at four on the ore and the axe. The least time to spare first; none at all, last)
            let spare = task.deadline().map_or(0, |d| crate::world::minutes_of(d) - crate::world::minutes_of(now) - walk);
            let shuts = urgent && task.start_by() == task.deadline();
            // (a shop that will have shut by the time the walk there is done is not walked to: from Robin's at ten to
            // four, Willy's counter an hour and ten minutes off was set out for, and reached as it shut at five)
            // (nor is work that only lasts until its hour walked to for the little of it left: the morning's clearing,
            // an hour from its end and half an hour's walk away)
            let work = task.deadline().is_some() && task.start_by().is_none() && steps > 0 && steps < crate::nav::travel::NO_WAY;
            if (shuts && steps > 0 && spare < TOO_LATE) || (work && spare < WORTH_COMING) {
                late.push(i);
                continue;
            }
            let key = if shuts && spare >= 0 {
                spare - crate::nav::travel::NO_WAY * 3
            } else if shuts {
                cost + crate::nav::travel::NO_WAY / 2
            // (what is to be done at home is done before a round of deliveries that is merely due: with the round
            // first, the farmer left a half-cleared morning at nine for Pierre's and walked back at ten for forty
            // minutes more of it)
            } else if first {
                // (and the round ahead of the rest of the home's work: the television after a morning's clearing was
                // left behind when a shop about to shut called the farmer away at noon)
                cost - crate::nav::travel::NO_WAY * 2 - if round { 500 } else { 0 }
            } else if urgent {
                cost - crate::nav::travel::NO_WAY
            } else if quest {
                cost - QUEST_AHEAD
            } else {
                cost
            };
            costs.push(format!("{}={}", task.name().chars().take(24).collect::<String>(), steps));
            if best.is_none_or(|(b, _)| key < b) {
                best = Some((key, i));
                best_steps = steps;
            }
        }
        if costs.len() > 1 {
            log_info!(LOG, "errands from {here}: {}", costs.join(", "));
        }
        self.front_steps = best_steps;
        for i in late.iter().rev() {
            if let Some(task) = self.queue.remove(*i) {
                log_info!(LOG, "too late for \"{}\" [{} {here}]: its hour is up before the walk there would be worth it", task.name(), world.clock.time);
            }
        }
        best.map(|(_, i)| i - late.iter().filter(|l| **l < i).count())
    }
}

impl Bot {
    /// A villager close by who still wants today's talk: a word with them before the task goes on.
    pub(super) fn chat_on_the_way(&mut self, world: &World) {
        let Some(task) = self.current.as_ref() else { return };
        if pressed(task.as_ref(), world.clock.time) {
            return;
        }
        let near = |b: &crate::world::Being| b.villager && crate::world::map::distance((b.x, b.y), world.player.pos()) <= crate::tasks::social::PASSING;
        if task.fishes() || !world.free() || world.clock.festival.is_some() || task.name().starts_with("visit ") || !world.here.npcs.iter().any(near) {
            return;
        }
        let Ok(npcs) = self.maps.npcs(&mut *self.game.borrow_mut(), 5.0) else { return };
        let Some(data) = self.data.as_ref() else { return };
        let Some(visit) = crate::tasks::social::passer_by(world, data, &self.progress, &npcs, &self.chatted) else { return };
        // (only one the ground walked really brings near: a villager a few tiles off across the river was "passed" by a
        // walk of 171 steps, three quarters of an hour, in the middle of an errand; asked again an hour later)
        let here = world.player.location.clone();
        let far = format!("far:{}:{}", visit.npc, world.clock.time / 100);
        if self.mem.given_up(&far) {
            return;
        }
        let near = world.here.npc(&visit.npc).and_then(|n| self.maps.grid(&mut *self.game.borrow_mut(), &here).ok().and_then(|grid| crate::nav::path_next_to(&grid, world.player.pos(), (n.x, n.y), &crate::nav::Avoid::none()))).is_some_and(|(path, _, _)| path.len() as i64 <= crate::tasks::social::PASSING * 3);
        if !near {
            self.mem.failed(&far, 1);
            return;
        }
        self.chatted.insert(visit.npc.clone());
        log_info!(LOG, "on the way: a word with {} (gift {:?})", visit.npc, visit.gift);
        let until = crate::world::time_of(crate::world::minutes_of(world.clock.time) + crate::tasks::social::PASSING_MINUTES);
        if let Some(then) = self.current.take() {
            self.current = Some(Box::new(crate::tasks::Interrupt { first: Some(Box::new(crate::tasks::social::Social::new(vec![visit], until))), then }));
        }
    }
}

/// How far off the way (in tiles, then in steps walked) something wild is picked up in passing.
const WAYSIDE: i64 = 7;

impl Bot {
    /// Something wild lying a few steps off the way (a leek, a mushroom, a shell): taken in passing, whatever the
    /// task. A bundle's spring leek lay beside the daily walk to the Mines while no forage round was ever worth its
    /// hour; and what is picked up is food, a gift or a first of its kind to ship.
    pub(super) fn forage_on_the_way(&mut self, world: &World) {
        let Some(task) = self.current.as_ref() else { return };
        if pressed(task.as_ref(), world.clock.time) {
            return;
        }
        let name = task.name();
        if task.fishes() || !world.free() || world.free_slots() <= 1 || world.here.farm || world.here.mine_level > 0 || world.clock.festival.is_some() || name.starts_with("forage") || name.starts_with("go to bed") {
            return;
        }
        let here = world.player.location.clone();
        let pos = world.player.pos();
        let key = |at: Pos| format!("wayside:{here}:{}:{}", at.0, at.1);
        let lying = crate::tasks::forage::wayside(world);
        let Some((at, what)) = lying.into_iter().filter(|(at, _)| distance(*at, pos) <= WAYSIDE && !self.mem.given_up(&key(*at))).min_by_key(|(at, _)| distance(*at, pos)) else { return };
        // (once each a day, and only what the ground walked really brings near: not a shell across the river)
        self.mem.failed(&key(at), 1);
        let Ok(grid) = self.maps.grid(&mut *self.game.borrow_mut(), &here) else { return };
        if crate::nav::path_next_to(&grid, pos, at, &crate::nav::Avoid::none()).is_none_or(|(path, _, _)| path.len() as i64 > WAYSIDE * 2) {
            return;
        }
        log_info!(LOG, "on the way: picking up the {what} at {here} {at:?}");
        if let Some(then) = self.current.take() {
            self.current = Some(Box::new(crate::tasks::Interrupt { first: Some(Box::new(crate::tasks::forage::Grab::new(&here, at))), then }));
        }
    }
}

/// When the activity blocks must end for the errands that wait: each wants three hours before its shop shuts (or its
/// own opening, if that is later). Of errands that are one thing tried at several hours (the day's six rounds of
/// deliveries), only the last counts: the first round's hour cut a morning in the Mines short at ten for a fish that
/// could as well be handed over in the evening.
pub(super) fn block_cap(later: &[Box<dyn Task>]) -> Option<i64> {
    let mut by_name: std::collections::HashMap<String, i64> = std::collections::HashMap::new();
    for task in later {
        if let Some(at) = task.deadline().map(|d| d - ERRAND_ROOM).max(task.not_before()) {
            let latest = by_name.entry(task.name()).or_insert(at);
            *latest = (*latest).max(at);
        }
    }
    by_name.into_values().min()
}

/// The farm's own round, by the names its errands begin with: done before anything else.
pub(super) const FARM_FIRST: [&str; 5] = ["chores", "read the mail", "tend the machines", "watch the Queen", "pack for"];

/// How long before its hour a morning shop's errand sets off (hhmm): the town's errands are walked to and waited for
/// at their doors before the day's long block begins. (Begun first, a trip down the Mines was cut at two for the
/// museum, an hour and a half's walk away, and walked back to after.)
const MORNING_EARLY: i64 = 200;

/// An errand this few steps off is done before a block for a quest off the board is begun.
pub(super) const AT_HAND: i64 = 40;

/// Slots left free when packing for the day's errands.
const PACK_ROOM: i64 = 3;
/// Where a walk from the farm is priced from: by the house.
const FARM_GATE: Pos = (64, 16);

/// Minutes before the errand in hand must be done within which nothing is stopped for on the way.
const NO_DETOURS: i64 = 120;

/// Is the errand in hand due soon? (No word with a passer-by and no shell picked up then: five chats on the way to
/// the museum, an hour before it shut, brought the farmer to its door as it did; Willy's counter went the same way.)
fn pressed(task: &dyn Task, now: i64) -> bool {
    task.deadline().is_some_and(|by| crate::world::minutes_of(by) - crate::world::minutes_of(now) < NO_DETOURS)
}

/// Minutes of work left at its place, after the walk there, under which work that ends at an hour is not gone to.
const WORTH_COMING: i64 = 60;

/// Minutes to spare at a shop's door, after the walk there, under which its errand is given up for the day.
const TOO_LATE: i64 = 10;

/// Is it too early to set off for this errand?
pub(super) fn too_early(task: &dyn Task, now: i64) -> bool {
    // (the journal's rounds of visits keep to their hour: before it people are behind their doors)
    task.not_before().is_some_and(|at| now < at - if at <= 900 && !task.for_quest() { MORNING_EARLY } else { ERRAND_EARLY })
}

