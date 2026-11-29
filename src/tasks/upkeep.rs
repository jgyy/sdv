//! The day's small jobs: ship what is to be sold, go to bed, read the mail, watch the Queen of Sauce, put things in the
//! storage chest, and walk somewhere to set off an event (the Wizard's tower, the Community Center's first visit).

use serde_json::json;

use crate::tasks::{busy, interact, Ctx, GoTo, Step, Task};
use crate::world::map::distance;
use crate::world::{Pos, World};

/// Picks inventory slots for a job (what to store).
pub type Picker = Box<dyn Fn(&World) -> Vec<i64>>;
/// Picks (slot, how many) to ship.
pub type Seller = Box<dyn Fn(&World) -> Vec<(i64, i64)>>;

fn walk(goto: &mut Option<GoTo>, ctx: &mut Ctx, target: impl FnOnce() -> GoTo) -> Option<Step> {
    let g = goto.get_or_insert_with(target);
    match g.step(ctx) {
        Step::Done => {
            *goto = None;
            None
        }
        other => Some(other),
    }
}

/// Ship what `pick` chooses through the farm's shipping bin.
pub struct Ship {
    pick: Seller,
    goto: Option<GoTo>,
    sent: bool,
}

impl Ship {
    pub fn new(pick: Seller) -> Ship {
        Ship { pick, goto: None, sent: false }
    }
}

impl Task for Ship {
    fn name(&self) -> String {
        "ship the day's goods".to_string()
    }

    fn step(&mut self, ctx: &mut Ctx) -> Step {
        if let Some(wait) = busy(ctx.world) {
            return wait;
        }
        let items = (self.pick)(ctx.world);
        if items.is_empty() || self.sent {
            return Step::Done;
        }
        let bin = match ctx.grid("Farm") {
            Ok(g) => g.spot("bin"),
            Err(e) => return Step::Fail(e.0),
        };
        let Some(bin) = bin else { return Step::Fail("no shipping bin on the farm".to_string()) };
        let w = ctx.world;
        if w.player.location == "Farm" && distance(w.player.pos(), bin) <= 1 {
            self.sent = true;
            let items: Vec<[i64; 2]> = items.iter().map(|(s, n)| [*s, *n]).collect();
            return Step::act("ship", json!({ "items": items }));
        }
        walk(&mut self.goto, ctx, || GoTo::next_to("Farm", bin)).unwrap_or(Step::Wait(0.0))
    }
}

/// Walk to the bed and sleep.
pub struct Sleep {
    goto: Option<GoTo>,
    asked: i64,
    bed_unreachable: bool,
}

impl Sleep {
    pub fn new() -> Sleep {
        Sleep { goto: None, asked: 0, bed_unreachable: false }
    }
}

impl Default for Sleep {
    fn default() -> Self {
        Sleep::new()
    }
}

impl Task for Sleep {
    fn name(&self) -> String {
        "go to bed".to_string()
    }

    fn on_menu(&mut self, ctx: &mut Ctx) -> Option<Step> {
        let menu = ctx.world.menu.as_ref()?;
        let yes = menu.responses.iter().find(|r| r.key.eq_ignore_ascii_case("yes"))?;
        Some(Step::act("answer", json!({ "key": yes.key })))
    }

    fn step(&mut self, ctx: &mut Ctx) -> Step {
        if let Some(wait) = busy(ctx.world) {
            return wait;
        }
        let bed = match ctx.grid("FarmHouse") {
            Ok(g) => g.spot("bed"),
            Err(e) => return Step::Fail(e.0),
        };
        let w = ctx.world;
        let at_home = w.player.location == "FarmHouse";
        // beside the bed (or anywhere at home when the bed cannot be reached): sleep
        let beside = bed.is_none_or(|b| distance(w.player.pos(), b) <= 1);
        if at_home && (beside || self.bed_unreachable) {
            self.asked += 1;
            if self.asked > 20 {
                return Step::Fail("could not get to sleep".to_string());
            }
            return if self.asked % 5 == 1 { Step::act("sleep", json!({})) } else { Step::Wait(0.5) };
        }
        if at_home {
            let bed = bed.unwrap_or_default();
            return match walk(&mut self.goto, ctx, || GoTo::next_to("FarmHouse", bed)) {
                Some(Step::Fail(_)) => {
                    self.goto = None;
                    self.bed_unreachable = true;
                    Step::Wait(0.0)
                }
                other => other.unwrap_or(Step::Wait(0.0)),
            };
        }
        walk(&mut self.goto, ctx, || GoTo::location("FarmHouse")).unwrap_or(Step::Wait(0.0))
    }
}

