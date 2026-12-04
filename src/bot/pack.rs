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
        if self.daylog.evening || !matches!(world.player.location.as_str(), "Farm" | "FarmHouse") || crate::plan::money::on(&self.progress) {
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
        if self.look_in_chest().is_err() {
            return None;
        }
        // and the gifts of the day's visits: carried from the morning on, whoever is met on an errand's way is handed
        // theirs (a word on the way gave a gift only when one happened to be carried, which was never)
        let gifts = self.gifts_to_pack(world);
        let with_gifts = !gifts.is_empty();
        needs.extend(gifts.into_iter().filter(|(id, _)| !needs.iter().any(|(n, _)| n == id)).collect::<Vec<_>>());
        if needs.is_empty() {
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
        if with_gifts {
            self.mem.failed(GIFTS_PACKED, 1);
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
        let mut away: Vec<usize> = Vec::new();
        let mut stops: Vec<Stop> = Vec::new();
        let mut best_steps = crate::nav::travel::NO_WAY;
        let animals_wait = self.queue.iter().any(|t| t.name() == "tend the animals");
        // (nor before the morning's chores, while the farmer is at home for them: with the island on odd days and the
        // desert on even ones, the trip left straight from the barn every morning, the chores were "too late" by the
        // time it was back, the empty tiles were never counted, no seed was bought, and two thousand tiles lay bare
        // all fall)
        let at_farm = matches!(here.as_str(), "Farm" | "FarmHouse") || here.starts_with("Coop") || here.starts_with("Barn");
        let animals_only = animals_wait;
        let animals_wait = animals_wait || (at_farm && now < CHORES_HOLD && self.queue.iter().any(|t| t.name() == "chores on the Farm"))
            // (and the seeds for the tiles the chores counted: Pierre's is on the way to the bus and the boat, and
            // by the time a trip is back he has left his counter)
            || (now < CHORES_HOLD && self.queue.iter().any(|t| t.name() == "buy seeds"));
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
            // (where the errand leaves the farmer: its spot, or the way in to its place)
            let mut stands = spot;
            let steps = match task.place() {
                Some(place) if place != here || spot.is_some() => {
                    let goal = match spot {
                        Some(tile) => crate::nav::travel::Goal::tile(&place, tile, true),
                        None => crate::nav::travel::Goal::location(&place),
                    };
                    let way = self.maps.way(&mut *self.game.borrow_mut(), &here, pos, &goal, at, &|_| true).ok().flatten();
                    stands = stands.or_else(|| way.as_ref().and_then(|w| w.links.last().map(|l| l.arrival())));
                    way.map_or(crate::nav::travel::NO_WAY, |w| w.steps)
                }
                _ => 0,
            };
            // (an errand whose things are still in the chest at home goes by the farm: priced by that walk, not by
            // the straight one. "Fill bundles", 157 steps from the beach, was two hours by way of the chest)
            let home = matches!(here.as_str(), "Farm" | "FarmHouse");
            let short = !home && task.place().is_some_and(|p| !matches!(p.as_str(), "Farm" | "FarmHouse")) && task.wants().iter().any(|(id, n)| world.count(id) < *n);
            let steps = if short && steps < crate::nav::travel::NO_WAY {
                let leg = |maps: &mut Maps, game: &mut dyn Game, from: &str, from_pos: Pos, to: &str| {
                    maps.way(game, from, from_pos, &crate::nav::travel::Goal::location(to), at, &|_| true).ok().flatten().map(|w| w.steps)
                };
                let there = leg(&mut self.maps, &mut *self.game.borrow_mut(), &here, pos, "Farm");
                let back = task.place().and_then(|p| leg(&mut self.maps, &mut *self.game.borrow_mut(), "Farm", FARM_GATE, &p));
                there.zip(back).map_or(steps, |(a, b)| (a + b).max(steps))
            } else {
                steps
            };
            // (a shop that shuts within two hours of the walk there comes first; one with no way there never does)
            let walk = crate::nav::travel::minutes(steps);
            // a counter is walked to only while its keeper will be behind it, by the villager's own schedule for
            // the day (Willy at the clinic, Robin at her aerobics, Marnie in town: the shop's hours say nothing of
            // it, and the walk to Willy's on the ninth of spring found nobody there)
            let mut by = task.deadline();
            if let Some(spans) = keeper_spans(&mut self.maps, &mut *self.game.borrow_mut(), task.as_ref()).filter(|_| steps < crate::nav::travel::NO_WAY) {
                let arrives = crate::world::minutes_of(now) + walk;
                match spans.iter().find(|(_, to)| crate::world::minutes_of(*to) - TOO_LATE > arrives) {
                    None => {
                        away.push(i);
                        continue;
                    }
                    // (not there yet: set off for when the keeper comes in, not before)
                    Some((from, _)) if crate::world::minutes_of(*from) > arrives + KEEPER_EARLY => continue,
                    Some((_, to)) => by = Some(by.map_or(*to, |b| b.min(*to))),
                }
            }
            let urgent = steps < crate::nav::travel::NO_WAY && task.start_by().is_some_and(|d| crate::world::minutes_of(d) - crate::world::minutes_of(now) - walk < URGENT_MINUTES);
            // (the farm's chores come before all, then the journal's errands, then the rest by the walk)
            // (the seeds too: a day's planting lost is a day's growth lost, and a round of quest visits can take all day)
            // (and the machines beside the house: left for after a quest's walk to town, they cost a walk back)
            let farm = |n: String| FARM_FIRST.iter().any(|f| n.starts_with(f));
            // (and whatever else is done right here on the farm: crafting from the chest before a walk to town and back)
            // (and whatever is done in the house while the farmer is on the farm, or the other way: the gift box in
            // the farmhouse, twenty steps from the chest, was left for a quest's walk to town and never opened)
            let at_home = |p: &str| matches!(p, "Farm" | "FarmHouse");
            // (in a coop or a barn the farmer is at home too: the animals' round, made first now, ends inside one, and
            // from there the chores were no longer "the farm's own round": a morning's foraging went ahead of them)
            let on_farm = at_home(&here) || here.starts_with("Coop") || here.starts_with("Barn");
            let home = on_farm && (steps == 0 || task.place().is_some_and(|p| at_home(&p)));
            // (not the journal's rounds: a round of deliveries has no place of its own, and counted as "done right
            // here" it left for Robin's ahead of the machines and the coop, which were walked back for)
            // (the farm's own round only while the farmer is there: named first from anywhere, the television pulled
            // the farmer home from Clint's at two and out again to the beach)
            let round = farm(task.name()) && on_farm;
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

            // (the day's great errand, once the animals have been seen to)
            // (the island's day waits for the animals alone: its chores are the evening's, or the volcano, the day's
            // whole point, is climbed for four hours of an afternoon. Not in a season's first days: the sowing is first)
            let foremost = task.foremost() && !(if task.name() == "a day on the island" && world.clock.day > crate::plan::farming::SOWING_DAYS { animals_only } else { animals_wait });
            // (and only once setting off now brings the farmer to its door about as it opens: before that the farm's
            // round and the errands near at hand go first. Foremost from half past six, the day on the island waited
            // at the beach for Willy's nine o'clock door every island morning)
            let foremost = foremost && wait <= FOREMOST_LEAD;
            let shuts = (urgent && task.start_by() == task.deadline()) || foremost;
            // (a shop that will have shut by the time the walk there is done is not walked to: from Robin's at ten to
            // four, Willy's counter an hour and ten minutes off was set out for, and reached as it shut at five)
            // (nor is work that only lasts until its hour walked to for the little of it left: the morning's clearing,
            // an hour from its end and half an hour's walk away)
            let work = task.deadline().is_some() && task.start_by().is_none() && steps > 0 && steps < crate::nav::travel::NO_WAY;
            // (the day's great errand is never "too late" by this reckoning: it waits at its door for the hour, and
            // ranks as the shop with the least time to spare)
            let spare = if foremost { spare.clamp(TOO_LATE, TOO_LATE + 1) } else { spare };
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
            let class = if shuts {
                0
            } else if first {
                1
            } else if urgent {
                2
            } else if quest {
                3
            } else {
                4
            };
            stops.push(Stop { i, class, steps, place: task.place(), spot, stands, quest, by, name: task.name() });
            if best.is_none_or(|(b, _)| key < b) {
                best = Some((key, i));
                best_steps = steps;
            }
        }
        if costs.len() > 1 {
            log_info!(LOG, "errands from {here}: {}", costs.join(", "));
        }
        // (of several errands out and about, the one a whole round of them begins with: not simply the nearest)
        if let Some(i) = best.and_then(|(_, b)| self.tour_first(world, &stops, b)) {
            best = best.map(|(key, _)| (key, i));
            best_steps = stops.iter().find(|s| s.i == i).map_or(best_steps, |s| s.steps);
        }
        self.front_steps = best_steps;
        late.extend(away.iter().copied());
        late.sort_unstable();
        for i in late.iter().rev() {
            if let Some(task) = self.queue.remove(*i) {
                if away.contains(i) {
                    log_info!(LOG, "nobody at the counter for \"{}\" [{} {here}]: its keeper is elsewhere for the rest of the day (by their schedule): not walked to", task.name(), world.clock.time);
                } else {
                    log_info!(LOG, "too late for \"{}\" [{} {here}]: its hour is up before the walk there would be worth it", task.name(), world.clock.time);
                }
            }
        }
        best.map(|(_, i)| i - late.iter().filter(|l| **l < i).count())
    }
}

