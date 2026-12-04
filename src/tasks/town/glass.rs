//! The greenhouse's bed as a field of taro, for Caroline's order (a hundred of an island crop gathered and shipped
//! within the month, the solar panel's recipe for it): only what is harvested after the order is taken counts, so
//! the taro is grown beforehand and left standing ripe under the glass, where nothing wilts, and reaped in one
//! morning when the order asks for it.
//!
//! Sowing: six iridium sprinklers set on the bed (they water all of it), every other tile of it hoed and a tuber
//! put in. Reaping: every ripe plant picked by hand.

use std::collections::{HashMap, HashSet};

use crate::nav::{Avoid, Distances};
use crate::tasks::{busy, interact, use_tool, Ctx, GoTo, Step, Task};
use crate::world::{Pos, Tool};

/// The log of the greenhouse errands.
const LOG: crate::logging::Logger = crate::logging::Logger::new("sdvbot.glass");

/// The greenhouse, as a place.
pub const PLACE: &str = "Greenhouse";
/// Where the sprinklers stand (each waters the five by five round it).
pub const SPRINKLERS: [Pos; 6] = [(6, 12), (11, 12), (15, 12), (6, 17), (11, 17), (15, 17)];
/// The iridium sprinkler's id.
pub const SPRINKLER: &str = "(O)645";
/// The taro tuber's id (the seed).
pub const TUBER: &str = "(O)831";
/// The taro root's id (the crop).
pub const TARO: &str = "830";

/// A bed kept sown with one crop: where, its corners, its sprinklers, the seed and what it bears.
#[derive(Clone, Copy)]
pub struct Bed {
    /// the place the bed is in
    pub place: &'static str,
    /// (the place errands count it at: the farm for the greenhouse)
    pub by: &'static str,
    /// the bed's corners: left, top, right, bottom tile
    pub rect: (i64, i64, i64, i64),
    /// the tiles the sprinklers stand on
    pub sprinklers: &'static [Pos],
    /// the seed's id
    pub seed: &'static str,
    /// the crop's id
    pub crop: &'static str,
    /// what the errand is called, in a phrase
    pub what: &'static str,
}

/// The greenhouse's bed, twelve tiles by ten, of taro.
pub const TARO_BED: Bed = Bed { place: PLACE, by: "Farm", rect: (4, 10, 15, 19), sprinklers: &SPRINKLERS, seed: TUBER, crop: TARO, what: "the greenhouse with taro" };
/// Ten tiles by five of the island farm's ground, of pineapples (they bear again every week, all year: two dozen
/// plants picked four times fill the same order).
pub const PINE_SEED: &str = "(O)833";
/// The pineapple's id (the crop).
pub const PINEAPPLE: &str = "832";
/// Where the island field's sprinklers stand.
pub const PINE_SPRINKLERS: [Pos; 2] = [(78, 46), (83, 46)];
/// The island farm's field of pineapples.
pub const PINE_BED: Bed =
    Bed { place: "IslandWest", by: "IslandWest", rect: (76, 44, 85, 48), sprinklers: &PINE_SPRINKLERS, seed: PINE_SEED, crop: PINEAPPLE, what: "the island's field with pineapples" };
/// The island field's bed again, sown with starfruit where the pineapples leave it room: the Junimo huts' makings
/// (nine each), grown there in any season.
pub const STAR_BED: Bed = Bed { place: "IslandWest", by: "IslandWest", rect: PINE_BED.rect, sprinklers: &PINE_SPRINKLERS, seed: "(O)486", crop: "268", what: "the island's field with starfruit" };
/// The island field's bed again, sown with the fruit salad's melons and blueberries (summer's seeds, sown there in any
/// season) where the pineapples and the starfruit leave it room.
pub const SALAD_BEDS: [Bed; 2] = [
    Bed { place: "IslandWest", by: "IslandWest", rect: PINE_BED.rect, sprinklers: &PINE_SPRINKLERS, seed: "(O)479", crop: "254", what: "the island's field with melons" },
    Bed { place: "IslandWest", by: "IslandWest", rect: PINE_BED.rect, sprinklers: &PINE_SPRINKLERS, seed: "(O)481", crop: "258", what: "the island's field with blueberries" },
];
/// The island farm's field below the pineapples, ten rows of thirty, for money: twelve iridium sprinklers in a five-tile
/// grid water it all, and the ancient fruit bears there every week of every season (twice what the farm's field gives a
/// seed in a year, where the winter kills it).
pub const ISLE_SPRINKLERS: [Pos; 12] = [(70, 51), (75, 51), (80, 51), (85, 51), (90, 51), (95, 51), (70, 56), (75, 56), (80, 56), (85, 56), (90, 56), (95, 56)];
/// The island farm's field of ancient fruit.
pub const ISLE_ANCIENT: Bed =
    Bed { place: "IslandWest", by: "IslandWest", rect: (68, 49, 97, 58), sprinklers: &ISLE_SPRINKLERS, seed: "(O)499", crop: "454", what: "the island's field of ancient fruit" };
