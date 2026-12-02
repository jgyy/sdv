//! The gift box in the town's walled-off east pocket (behind the JojaMart's yard): "The Alleyway Buffet", one of the
//! books of "Well-read", lies in it from the first day, the pocket shut by a big log (a steel axe) and a boulder (a
//! steel pickaxe) on its one way in. Otherwise the book comes only as the bookseller's random book, from the third
//! year, one time in eleven. (The last farm read it in its ninth year.)

use crate::tasks::{busy, interact, use_tool, Ctx, GoTo, Step, Task};
use crate::world::map::distance;
use crate::world::{Pos, Tool};

const LOG: crate::logging::Logger = crate::logging::Logger::new("sdvbot.town");

/// Where it is, and what shuts the way in, in the order met from the town: (clump's top-left tile, its kind).
pub const PLACE: &str = "Town";
pub const BOX: Pos = (123, 58);
pub const BLOCKERS: [(Pos, &str); 2] = [((120, 68), "log"), ((120, 63), "boulder")];
/// Noted (the day) once the box is opened, or found gone.
pub const OPENED: &str = "town_gift_box";
/// Swings at one clump before the errand is given up for the day, and presses of the box.
const SWINGS: i64 = 60;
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
    goto: Option<GoTo>,
    swings: i64,
    presses: i64,
}

impl PocketGift {
    pub fn new() -> PocketGift {
        PocketGift { goto: None, swings: 0, presses: 0 }
    }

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
