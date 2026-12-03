//! The Lost and Found at the mayor's: a tool thrown away comes back there (a hoe went so, and with no hoe to break the
//! soil a field of nineteen hundred sprinkled tiles stood unplanted for a year). What lies there is taken back.

use serde_json::json;

use crate::tasks::{busy, interact, Ctx, GoTo, Step, Task};
use crate::world::map::distance;
use crate::world::Pos;

/// The log of the Lost and Found errand.
const LOG: crate::logging::Logger = crate::logging::Logger::new("sdvbot.lost");

/// The mayor's house, and the Lost and Found box in it.
pub const MANOR: &str = "ManorHouse";
/// The Lost and Found box in the mayor's house.
pub const BOX: Pos = (4, 5);
/// The hours the mayor's door is open (`LockedDoorWarp ... 830 2200`).
pub const OPENS: i64 = 830;
/// As many of a thing as the box holds.
const ALL: i64 = 999;
/// Presses of the box that open nothing before the errand is given up.
const PRESSES: i64 = 4;

/// Open the Lost and Found and take everything in it.
pub struct LostAndFound {
    /// the walk to the box
    goto: Option<GoTo>,
    /// presses of the box so far
    presses: i64,
    /// whether everything has been taken out
    grabbed: bool,
    /// the tools already taken out of the box
    taken: Vec<String>,
}

impl LostAndFound {
    /// The errand with nothing taken yet.
    pub fn new() -> LostAndFound {
        LostAndFound { goto: None, presses: 0, grabbed: false, taken: Vec::new() }
    }
}

impl Default for LostAndFound {
    fn default() -> Self {
        LostAndFound::new()
    }
}

impl Task for LostAndFound {
    fn name(&self) -> String {
        "take back what lies in the Lost and Found".to_string()
    }

    fn place(&self) -> Option<String> {
        Some(MANOR.to_string())
    }

    fn on_menu(&mut self, ctx: &mut Ctx) -> Option<Step> {
        let menu = ctx.world.menu.as_ref()?;
        crate::log_info!(LOG, "the Lost and Found shows a {} ({:?}; choices {:?})", menu.kind, menu.text, menu.responses.iter().map(|r| r.key.as_str()).collect::<Vec<_>>());
        // (the box asks first what is to be looked at: the things it holds, "CheckDonations")
        if menu.responses.iter().any(|r| r.key == "CheckDonations") && !self.grabbed {
            if menu.opening {
                return Some(Step::Wait(0.2));
            }
            return Some(Step::act("answer", json!({ "key": "CheckDonations" })));
        }
        if menu.kind == "ItemGrabMenu" && !self.grabbed {
            self.grabbed = true;
            return Some(Step::act("grab_all", json!({})));
        }
        // (the box is a shop that asks nothing for what it holds: each thing in it is "bought", the museum's first,
        // then the tools, then the rest, as many as it holds of each)
        if menu.kind == "ShopMenu" && !self.grabbed {
            let progress = ctx.progress;
            let mut lost: Vec<(String, bool)> = progress.extra.lost_found.iter().map(|i| (i.id.clone(), i.tool)).collect();
            lost.sort_by_key(|(id, tool)| (!progress.museum.is_missing(crate::world::item::bare(id)), !*tool));
            if let Some((id, tool)) = lost.into_iter().find(|(id, _)| !self.taken.contains(id)) {
                crate::log_info!(LOG, "taking {id} back out of the Lost and Found");
                self.taken.push(id.clone());
                return Some(Step::act("buy", json!({ "id": id, "count": if tool { 1 } else { ALL } })));
            }
        }
        // (the box taken, or a notice that it is empty)
        self.grabbed = true;
        Some(Step::act("menu_close", json!({})))
    }

    fn step(&mut self, ctx: &mut Ctx) -> Step {
        if let Some(wait) = busy(ctx.world) {
            return wait;
        }
        if self.grabbed {
            return Step::Done;
        }
        let w = ctx.world;
        // (the mayor's door is locked before nine: begun early for the walk, the errand waits at it. Walked to, the
        // locked door gave "no route")
        if w.player.location != MANOR && w.clock.time < OPENS {
            return crate::tasks::wait_at_door(ctx, &mut self.goto, MANOR);
        }
        if w.player.location == MANOR && distance(w.player.pos(), BOX) <= 1 {
            self.presses += 1;
            if self.presses > PRESSES {
                return Step::Fail("the Lost and Found opened nothing".to_string());
            }
            crate::log_info!(LOG, "pressing the Lost and Found at {BOX:?} from {:?} (press {})", w.player.pos(), self.presses);
            return interact(BOX, None);
        }
        let goto = self.goto.get_or_insert_with(|| GoTo::next_to(MANOR, BOX));
        match goto.step(ctx) {
            Step::Done => {
                self.goto = None;
                Step::Wait(0.0)
            }
            other => other,
        }
    }
}
