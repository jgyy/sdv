//! The wait for a door to open, put to use. An errand sets off early for a shop that is still shut (the town's
//! errands are walked before the day's long block), and the farmer then stood at the door until the hour: fifty
//! minutes outside Pierre's of a morning, seen. Here the time to spare is worked out before the errand starts (its
//! opening hour, less the walk there), and spent where the farmer is: on the farm's junk when at home, with the rod
//! when there is water by the way. The errand starts when what is left is the walk.

use super::*;
use crate::plan::activities::FISHING_PLACES;
use crate::tasks::fish::Fishing;
use crate::tasks::forage::Lumber;
use crate::world::{minutes_of, time_of};

/// A wait shorter than this (game minutes) is stood out at the door. (The user's rule: never more than ten game
/// minutes on one tile doing nothing.)
const GAP_WORTH: i64 = 10;
/// Minutes before its hour the farmer means to be at the door.
const ARRIVE_EARLY: i64 = 5;
/// Fishing fills a wait of this many minutes and more, and ends this long before the hour (the walk from the water).
const FISH_WORTH: i64 = 50;
/// Minutes before the hour at which a fishing filler ends (the walk from the water).
const FISH_WALK: i64 = 20;
/// A filler over in less than this (game minutes) found nothing to do: its kind is not tried again today.
const QUICK: i64 = 10;

impl Bot {
    /// Game minutes of walking home to the farm from each place a block of the day may be at.
    pub(super) fn home_walks(&mut self, world: &World) -> std::collections::HashMap<String, i64> {
        let mut out = std::collections::HashMap::new();
        for place in plan::BLOCK_PLACES.iter().filter(|p| **p != "Farm") {
            // (from the farm to the place: the same ground the other way, and one place to measure from)
            let way = self.maps.way(&mut *self.game.borrow_mut(), "Farm", (64, 16), &crate::nav::travel::Goal::location(place), world.clock.time, &|_| true).ok().flatten();
            if let Some(way) = way {
                out.insert(place.to_string(), crate::nav::travel::minutes(way.steps));
            }
        }
        out
    }

    /// Game minutes of walking from where the farmer stands to each place a block of the day may be at.
    pub(super) fn walks(&mut self, world: &World) -> std::collections::HashMap<String, i64> {
        let here = world.player.location.clone();
        let mut out = std::collections::HashMap::new();
        for place in plan::BLOCK_PLACES {
            if crate::plan::activities::region(&here) == place || here == place {
                continue;
            }
            let way = self.maps.way(&mut *self.game.borrow_mut(), &here, world.player.pos(), &crate::nav::travel::Goal::location(place), world.clock.time, &|_| true).ok().flatten();
            if let Some(way) = way {
                out.insert(place.to_string(), crate::nav::travel::minutes(way.steps));
            }
        }
        out
    }

    /// Something to do until it is time to set off for the errand that would start now, when its door opens only
    /// later and the walk there leaves time to spare.
    pub(super) fn fill_gap(&mut self, world: &World) -> Option<Box<dyn Task>> {
        let clock = world.clock.time;
        let now = minutes_of(clock);
        if let Some((kind, started)) = self.gap.take() {
            if now - started < QUICK {
                self.gap_tried.insert(kind);
            }
        }
        let next = self.queue.iter().find(|t| !pack::too_early(t.as_ref(), clock))?;
        let open = next.not_before().filter(|t| *t > clock)?;
        let here = world.player.location.clone();
        // (the way as it will be when the door is open: before, a shut shop has none)
        let way = match next.place() {
            Some(place) if place != here => Some(self.maps.way(&mut *self.game.borrow_mut(), &here, world.player.pos(), &crate::nav::travel::Goal::location(&place), open, &|_| true).ok().flatten()?),
            _ => None,
        };
        let walk = crate::nav::travel::minutes(way.as_ref().map_or(0, |w| w.steps));
        let spare = minutes_of(open) - now - walk - ARRIVE_EARLY;
        if spare < GAP_WORTH {
            return None;
        }
        let home = matches!(here.as_str(), "Farm" | "FarmHouse");
        // water on the way: where the farmer stands, or outside the door the errand goes in by
        let outside = way.as_ref().and_then(|w| w.links.last()).map(|l| l.from.clone());
        let outside_door = outside.clone();
        let water = std::iter::once(here.clone()).chain(outside).find(|l| FISHING_PLACES.contains(&l.as_str()) && !crate::data::calendar::festival_at(&world.clock, l));
        let rod = world.tool(Tool::FishingRod).is_some() && world.player.energy() > 0.3 && world.free_slots() >= 2;
        let (kind, task): (&'static str, Box<dyn Task>) = if home && self.daylog.cluttered() && !self.gap_tried.contains("clear") {
            ("clear", Box::new(Lumber::clean("Farm", time_of(now + spare), plan::CLEAN_MORNING_RESERVE)))
        } else if let Some(place) = water.filter(|_| rod && spare >= FISH_WORTH && !self.gap_tried.contains("fish")) {
            ("fish", Box::new(Fishing::new(&place, time_of(now + spare + ARRIVE_EARLY - FISH_WALK))))
        } else {
            // (anywhere else: what lies about outdoors where the farmer is, or outside the door the errand goes in by,
            // and its dig spots, rather than ten minutes and more stood at a shut door. Indoors there is nothing:
            // "forage in SeedShop" was over at once, and the Saloon's door was stood at for twenty minutes)
            let place = std::iter::once(here.clone())
                .filter(|_| world.here.outdoors)
                .chain(outside_door)
                .find(|l| !crate::data::calendar::festival_at(&world.clock, l))
                .filter(|_| !self.gap_tried.contains("forage") && world.free_slots() >= 1)?;
            ("forage", Box::new(crate::tasks::forage::Forage::new(vec![place], time_of(now + spare))))
        };
        log_info!(LOG, "\"{}\" opens at {open}: {spare} minutes to spare, for \"{}\"", next.name(), task.name());
        self.gap = Some((kind, now));
        Some(task)
    }
}
