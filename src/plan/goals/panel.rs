//! The solar panel, the one recipe an order of Caroline's pays for: a hundred of an island crop gathered and shipped
//! within its month. Nothing gathered before the order is taken counts, so the crop is grown ahead and left ripe:
//! taro in the greenhouse's bed (tubers from the island's trader, two bone fragments each), reaped and shipped the
//! day the order asks for taro. (It asks for pineapples or ginger as often: then it is let run out and taken again.)

use crate::data::perfection::Progress;
use crate::plan::keep::Keep;
use crate::tasks::town::glass::{Glass, BERRY_BED, BERRY_SEED, PINEAPPLE, PINE_BED, PINE_SEED, PINE_SPRINKLERS, SPRINKLER, SPRINKLERS, STRAWBERRY, TARO, TARO_BED, TUBER};
use crate::tasks::upkeep::{Fetch, Tidy};
use crate::tasks::{Sequence, Task};
use crate::world::World;

/// The craft the order asks for, the Solar Panel.
const PANEL: &str = "Solar Panel";
/// Plants wanted under the glass (the bed holds 114 beside its sprinklers), and ripe ones before the order is taken.
pub const PLANTS: i64 = 112;
/// Ripe plants counted before the order is taken.
pub const RIPE: i64 = 104;

/// A number the bridge sends as a flag: "taroSown57" -> 57.
pub fn count(progress: &Progress, flag: &str) -> i64 {
    progress.flags.iter().find_map(|f| f.strip_prefix(flag).and_then(|n| n.parse::<i64>().ok())).unwrap_or(0)
}

/// Is the recipe still to be earned?
pub fn wanted(progress: &Progress) -> bool {
    progress.crafting.is_missing(PANEL) && !progress.known_crafting.iter().any(|r| r == PANEL) && progress.built.iter().any(|b| b == "Greenhouse")
}

/// Tubers still to be bought of the island's trader.
pub fn tubers_short(all: &World, progress: &Progress) -> i64 {
    if !wanted(progress) {
        return 0;
    }
    (PLANTS - count(progress, "taroSown") - all.count(TUBER)).max(0)
}

/// Is the bed ripe for the order to be taken?
pub fn ripe(progress: &Progress) -> bool {
    count(progress, "taroReady") >= RIPE
}

/// The errands that grow the plants for the Solar Panel order.
pub fn errands(w: &World, all: &World, progress: &Progress, keep: &Keep) -> Vec<Box<dyn Task>> {
    let mut out: Vec<Box<dyn Task>> = Vec::new();
    if !wanted(progress) {
        // (the order done, the bed's taro is reaped all at once and the lower rows go back to the ancient fruit: fifty-
        // seven ripe taro stood there a year after the panel was made, and the ancient fruit kept to the upper rows)
        if count(progress, "taroSown") > 0 {
            out.push(Box::new(Sequence { label: "clear the greenhouse's taro".to_string(), tasks: vec![Box::new(Tidy::with_room(keep.clone(), 4)), Box::new(Glass::reap(TARO_BED))] }));
        }
        return out;
    }
    // the order under way asks for taro: all of it reaped (the day's shipping takes it to the bin)
    if asked(progress, TARO) && count(progress, "taroReady") > 0 {
        out.push(Box::new(Sequence { label: "reap the greenhouse's taro".to_string(), tasks: vec![Box::new(Tidy::with_room(keep.clone(), 4)), Box::new(Glass::reap(TARO_BED))] }));
        return out;
    }
    // (six of the ripe taro picked for the shipping collection and the poi (four go in), while either is undone: the rest stands for
    // the order. A bed of thirty-four ripe for a year, and the bin never had a taro root)
    let poi = progress.cooking.is_missing("Poi") && progress.known_cooking.iter().any(|r| r == "Poi");
    if (progress.shipped.is_missing(TARO) || poi) && count(progress, "taroReady") > 0 && all.count(TARO) < 4 {
        out.push(Box::new(Sequence {
            label: "pick a little of the greenhouse's taro".to_string(),
            tasks: vec![Box::new(Tidy::with_room(keep.clone(), 4)), Box::new(Glass::reap(TARO_BED).at_most(6))],
        }));
    }
    // tubers at hand and the bed not full: sprinklers set, the bed hoed and sown
    let sown = count(progress, "taroSown");
    let sprinklers = (SPRINKLERS.len() as i64 - count(progress, "glassSprinklers")).max(0).min(all.count(SPRINKLER));
    if all.count(TUBER) > 0 && sown < PLANTS && w.tool(crate::world::Tool::Hoe).is_some() && w.clock.time < 1800 {
        let mut needs = vec![(crate::world::item::bare(TUBER).to_string(), (PLANTS - sown).min(all.count(TUBER)))];
        if sprinklers > 0 {
            needs.push((crate::world::item::bare(SPRINKLER).to_string(), sprinklers));
        }
        out.push(Box::new(Sequence {
            label: "sow the greenhouse with taro".to_string(),
            tasks: vec![Box::new(Tidy::with_room(keep.clone(), 4)), Box::new(Fetch::optional(needs)), Box::new(Glass::sow(TARO_BED))],
        }));
    }
    out
}

