//! The gift box in the town's walled-off east pocket (behind the JojaMart's yard): "The Alleyway Buffet", one of the
//! books of "Well-read", lies in it from the first day, the pocket shut by a big log (a steel axe) and a boulder (a
//! steel pickaxe) on its one way in. Otherwise the book comes only as the bookseller's random book, from the third
//! year, one time in eleven. (The last farm read it in its ninth year.)

use crate::tasks::{busy, interact, use_tool, Ctx, GoTo, Step, Task};
use crate::world::map::distance;
use crate::world::{Pos, Tool};

/// The log of the town errands.
const LOG: crate::logging::Logger = crate::logging::Logger::new("sdvbot.town");

/// The town, where the box is.
pub const PLACE: &str = "Town";
/// The box's tile.
pub const BOX: Pos = (123, 58);
/// What shuts the way in, in the order met from the town: (clump's top-left tile, its kind).
pub const BLOCKERS: [(Pos, &str); 2] = [((120, 68), "log"), ((120, 63), "boulder")];
/// Noted (the day) once the box is opened, or found gone.
pub const OPENED: &str = "town_gift_box";
/// Swings at one clump before the errand is given up for the day.
const SWINGS: i64 = 60;
/// Presses of the box before it is given up.
const PRESSES: i64 = 4;
/// The farmer's strength below which no more swings are made (a share of the day's).
const TIRED: f64 = 0.12;

/// The tool a clump of this kind needs, at its least level (as ResourceClump.performToolAction has it: the Mines'
/// big rocks break to any pickaxe, a boulder to a steel one, a meteorite to gold; a stump to a copper axe, a log to
/// steel). Anything else is out of reach.
pub fn tool_for(kind: &str) -> (Tool, i64) {
    match kind {
        "rock" => (Tool::Pickaxe, 0),
        "boulder" => (Tool::Pickaxe, 2),
        "meteorite" => (Tool::Pickaxe, 3),
        "stump" => (Tool::Axe, 1),
        "log" => (Tool::Axe, 2),
        _ => (Tool::Pickaxe, 9),
    }
}

/// Can the farmer's tools break everything in the way?
pub fn tools_ready(w: &crate::world::World) -> bool {
    BLOCKERS.iter().all(|(_, kind)| {
        let (tool, level) = tool_for(kind);
        w.tool(tool).is_some_and(|t| t.level >= level)
    })
}

/// Break the way into the pocket, then open the box.
pub struct PocketGift {
    /// the walk to the clump or the box
    goto: Option<GoTo>,
    /// swings at the clump in the way so far
    swings: i64,
    /// presses of the box so far
    presses: i64,
}

impl PocketGift {
    /// The errand with nothing broken yet.
    pub fn new() -> PocketGift {
        PocketGift { goto: None, swings: 0, presses: 0 }
    }

    /// The walk to beside `to`, or the next step on it.
    fn walk(&mut self, ctx: &mut Ctx, to: Pos) -> Step {
        let goto = self.goto.get_or_insert_with(|| GoTo::next_to(PLACE, to));
        match goto.step(ctx) {
            Step::Done => {
                self.goto = None;
                Step::Wait(0.0)
            }
            other => other,
        }
    }
}

impl Default for PocketGift {
    fn default() -> Self {
        PocketGift::new()
    }
}

impl Task for PocketGift {
    fn name(&self) -> String {
        "open the gift box in the town's east pocket".to_string()
    }

    fn place(&self) -> Option<String> {
        Some(PLACE.to_string())
    }

    fn step(&mut self, ctx: &mut Ctx) -> Step {
        if let Some(wait) = busy(ctx.world) {
            return wait;
        }
        let w = ctx.world;
        if w.player.location != PLACE {
            // (to the first one's bottom row, from the south: its top is inside the shut corridor)
            let (at, _) = BLOCKERS[0];
            return self.walk(ctx, (at.0, at.1 + 1));
        }
        // what still stands in the way, in order
        if let Some(c) = BLOCKERS.iter().find_map(|(at, _)| w.here.clumps.iter().find(|c| (c.x, c.y) == *at)) {
            let (tool, level) = tool_for(&c.kind);
            let Some(slot) = w.tool(tool).filter(|t| t.level >= level).map(|t| t.slot) else {
                return Step::Fail(format!("the {} in the way takes a better {tool:?}", c.kind));
            };
            if w.player.energy() < TIRED {
                return Step::Fail(format!("too tired to break the {}", c.kind));
            }
            // (struck from below: the way in comes from the south)
            let target = (c.x, c.y + c.h - 1);
            if distance(w.player.pos(), target) <= 1 {
                self.swings += 1;
                if self.swings > SWINGS {
                    return Step::Fail(format!("the {} at {:?} would not break", c.kind, (c.x, c.y)));
                }
                ctx.maps.touch(PLACE);
                return use_tool(slot, target);
            }
            return self.walk(ctx, target);
        }
        if w.here.object_at(BOX.0, BOX.1).is_none() {
            crate::log_info!(LOG, "the gift box in the town's east pocket is opened");
            ctx.mem.note(OPENED, serde_json::json!(w.clock.days_played));
            ctx.mem.save();
            return Step::Done;
        }
        if distance(w.player.pos(), BOX) <= 1 {
            self.presses += 1;
            if self.presses > PRESSES {
                return Step::Fail(format!("the gift box at {BOX:?} would not open"));
            }
            ctx.maps.touch(PLACE);
            return interact(BOX, None);
        }
        self.walk(ctx, BOX)
    }
}

