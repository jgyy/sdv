//! Fiber for the statue of blessings (a thousand of it, with as much sap and stone): the last thing known and never
//! crafted for most of two years, because the farm's weeds are cut as they come and a day's work leaves a few dozen.
//! Three ways to it: the weeds of the woods cut on purpose, the green rain's weeds when it falls, and Linus's fiber
//! seeds, made of every packet of mixed seeds the weeds give up and sown with the crops. And its moss (333): scraped
//! off the old trees of the woods with the scythe, from spring to fall (the winter takes it off them).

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
/// Item id of moss.
const MOSS: &str = "Moss";
/// Moss the statue takes.
const MOSS_WANTED: i64 = 333;
/// Where moss is scraped off the trees, in order: the places with the most old wild trees.
const MOSS_WOODS: [&str; 5] = ["Forest", "Mountain", "Backwoods", "BusStop", "Town"];

/// Is the statue still to be made, and its fiber short?
pub fn short(all: &World, progress: &Progress) -> bool {
    progress.crafting.is_missing(STATUE) && progress.known_crafting.iter().any(|r| r == STATUE) && all.count(FIBER) + A_SEED * all.count(FIBER_SEEDS) < WANTED
}

/// Are mixed seeds kept out of the ground, for the fiber seeds they make?
pub fn saves_mixed(progress: &Progress) -> bool {
    progress.crafting.is_missing(STATUE) && progress.known_crafting.iter().any(|r| r == "Fiber Seeds")
}

/// Item id of sap.
const SAP: &str = "92";
/// Sap the statue takes.
const SAP_WANTED: i64 = 999;

/// Is the statue still to be made, and its sap short?
pub fn sap_short(all: &World, progress: &Progress) -> bool {
    progress.crafting.is_missing(STATUE) && progress.known_crafting.iter().any(|r| r == STATUE) && all.count(SAP) < SAP_WANTED
}

/// The sap row's errands while the statue's sap is short: its mahoganies planted and fed until each is (as
/// remembered), and a tapper set on each one grown, until each bears one (the machines' round takes the sap, five to
/// ten a day a tree). Planned from what is remembered: the farm's trees are in view only from the farm itself, and a
/// plan made from the house set one tapper in a week.
pub fn sap_errands(w: &World, all: &World, data: &GameData, progress: &Progress, keep: &Keep, mem: &mut crate::tasks::Memory) -> Vec<Box<dyn Task>> {
    use crate::tasks::tapper::{sap_row, PlantSapRow, SetTapper, MAHOGANY_SEED, SAP_FED, TAPPER, TREE_FEED};
    let mut out: Vec<Box<dyn Task>> = Vec::new();
    let row = sap_row(mem);
    if !sap_short(all, progress) || row.is_empty() || w.clock.season == crate::world::Season::Winter || w.clock.time >= 1800 {
        return out;
    }
    let fed = crate::tasks::plot::from_json(mem.recall(SAP_FED));
    let tapped = crate::tasks::tapper::sap_tapped(w, mem);
    // planted and fed, each tile (a seed at hand)
    if row.iter().any(|p| !fed.contains(p)) && all.count(MAHOGANY_SEED) > 0 {
        let mut tasks: Vec<Box<dyn Task>> = vec![Box::new(crate::tasks::upkeep::Tidy::with_room(keep.clone(), 3))];
        // (tree feed made first, when none is by: five fiber and five stone each)
        if all.count(TREE_FEED) == 0 && progress.known_crafting.iter().any(|r| r == "Tree Fertilizer") && all.count(FIBER) >= 15 && all.count("390") >= 15 {
            tasks.push(crate::plan::milestones::fetching(vec![(FIBER.to_string(), 15), ("390".to_string(), 15)], Box::new(crate::tasks::craft::Craft::new("Tree Fertilizer", false, 3))));
        }
        let n = crate::tasks::tapper::SAP_TREES as i64;
        let needs: Vec<(String, i64)> = [(MAHOGANY_SEED, n), (TREE_FEED, n)].iter().map(|(id, k)| (crate::world::item::bare(id).to_string(), all.count(id).min(*k))).filter(|(_, k)| *k > 0).collect();
        tasks.push(Box::new(crate::tasks::upkeep::Fetch::optional(needs)));
        tasks.push(Box::new(PlantSapRow::default()));
        out.push(Box::new(Sequence { label: "plant the sap row's mahoganies".to_string(), tasks }));
    }
    // a tapper on each planted one with none (the task finds those grown; made when none is by: forty wood and two
    // copper bars)
    if fed.iter().any(|p| !tapped.contains(p)) {
        let mut tasks: Vec<Box<dyn Task>> = vec![Box::new(crate::tasks::upkeep::Tidy::with_room(keep.clone(), 2))];
        if all.count(TAPPER) > 0 {
            tasks.push(Box::new(crate::tasks::upkeep::Fetch::optional(vec![(crate::world::item::bare(TAPPER).to_string(), 1)])));
        } else if let Some(r) = data.recipes.get("Tapper", false).filter(|r| r.ingredients.iter().all(|(id, k)| all.count(id) >= *k)) {
            tasks.push(crate::plan::milestones::fetching(r.ingredients.clone(), Box::new(crate::tasks::craft::Craft::new("Tapper", false, 1))));
        } else {
            return out;
        }
        tasks.push(Box::new(SetTapper::sap()));
        out.push(Box::new(Sequence { label: "set a tapper on the sap row".to_string(), tasks }));
    }
    out
}

/// Is the statue still to be made, and its moss short (beside what the raccoons' requests ask for)?
pub fn moss_short(all: &World, progress: &Progress) -> bool {
    let racc = crate::tasks::home::raccoon::reserved(&progress.extra, MOSS, 2);
    progress.crafting.is_missing(STATUE) && progress.known_crafting.iter().any(|r| r == STATUE) && all.count(MOSS) < MOSS_WANTED + racc
}

/// The errands that gather fiber and moss for the statue, while either is short.
pub fn errands(w: &World, all: &World, data: &GameData, progress: &Progress, keep: &Keep) -> Vec<Box<dyn Task>> {
    let mut out: Vec<Box<dyn Task>> = Vec::new();
    // the moss: an afternoon's round of the woods' old trees with the scythe, every day but in winter (none grows then)
    if moss_short(all, progress) && w.clock.season != crate::world::Season::Winter && w.clock.time < UNTIL - 200 && w.weapon().is_some() {
        // (with a stack of moss carried, what is scraped off joins it: begun with two free slots, the weeds the
        // blade took beside the trees filled them, and a dozen trees' moss was left on the ground)
        let round = Box::new(crate::tasks::forage::Moss::new(&MOSS_WOODS, UNTIL));
        let tasks: Vec<Box<dyn Task>> = vec![Box::new(crate::tasks::upkeep::Tidy::with_room(keep.clone(), 4)), Box::new(crate::tasks::upkeep::Fetch::optional(vec![(MOSS.to_string(), 1)])), round];
        out.push(Box::new(Between { from: FROM, to: UNTIL, task: Box::new(Sequence { label: "scrape the moss off the woods' trees".to_string(), tasks }) }));
    }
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
