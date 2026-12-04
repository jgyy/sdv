//! The works: halls of machines (the cellar, Robin's sheds) laid out in lanes and worked a stop at a time. At each
//! stop the bridge does for every machine in reach what a click on each would: takes what is ready, loads what stands
//! empty, or sets down the machines carried on the free tiles. A hall of a hundred and thirty kegs is some forty
//! stops, not four hundred clicks walked to one by one.

pub mod field;
pub mod layout;
pub mod round;

use std::collections::HashSet;

use serde_json::json;

use crate::nav::{Avoid, Distances};
use crate::tasks::{busy, Ctx, GoTo, Step, Task};
use crate::world::{Pos, World};
use layout::{around, Layout};

/// Where the halls' free room is noted, by location: what the planner makes machines for.
pub const ROOM: &str = "hall_room";

/// How many of its input a machine takes at once.
pub fn batch(machine: &str) -> i64 {
    match machine {
        "Dehydrator" | "Furnace" => 5,
        _ => 1,
    }
}

/// The hall's plan, from the room's map.
fn plan(ctx: &mut Ctx, location: &str) -> Result<Layout, String> {
    let grid = ctx.grid(location).map_err(|e| e.0)?;
    layout::layout(&grid).ok_or_else(|| format!("{location} has no way in to lay a hall out from"))
}

/// The stop worth walking to next: the lane tile whose reach holds the most `jobs`, less a third of a job for every
/// step to it.
fn best_stop(ctx: &mut Ctx, lanes: &HashSet<Pos>, jobs: &dyn Fn(Pos) -> usize, skip: &HashSet<Pos>) -> Result<Option<Pos>, String> {
    let grid = ctx.here().map_err(|e| e.0)?;
    let dist = Distances::new(&grid, ctx.world.player.pos(), &Avoid::none());
    let mut best: Option<(f64, Pos)> = None;
    for &stop in lanes.iter().filter(|s| !skip.contains(s)) {
        let n = jobs(stop);
        let Some(steps) = dist.to(stop).filter(|_| n > 0) else { continue };
        let score = n as f64 - steps as f64 / 3.0;
        if best.is_none_or(|(b, at)| score > b || score == b && (stop.1, stop.0) < (at.1, at.0)) {
            best = Some((score, stop));
        }
    }
    Ok(best.map(|(_, at)| at))
}

/// The walk along a hall's lanes to a stop: one walk sent along the lane's own free tiles and waited out (the bridge
/// wakes the bot when it ends), not the cross-country walker's round of looks for every three tiles.
#[derive(Default)]
struct Lane {
    /// the stop the walk in hand goes to, and how often it was sent
    to: Option<(Pos, i64)>,
    /// the cross-country walker, once the plain walk has failed
    goto: Option<GoTo>,
}

impl Lane {
    /// The step that brings the farmer to `stop`; `None` once there.
    fn step(&mut self, ctx: &mut Ctx, location: &str, stop: Pos) -> Result<Option<Step>, String> {
        let at = ctx.world.player.pos();
        if at == stop {
            *self = Lane::default();
            return Ok(None);
        }
        if let Some(goto) = self.goto.as_mut() {
            return match goto.step(ctx) {
                Step::Done => {
                    self.goto = None;
                    Ok(Some(Step::Wait(0.0)))
                }
                Step::Fail(why) => Err(why),
                other => Ok(Some(other)),
            };
        }
        let sent = self.to.filter(|(to, _)| *to == stop).map_or(0, |(_, n)| n);
        if sent > 0 && ctx.world.player.walking {
            return Ok(Some(Step::Wait(0.5)));
        }
        let grid = ctx.here().map_err(|e| e.0)?;
        let path = crate::nav::path_to(&grid, at, stop, &Avoid::none()).filter(|p| !p.is_empty() && sent < 3);
        let Some(path) = path else {
            self.goto = Some(GoTo::tile(location, stop));
            return Ok(Some(Step::Wait(0.0)));
        };
        self.to = Some((stop, sent + 1));
        let tiles: Vec<[i64; 2]> = path.iter().map(|p| [p.0, p.1]).collect();
        Ok(Some(Step::act("walk", json!({ "path": tiles }))))
    }
}