/// A one-time gift box the game sets down in a place when it is walked into (the Adventurer's Guild has one for
/// "Mapping Cave Systems", a book of "Well-read", at (10, 4) from the first visit): walked to and pressed until it
/// is gone, then noted under `key` so it is not gone for again.
pub struct GiftBox {
    /// what the errand is called
    label: String,
    /// the place the box is in
    place: String,
    /// the box's tile
    at: Pos,
    /// the memory key the day is noted under once it is gone
    key: String,
    /// the walk to the box
    goto: Option<GoTo>,
    /// presses of the box so far
    presses: i64,
    /// whether the place has been given one more look after arriving
    looked: bool,
    /// a door on the way that opens to a press once the game's condition holds (the Guild's back room: a thousand
    /// monsters slain), and the tile it is pressed from; presses of it so far
    door: Option<(Pos, Pos)>,
    /// presses of the door so far
    knocks: i64,
}

impl GiftBox {
    /// The errand `label` for the box at `at` in `place`, noted under `key` when it is gone.
    pub fn new(label: &str, place: &str, at: Pos, key: &str) -> GiftBox {
        GiftBox { label: label.to_string(), place: place.to_string(), at, key: key.to_string(), goto: None, presses: 0, looked: false, door: None, knocks: 0 }
    }

    /// Behind a door pressed open from `from` (its "ConditionalDoor": the bot's map draws it as wall).
    pub fn behind(mut self, door: Pos, from: Pos) -> GiftBox {
        self.door = Some((door, from));
        self
    }
}

/// Presses of a conditional door before the way is given up.
const DOOR_KNOCKS: i64 = 4;

impl Task for GiftBox {
    fn name(&self) -> String {
        self.label.clone()
    }

    fn place(&self) -> Option<String> {
        Some(self.place.clone())
    }

    fn step(&mut self, ctx: &mut Ctx) -> Step {
        if let Some(wait) = busy(ctx.world) {
            return wait;
        }
        if let Some(goto) = self.goto.as_mut() {
            match goto.step(ctx) {
                Step::Done => self.goto = None,
                // (no way to the box: the door between is pressed open first, from its own side of the room)
                Step::Fail(why) if ctx.world.player.location == self.place && self.knocks < DOOR_KNOCKS && self.door.is_some() => {
                    crate::log_info!(LOG, "{}: {why}; the door first", self.label);
                    self.goto = None;
                    let Some((door, from)) = self.door else { return Step::Wait(0.0) };
                    if ctx.world.player.pos() != from {
                        self.goto = Some(GoTo::tile(&self.place, from));
                        return Step::Wait(0.0);
                    }
                    self.knocks += 1;
                    ctx.maps.touch(&self.place);
                    return interact(door, None);
                }
                other => return other,
            }
        }
        let w = ctx.world;
        if w.player.location != self.place {
            // (into the place first, by its door: the box may lie beyond a door the map draws as wall)
            self.goto = Some(if self.door.is_some() { GoTo::location(&self.place) } else { GoTo::next_to(&self.place, self.at) });
            return Step::Wait(0.0);
        }
        // (pressed open: the way through is walked while it stands open)
        if let Some((door, from)) = self.door.filter(|_| self.knocks > 0) {
            if w.player.pos() == from {
                let beyond = (door.0 + (door.0 - from.0), door.1 + (door.1 - from.1));
                ctx.maps.touch(&self.place);
                return Step::act("walk", serde_json::json!({ "path": [[door.0, door.1], [beyond.0, beyond.1]] }));
            }
        }
        // (inside: the box is there, or it was opened long ago and the game sets none down)
        if w.here.object_at(self.at.0, self.at.1).is_none() {
            // (out of the back room again by its door, pressed open from this side: the bot's map draws it as wall,
            // and every way out from behind it would read as none)
            if let Some((door, from)) = self.door.filter(|_| self.knocks > 0) {
                let inside = (door.0 - (from.0 - door.0), door.1 - (from.1 - door.1));
                let behind = (w.player.pos().1 - door.1).signum() == (inside.1 - door.1).signum() && w.player.pos().1 != door.1;
                if behind && self.knocks < DOOR_KNOCKS * 2 {
                    if w.player.pos() != inside {
                        self.goto = Some(GoTo::tile(&self.place, inside));
                        return Step::Wait(0.0);
                    }
                    self.knocks += 1;
                    ctx.maps.touch(&self.place);
                    if self.knocks % 2 == 0 {
                        return interact(door, None);
                    }
                    return Step::act("walk", serde_json::json!({ "path": [[door.0, door.1], [from.0, from.1]] }));
                }
            }
            if !self.looked {
                // (a look more once in: the place's things are read as the farmer comes in)
                self.looked = true;
                return Step::Wait(0.3);
            }
            crate::log_info!(LOG, "{}: no box at {} {:?} (opened)", self.label, self.place, self.at);
            ctx.mem.note(&self.key, serde_json::json!(w.clock.days_played));
            ctx.mem.save();
            return Step::Done;
        }
        if distance(w.player.pos(), self.at) > 1 || w.player.pos() == self.at {
            self.goto = Some(GoTo::next_to(&self.place, self.at));
            return Step::Wait(0.0);
        }
        self.presses += 1;
        if self.presses > PRESSES {
            return Step::Fail(format!("the gift box at {} {:?} would not open", self.place, self.at));
        }
        ctx.maps.touch(&self.place);
        interact(self.at, None)
    }
}

