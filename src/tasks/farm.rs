//! The farm chores: harvest what is ready, water what is dry, clear dead crops, and clear, till and plant the plot with
//! the seeds carried. Each step picks the nearest job of the most urgent kind.

use std::collections::HashSet;

use crate::data::perfection::Progress;
use crate::nav::{Avoid, Distances};
use crate::tasks::plot;
use crate::tasks::{busy, interact, place, use_tool, Ctx, GoTo, Step, Task};
use crate::world::map::{distance, Grid, Tile};
use crate::world::{Item, Pos, Tool, World};

/// Stamina (share of the maximum) kept back: below it only harvesting goes on.
pub const RESERVE: f64 = 0.12;
/// Below this share no new ground is cleared or tilled (watering what is planted comes first).
pub const BREAK_GROUND: f64 = 0.35;

/// A kind of work on a farm tile.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Job {
    /// Pick a crop, fruit or forage item by hand.
    Harvest,
    /// a crop the scythe harvests (wheat, amaranth ...)
    Scythe,
    /// Water a crop.
    Water,
    /// fill the watering can at this water tile
    Refill,
    /// a dead crop
    ClearDead,
    /// Clear debris with this tool.
    Clear(Tool),
    /// Till the ground with the hoe.
    Till,
    /// Plant a seed.
    Plant,
}

impl Job {
    /// Lower is more urgent.
    fn rank(self) -> i64 {
        match self {
            Job::Harvest | Job::Scythe => 0,
            Job::Refill => 1,
            Job::Water => 1,
            Job::ClearDead => 2,
            Job::Plant => 3,
            Job::Till => 4,
            Job::Clear(_) => 5,
        }
    }
}

/// The scythe (a weapon to the game).
pub fn scythe(world: &World) -> Option<&Item> {
    world.items().filter(|i| i.name.contains("Scythe")).max_by_key(|i| (i.id == IRIDIUM_SCYTHE, i.price))
}

/// The scythe that reaps any crop (the mastery of farming gives it).
pub const IRIDIUM_SCYTHE: &str = "(W)66";

/// About what a seed costs, for how much ground a purse is worth breaking ahead of the seeds.
const SEED_PRICE: usize = 80;

/// Where the empty plot tiles seen by today's chores are noted: [day, count].
pub const FREE_TILES: &str = "free_tiles";

/// Mixed Seeds: they grow into one of the season's crops.
/// Packets that come up as some crop or flower of the season: sown like any seed in a season's first half.
pub const MIXED_SEEDS: [&str; 2] = ["(O)770", "(O)MixedFlowerSeeds"];

/// Do mixed packets still have the season to grow in?
pub fn mixed_grow(clock: &crate::world::Clock) -> bool {
    clock.season != crate::world::Season::Winter && clock.day <= 14
}

/// Plot tiles a crop on a trellis may take: corners, with two sides off the plot (the plot is still walked through).
pub fn trellis_tiles(plot: &[Pos]) -> HashSet<Pos> {
    let all: HashSet<Pos> = plot.iter().copied().collect();
    plot.iter().copied().filter(|&(x, y)| [(x + 1, y), (x - 1, y), (x, y + 1), (x, y - 1)].iter().filter(|n| !all.contains(n)).count() >= 2).collect()
}

/// Times room is made in the pack in one round of chores, when the harvest fills it.
const HARVEST_TIDIES: i64 = 6;

/// A seed carried that can still be harvested this season if planted today (a trellis crop only while a corner of
/// the plot is free for it: `trellis_room`).
pub fn plantable_seed<'a>(world: &'a World, ctx_data: &crate::data::GameData, progress: &Progress, trellis_room: bool) -> Option<&'a Item> {
    let season = world.clock.season;
    let day = world.clock.day;
    // (not while the statue of blessings waits for its fiber: the packets are made into fiber seeds then)
    let mixed = || world.items().find(|i| mixed_grow(&world.clock) && MIXED_SEEDS.contains(&i.id.as_str()) && !crate::plan::goals::fiber::saves_mixed(progress));
    world
        .items()
        .filter(|i| i.is_seed())
        // (taro tubers are the greenhouse's while the solar panel's order waits on them)
        .filter(|i| !((i.id == crate::tasks::town::glass::TUBER || i.id == crate::tasks::town::glass::PINE_SEED) && crate::plan::goals::panel::wanted(progress)))
        .filter(|i| ctx_data.crops.by_seed(&i.id).is_some_and(|c| c.harvests(c.days_available(season, day), 0.0) > 0 && (trellis_room || !c.trellis)))
        // what the shipping collection still wants goes in first, then what sells best
        .max_by_key(|i| ctx_data.crops.by_seed(&i.id).map_or((false, 0), |c| (progress.shipped.is_missing(&c.harvest), c.sell)))
        .or_else(mixed)
}