/// Who must be behind the counter for an errand at a shop: (the shop's location, its keeper, where the keeper
/// stands at the counter). Pierre and Gus live in their shops: a stop in a back room is not one at the counter.
const KEEPERS: [(&str, &str, Pos); 6] = [
    ("SeedShop", "Pierre", (4, 17)),
    ("FishShop", "Willy", (5, 4)),
    ("Blacksmith", "Clint", (3, 13)),
    ("AnimalShop", "Marnie", (12, 14)),
    ("ScienceHouse", "Robin", (8, 18)),
    ("Saloon", "Gus", (12, 18)),
];
/// Tiles from that spot a stop still counts as at the counter.
const AT_COUNTER: i64 = 4;
/// Minutes a keeper takes to reach the counter from elsewhere, and how long before that an errand sets off for it.
const KEEPER_WALK: i64 = 30;
/// (Ten: thirty let the farmer stand at the Saloon's counter from ten past twelve until Gus came in at half past;
/// the user's rule is never more than ten minutes on one tile with nothing done.)
const KEEPER_EARLY: i64 = 10;

/// The spans (hhmm) a villager spends in `place` today, by the stops of their schedule: from a stop there (a while
/// after it, when they come from elsewhere) until the next stop somewhere else.
pub(super) fn spans_in(stops: &[(i64, String)], place: &str) -> Vec<(i64, i64)> {
    let mut spans: Vec<(i64, i64)> = Vec::new();
    for (n, (time, at)) in stops.iter().enumerate() {
        if at != place {
            continue;
        }
        let came = n > 0 && stops[n - 1].1 != place;
        let from = if came { crate::world::time_of(crate::world::minutes_of(*time) + KEEPER_WALK) } else { *time };
        let to = stops[n + 1..].iter().find(|(_, next)| next != place).map_or(2600, |(t, _)| *t);
        match spans.last_mut() {
            Some(last) if last.1 >= *time => last.1 = to,
            _ => spans.push((from, to)),
        }
    }
    spans
}