/// What lies on the ground near the farmer (prizes that fell from a full pack: the SquidFest's booth, the mayor's
/// machine), walked up to until it is picked up or the walks run out.
pub struct Sweep {
    /// how far from the farmer something may lie to be gone for, in tiles
    reach: i64,
    /// walks made so far
    walks: i64,
}

impl Sweep {
    /// A sweep of what lies within `reach` tiles.
    pub fn new(reach: i64) -> Sweep {
        Sweep { reach, walks: 0 }
    }
}

/// Walks a sweep makes at most.
const SWEEP_WALKS: i64 = 16;

impl Task for Sweep {
    fn name(&self) -> String {
        "pick up what fell to the ground".to_string()
    }

    fn step(&mut self, ctx: &mut Ctx) -> Step {
        if let Some(wait) = busy(ctx.world) {
            return wait;
        }
        let w = ctx.world;
        let me = w.player.pos();
        let Some(&(x, y, ref id)) = w.here.debris.iter().filter(|(x, y, _)| distance(me, (*x, *y)) <= self.reach).min_by_key(|(x, y, _)| distance(me, (*x, *y))) else {
            return Step::Done;
        };
        if w.free_slots() == 0 && !w.items().any(|i| i.id == *id) {
            crate::log_info!(LOG, "no room in the pack for {id} lying at {:?}", (x, y));
            return Step::Done;
        }
        self.walks += 1;
        if self.walks > SWEEP_WALKS {
            return Step::Done;
        }
        if let Some(walk) = ctx.here().ok().and_then(|g| walk_to_reach(&g, me, (x, y))) {
            return walk;
        }
        Step::Wait(0.5)
    }
}

/// The walk to a tile from which a thing lying at `at` is drawn into the pack (the game pulls in what lies within two
/// tiles): the nearest reachable one. Prizes the mayor's machine let fall lay half inside his wall, with no walkable
/// tile beside them, and a sweep that looked only beside them never moved.
pub fn walk_to_reach(grid: &crate::world::map::Grid, me: Pos, at: Pos) -> Option<Step> {
    let dist = crate::nav::Distances::new(grid, me, &crate::nav::Avoid::none());
    let near = |p: Pos| (p.0 - at.0).pow(2) + (p.1 - at.1).pow(2) <= 2;
    if near(me) {
        return None;
    }
    let (stand, _) = (-2..=2).flat_map(|dx| (-2..=2).map(move |dy| (at.0 + dx, at.1 + dy))).filter(|p| near(*p)).filter_map(|p| dist.to(p).map(|d| (p, d))).min_by_key(|(_, d)| *d)?;
    let path = crate::nav::path_to(grid, me, stand, &crate::nav::Avoid::none())?;
    (!path.is_empty()).then(|| Step::act("walk", serde_json::json!({ "path": path.iter().map(|p| [p.0, p.1]).collect::<Vec<_>>() })))
}