/// Every job on the farm now, with the tile it is done on.
pub fn jobs(world: &World, grid: &Grid, plot_tiles: &[Pos], seed: Option<&Item>, skip: &HashSet<Pos>) -> Vec<(Job, Pos)> {
    let mut out = Vec::new();
    let energy = world.player.energy();
    let rain = world.clock.weather.wet() || !world.here.outdoors;
    let can = world.tool(Tool::WateringCan);
    let reaps = world.items().any(|i| i.id == IRIDIUM_SCYTHE);
    // what lies on the farm: the pigs' truffles, and wild things sprung up
    if world.here.farm {
        for o in world.here.objects.iter().filter(|o| o.kind == "forage" && !skip.contains(&(o.x, o.y))) {
            out.push((Job::Harvest, (o.x, o.y)));
        }
    }
    // fruit hanging on the orchard's trees
    for t in world.here.trees.iter().filter(|t| t.kind == "fruit" && t.fruit > 0 && !skip.contains(&(t.x, t.y))) {
        out.push((Job::Harvest, (t.x, t.y)));
    }
    // the tea bushes' leaves (the last week of a season)
    if world.here.farm {
        for &b in world.here.bushes.iter().filter(|b| !skip.contains(b)) {
            out.push((Job::Harvest, b));
        }
    }
    for d in &world.here.dirt {
        let at = (d.x, d.y);
        if skip.contains(&at) {
            continue;
        }
        match &d.crop {
            Some(c) if c.dead => {
                if energy > RESERVE {
                    out.push((Job::ClearDead, at));
                }
            }
            // (with the iridium scythe every crop is reaped, several tiles a swing: picked by hand one tile at a
            // time, a field of five hundred was a three hours' morning and still "out of time" at noon)
            Some(c) if c.ready => out.push((if c.scythe || reaps { Job::Scythe } else { Job::Harvest }, at)),
            Some(_) if !d.watered && !rain && can.is_some() && energy > RESERVE => out.push((Job::Water, at)),
            _ => {}
        }
    }
    // the ground for the seeds the day's purse will buy is broken in the morning, before they are bought: they go in
    // in the evening, when there is no strength left to break it (and a day's growth was lost to that, twice)
    let empty = plot_tiles.iter().filter(|p| world.here.dirt_at(p.0, p.1).is_some_and(|d| d.crop.is_none())).count();
    let afford = (world.player.money.max(0) as usize * 9 / 10) / SEED_PRICE;
    let ahead = if seed.is_none() && world.here.farm && world.clock.time < 900 && world.clock.season != crate::world::Season::Winter && world.clock.days_left() >= 4 {
        afford.min(crate::plan::farming::sown_a_day(world)).saturating_sub(empty)
    } else {
        0
    };
    // (and no more ground broken than the seeds in hand and the day's buying will fill: with ten seeds carried, all
    // two thousand bare tiles of a spring plot were to be hoed, the chores were out of time at noon every day, the
    // empty tiles were never counted, and not a seed was bought for a week)
    let carried = seed.map_or(0, |s| s.stack.max(0) as usize);
    let mut to_break = carried.saturating_sub(empty) + ahead;
    if seed.is_some() || ahead > 0 {
        for &at in plot_tiles {
            if skip.contains(&at) {
                continue;
            }
            match world.here.dirt_at(at.0, at.1) {
                // (a seed set in tilled soil costs no strength: the evening's planting goes on however tired)
                Some(d) if d.crop.is_none() && seed.is_some() => out.push((Job::Plant, at)),
                Some(_) => {}
                None if energy <= BREAK_GROUND || to_break == 0 => {}
                None => {
                    let job = match grid.at(at.0, at.1) {
                        Tile::Soil if world.tool(Tool::Hoe).is_some() => Some(Job::Till),
                        // grass and weeds over tillable ground are cut before the hoe can break the soil
                        Tile::Weed | Tile::Grass => Some(Job::Clear(Tool::Weapon)),
                        Tile::Floor if grid.diggable(at.0, at.1) => Some(Job::Clear(Tool::Weapon)),
                        // (a wild tree's seed or sprout: the axe takes it out whatever its age)
                        Tile::Sprout | Tile::Twig if world.tool(Tool::Axe).is_some() => Some(Job::Clear(Tool::Axe)),
                        Tile::Stone if world.tool(Tool::Pickaxe).is_some() => Some(Job::Clear(Tool::Pickaxe)),
                        _ => None,
                    };
                    if let Some(job) = job {
                        to_break -= 1;
                        out.push((job, at));
                    }
                }
            }
        }
    }
    out
}