/// Strawberry plants the greenhouse's lower rows hold beside their sprinklers.
const BERRIES: i64 = 57;

/// Strawberries under the glass (they bear there all year, again every four days) while the raccoons ask for them, or
/// the bin and "Polyculture" still want them: sown from the chests' packets, picked as they ripen.
pub fn berries(w: &World, all: &World, progress: &Progress, keep: &Keep) -> Vec<Box<dyn Task>> {
    let mut out: Vec<Box<dyn Task>> = Vec::new();
    if !progress.built.iter().any(|b| b == "Greenhouse") {
        return out;
    }
    if count(progress, "berryReady") > 0 {
        out.push(Box::new(Sequence { label: "pick the greenhouse's strawberries".to_string(), tasks: vec![Box::new(Tidy::with_room(keep.clone(), 4)), Box::new(Glass::reap(BERRY_BED))] }));
        return out;
    }
    let raccoons = crate::tasks::home::raccoon::wants(&progress.extra).iter().any(|(id, _)| id == STRAWBERRY || id.ends_with(&format!(":{STRAWBERRY}")));
    let shipped = progress.crops_shipped.get(STRAWBERRY).copied().unwrap_or(0);
    let wanted = raccoons || progress.shipped.is_missing(STRAWBERRY) || shipped < crate::plan::goals::honours::POLYCULTURE;
    let sown = count(progress, "berrySown");
    if wanted && sown < BERRIES && all.count(BERRY_SEED) > 0 && w.tool(crate::world::Tool::Hoe).is_some() && w.clock.time < 1800 {
        let needs = vec![(crate::world::item::bare(BERRY_SEED).to_string(), (BERRIES - sown).min(all.count(BERRY_SEED)))];
        out.push(Box::new(Sequence {
            label: "sow the greenhouse with strawberries".to_string(),
            tasks: vec![Box::new(Tidy::with_room(keep.clone(), 4)), Box::new(Fetch::optional(needs)), Box::new(Glass::sow(BERRY_BED))],
        }));
    }
    out
}

/// The greenhouse's ancient fruit: tended every day there is a seed to sow or a plant under the glass (sown, watered
/// by hand until iridium sprinklers stand on the bed, and picked). The museum's ancient seed gives the first plant; the
/// seed makers make more of its fruit.
pub fn ancient(w: &World, all: &World, progress: &Progress, keep: &Keep, mem: &crate::tasks::Memory) -> Vec<Box<dyn Task>> {
    use crate::tasks::town::glass::{FillCan, ANCIENT_BED, ANCIENT_FULL, ANCIENT_KEY};
    let mut out: Vec<Box<dyn Task>> = Vec::new();
    if !progress.built.iter().any(|b| b == "Greenhouse") || w.clock.time >= 1800 {
        return out;
    }
    // (the lower rows too while nothing else is grown or wanted there: the raccoons' strawberries, the solar panel's
    // taro)
    let berries = crate::tasks::home::raccoon::wants(&progress.extra).iter().any(|(id, _)| id == STRAWBERRY || id.ends_with(&format!(":{STRAWBERRY}")));
    let lower_busy = berries || count(progress, "berrySown") > 0 || count(progress, "taroSown") > 0 || all.count(TUBER) > 0;
    let bed = if lower_busy { ANCIENT_BED } else { ANCIENT_FULL };
    let seed = crate::world::item::bare(bed.seed);
    let seeds = all.count(seed);
    let planted = mem.recall(ANCIENT_KEY).as_i64().unwrap_or(0);
    if seeds == 0 && planted == 0 {
        return out;
    }
    let (x0, y0, x1, y1) = bed.rect;
    let room = ((x1 - x0 + 1) * (y1 - y0 + 1) - bed.sprinklers.len() as i64 - planted).max(0);
    let take = seeds.min(room);
    // (room for the harvest in each of its qualities: with two slots the picking said "Inventory Full" twenty times)
    let mut tasks: Vec<Box<dyn Task>> = vec![Box::new(Tidy::with_room(keep.clone(), 6)), Box::new(FillCan::new())];
    if take > w.count(seed) {
        tasks.push(Box::new(Fetch::optional(vec![(seed.to_string(), take)])));
    }
    tasks.push(Box::new(Glass::tend(bed).noting(ANCIENT_KEY)));
    out.push(Box::new(Sequence { label: "tend the greenhouse's ancient fruit".to_string(), tasks }));
    out
}

