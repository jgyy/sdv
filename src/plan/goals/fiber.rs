//! Fiber for the statue of blessings (a thousand of it, with as much sap and stone): the last thing known and never
//! crafted for most of two years, because the farm's weeds are cut as they come and a day's work leaves a few dozen.
//! Three ways to it: the weeds of the woods cut on purpose, the green rain's weeds when it falls, and Linus's fiber
//! seeds, made of every packet of mixed seeds the weeds give up and sown with the crops.

use crate::data::perfection::Progress;
use crate::data::GameData;
use crate::plan::keep::Keep;
use crate::tasks::forage::Lumber;
use crate::tasks::quest::Between;
use crate::tasks::{Sequence, Task};
use crate::world::{Weather, World};

/// The craft that wants the fiber, the Statue of Blessings.
const STATUE: &str = "Statue Of Blessings";
/// Item id of fiber.
const FIBER: &str = "771";
/// Item id of fiber seeds.
const FIBER_SEEDS: &str = "885";
/// Item id of mixed seeds.
const MIXED: &str = "770";
/// Fiber gathered for until this much is had (the statue's, and the totems' beside it).
const WANTED: i64 = 1_050;
/// What a fiber seed in the ground or in hand is counted as.
const A_SEED: i64 = 5;
/// The weeds are cut between these hours.
const FROM: i64 = 1300;
/// Hour (hhmm) the weeds stop being cut for fiber.
const UNTIL: i64 = 1800;

/// Is the statue still to be made, and its fiber short?
pub fn short(all: &World, progress: &Progress) -> bool {
    progress.crafting.is_missing(STATUE) && progress.known_crafting.iter().any(|r| r == STATUE) && all.count(FIBER) + A_SEED * all.count(FIBER_SEEDS) < WANTED
}

/// Are mixed seeds kept out of the ground, for the fiber seeds they make?
pub fn saves_mixed(progress: &Progress) -> bool {
    progress.crafting.is_missing(STATUE) && progress.known_crafting.iter().any(|r| r == "Fiber Seeds")
}

/// The errands that gather fiber for the statue, while it is short.
pub fn errands(w: &World, all: &World, data: &GameData, progress: &Progress, keep: &Keep) -> Vec<Box<dyn Task>> {
    let mut out: Vec<Box<dyn Task>> = Vec::new();
    if !short(all, progress) {
        return out;
    }
    // fiber seeds of what mixed seeds there are (one packet, five of sap and a lump of clay make four)
    if saves_mixed(progress) {
        if let Some(r) = data.recipes.get("Fiber Seeds", false) {
            let n = r.ingredients.iter().map(|(id, each)| all.count(id) / (*each).max(1)).min().unwrap_or(0).min(20);
            if n > 0 && all.count(MIXED) > 0 {
                let needs = r.ingredients.iter().map(|(id, each)| (id.clone(), each * n)).collect();
                out.push(crate::plan::milestones::fetching(needs, Box::new(crate::tasks::craft::Craft::new("Fiber Seeds", false, n))));
            }
        }
    }
    // the weeds of the woods and the town, an afternoon of the scythe: every day the green rain falls or has just
    // fallen (they stand thick everywhere then), and on the town's days otherwise
    let green = w.clock.weather == Weather::GreenRain;
    if (green || crate::plan::town_day(&w.clock)) && w.clock.time < UNTIL - 200 && w.weapon().is_some() {
        let cut = Lumber::fiber("Forest", UNTIL, 0.25);
        out.push(Box::new(Between {
            from: if green { 900 } else { FROM },
            to: UNTIL,
            task: Box::new(Sequence { label: "cut the woods' weeds for fiber".to_string(), tasks: vec![Box::new(crate::tasks::upkeep::Tidy::with_room(keep.clone(), 6)), Box::new(cut)] }),
        }));
    }
    out
}