/// The nearest tile to fill the watering can at that can be stood beside. (A pond's open water is often out of reach
/// behind its edge tiles, which fill the can just as well.)
pub fn nearest_water(grid: &Grid, dist: &Distances) -> Option<Pos> {
    let open = (0..grid.h).flat_map(|y| (0..grid.w).map(move |x| (x, y))).filter(|(x, y)| grid.water(*x, *y));
    grid.refill.iter().copied().chain(open).filter_map(|p| dist.next_to(p).map(|d| (d, p))).min_by_key(|(d, p)| (*d, p.1, p.0)).map(|(_, p)| p)
}

/// The farm's daily work: harvest, water, clear, till and plant until the deadline.
pub struct Chores {
    /// the location worked
    pub location: String,
    /// the walk to the location or to a job
    goto: Option<GoTo>,
    /// the job being done and its tile
    job: Option<(Job, Pos)>,
    /// tries at that job from beside it
    tries: i64,
    /// tiles given up on
    skip: HashSet<Pos>,
    /// the game time (hhmm) to stop by
    deadline: i64,
    /// tool uses sent (for the log)
    pub actions: i64,
    /// looks from which next to nothing could be walked to
    blind: i64,
    /// room being made in a pack the harvest filled, and how often that was done
    tidy: Option<crate::tasks::upkeep::Tidy>,
    /// times room was made in the pack for the harvest
    tidied: i64,
}

/// Tiles within reach from where the farmer stands that say the farmer stands on real ground.
const OPEN_GROUND: usize = 20;

impl Chores {
    /// Chores on the farm.
    pub fn new(deadline: i64) -> Chores {
        Chores::at("Farm", deadline)
    }

    /// Chores on a location, such as the farm or the greenhouse.
    pub fn at(location: &str, deadline: i64) -> Chores {
        Chores { location: location.to_string(), goto: None, job: None, tries: 0, skip: HashSet::new(), deadline, actions: 0, blind: 0, tidy: None, tidied: 0 }
    }

    /// The step that does `job` on `at`, standing next to it.
    fn act(&mut self, job: Job, at: Pos, world: &World, seed: Option<&Item>) -> Step {
        let slot_of = |tool: Tool| world.tool(tool).map(|t| t.slot);
        let step = match job {
            Job::Harvest => Some(interact(at, None)),
            Job::Scythe | Job::ClearDead | Job::Clear(Tool::Weapon) => scythe(world).map(|s| use_tool(s.slot, at)).or_else(|| slot_of(Tool::Hoe).map(|s| use_tool(s, at))),
            Job::Water | Job::Refill => slot_of(Tool::WateringCan).map(|s| use_tool(s, at)),
            Job::Till => slot_of(Tool::Hoe).map(|s| use_tool(s, at)),
            Job::Clear(tool) => slot_of(tool).map(|s| use_tool(s, at)),
            Job::Plant => seed.map(|s| place(s.slot, at)),
        };
        self.actions += 1;
        step.unwrap_or_else(|| {
            self.skip.insert(at);
            Step::Wait(0.0)
        })
    }
}

impl Task for Chores {
    fn place(&self) -> Option<String> {
        Some("Farm".to_string())
    }

    fn name(&self) -> String {
        format!("chores on the {}", self.location)
    }

    fn deadline(&self) -> Option<i64> {
        Some(self.deadline)
    }