/// The rows above that field, the pineapples' bed among them, once gold is all the farm grows: six sprinklers (the
/// pineapples' two are of them) water five rows of twenty-eight.
pub const ISLE_NORTH_SPRINKLERS: [Pos; 6] = [(73, 46), (78, 46), (83, 46), (88, 46), (93, 46), (98, 46)];
/// The island farm's upper rows, of ancient fruit.
pub const ISLE_NORTH: Bed =
    Bed { place: "IslandWest", by: "IslandWest", rect: (71, 44, 98, 48), sprinklers: &ISLE_NORTH_SPRINKLERS, seed: "(O)499", crop: "454", what: "the island's upper rows of ancient fruit" };
/// The rows below the field: seven sprinklers water five rows of thirty-five.
pub const ISLE_SOUTH_SPRINKLERS: [Pos; 7] = [(65, 61), (70, 61), (75, 61), (80, 61), (85, 61), (90, 61), (95, 61)];
/// The island farm's lower rows, of ancient fruit.
pub const ISLE_SOUTH: Bed =
    Bed { place: "IslandWest", by: "IslandWest", rect: (63, 59, 97, 63), sprinklers: &ISLE_SOUTH_SPRINKLERS, seed: "(O)499", crop: "454", what: "the island's lower rows of ancient fruit" };
/// The greenhouse bed's lower five rows (its three lower sprinklers water them), of strawberries: grown out of their
/// spring for the raccoons' dried strawberries, the bin and "Polyculture" (an Egg Festival's packets lay in a chest).
pub const BERRY_SPRINKLERS: [Pos; 3] = [(6, 17), (11, 17), (15, 17)];
/// The strawberry seed's id.
pub const BERRY_SEED: &str = "(O)745";
/// The strawberry's id (the crop).
pub const STRAWBERRY: &str = "400";
/// The greenhouse bed's lower rows, of strawberries.
pub const BERRY_BED: Bed = Bed { place: PLACE, by: "Farm", rect: (4, 15, 15, 19), sprinklers: &BERRY_SPRINKLERS, seed: BERRY_SEED, crop: STRAWBERRY, what: "the greenhouse with strawberries" };
/// The greenhouse bed's upper five rows (its three upper sprinklers water them, once iridium ones stand), of ancient
/// fruit: the farm's best crop (550 gold a week a plant, planted once), and under the glass it bears all year. One
/// seed comes with the museum's ancient seed; the seed makers make more of the fruit.
pub const ANCIENT_SPRINKLERS: [Pos; 3] = [(6, 12), (11, 12), (15, 12)];
/// The greenhouse bed's upper rows, of ancient fruit.
pub const ANCIENT_BED: Bed = Bed { place: PLACE, by: "Farm", rect: (4, 10, 15, 14), sprinklers: &ANCIENT_SPRINKLERS, seed: "(O)499", crop: "454", what: "the greenhouse's ancient fruit" };
/// The whole of the greenhouse's bed of ancient fruit, its lower rows too, while no strawberries or taro want them:
/// fifty-seven more plants, a fruit a week each. (The lower rows stood bare for years.)
pub const ANCIENT_FULL: Bed = Bed { place: PLACE, by: "Farm", rect: (4, 10, 15, 19), sprinklers: &SPRINKLERS, seed: "(O)499", crop: "454", what: "the greenhouse's ancient fruit" };
/// Where the ancient fruit plants standing under the glass are counted (as the last tending found them).
pub const ANCIENT_KEY: &str = "ancient_glass";
/// Tries at one tile before it is left.
const TRIES: i64 = 4;
/// Swings at a stump, a log or a boulder on a bed before it is given up.
const CLUMP_TRIES: i64 = 12;