/// Take up the things standing on some tiles (the field's sprinklers, where a shed is to stand): a blow of the
/// pickaxe lifts each into the pack.
pub struct Lift {
    /// the location
    location: String,
    /// the tiles still to clear
    tiles: Vec<Pos>,
    /// the walk in hand
    goto: Option<GoTo>,
    /// blows at the tile in hand
    blows: i64,
}

/// Blows of the pickaxe at one thing before it is left standing.
const LIFT_BLOWS: i64 = 4;

impl Lift {
    /// Take up what stands on `tiles` of `location`.
    pub fn new(location: &str, tiles: Vec<Pos>) -> Lift {
        Lift { location: location.to_string(), tiles, goto: None, blows: 0 }
    }
}

impl Task for Lift {
    fn place(&self) -> Option<String> {
        Some(self.location.clone())
    }

    fn name(&self) -> String {
        format!("take up {} things in {}", self.tiles.len(), self.location)
    }

    fn step(&mut self, ctx: &mut Ctx) -> Step {
        if let Some(wait) = busy(ctx.world) {
            return wait;
        }
        if let Some(goto) = self.goto.as_mut() {
            match goto.step(ctx) {
                Step::Done => self.goto = None,
                Step::Fail(why) if ctx.world.player.location != self.location => return Step::Fail(why),
                Step::Fail(_) => {
                    self.goto = None;
                    self.tiles.pop();
                    self.blows = 0;
                }
                other => return other,
            }
        }
        let w = ctx.world;
        if w.player.location != self.location {
            self.goto = Some(GoTo::location(&self.location));
            return Step::Wait(0.0);
        }
        // (the nearest first)
        let at = w.player.pos();
        self.tiles.sort_by_key(|t| -crate::world::map::distance(at, *t));
        let Some(&tile) = self.tiles.last() else { return Step::Done };
        if w.here.object_at(tile.0, tile.1).is_none() || self.blows >= LIFT_BLOWS || w.free_slots() == 0 {
            self.tiles.pop();
            self.blows = 0;
            return Step::Wait(0.0);
        }
        let Some(pick) = w.tool(crate::world::Tool::Pickaxe) else { return Step::Fail("no pickaxe to take things up with".to_string()) };
        if crate::world::map::distance(at, tile) == 1 {
            self.blows += 1;
            ctx.maps.touch(&self.location);
            return crate::tasks::use_tool(pick.slot, tile);
        }
        self.goto = Some(GoTo::next_to(&self.location, tile));
        Step::Wait(0.0)
    }
}

/// Note how many machine tiles of a hall stand free.
fn note_room(ctx: &mut Ctx, location: &str, plan: &Layout) {
    let free = plan.machines.iter().filter(|m| ctx.world.here.object_at(m.0, m.1).is_none()).count();
    let mut rooms = ctx.mem.recall(ROOM).as_object().cloned().unwrap_or_default();
    rooms.insert(location.to_string(), json!(free));
    ctx.mem.note(ROOM, serde_json::Value::Object(rooms));
}

/// Tend a hall: take what its machines have ready and load the empty ones with what is carried for them.
pub struct Tend {
    /// the hall's location
    pub location: String,
    /// what each kind of machine is fed: (machine name, qualified item id), the first carried wins
    pub feeds: Vec<(String, String)>,
    /// rounds made again while machines are within this many game minutes of ready (the seed makers' twenty)
    pub again_within: i64,
    /// the walk in hand
    goto: Option<GoTo>,
    /// the walk along the lanes, and the stop it goes to
    lane: Lane,
    /// the stop walked to
    stop: Option<Pos>,
    /// the hall's plan, once there
    plan: Option<Layout>,
    /// stops tended this round
    tended: HashSet<Pos>,
    /// stops made in all
    stops: i64,
    /// looks spent waiting for machines about to be ready
    waits: i64,
    /// rounds begun after the first
    rounds: i64,
}

/// Looks a round waits for machines about to be ready before it ends.
const WAIT_LOOKS: i64 = 60;
/// Rounds made again in one visit at most.
const ROUNDS: i64 = 12;

impl Tend {
    /// Tend the hall at `location`, feeding its machines by `feeds`.
    pub fn new(location: &str, feeds: Vec<(String, String)>) -> Tend {
        Tend { location: location.to_string(), feeds, again_within: 0, goto: None, lane: Lane::default(), stop: None, plan: None, tended: HashSet::new(), stops: 0, waits: 0, rounds: 0 }
    }