/// Pineapple plants wanted on the island's field: all the two sprinklers water. (They bear every week, but the
/// order ends with its month whenever it was taken: twenty plants picked on the eleventh gave twenty, and two more
/// pickings before the month was out. Forty-eight fill it in three.)
pub const PINES: i64 = 48;

/// Does the order under way ask for this crop?
pub fn asked(progress: &Progress, crop: &str) -> bool {
    progress.quests.orders.iter().any(|o| o.key == "Caroline" && o.objectives.iter().any(|ob| !ob.complete && ob.tags.iter().any(|t| t.ends_with(&format!("_{crop}")))))
}

/// Pineapple seeds still to be bought of the island's trader (a magma cap each).
pub fn pines_short(all: &World, progress: &Progress) -> i64 {
    if !wanted(progress) {
        return 0;
    }
    (PINES - count(progress, "pineSown") - all.count(PINE_SEED)).max(0)
}

/// The island's side of it, for a day there: (what is fetched first, the jobs). Seeds at hand are sown round two
/// sprinklers on the island farm's ground, and the ripe pineapples are picked while the order asks for them.
pub fn island(all: &World, progress: &Progress) -> (Vec<(String, i64)>, Vec<Box<dyn Task>>, bool) {
    let (mut fetch, mut jobs): (Vec<(String, i64)>, Vec<Box<dyn Task>>) = (Vec::new(), Vec::new());
    if !wanted(progress) {
        return (fetch, jobs, false);
    }
    let reap = asked(progress, PINEAPPLE) && count(progress, "pineReady") > 0;
    if reap {
        jobs.push(Box::new(Glass::reap(PINE_BED)));
    }
    let sown = count(progress, "pineSown");
    if all.count(PINE_SEED) > 0 && sown < PINES {
        fetch.push((crate::world::item::bare(PINE_SEED).to_string(), (PINES - sown).min(all.count(PINE_SEED))));
        let sprinklers = (PINE_SPRINKLERS.len() as i64 - count(progress, "pineSprinklers")).max(0).min(all.count(SPRINKLER));
        if sprinklers > 0 {
            fetch.push((crate::world::item::bare(SPRINKLER).to_string(), sprinklers));
        }
        jobs.push(Box::new(Glass::sow(PINE_BED)));
    }
    (fetch, jobs, reap)
}

/// Would the order on the board be filled by what stands ripe? Taro whenever the greenhouse is ripe; pineapples when
/// the pickings left in the month (one now, one a week after) come to a hundred.
pub fn can_fill(progress: &Progress, asks: &[String], day: i64) -> bool {
    let asks_for = |crop: &str| asks.iter().any(|a| a.starts_with("Caroline:") && a.ends_with(&format!("_{crop}")));
    let pickings = 1 + (27 - day).max(0) / 7;
    asks_for(TARO) && ripe(progress) || asks_for(PINEAPPLE) && count(progress, "pineReady") * pickings >= 104
}

/// The summit, once everything is done: the way up from the railroad opens the night Perfection is reached, and the
/// last of the game's own achievements is given to whoever walks up it.
pub fn summit(w: &World, progress: &Progress) -> Option<Box<dyn Task>> {
    let earned = progress.achievements.iter().any(|a| a.name == "Perfection" && a.earned);
    if progress.game_percent < 1.0 || earned || w.clock.time >= 1700 {
        return None;
    }
    Some(Box::new(crate::tasks::quest::Between { from: 900, to: 1900, task: Box::new(crate::tasks::upkeep::Visit::new("walk up to the summit", crate::tasks::GoTo::location("Summit"))) }))
}