/// When the keeper of the errand's shop is in it today (`None`: no keeper to wait for, or no schedule known).
fn keeper_spans(maps: &mut Maps, game: &mut dyn Game, task: &dyn Task) -> Option<Vec<(i64, i64)>> {
    {
        let place = task.place()?;
        let (_, keeper, counter) = KEEPERS.iter().find(|(p, ..)| *p == place)?;
        // (the backpack is taken off Pierre's shelf without him)
        // (nor does an order's drop box in a shop need its keeper)
        if task.name().contains("backpack") || task.name().starts_with("fill the drop box") {
            return None;
        }
        let all = maps.npcs(game, 300.0).ok()?;
        let me = all.get(keeper)?;
        // (a stop in the shop but away from its counter reads as a stop elsewhere)
        let near = |at: &Pos| (at.0 - counter.0).abs().max((at.1 - counter.1).abs()) <= AT_COUNTER;
        let stops: Vec<(i64, String)> = me.schedule.iter().map(|(time, at_place, at)| (*time, if *at_place == place && !near(at) { format!("{place} (back)") } else { at_place.clone() })).collect();
        (!stops.is_empty()).then(|| spans_in(&stops, &place))
    }
}

/// An errand that could be set off for now, as the choice among them sees it.
struct Stop {
    /// its place in the queue
    i: usize,
    /// 0: its shop is about to shut; 1: done at home; 2: due; 3: the journal's; 4: the rest
    class: u8,
    /// the walk to it from here
    steps: i64,
    /// the location it is done in
    place: Option<String>,
    /// the tile it is done at, when it has one
    spot: Option<Pos>,
    /// where it leaves the farmer standing, in its place
    stands: Option<Pos>,
    /// whether it is for a quest
    quest: bool,
    /// the hhmm time it has to be done by, if it has one
    by: Option<i64>,
    /// the name of its task
    name: String,
}