    /// Rounds are made again while a machine is within `minutes` of ready and something is carried to load it with.
    pub fn again_within(mut self, minutes: i64) -> Tend {
        self.again_within = minutes;
        self
    }

    /// Is there a load carried for this kind of machine?
    fn load_for(&self, w: &World, machine: &str) -> bool {
        self.feeds.iter().any(|(m, id)| m == machine && w.count_one_quality(id) >= batch(machine))
    }

    /// The machines within a stop's reach that want a hand: something ready (with room for it), or empty with a
    /// load carried.
    fn jobs(&self, w: &World, stop: Pos) -> usize {
        around(stop)
            .filter_map(|p| w.here.object_at(p.0, p.1))
            .filter(|o| o.kind == "machine" && o.name != "Cask")
            .filter(|o| if o.ready { w.free_slots() > 0 || o.held.as_ref().is_some_and(|h| w.count(h) > 0) } else { o.held.is_none() && o.minutes <= 0 && self.load_for(w, &o.name) })
            .count()
    }
}

impl Task for Tend {
    fn place(&self) -> Option<String> {
        Some(self.location.clone())
    }

    fn name(&self) -> String {
        format!("tend the hall in {}", self.location)
    }

    fn achieved(&self) -> Option<i64> {
        Some(self.stops)
    }

    fn step(&mut self, ctx: &mut Ctx) -> Step {
        if let Some(wait) = busy(ctx.world) {
            return wait;
        }
        if let Some(goto) = self.goto.as_mut() {
            match goto.step(ctx) {
                Step::Done => self.goto = None,
                Step::Fail(why) if ctx.world.player.location != self.location => return Step::Fail(why),
                Step::Fail(_) => self.goto = None,
                other => return other,
            }
        }
        if ctx.world.player.location != self.location {
            self.goto = Some(GoTo::location(&self.location));
            return Step::Wait(0.0);
        }
        if self.plan.is_none() {
            match plan(ctx, &self.location) {
                Ok(p) => self.plan = Some(p),
                Err(why) => return Step::Fail(why),
            }
        }
        let Some(plan) = self.plan.clone() else { return Step::Fail("no plan of the hall".to_string()) };
        if let Some(stop) = self.stop {
            match self.lane.step(ctx, &self.location, stop) {
                Ok(Some(step)) => return step,
                Ok(None) => self.stop = None,
                Err(_) => {
                    // (a stop that cannot be walked to is left for this round)
                    self.stop = None;
                    self.tended.insert(stop);
                }
            }
        }
        let w = ctx.world;
        let at = w.player.pos();
        // standing at a stop with work in reach: one request does it all
        if plan.lanes.contains(&at) && !self.tended.contains(&at) && self.jobs(w, at) > 0 {
            self.tended.insert(at);
            self.stops += 1;
            let mut feeds = serde_json::Map::new();
            for (machine, id) in &self.feeds {
                if let Some(list) = feeds.entry(machine.clone()).or_insert_with(|| json!([])).as_array_mut() {
                    list.push(json!(id));
                }
            }
            return Step::act("tend", json!({ "feeds": feeds }));
        }
        let jobs = |stop: Pos| self.jobs(w, stop);
        match best_stop(ctx, &plan.lanes, &jobs, &self.tended) {
            Err(why) => Step::Fail(why),
            Ok(Some(stop)) => {
                self.stop = Some(stop);
                Step::Wait(0.0)
            }
            Ok(None) => {
                // a round is done: another once the machines about to be ready are, while there is something to load
                if self.again_within > 0 && self.rounds < ROUNDS {
                    let work = plan.lanes.iter().any(|s| self.jobs(w, *s) > 0);
                    let soon = w.here.objects.iter().any(|o| o.kind == "machine" && !o.ready && o.minutes > 0 && o.minutes <= self.again_within && self.load_for(w, &o.name));
                    if work && !self.tended.is_empty() {
                        self.rounds += 1;
                        self.waits = 0;
                        self.tended.clear();
                        return Step::Wait(0.0);
                    }
                    if soon && self.waits < WAIT_LOOKS {
                        self.waits += 1;
                        return Step::Wait(1.0);
                    }
                }
                note_room(ctx, &self.location, &plan);
                let (ready, empty) =
                    w.here.objects.iter().filter(|o| o.kind == "machine").fold((0, 0), |a, o| (a.0 + i64::from(o.ready), a.1 + i64::from(!o.ready && o.held.is_none() && o.minutes <= 0)));
                crate::log_info!(crate::logging::Logger::new("sdvbot.works"), "{}: {} stops; left {ready} ready and {empty} empty, {} slots free", self.name(), self.stops, w.free_slots());
                Step::Done
            }
        }
    }
}

