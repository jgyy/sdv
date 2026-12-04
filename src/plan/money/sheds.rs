//! Robin's sheds: the halls the machines stand in. One is ordered whenever Robin is free, enlarged as soon as it
//! stands (a big shed is seventeen tiles by twelve inside on seven by three of the farm's ground), and the next
//! begun: a hundred and thirty machines on twenty-one tiles of field. The site is open, untilled ground nearest the
//! farmhouse, with the row before its door left free.

use std::collections::{HashSet, VecDeque};

use serde_json::{json, Value};

use crate::plan::keep::Keep;
use crate::plan::Inputs;
use crate::tasks::livestock::AtCounter;
use crate::tasks::shop::{Shopping, Want};
use crate::tasks::upkeep::{Fetch, Tidy};
use crate::tasks::{plot, Memory, Sequence, Task};
use crate::world::map::{Grid, Tile};
use crate::world::Pos;

/// Sheds raised at most.
const MOST: usize = 24;
/// A shed's footprint: tiles wide and high.
const SIZE: (i64, i64) = (7, 3);
/// What Robin asks for a shed: gold and wood.
const SHED: (i64, i64) = (15_000, 300);
/// What she asks to make it a big one: gold, wood and stone.
const BIG: (i64, i64, i64) = (20_000, 550, 300);
/// Her counter is set out for by this hour (hhmm).
const ROBIN_BY: i64 = 1000;
/// Where the site last asked for is noted: [x, y, day, sheds standing then].
const ASKED: &str = "shed_asked";
/// Sites Robin would not build on.
const REFUSED: &str = "shed_refused";

/// What is asked of Robin next.
pub struct Order {
    /// the gold it takes
    pub gold: i64,
    /// the wood it takes
    pub wood: i64,
    /// the stone it takes
    pub stone: i64,
    /// what the errand is called
    label: &'static str,
    /// the bridge's action at her counter
    action: &'static str,
    /// what is sent with it
    body: Value,
    /// the sprinklers standing on the site, taken up first
    lift: Vec<Pos>,
}

/// The next thing to ask of Robin, when she is free and the purse allows: a shed made big, else a new shed.
pub fn order(i: &Inputs, mem: &mut Memory, farm: Option<&Grid>) -> Option<Order> {
    let works = &i.progress.extra.works;
    let sheds: Vec<_> = works.halls.iter().filter(|h| h.building.ends_with("Shed")).collect();
    // a site asked for on an earlier day with no shed begun on it: Robin would not build there
    if let Some(asked) = mem.recall(ASKED).as_array().cloned() {
        let at = (asked.first().and_then(Value::as_i64).unwrap_or(0), asked.get(1).and_then(Value::as_i64).unwrap_or(0));
        let (day, had) = (asked.get(2).and_then(Value::as_i64).unwrap_or(0), asked.get(3).and_then(Value::as_i64).unwrap_or(0));
        if day < mem.day {
            if sheds.len() as i64 <= had && !works.robin_busy {
                let mut refused = plot::from_json(mem.recall(REFUSED));
                refused.push(at);
                mem.note(REFUSED, plot::to_json(&refused));
            }
            mem.forget(ASKED);
        }
    }
    if works.robin_busy || i.world.player.house_upgrade_days >= 0 {
        return None;
    }
    let money = i.world.player.money - super::RESERVE;
    if sheds.iter().any(|h| h.building == "Shed" && h.days == 0) {
        return (money >= BIG.0).then(|| Order {
            gold: BIG.0,
            wood: BIG.1,
            stone: BIG.2,
            label: "have Robin enlarge a shed",
            action: "upgrade_building",
            body: json!({"building": "Big Shed"}),
            lift: Vec::new(),
        });
    }
    if sheds.len() >= MOST || money < SHED.0 {
        return None;
    }
    let (at, lift) = site(farm?, mem)?;
    mem.note(ASKED, json!([at.0, at.1, mem.day, sheds.len()]));
    crate::log_info!(crate::logging::Logger::new("sdvbot.money"), "a shed's site at {at:?}, {} sprinklers to take up first", lift.len());
    Some(Order { gold: SHED.0, wood: SHED.1, stone: 0, label: "have Robin build a shed", action: "build", body: json!({"building": "Shed", "x": at.0, "y": at.1}), lift })
}

/// The walk to Robin's counter: the stock bought (`wants`), and the order placed with its wood and stone.
pub fn errand(order: Option<Order>, wants: Vec<Want>, keep: &Keep, robin_busy: bool) -> Option<Box<dyn Task>> {
    if order.is_none() && wants.is_empty() {
        return None;
    }
    let slots = wants.iter().map(|w| (w.count + 998) / 999).sum::<i64>() + 3;
    let mut tasks: Vec<Box<dyn Task>> = vec![Box::new(Tidy::with_room(keep.clone(), slots))];
    let mut label = "buy wood and stone at Robin's";
    if let Some(o) = &order {
        if !o.lift.is_empty() {
            tasks.push(Box::new(crate::tasks::works::Lift::new("Farm", o.lift.clone())));
        }
        tasks.push(Box::new(Fetch::optional(vec![("388".to_string(), o.wood), ("390".to_string(), o.stone)].into_iter().filter(|(_, n)| *n > 0).collect())));
        label = o.label;
    }
    if !wants.is_empty() {
        tasks.push(Box::new(Shopping::new("Carpenter", wants)?));
    }
    if let Some(o) = order {
        tasks.push(Box::new(AtCounter::new("Carpenter", o.label, o.action, o.body, 1)?.costing(o.gold)));
    }
    if robin_busy {
        crate::log_debug!(crate::logging::Logger::new("sdvbot.money"), "Robin is building: her counter is tried for the stock all the same");
    }
    Some(crate::tasks::town::Pressing::boxed(Box::new(Sequence { label: label.to_string(), tasks }), ROBIN_BY))
}