/// Errands a round is worked out for at most (every order of them is weighed), and the fewest worth it.
const TOUR_MOST: usize = 8;
/// Fewest errands a round is worked out for.
const TOUR_LEAST: usize = 3;
/// Minutes an errand is taken to last when a round is timed; what an errand reached after its hour counts as, in steps.
const AT_ERRAND: i64 = 15;
/// Steps an errand that cannot be reached, or is reached too late, counts as.
const LOST: i64 = 5000;

/// Every order of the stops still to make, weighed: the steps walked (and half the walk home after the last), an
/// errand reached after its hour counted as lost, the journal's errands the sooner the better. `best`: the least
/// weight found and the stop its order begins with.
#[allow(clippy::too_many_arguments)]
fn weigh(tour: &[&Stop], leg: &[Vec<i64>], now: i64, at: Option<usize>, used: &mut [bool], made: i64, steps: i64, cost: i64, first: Option<usize>, best: &mut (i64, Option<usize>)) {
    if cost >= best.0 {
        return;
    }
    let n = tour.len();
    if made as usize == n {
        let total = cost + at.map_or(0, |a| leg[a][n].min(LOST) / 2);
        if total < best.0 {
            *best = (total, first);
        }
        return;
    }
    for b in 0..n {
        if used[b] {
            continue;
        }
        let walk = at.map_or(tour[b].steps, |a| leg[a][b]).min(LOST);
        let so_far = steps + walk;
        let arrives = now + crate::nav::travel::minutes(so_far) + AT_ERRAND * made;
        let mut weight = cost + walk;
        if tour[b].by.is_some_and(|by| arrives > crate::world::minutes_of(by) - TOO_LATE) {
            weight += LOST;
        }
        if tour[b].quest {
            weight += so_far / 2;
        }
        used[b] = true;
        weigh(tour, leg, now, Some(b), used, made + 1, so_far, weight, first.or(Some(b)), best);
        used[b] = false;
    }
}