/// What a visit to a bed is for.
#[derive(Clone, Copy, PartialEq)]
enum Mode {
    /// Sowing.
    Sow,
    /// Reaping.
    Reap,
    /// sow what is carried, water what is dry, pick what is ripe
    Tend,
}

/// One visit to a bed: sow it, reap it or tend it.
pub struct Glass {
    /// the bed
    bed: Bed,
    /// what the visit is for
    mode: Mode,
    /// the walk to the tile in hand
    goto: Option<GoTo>,
    /// tries at each tile so far
    tries: HashMap<Pos, i64>,
    /// tiles given up
    skip: HashSet<Pos>,
    /// tiles worked so far (planted, watered or picked)
    pub done: i64,
    /// plants picked at most (a few of a bed kept standing ripe for an order: one for the bin, one for a dish)
    most: Option<i64>,
    /// where the day of a sowing that put anything in is noted
    note: Option<&'static str>,
    /// where how many of the bed's sprinklers stand is noted
    sprinkler_note: Option<&'static str>,
}

impl Glass {
    /// A sowing of the bed.
    pub fn sow(bed: Bed) -> Glass {
        Glass { bed, mode: Mode::Sow, goto: None, tries: HashMap::new(), skip: HashSet::new(), done: 0, most: None, note: None, sprinkler_note: None }
    }

    /// How many of the bed's sprinklers stand, noted under `key` at the end of the visit.
    pub fn noting_sprinklers(mut self, key: &'static str) -> Glass {
        self.sprinkler_note = Some(key);
        self
    }

    /// The day noted under `key` when the sowing puts anything in the ground.
    pub fn noting(mut self, key: &'static str) -> Glass {
        self.note = Some(key);
        self
    }

    /// No more than so many plants picked.
    pub fn at_most(mut self, n: i64) -> Glass {
        self.most = Some(n);
        self
    }

    /// A reaping of the bed: every ripe plant picked.
    pub fn reap(bed: Bed) -> Glass {
        Glass { mode: Mode::Reap, ..Glass::sow(bed) }
    }

    /// Sow, water and pick: a bed with no sprinklers yet, looked after every day.
    pub fn tend(bed: Bed) -> Glass {
        Glass { mode: Mode::Tend, ..Glass::sow(bed) }
    }
}

/// The tiles of the bed that are not sprinklers.
fn tiles(bed: Bed) -> impl Iterator<Item = Pos> {
    (bed.rect.1..=bed.rect.3).flat_map(move |y| (bed.rect.0..=bed.rect.2).map(move |x| (x, y))).filter(move |p| !bed.sprinklers.contains(p))
}

impl Task for Glass {
    fn name(&self) -> String {
        match self.mode {
            Mode::Sow => format!("sow {}", self.bed.what),
            Mode::Reap => format!("reap {}", self.bed.what),
            Mode::Tend => format!("tend {}", self.bed.what),
        }
    }

    fn place(&self) -> Option<String> {
        Some(self.bed.by.to_string())
    }

    fn achieved(&self) -> Option<i64> {
        Some(self.done)
    }