    fn step(&mut self, ctx: &mut Ctx) -> Step {
        if let Some(wait) = busy(ctx.world) {
            return wait;
        }
        if let Some(tidy) = self.tidy.as_mut() {
            match tidy.step(ctx) {
                Step::Done | Step::Fail(_) => self.tidy = None,
                other => return other,
            }
        }
        let world = ctx.world;
        if world.player.location != self.location {
            let goto = self.goto.get_or_insert_with(|| GoTo::location(&self.location));
            return match goto.step(ctx) {
                Step::Done => {
                    self.goto = None;
                    Step::Wait(0.0)
                }
                other => other,
            };
        }
        let grid = match ctx.here() {
            Ok(g) => g,
            Err(e) => return Step::Fail(e.0),
        };
        // walking to a job: keep walking unless the job is gone
        if let Some(goto) = self.goto.as_mut() {
            match goto.step(ctx) {
                Step::Done => self.goto = None,
                Step::Fail(why) => {
                    self.goto = None;
                    if let Some((_, at)) = self.job.take() {
                        self.skip.insert(at);
                    }
                    crate::log_debug!(crate::logging::Logger::new("sdvbot.farm"), "skipping a job: {why}");
                    return Step::Wait(0.0);
                }
                other => return other,
            }
        }
        let plot_tiles = plot::from_json(ctx.mem.recall("plot"));
        // a crop on a trellis is walked round, not through: it goes only in a free corner of the plot
        let corners = trellis_tiles(&plot_tiles);
        let room = corners.iter().any(|p| world.here.dirt_at(p.0, p.1).is_none_or(|d| d.crop.is_none()));
        let seed = plantable_seed(world, ctx.data, ctx.progress, room);
        let trellis = seed.is_some_and(|s| ctx.data.crops.by_seed(&s.id).is_some_and(|c| c.trellis));
        let tiles: Vec<Pos> = if trellis { plot_tiles.iter().copied().filter(|p| corners.contains(p)).collect() } else { plot_tiles.clone() };
        // the job in hand: done once the tile no longer needs it
        let all = jobs(world, &grid, &tiles, seed, &self.skip);
        // (a full pack before any harvest left: a crop cut with the scythe falls to the ground and is not taken, and
        // no try "fails" to call for the tidy below. Sixty-five "Inventory Full" in a season of mornings, the animals'
        // round having filled the pack just before)
        // (one slot left is full enough: a harvest may bring two things, a crop and what came with it)
        if world.free_slots() <= 1 && self.tidied < HARVEST_TIDIES && self.job.is_none() && all.iter().any(|(j, _)| *j == Job::Harvest) {
            self.tidied += 1;
            crate::log_info!(crate::logging::Logger::new("sdvbot.farm"), "the pack is full before the harvest: making room");
            let keep = crate::plan::keep::Keep::build(world, ctx.data, ctx.progress, !ctx.mem.recall("chest").is_null());
            self.tidy = Some(crate::tasks::upkeep::Tidy::with_room(keep, 4));
            return Step::Wait(0.0);
        }
        if let Some((job, at)) = self.job {
            let still = job == Job::Refill || all.iter().any(|(j, p)| *j == job && *p == at);
            if !still {
                self.job = None;
                self.tries = 0;
            } else if distance(world.player.pos(), at) == 1 {
                self.tries += 1;
                // a harvest the pack has no slot for (a crop's gold-starred ones want a slot of their own): the bin
                // and the chest are a few steps off, and the crop left standing is lost when the season turns
                // (after the first try the pack turned away, not the fourth: each try is an "Inventory Full", and the
                // chores were thirteen hundred of them)
                if self.tries > 1 && job == Job::Harvest && world.free_slots() <= 0 && self.tidied < HARVEST_TIDIES {
                    self.tidied += 1;
                    self.tries = 0;
                    self.job = None;
                    crate::log_info!(crate::logging::Logger::new("sdvbot.farm"), "the pack is full in the middle of the harvest: making room");
                    let keep = crate::plan::keep::Keep::build(world, ctx.data, ctx.progress, !ctx.mem.recall("chest").is_null());
                    self.tidy = Some(crate::tasks::upkeep::Tidy::new(keep, false));
                    return Step::Wait(0.0);
                }
                if self.tries > 3 {
                    self.skip.insert(at);
                    self.job = None;
                    self.tries = 0;
                    return Step::Wait(0.0);
                }
                if job == Job::Refill {
                    self.job = None;
                }
                ctx.maps.touch(&self.location);
                return self.act(job, at, world, seed);
            }
        }
        let dist = Distances::new(&grid, world.player.pos(), &Avoid::none());
        // the watering can is empty and there is watering to do: fill it first
        let can_empty = world.tool(Tool::WateringCan).is_some_and(|c| c.water <= 0 && c.water_max > 0);
        if can_empty && all.iter().any(|(j, _)| *j == Job::Water) {
            match nearest_water(&grid, &dist) {
                Some(water) => {
                    self.job = Some((Job::Refill, water));
                    self.goto = Some(GoTo::next_to(&self.location, water));
                    return Step::Wait(0.0);
                }
                None => {
                    crate::log_warning!(crate::logging::Logger::new("sdvbot.farm"), "the watering can is empty and no water is in reach");
                    // no water in reach: water nothing today
                    for (j, p) in &all {
                        if *j == Job::Water {
                            self.skip.insert(*p);
                        }
                    }
                }
            }
        }
        let Some(rank) = all.iter().filter(|(j, _)| !(*j == Job::Water && can_empty)).map(|(j, _)| j.rank()).min() else {
            // how much of the plot stands empty can only be seen from the farm: note it for the seed shopping
            if self.location == "Farm" {
                let free = crate::plan::farming::free_tiles(world, &plot_tiles);
                // (and how many of them a sprinkler waters: a crop not worth the can each morning still goes there)
                let fed: HashSet<Pos> = crate::plan::irrigation::MAKES.iter().flat_map(|m| m.placed(ctx.mem).into_iter().flat_map(move |b| m.watered(b))).collect();
                let fed_tiles: Vec<Pos> = plot_tiles.iter().copied().filter(|p| fed.contains(p)).collect();
                let free_fed = crate::plan::farming::free_tiles(world, &fed_tiles);
                ctx.mem.note(FREE_TILES, serde_json::json!([ctx.mem.day, free, free_fed]));
                let mut growing: Vec<&str> = world.here.dirt.iter().filter_map(|d| d.crop.as_ref().filter(|c| !c.dead).map(|c| c.seed.as_str())).collect();
                // (one entry a plant: the planner counts how many of a crop stand)
                growing.sort_unstable();
                ctx.mem.note(crate::plan::farming::GROWING, serde_json::json!(growing));
                // (kept on disk: a bot restarted later in the day knows the round was made)
                ctx.mem.save();
                // (for the log: an evening's planting that planted nothing says here why)
                let tilled = plot_tiles.iter().filter(|p| world.here.dirt_at(p.0, p.1).is_some_and(|d| d.crop.is_none())).count();
                crate::log_info!(
                    crate::logging::Logger::new("sdvbot.farm"),
                    "chores done: {} tool uses, {free} of {} plot tiles empty ({tilled} of them tilled), seed in hand {:?}, energy {:.0}%, {} tiles skipped",
                    self.actions,
                    plot_tiles.len(),
                    seed.map(|s| s.name.as_str()),
                    world.player.energy() * 100.0,
                    self.skip.len()
                );
            }
            return Step::Done;
        };
        let candidates: Vec<&(Job, Pos)> = all.iter().filter(|(j, _)| j.rank() == rank && !(*j == Job::Water && can_empty)).collect();
        let Some((&(job, at), _)) = dist.nearest_next_to(candidates, |(_, p)| *p) else {
            // (a farmer just through the gate may stand, for a look or two, where the tile map has no ground: "nothing
            // in reach" from there says nothing about the jobs. An evening's planting was given up on arrival that way,
            // twenty-one seeds in the pack)
            if dist.reachable().count() < OPEN_GROUND && self.blind < 30 {
                self.blind += 1;
                return Step::Wait(0.2);
            }
            // none of them can be reached
            for (_, p) in all.iter().filter(|(j, _)| j.rank() == rank) {
                self.skip.insert(*p);
            }
            return Step::Wait(0.0);
        };
        self.job = Some((job, at));
        self.tries = 0;
        if distance(world.player.pos(), at) == 1 {
            ctx.maps.touch(&self.location);
            return self.act(job, at, world, seed);
        }
        self.goto = Some(GoTo::next_to(&self.location, at));
        Step::Wait(0.0)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn world(stamina: f64, weather: &str) -> World {
        World::parse(&json!({
            "ready": true,
            "time": {"time": 700, "day": 2, "season": "spring", "weather": weather},
            "player": {"location": "Farm", "x": 5, "y": 5, "stamina": stamina, "max_stamina": 270, "can_move": true},
            "inventory": [
                {"slot": 0, "id": "(T)Hoe", "type": "tool", "tool": "Hoe"},
                {"slot": 1, "id": "(T)WateringCan", "type": "tool", "tool": "WateringCan", "water": 40, "water_max": 40},
                {"slot": 2, "id": "(T)Pickaxe", "type": "tool", "tool": "Pickaxe"},
                {"slot": 3, "id": "(W)47", "name": "Scythe", "type": "tool"},
                {"slot": 4, "id": "(O)472", "name": "Parsnip Seeds", "type": "object", "category": -74, "stack": 5}
            ],
            "here": {"name": "Farm", "farm": true, "outdoors": true, "dirt": [
                {"x": 6, "y": 5, "watered": false, "crop": {"seed": "472", "harvest": "24", "ready": false}},
                {"x": 7, "y": 5, "watered": false, "crop": {"seed": "472", "harvest": "24", "ready": true}},
                {"x": 8, "y": 5, "watered": true, "crop": {"seed": "472", "dead": true}},
                {"x": 5, "y": 6, "watered": false}
            ]}
        }))
    }

    fn grid() -> Grid {
        Grid::from_rows("Farm", &["##########", "#~.......#", "#........#", "#........#", "#.,S.....#", "#....===.#", "#....=...#", "##########"])
    }

    #[test]
    fn trellis_crops_go_in_corners() {
        let plot: Vec<Pos> = (0..3).flat_map(|x| (0..3).map(move |y| (x, y))).collect();
        let c = trellis_tiles(&plot);
        assert_eq!(c.len(), 4);
        assert!(c.contains(&(0, 0)) && c.contains(&(2, 2)) && !c.contains(&(1, 1)) && !c.contains(&(1, 0)));
    }

    #[test]
    fn finds_every_kind_of_job() {
        let w = world(270.0, "sun");
        let seed = w.items().find(|i| i.is_seed());
        let plot = vec![(2, 4), (3, 4), (5, 6)];
        let j = jobs(&w, &grid(), &plot, seed, &HashSet::new());
        assert!(j.contains(&(Job::Water, (6, 5))));
        assert!(j.contains(&(Job::Harvest, (7, 5))));
        assert!(j.contains(&(Job::ClearDead, (8, 5))));
        assert!(j.contains(&(Job::Till, (2, 4))));
        assert!(j.contains(&(Job::Clear(Tool::Pickaxe), (3, 4))));
        assert!(j.contains(&(Job::Plant, (5, 6))));
    }

    #[test]
    fn rain_waters_and_tiredness_stops_the_digging() {
        let w = world(270.0, "rain");
        let j = jobs(&w, &grid(), &[(2, 4)], w.items().find(|i| i.is_seed()), &HashSet::new());
        assert!(!j.iter().any(|(k, _)| *k == Job::Water));
        let tired = world(60.0, "sun");
        let j = jobs(&tired, &grid(), &[(2, 4)], tired.items().find(|i| i.is_seed()), &HashSet::new());
        assert!(j.iter().any(|(k, _)| *k == Job::Water));
        assert!(!j.iter().any(|(k, _)| *k == Job::Till), "no new ground below the break-ground reserve");
        let spent = world(10.0, "sun");
        let j = jobs(&spent, &grid(), &[], None, &HashSet::new());
        assert_eq!(j, vec![(Job::Harvest, (7, 5))], "only harvesting when spent");
    }

    #[test]
    fn grass_on_the_plot_is_cut() {
        let mut g = grid();
        g.diggable[(4 * g.w + 4) as usize] = true;
        let w = world(270.0, "rain");
        let j = jobs(&w, &g, &[(4, 4)], w.items().find(|i| i.is_seed()), &HashSet::new());
        assert!(j.contains(&(Job::Clear(Tool::Weapon), (4, 4))));
    }

    #[test]
    fn truffles_on_the_farm_are_picked_up() {
        let mut w = world(270.0, "rain");
        w.here.objects = World::parse(&json!({"here": {"objects": [{"x": 3, "y": 3, "kind": "forage", "id": "(O)430"}]}})).here.objects;
        assert!(jobs(&w, &grid(), &[], None, &HashSet::new()).contains(&(Job::Harvest, (3, 3))));
    }

    #[test]
    fn water_for_the_can() {
        let g = grid();
        let d = Distances::new(&g, (5, 5), &Avoid::none());
        assert_eq!(nearest_water(&g, &d), Some((1, 1)));
    }
}