impl Bot {
    /// The errand a round of the errands out and about begins with, when that is another than `chosen` (the nearest):
    /// the walks between every two of them are priced, and every order weighed. Only among errands with nothing
    /// pressing about them: a shop about to shut, the work at home and what is due keep their turn.
    fn tour_first(&mut self, world: &World, stops: &[Stop], chosen: usize) -> Option<usize> {
        let nearest = stops.iter().find(|s| s.i == chosen)?;
        if nearest.class < 3 || nearest.steps == 0 {
            return None;
        }
        let tour: Vec<&Stop> = stops.iter().filter(|s| s.class >= 3 && s.steps > 0 && s.steps < crate::nav::travel::NO_WAY && s.place.is_some() && s.stands.is_some()).collect();
        let n = tour.len();
        if !(TOUR_LEAST..=TOUR_MOST).contains(&n) {
            return None;
        }
        let mut leg = vec![vec![crate::nav::travel::NO_WAY; n + 1]; n];
        for a in 0..n {
            let (from, at) = (tour[a].place.clone()?, tour[a].stands?);
            for b in (0..=n).filter(|b| *b != a) {
                let goal = match tour.get(b) {
                    None => crate::nav::travel::Goal::location("Farm"),
                    Some(to) => match to.spot {
                        Some(tile) => crate::nav::travel::Goal::tile(to.place.as_deref()?, tile, true),
                        None => crate::nav::travel::Goal::location(to.place.as_deref()?),
                    },
                };
                leg[a][b] = self.maps.way(&mut *self.game.borrow_mut(), &from, at, &goal, world.clock.time, &|_| true).ok().flatten().map_or(crate::nav::travel::NO_WAY, |w| w.steps);
            }
        }
        let mut best = (i64::MAX, None);
        weigh(&tour, &leg, crate::world::minutes_of(world.clock.time), None, &mut vec![false; n], 0, 0, 0, None, &mut best);
        let first = tour[best.1?];
        if first.i == chosen {
            return None;
        }
        log_info!(LOG, "a round of {n} errands begins with \"{}\" ({} steps off) rather than the nearest, \"{}\" ({})", first.name, first.steps, nearest.name, nearest.steps);
        Some(first.i)
    }
}

impl Bot {
    /// About to leave the farm for an errand elsewhere with the pack all but full: room for the day is made first,
    /// while the chests and the bin are at hand. (Marnie's hay, one stack of it, was refused to a full pack three
    /// mornings in a fortnight; Clint's geodes and ore likewise. Once an hour at most: a pack that cannot be emptied
    /// is not tried for ever.)
    pub(super) fn room_to_leave(&mut self, world: &World) -> Option<Box<dyn Task>> {
        let home = |p: &str| matches!(p, "Farm" | "FarmHouse");
        if !home(&world.player.location) || world.free_slots() >= crate::plan::DAY_ROOM {
            return None;
        }
        let away = self.queue.front()?.place().is_some_and(|p| !home(&p));
        let key = format!("room:{}", world.clock.time / 100);
        if !away || self.mem.given_up(&key) {
            return None;
        }
        self.mem.failed(&key, 1);
        let mut keep = crate::plan::keep::Keep::build(world, self.data.as_ref()?, &self.progress, self.storage.is_some());
        keep.discount(self.storage.as_ref());
        Some(Box::new(crate::tasks::upkeep::Tidy::with_room(keep, crate::plan::DAY_ROOM)))
    }
}

/// Game minutes between one word on the way and the next begun.
const CHAT_GAP: i64 = 10;

/// Noted once the day's gifts have been packed.
const GIFTS_PACKED: &str = "gifts packed";