    fn step(&mut self, ctx: &mut Ctx) -> Step {
        let Bed { place, sprinklers, seed, crop, .. } = self.bed;
        let bed = self.bed;
        if let Some(wait) = busy(ctx.world) {
            return wait;
        }
        if let Some(goto) = self.goto.as_mut() {
            match goto.step(ctx) {
                Step::Done => self.goto = None,
                Step::Fail(why) if ctx.world.player.location != place => return Step::Fail(why),
                Step::Fail(_) => {
                    if let crate::tasks::Target::Next(_, p) = &goto.target {
                        self.skip.insert(*p);
                    }
                    self.goto = None;
                }
                other => return other,
            }
        }
        let w = ctx.world;
        if w.player.location != place {
            self.goto = Some(GoTo::location(place));
            return Step::Wait(0.0);
        }
        let me = w.player.pos();
        let dirt = |p: Pos| w.here.dirt.iter().find(|d| (d.x, d.y) == p);
        // (only the ground that can be hoed: a bed drawn over a field's edge tried each rock and path five times a visit)
        let ground = match ctx.here() {
            Ok(g) => g,
            Err(e) => return Step::Fail(e.0),
        };
        // what there is to do, tile by tile: (the tile, the tool or thing used on it; none: by hand)
        let mut jobs: Vec<(Pos, Option<i64>)> = Vec::new();
        if matches!(self.mode, Mode::Sow | Mode::Tend) {
            let hoe = w.tool(Tool::Hoe).map(|t| t.slot);
            let (sprinkler, tuber) = (w.slot_of(SPRINKLER), w.slot_of(seed));
            for at in sprinklers.iter().copied() {
                if w.here.object_at(at.0, at.1).is_none() && dirt(at).is_none_or(|d| d.crop.is_none()) {
                    if let Some(slot) = sprinkler {
                        jobs.push((at, Some(slot)));
                    }
                }
            }
            // (a bed off the farm is cleared first, the island's field of its weeds, stones and twigs, and of the
            // stumps, logs and boulders lying on it: tiles under them were never sown)
            let scythe = crate::tasks::farm::scythe(w).map(|s| s.slot);
            let (axe, pick) = (w.tool(Tool::Axe).map(|t| t.slot), w.tool(Tool::Pickaxe).map(|t| t.slot));
            let inside = |x: i64, y: i64| x >= bed.rect.0 && x <= bed.rect.2 && y >= bed.rect.1 && y <= bed.rect.3;
            if place != "Greenhouse" {
                for at in tiles(bed) {
                    let tool = w.here.object_at(at.0, at.1).and_then(|o| match o.kind.as_str() {
                        "weed" => scythe,
                        "stone" => pick,
                        "twig" => axe,
                        _ => None,
                    });
                    jobs.extend(tool.map(|t| (at, Some(t))));
                }
                for c in w.here.clumps.iter().filter(|c| (c.x..c.x + c.w).any(|x| (c.y..c.y + c.h).any(|y| inside(x, y)))) {
                    let (tool, level) = crate::tasks::town::gifts::tool_for(&c.kind);
                    jobs.extend(w.tool(tool).filter(|t| t.level >= level).map(|t| ((c.x, c.y), Some(t.slot))));
                }
            }
            for at in tiles(bed) {
                match dirt(at) {
                    None => jobs.extend(hoe.filter(|_| tuber.is_some() && w.here.object_at(at.0, at.1).is_none() && ground.diggable(at.0, at.1)).map(|h| (at, Some(h)))),
                    Some(d) if d.crop.is_none() => jobs.extend(tuber.map(|t| (at, Some(t)))),
                    Some(_) => {}
                }
            }
        }
        if matches!(self.mode, Mode::Reap | Mode::Tend) {
            if self.most.is_some_and(|m| self.done >= m) {
                return Step::Done;
            }
            let inside = |d: &&crate::world::Dirt| d.x >= bed.rect.0 && d.x <= bed.rect.2 && d.y >= bed.rect.1 && d.y <= bed.rect.3;
            jobs.extend(w.here.dirt.iter().filter(inside).filter(|d| d.crop.as_ref().is_some_and(|c| c.ready && !c.dead && c.harvest == crop)).map(|d| ((d.x, d.y), None)));
            // (no sprinklers yet: what is dry gets the can, while it holds water)
            if self.mode == Mode::Tend {
                if let Some(can) = w.tool(Tool::WateringCan).filter(|c| c.water > 0) {
                    jobs.extend(w.here.dirt.iter().filter(inside).filter(|d| !d.watered && d.crop.as_ref().is_some_and(|c| !c.dead)).map(|d| ((d.x, d.y), Some(can.slot))));
                }
            }
            if self.mode == Mode::Reap && w.free_slots() == 0 && w.count(crop) == 0 {
                return Step::Fail("no room in the backpack for the crop".to_string());
            }
        }
        jobs.retain(|(p, _)| !self.skip.contains(p) && *p != me);
        let grid = match ctx.here() {
            Ok(g) => g,
            Err(e) => return Step::Fail(e.0),
        };
        let dist = Distances::new(&grid, me, &Avoid::none());
        let Some((at, with, d)) = jobs.iter().filter_map(|(p, with)| dist.next_to(*p).map(|d| (*p, *with, d))).min_by_key(|(_, _, d)| *d) else {
            let w = ctx.world;
            let sown = w.here.dirt.iter().filter(|d| d.crop.as_ref().is_some_and(|c| c.harvest == crop)).count();
            let ripe = w.here.dirt.iter().filter(|d| d.crop.as_ref().is_some_and(|c| c.harvest == crop && c.ready)).count();
            crate::log_info!(
                LOG,
                "{}: {} tiles worked; standing now {sown} plants ({ripe} ripe), {} of the seed and {} of the crop carried, {} tiles left alone",
                self.name(),
                self.done,
                w.count(seed),
                w.count(crop),
                self.skip.len()
            );
            if let Some(key) = self.sprinkler_note {
                ctx.mem.note(key, serde_json::json!(sprinklers.iter().filter(|p| w.here.object_at(p.0, p.1).is_some()).count()));
            }
            if let (Mode::Sow, Some(key), true) = (self.mode, self.note, self.done > 0) {
                ctx.mem.note(key, serde_json::json!(ctx.world.clock.days_played));
            }
            // (a tended bed's plants are counted, so the morning knows there is something under the glass to see to)
            if let (Mode::Tend, Some(key)) = (self.mode, self.note) {
                ctx.mem.note(key, serde_json::json!(sown));
            }
            return Step::Done;
        };
        if d > 0 && (me.0 - at.0).abs() + (me.1 - at.1).abs() != 1 {
            self.goto = Some(GoTo::next_to(place, at));
            return Step::Wait(0.0);
        }
        // (a log takes six swings of the iridium axe, a stump or a boulder three)
        let clump = ctx.world.here.clumps.iter().any(|c| (c.x, c.y) == at);
        let n = self.tries.entry(at).or_insert(0);
        *n += 1;
        if *n > if clump { CLUMP_TRIES } else { TRIES } {
            self.skip.insert(at);
            return Step::Wait(0.0);
        }
        self.done += i64::from(*n == 1);
        ctx.maps.touch(place);
        let tool = |t: Tool| ctx.world.tool(t).is_some_and(|i| Some(i.slot) == with);
        let swung = tool(Tool::Hoe) || tool(Tool::WateringCan) || tool(Tool::Axe) || tool(Tool::Pickaxe) || crate::tasks::farm::scythe(ctx.world).is_some_and(|s| Some(s.slot) == with);
        match with {
            None => interact(at, None),
            Some(slot) if swung => use_tool(slot, at),
            Some(slot) => crate::tasks::place(slot, at),
        }
    }
}