/// Read the letters in the mailbox (their items and recipes are taken when each letter closes).
pub struct Mailbox {
    goto: Option<GoTo>,
    opened: i64,
}

impl Mailbox {
    pub fn new() -> Mailbox {
        Mailbox { goto: None, opened: 0 }
    }
}

impl Default for Mailbox {
    fn default() -> Self {
        Mailbox::new()
    }
}

impl Task for Mailbox {
    fn name(&self) -> String {
        "read the mail".to_string()
    }

    fn step(&mut self, ctx: &mut Ctx) -> Step {
        if let Some(wait) = busy(ctx.world) {
            return wait;
        }
        if !ctx.world.player.has("mail_waiting") || self.opened > 12 {
            return Step::Done;
        }
        let mailbox = match ctx.grid("Farm") {
            Ok(g) => g.spot("mailbox"),
            Err(e) => return Step::Fail(e.0),
        };
        let Some(mailbox) = mailbox else { return Step::Done };
        let w = ctx.world;
        if w.player.location == "Farm" && distance(w.player.pos(), mailbox) <= 1 {
            self.opened += 1;
            return interact(mailbox, None);
        }
        walk(&mut self.goto, ctx, || GoTo::next_to("Farm", mailbox)).unwrap_or(Step::Wait(0.0))
    }
}

/// Watch the Queen of Sauce (a new recipe on Sundays, a repeat on Wednesdays).
pub struct WatchTv {
    goto: Option<GoTo>,
    watched: bool,
}

impl WatchTv {
    pub fn new() -> WatchTv {
        WatchTv { goto: None, watched: false }
    }
}

impl Default for WatchTv {
    fn default() -> Self {
        WatchTv::new()
    }
}

impl Task for WatchTv {
    fn name(&self) -> String {
        "watch the Queen of Sauce".to_string()
    }

    fn on_menu(&mut self, ctx: &mut Ctx) -> Option<Step> {
        let menu = ctx.world.menu.as_ref()?;
        let show = menu.responses.iter().find(|r| r.text.contains("Queen of Sauce") || r.key == "The")?;
        Some(Step::act("answer", json!({ "key": show.key })))
    }

    fn step(&mut self, ctx: &mut Ctx) -> Step {
        if let Some(wait) = busy(ctx.world) {
            return wait;
        }
        if self.watched {
            return Step::Done;
        }
        let tv = match ctx.grid("FarmHouse") {
            Ok(g) => g.spot("tv"),
            Err(e) => return Step::Fail(e.0),
        };
        let Some(tv) = tv else { return Step::Done };
        let w = ctx.world;
        if w.player.location == "FarmHouse" && distance(w.player.pos(), tv) <= 1 {
            self.watched = true;
            return interact(tv, None);
        }
        walk(&mut self.goto, ctx, || GoTo::next_to("FarmHouse", tv)).unwrap_or(Step::Wait(0.0))
    }
}

/// Put the slots `pick` chooses into the chest at `at` on the farm.
pub struct Store {
    pub at: Pos,
    pick: Picker,
    goto: Option<GoTo>,
    sent: bool,
}

impl Store {
    pub fn new(at: Pos, pick: Picker) -> Store {
        Store { at, pick, goto: None, sent: false }
    }
}

impl Task for Store {
    fn name(&self) -> String {
        "store things in the chest".to_string()
    }

    fn step(&mut self, ctx: &mut Ctx) -> Step {
        if let Some(wait) = busy(ctx.world) {
            return wait;
        }
        let slots = (self.pick)(ctx.world);
        if slots.is_empty() || self.sent {
            return Step::Done;
        }
        let w = ctx.world;
        if w.player.location == "Farm" && distance(w.player.pos(), self.at) <= 1 {
            self.sent = true;
            return Step::act("store", json!({"x": self.at.0, "y": self.at.1, "slots": slots}));
        }
        let at = self.at;
        walk(&mut self.goto, ctx, || GoTo::next_to("Farm", at)).unwrap_or(Step::Wait(0.0))
    }
}

/// Walk somewhere (to set off an event there) and wait out what happens.
pub struct Visit {
    goto: GoTo,
    label: String,
}

impl Visit {
    pub fn new(label: &str, goto: GoTo) -> Visit {
        Visit { goto, label: label.to_string() }
    }
}

impl Task for Visit {
    fn name(&self) -> String {
        self.label.clone()
    }

    fn step(&mut self, ctx: &mut Ctx) -> Step {
        if let Some(wait) = busy(ctx.world) {
            return wait;
        }
        self.goto.step(ctx)
    }
}