impl Bot {
    /// The gifts the day's round of visits would be made with, as the chest and the pack stand: (bare id, how many),
    /// the kinds a round's fetch would take.
    fn gifts_to_pack(&self, world: &World) -> Vec<(String, i64)> {
        let (Some(data), Some(storage)) = (self.data.as_ref(), self.storage.as_ref()) else { return Vec::new() };
        if self.mem.given_up(GIFTS_PACKED) || world.clock.festival.is_some() {
            return Vec::new();
        }
        let all = world.with_stored(Some(storage));
        let keep = crate::plan::keep::Keep::build(&all, data, &self.progress, true);
        let mut out: Vec<(String, i64)> = Vec::new();
        for (visit, _) in crate::plan::activities::plan_visits(&all, data, &self.progress, &keep, crate::plan::activities::ROUND) {
            let Some(gift) = visit.gift else { continue };
            match out.iter_mut().find(|(id, _)| *id == gift) {
                Some((_, n)) => *n += 1,
                None => out.push((gift, 1)),
            }
        }
        out.truncate(crate::plan::GIFT_SLOTS);
        out
    }
}

impl Bot {
    /// A villager close by who still wants today's talk: a word with them before the task goes on.
    pub(super) fn chat_on_the_way(&mut self, world: &World) {
        let Some(task) = self.current.as_ref() else { return };
        if pressed(task.as_ref(), world.clock.time) || crate::plan::money::on(&self.progress) {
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
        let near = world
            .here
            .npc(&visit.npc)
            .and_then(|n| self.maps.grid(&mut *self.game.borrow_mut(), &here).ok().and_then(|grid| crate::nav::path_next_to(&grid, world.player.pos(), (n.x, n.y), &crate::nav::Avoid::none())))
            .is_some_and(|(path, _, _)| path.len() as i64 <= crate::tasks::social::PASSING * 3);
        if !near {
            self.mem.failed(&far, 1);
            return;
        }
        // (one at a time: in a full Saloon seven were stopped for within a second, each on top of the last, and the
        // first four, the one courted among them with her gift, timed out underneath unspoken to, struck off for the day)
        let turn = format!("chat:{}", crate::world::minutes_of(world.clock.time) / CHAT_GAP);
        if self.mem.given_up(&turn) {
            return;
        }
        self.mem.failed(&turn, 1);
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
        if pressed(task.as_ref(), world.clock.time) || crate::plan::money::on(&self.progress) {
            return;
        }
        let name = task.name();
        if task.fishes()
            || !world.free()
            || world.free_slots() <= 1
            || world.here.farm
            || world.player.location == "Greenhouse"
            || world.here.mine_level > 0
            || world.clock.festival.is_some()
            || name.starts_with("forage")
            || name.starts_with("go to bed")
        {
            return;
        }
        let here = world.player.location.clone();
        let pos = world.player.pos();
        let key = |at: Pos| format!("wayside:{here}:{}:{}", at.0, at.1);
        let lying = crate::tasks::forage::wayside(world);
        // (not, indoors, what a quest waits for: Lewis's lost shorts lie in Marnie's bedroom, shut to the farmer below
        // two hearts, and the walk "on the way" to them went into her door until the day's call on her was dropped)
        let mut quest: Vec<String> = self.progress.quests.kept().into_iter().map(|(id, _)| id).collect();
        quest.extend(self.progress.quests.open().filter(|q| q.ask == crate::data::quests::Ask::Lost).filter_map(|q| q.item.clone()));
        let lost = |at: &Pos| !world.here.outdoors && world.here.objects.iter().any(|o| (o.x, o.y) == *at && quest.iter().any(|q| q == crate::world::item::bare(&o.id)));
        let Some((at, what)) = lying.into_iter().filter(|(at, _)| distance(*at, pos) <= WAYSIDE && !self.mem.given_up(&key(*at)) && !lost(at)).min_by_key(|(at, _)| distance(*at, pos)) else { return };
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
/// Until then the day's great errand waits for the morning's chores.
const CHORES_HOLD: i64 = 1000;
/// Minutes of waiting at its door within which the day's great errand is set off for before anything else.
const FOREMOST_LEAD: i64 = 15;
/// (And the greenhouse's fruit: left to its turn among the day's errands it was never reached on an island day.)
pub(super) const FARM_FIRST: [&str; 9] =
    ["chores", "read the mail", "tend the machines", "watch the Queen", "pack for", "tend the animals", "pick the fruit", "look after the family", "put on the best"];

/// How long before its hour a morning shop's errand sets off (hhmm): the town's errands are walked to and waited for
/// at their doors before the day's long block begins. (Begun first, a trip down the Mines was cut at two for the
/// museum, an hour and a half's walk away, and walked back to after.)
const MORNING_EARLY: i64 = 200;

/// An errand this few steps off is done before a block for a quest off the board is begun.
pub(super) const AT_HAND: i64 = 40;

/// Slots left free when packing for the day's errands.
/// (Twelve, not three: what is packed in the morning stays in the pack until evening, and with three slots left
/// the animals' round, made next, found no room for the eggs, the milk and the wool of forty-six animals in their
/// several qualities. They were left lying, day after day, and a winter earned nothing.)
const PACK_ROOM: i64 = 12;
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

#[cfg(test)]
mod tests {
    use super::*;

    fn stop(i: usize, steps: i64, by: Option<i64>, quest: bool) -> Stop {
        Stop { i, class: 4, steps, place: Some(format!("P{i}")), spot: None, stands: Some((0, 0)), quest, by, name: format!("errand {i}") }
    }

    /// Stops on a line through the start (home is the start): the walks between them.
    fn legs(at: &[i64]) -> Vec<Vec<i64>> {
        at.iter().map(|a| at.iter().map(|b| (a - b).abs()).chain(std::iter::once(a.abs())).collect()).collect()
    }

    fn first(stops: &[Stop], at: &[i64], now: i64) -> Option<usize> {
        let tour: Vec<&Stop> = stops.iter().collect();
        let mut best = (i64::MAX, None);
        weigh(&tour, &legs(at), now, None, &mut vec![false; stops.len()], 0, 0, 0, None, &mut best);
        best.1
    }

    #[test]
    fn a_keeper_is_in_by_their_schedule() {
        let day = |stops: &[(i64, &str)]| stops.iter().map(|(t, p)| (*t, p.to_string())).collect::<Vec<_>>();
        // Willy on an ordinary day: the pier, the shop from nine, the Saloon at five
        assert_eq!(spans_in(&day(&[(610, "Beach"), (850, "FishShop"), (1700, "Saloon"), (2320, "FishShop")]), "FishShop"), vec![(920, 1700), (2350, 2600)]);
        // and on the day of his visit to the clinic: in only from the afternoon
        assert_eq!(spans_in(&day(&[(610, "Beach"), (1030, "Hospital"), (1400, "FishShop"), (1700, "Saloon")]), "FishShop"), vec![(1430, 1700)]);
        // Pierre lives in his shop; a day out is no span at all
        assert_eq!(spans_in(&day(&[(700, "SeedShop"), (830, "SeedShop"), (1700, "Saloon")]), "SeedShop"), vec![(700, 1700)]);
        assert!(spans_in(&day(&[(800, "Town"), (1700, "Saloon")]), "AnimalShop").is_empty());
    }

    #[test]
    fn a_round_does_not_begin_with_the_nearest_when_that_means_walking_back() {
        // ten steps east, a hundred east, fifteen west: west first, then east and on east (not east, back west, east again)
        let at = [10, 100, -15];
        let plain = [stop(0, 10, None, false), stop(1, 100, None, false), stop(2, 15, None, false)];
        assert_eq!(first(&plain, &at, crate::world::minutes_of(1000)), Some(2));
        // the far shop shuts in an hour: no round by way of the west reaches it in time
        let shuts = [stop(0, 10, None, false), stop(1, 100, Some(1300), false), stop(2, 15, None, false)];
        assert_ne!(first(&shuts, &at, crate::world::minutes_of(1200)), Some(2));
        // the journal's errand is not left for last for the sake of a few steps
        let at = [20, -25, -60];
        let quest = [stop(0, 20, None, true), stop(1, 25, None, false), stop(2, 60, None, false)];
        assert_eq!(first(&quest, &at, crate::world::minutes_of(1000)), Some(0));
    }
}