/// Fill the watering can at the farm's nearest water, when it is under half full (a bed under the glass with no
/// sprinklers is watered by hand, and in winter nothing else on the farm needs the can: it stood empty).
pub struct FillCan {
    /// the walk to the water
    goto: Option<GoTo>,
    /// tries at the water so far
    tries: i64,
}

impl FillCan {
    /// The errand with no tries yet.
    pub fn new() -> FillCan {
        FillCan { goto: None, tries: 0 }
    }
}

impl Default for FillCan {
    fn default() -> Self {
        FillCan::new()
    }
}

impl Task for FillCan {
    fn name(&self) -> String {
        "fill the watering can".to_string()
    }

    fn place(&self) -> Option<String> {
        Some("Farm".to_string())
    }

    fn step(&mut self, ctx: &mut Ctx) -> Step {
        if let Some(wait) = busy(ctx.world) {
            return wait;
        }
        let w = ctx.world;
        let Some(can) = w.tool(Tool::WateringCan) else { return Step::Done };
        if can.water_max <= 0 || can.water * 2 >= can.water_max || self.tries >= 3 {
            return Step::Done;
        }
        if let Some(goto) = self.goto.as_mut() {
            match goto.step(ctx) {
                Step::Done | Step::Fail(_) => self.goto = None,
                other => return other,
            }
        }
        let w = ctx.world;
        if w.player.location != "Farm" {
            self.goto = Some(GoTo::location("Farm"));
            return Step::Wait(0.0);
        }
        let grid = match ctx.here() {
            Ok(g) => g,
            Err(e) => return Step::Fail(e.0),
        };
        let dist = Distances::new(&grid, w.player.pos(), &Avoid::none());
        let Some(water) = crate::tasks::farm::nearest_water(&grid, &dist) else { return Step::Done };
        if dist.next_to(water) == Some(0) {
            self.tries += 1;
            return use_tool(can.slot, water);
        }
        self.goto = Some(GoTo::next_to("Farm", water));
        Step::Wait(0.0)
    }
}