/// Set the machines carried down on a hall's free tiles.
pub struct Furnish {
    /// the hall's location
    pub location: String,
    /// the machine's qualified item id
    pub id: String,
    /// the walk in hand
    goto: Option<GoTo>,
    /// the walk along the lanes, and the stop it goes to
    lane: Lane,
    /// the stop walked to
    stop: Option<Pos>,
    /// the hall's plan, once there
    plan: Option<Layout>,
    /// stops already tried
    tried: HashSet<Pos>,
    /// machines carried when the work began
    had: Option<i64>,
}

impl Furnish {
    /// Set down what is carried of `id` in the hall at `location`.
    pub fn new(location: &str, id: &str) -> Furnish {
        Furnish { location: location.to_string(), id: id.to_string(), goto: None, lane: Lane::default(), stop: None, plan: None, tried: HashSet::new(), had: None }
    }

    /// The hall's free machine tiles within a stop's reach.
    fn free(plan: &Layout, w: &World, stop: Pos) -> Vec<Pos> {
        around(stop).filter(|p| plan.machines.contains(p) && w.here.object_at(p.0, p.1).is_none()).collect()
    }
}

impl Task for Furnish {
    fn place(&self) -> Option<String> {
        Some(self.location.clone())
    }

    fn name(&self) -> String {
        format!("set up {} in {}", self.id, self.location)
    }

    fn achieved(&self) -> Option<i64> {
        self.had
    }

    fn step(&mut self, ctx: &mut Ctx) -> Step {
        if let Some(wait) = busy(ctx.world) {
            return wait;
        }
        if let Some(goto) = self.goto.as_mut() {
            match goto.step(ctx) {
                Step::Done => self.goto = None,
                Step::Fail(why) if ctx.world.player.location != self.location => return Step::Fail(why),
                Step::Fail(_) => self.goto = None,
                other => return other,
            }
        }
        let carried = ctx.world.count(&self.id);
        if carried <= 0 && self.had.is_none() {
            return Step::Fail(format!("no {} carried", self.id));
        }
        self.had.get_or_insert(carried);
        if ctx.world.player.location != self.location {
            self.goto = Some(GoTo::location(&self.location));
            return Step::Wait(0.0);
        }
        if self.plan.is_none() {
            match plan(ctx, &self.location) {
                Ok(p) => self.plan = Some(p),
                Err(why) => return Step::Fail(why),
            }
        }
        let Some(plan) = self.plan.clone() else { return Step::Fail("no plan of the hall".to_string()) };
        if let Some(stop) = self.stop {
            match self.lane.step(ctx, &self.location, stop) {
                Ok(Some(step)) => return step,
                Ok(None) => self.stop = None,
                Err(_) => {
                    self.stop = None;
                    self.tried.insert(stop);
                }
            }
        }
        let w = ctx.world;
        let at = w.player.pos();
        if carried > 0 && plan.lanes.contains(&at) && !self.tried.contains(&at) {
            let free = Furnish::free(&plan, w, at);
            if !free.is_empty() {
                self.tried.insert(at);
                ctx.maps.touch(&self.location);
                return Step::act("set_down", json!({ "id": self.id, "tiles": free }));
            }
        }
        let jobs = |stop: Pos| Furnish::free(&plan, w, stop).len();
        let next = if carried > 0 { best_stop(ctx, &plan.lanes, &jobs, &self.tried) } else { Ok(None) };
        match next {
            Err(why) => Step::Fail(why),
            Ok(Some(stop)) => {
                self.stop = Some(stop);
                Step::Wait(0.0)
            }
            Ok(None) => {
                note_room(ctx, &self.location, &plan);
                let free = plan.machines.iter().filter(|m| w.here.object_at(m.0, m.1).is_none()).count();
                crate::log_info!(
                    crate::logging::Logger::new("sdvbot.works"),
                    "{}: {} set down, {carried} still carried, {free} tiles free of {}",
                    self.name(),
                    self.had.unwrap_or(0) - carried,
                    plan.machines.len()
                );
                ctx.mem.save();
                Step::Done
            }
        }
    }
}