/// A site for a shed on the farm (its top left tile, and the sprinklers to take up from it first): untilled, diggable
/// ground under it and on the row before its door, bare or with a sprinkler of the field's (the field is sprinklers
/// every third tile: no seven tiles by four of it are bare), the door's step walked to from the farmhouse; nearest
/// the farmhouse first.
pub fn site(farm: &Grid, mem: &Memory) -> Option<(Pos, Vec<Pos>)> {
    let refused: HashSet<Pos> = plot::from_json(mem.recall(REFUSED)).into_iter().collect();
    let mut clear = plot::keep_clear(farm);
    clear.extend(crate::plan::life::junimo::sites(mem).into_iter().flat_map(crate::plan::life::junimo::footprint));
    let sprinklers: HashSet<Pos> = crate::plan::irrigation::MAKES.iter().flat_map(|m| m.placed(mem)).collect();
    let bare = |x: i64, y: i64| matches!(farm.at(x, y), Tile::Soil | Tile::Grass);
    let open = |x: i64, y: i64| (bare(x, y) || farm.at(x, y) == Tile::Object && sprinklers.contains(&(x, y))) && farm.diggable(x, y) && !clear.contains(&(x, y));
    let home = farm.spot("house_door").or_else(|| farm.doors.iter().find(|d| d.to == "FarmHouse").map(|d| (d.x, d.y + 1))).unwrap_or((farm.w / 2, farm.h / 2));
    let mut sites: Vec<Pos> = Vec::new();
    for y in 1..farm.h - SIZE.1 - 1 {
        for x in 0..farm.w - SIZE.0 {
            let ground = (0..SIZE.1).all(|dy| (0..SIZE.0).all(|dx| open(x + dx, y + dy)));
            let step = (0..SIZE.0).all(|dx| open(x + dx, y + SIZE.1) && (farm.passable(x + dx, y - 1) || sprinklers.contains(&(x + dx, y - 1))));
            if ground && step && !refused.contains(&(x, y)) {
                sites.push((x, y));
            }
        }
    }
    sites.sort_by_key(|(x, y)| ((x + SIZE.0 / 2 - home.0).abs() + (y + SIZE.1 - home.1).abs(), *y, *x));
    let at = sites.into_iter().find(|&(x, y)| {
        // the door's step is still walked to from the house with the shed standing
        let under = |p: Pos| p.0 >= x && p.0 < x + SIZE.0 && p.1 >= y && p.1 < y + SIZE.1;
        let goal = (x + SIZE.0 / 2, y + SIZE.1);
        let mut seen: HashSet<Pos> = HashSet::from([home]);
        let mut queue = VecDeque::from([home]);
        while let Some(p) = queue.pop_front() {
            if p == goal {
                return true;
            }
            for n in farm.neighbours(p) {
                if (farm.passable(n.0, n.1) || n == goal) && !under(n) && seen.insert(n) {
                    queue.push_back(n);
                }
            }
        }
        false
    })?;
    let lift = (0..=SIZE.1).flat_map(|dy| (0..SIZE.0).map(move |dx| (at.0 + dx, at.1 + dy))).filter(|p| sprinklers.contains(p)).collect();
    Some((at, lift))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_shed_goes_on_open_ground_with_its_doorstep_free() {
        let rows = ["############", "#,,,,,,,,,,#", "#,,,,,,,,,,#", "#,,,,,,,,,,#", "#,,,,,,,,,,#", "#,,,,,,,,,,#", "#,,,,,,,,,,#", "############"];
        let mut farm = Grid::from_rows("Farm", &rows);
        farm.spots.push(("house_door".to_string(), 10, 6));
        let mem = Memory::default();
        let (at, lift) = site(&farm, &mem).unwrap();
        assert!(at.1 >= 2 && at.1 + SIZE.1 <= 6 && lift.is_empty(), "a free row above it and one below: {at:?}");
        // things in the way that are no sprinklers of the field's: no site holds them
        farm.set(5, 3, Tile::Object);
        farm.set(5, 4, Tile::Object);
        assert!(site(&farm, &mem).is_none());
        // the field's own sprinklers are taken up for it
        let mut mem = Memory::default();
        mem.note("sprinklers", serde_json::json!([[5, 3], [5, 4]]));
        let (at, lift) = site(&farm, &mem).unwrap();
        assert!(!lift.is_empty() && lift.iter().all(|p| p.0 == 5), "{at:?} {lift:?}");
    }
}
