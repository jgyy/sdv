//! The day's small jobs: ship what is to be sold, go to bed, read the mail, watch the Queen of Sauce, put things in the
//! storage chest, and walk somewhere to set off an event (the Wizard's tower, the Community Center's first visit).

use serde_json::json;

use crate::data::recipes::Recipe;
use crate::nav::{Avoid, Distances};
use crate::plan::keep::{Keep, CHEST_CROWDED, CHEST_SLOTS, ROOM};
use crate::tasks::{busy, interact, Ctx, GoTo, Step, Task};
use crate::world::map::distance;
use crate::world::{Grid, Pos, Storage, World};

/// Picks inventory slots for a job (what to store).
pub type Picker = Box<dyn Fn(&World) -> Vec<i64>>;
/// Picks (slot, how many) to ship.
pub type Seller = Box<dyn Fn(&World) -> Vec<(i64, i64)>>;

/// Step the walk in hand, starting one with `target` when there is none: none once it has arrived, else the step
/// to take.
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
    /// chooses what to ship: slot and count
    pick: Seller,
    /// the walk to the bin, while it lasts
    goto: Option<GoTo>,
    /// the shipping was sent
    sent: bool,
}

impl Ship {
    /// Ship what `pick` chooses.
    pub fn new(pick: Seller) -> Ship {
        Ship { pick, goto: None, sent: false }
    }
}

impl Task for Ship {
    fn place(&self) -> Option<String> {
        Some("Farm".to_string())
    }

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
    /// the walk to the bed, while it lasts
    goto: Option<GoTo>,
    /// times the bed has been asked for sleep
    asked: i64,
    /// no way to the bed was found: sleep anywhere at home
    bed_unreachable: bool,
    /// walks home that failed
    lost: i64,
}

impl Sleep {
    /// Go to bed.
    pub fn new() -> Sleep {
        Sleep { goto: None, asked: 0, bed_unreachable: false, lost: 0 }
    }
}

impl Default for Sleep {
    fn default() -> Self {
        Sleep::new()
    }
}

impl Task for Sleep {
    fn stands_by(&self) -> bool {
        true
    }

    fn place(&self) -> Option<String> {
        Some("FarmHouse".to_string())
    }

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
        match walk(&mut self.goto, ctx, || GoTo::location("FarmHouse")) {
            // no way home once it is past midnight: the game has the farmer pass out at two and wake in his bed, so
            // the errand waits for that instead of giving up and walking the same dead end again
            Some(Step::Fail(_)) if ctx.world.clock.time >= LATE_ENOUGH_TO_PASS_OUT => {
                self.goto = None;
                Step::Wait(1.0)
            }
            // a failed walk is tried again after a pause, not given up and planned anew at once
            Some(Step::Fail(_)) if self.lost < 20 => {
                self.lost += 1;
                self.goto = None;
                Step::Wait(1.0)
            }
            other => other.unwrap_or(Step::Wait(0.0)),
        }
    }
}

/// Slots the pack still holds after the evening's tidying, at most (the tools alone are eight).
const EVENING_CARRIED: i64 = 10;

/// Chests one fetch visits at most: one for every chest the farm may have, and one over.
const FETCH_PASSES: i64 = 6;

/// From here on (game time, hhmm) there is no point walking home: the farmer passes out before two.
pub const LATE_ENOUGH_TO_PASS_OUT: i64 = 2400;

/// Read the letters in the mailbox (their items and recipes are taken when each letter closes).
pub struct Mailbox {
    /// the walk to the mailbox, while it lasts
    goto: Option<GoTo>,
    /// times the mailbox has been opened
    opened: i64,
}

impl Mailbox {
    /// Read the mail.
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
    fn place(&self) -> Option<String> {
        Some("Farm".to_string())
    }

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

/// Where the day the Queen of Sauce was last watched is noted.
pub const WATCHED: &str = "tv_watched";

/// Watch the Queen of Sauce (a new recipe on Sundays, a repeat on Wednesdays): stand near the television, switch it on,
/// choose the channel and let the show run.
pub struct WatchTv {
    /// the walk to the television, while it lasts
    goto: Option<GoTo>,
    /// times the television was switched on
    sent: i64,
    /// the show has been chosen
    answered: bool,
}

impl WatchTv {
    /// Watch the Queen of Sauce.
    pub fn new() -> WatchTv {
        WatchTv { goto: None, sent: 0, answered: false }
    }
}

impl Default for WatchTv {
    fn default() -> Self {
        WatchTv::new()
    }
}

/// The floor tile within two steps of the television that is nearest.
fn viewing_spot(grid: &Grid, tv: Pos, from: Pos) -> Option<Pos> {
    let dist = Distances::new(grid, from, &Avoid::none());
    (-2..=2).flat_map(|dx| (-2..=2).map(move |dy| (tv.0 + dx, tv.1 + dy))).filter(|p| distance(*p, tv) <= 2).filter_map(|p| dist.to(p).map(|d| (d, p))).min().map(|(_, p)| p)
}

impl Task for WatchTv {
    fn stands_by(&self) -> bool {
        true
    }

    fn place(&self) -> Option<String> {
        Some("FarmHouse".to_string())
    }

    fn name(&self) -> String {
        "watch the Queen of Sauce".to_string()
    }

    fn on_menu(&mut self, ctx: &mut Ctx) -> Option<Step> {
        let menu = ctx.world.menu.as_ref()?;
        let show = menu.responses.iter().find(|r| r.text.contains("Queen of Sauce") || r.key == "The")?;
        self.answered = true;
        // (noted: a day planned anew after this does not walk home to watch it again)
        ctx.mem.note(WATCHED, json!(ctx.mem.day));
        ctx.mem.save();
        Some(Step::act("answer", json!({ "key": show.key })))
    }

    fn step(&mut self, ctx: &mut Ctx) -> Step {
        if let Some(wait) = busy(ctx.world) {
            return wait;
        }
        if self.answered {
            return Step::Done;
        }
        if self.sent > 3 {
            return Step::Fail("the television would not switch on".to_string());
        }
        let grid = match ctx.grid("FarmHouse") {
            Ok(g) => g,
            Err(e) => return Step::Fail(e.0),
        };
        let Some(tv) = grid.spot("tv") else { return Step::Done };
        let w = ctx.world;
        if w.player.location == "FarmHouse" && distance(w.player.pos(), tv) <= 2 {
            self.sent += 1;
            return Step::act("tv", json!({}));
        }
        if w.player.location != "FarmHouse" {
            return walk(&mut self.goto, ctx, || GoTo::location("FarmHouse")).unwrap_or(Step::Wait(0.0));
        }
        let Some(spot) = viewing_spot(&grid, tv, w.player.pos()) else { return Step::Fail("no floor near the television".to_string()) };
        walk(&mut self.goto, ctx, || GoTo::tile("FarmHouse", spot)).unwrap_or(Step::Wait(0.0))
    }
}

/// Put the slots `pick` chooses into the chest at `at` on the farm.
pub struct Store {
    /// the chest's tile
    pub at: Pos,
    /// chooses what to store: the backpack slots
    pick: Picker,
    /// the walk to the chest, while it lasts
    goto: Option<GoTo>,
    /// the storing was sent
    sent: bool,
}

impl Store {
    /// Put what `pick` chooses into the chest at `at`.
    pub fn new(at: Pos, pick: Picker) -> Store {
        Store { at, pick, goto: None, sent: false }
    }
}

impl Task for Store {
    fn place(&self) -> Option<String> {
        Some("Farm".to_string())
    }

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
    /// the walk to make
    goto: GoTo,
    /// what the errand is called in the log
    label: String,
}

impl Visit {
    /// Walk by `goto` and call the errand `label`.
    pub fn new(label: &str, goto: GoTo) -> Visit {
        Visit { goto, label: label.to_string() }
    }
}

impl Task for Visit {
    fn place(&self) -> Option<String> {
        self.goto.target.location().map(str::to_string)
    }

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

/// Where the farmer soaks: in the bathhouse's pool, north of the Mountain past the railroad.
pub const POOL: (&str, Pos) = ("BathHouse_Pool", (12, 15));

/// A soak in the bathhouse's pool: standing still in its water gives back energy and health, a point of each ten times
/// a second. (The way there opens on the third of the first summer.)
pub struct Soak {
    /// the walk to the pool, while it lasts
    goto: Option<GoTo>,
    /// the hour (hhmm) the soak ends at the latest
    until: i64,
    /// energy and health when the farmer stepped in
    before: Option<(f64, i64)>,
    /// energy and health gained so far
    gained: i64,
}

impl Soak {
    /// Soak in the pool until `until` (hhmm) or until strength and health are full.
    pub fn new(until: i64) -> Soak {
        Soak { goto: None, until, before: None, gained: 0 }
    }
}

impl Task for Soak {
    fn stands_by(&self) -> bool {
        true
    }

    fn place(&self) -> Option<String> {
        Some(POOL.0.to_string())
    }

    fn name(&self) -> String {
        "soak in the bathhouse".to_string()
    }

    fn achieved(&self) -> Option<i64> {
        Some(self.gained)
    }

    fn step(&mut self, ctx: &mut Ctx) -> Step {
        if let Some(wait) = busy(ctx.world) {
            return wait;
        }
        let p = &ctx.world.player;
        if p.location == POOL.0 && p.pos() == POOL.1 {
            let (energy, health) = *self.before.get_or_insert((p.stamina, p.health));
            self.gained = (p.stamina - energy) as i64 + p.health - health;
            let full = p.stamina >= p.max_stamina - 1.0 && p.health >= p.max_health;
            if full || ctx.world.clock.time >= self.until {
                crate::log_info!(crate::logging::Logger::new("sdvbot"), "soaked: energy {energy:.0} -> {:.0}, health {health} -> {}", p.stamina, p.health);
                return Step::Done;
            }
            return Step::Wait(1.0);
        }
        walk(&mut self.goto, ctx, || GoTo::tile(POOL.0, POOL.1)).unwrap_or(Step::Wait(0.0))
    }
}

/// The farm's storage chest: the one remembered if it stands, else any chest on the farm.
pub fn farm_chest(ctx: &mut Ctx) -> Option<Pos> {
    let chests = ctx.game.chests().ok()?;
    let on_farm: Vec<Pos> = crate::world::Storage::parse(&chests).map(|s| s.chests).unwrap_or_default();
    let remembered = ctx.mem.recall_as::<Pos>("chest");
    remembered.filter(|p| on_farm.contains(p)).or_else(|| on_farm.first().copied())
}

/// Throw away what a crowded chest need not hold.
struct ClearChest {
    /// the chest's tile
    at: Pos,
    /// the walk to the chest, while it lasts
    goto: Option<GoTo>,
    /// the throwing away was sent
    sent: bool,
}

impl ClearChest {
    /// Throw away the junk the crowded chest holds.
    fn step(&mut self, ctx: &mut Ctx) -> Step {
        if self.sent {
            return Step::Done;
        }
        let w = ctx.world;
        if w.player.location == "Farm" && distance(w.player.pos(), self.at) <= 1 {
            let slots = ctx.game.chests().ok().and_then(|v| Storage::parse(&v)).map(|s| Keep::chest_junk(ctx.world, &s, self.at)).unwrap_or_default();
            self.sent = true;
            if slots.is_empty() {
                return Step::Done;
            }
            return Step::act("chest_trash", json!({"x": self.at.0, "y": self.at.1, "slots": slots}));
        }
        let at = self.at;
        walk(&mut self.goto, ctx, || GoTo::next_to("Farm", at)).unwrap_or(Step::Wait(0.0))
    }
}

/// The part of the tidying in hand.
enum Stage {
    /// throwing away what a crowded chest need not hold
    Clear(ClearChest),
    /// shipping what is to be sold
    Ship(Ship),
    /// putting things in a chest
    Store(Store),
}

/// Make room in the backpack: throw the junk away, ship what is to be sold (and, with no chest, what can best be
/// spared), then put what is wanted least soon in the chest. In the evening everything to be sold is shipped even when
/// there is room.
pub struct Tidy {
    /// what to throw away, sell and keep
    keep: Keep,
    /// the evening's round: everything to be sold is shipped
    evening: bool,
    /// the part in hand
    stage: Option<Stage>,
    /// the farm's chest, once looked for (none inside: no chest stands)
    chest: Option<Option<Pos>>,
    /// times junk has been thrown away
    trashes: i64,
    /// free slots in the backpack when the errand began
    start_free: Option<i64>,
    /// free slots in the backpack at the last look
    free: i64,
    /// the shipping is done and the storing begun
    stored: bool,
    /// the crowded chests have been looked over
    cleared: bool,
    /// chests still to put things in: (chest, backpack slots)
    stores: Vec<(Pos, Vec<i64>)>,
    /// slots to leave free, when more than usual are wanted (the animal round: a slot for each kind of produce)
    room: Option<i64>,
}

impl Tidy {
    /// Tidy the backpack with this `keep`, as the evening's round when `evening` is set.
    pub fn new(keep: Keep, evening: bool) -> Tidy {
        Tidy { keep, evening, stage: None, chest: None, trashes: 0, start_free: None, free: 0, stored: false, cleared: false, stores: Vec::new(), room: None }
    }

    /// Room for `room` slots made, not the usual few.
    pub fn with_room(keep: Keep, room: i64) -> Tidy {
        let mut t = Tidy::new(keep, false);
        t.room = Some(room);
        t
    }
}

impl Tidy {
    /// Begin putting things in the next chest on the list, if there is one.
    fn next_store(&mut self) {
        self.stage = self.stores.pop().map(|(at, slots)| Stage::Store(Store::new(at, Box::new(move |_| slots.clone()))));
    }
}

impl Task for Tidy {
    fn place(&self) -> Option<String> {
        Some("Farm".to_string())
    }

    fn name(&self) -> String {
        if self.evening {
            "ship the day's goods".to_string()
        } else {
            "make room in the backpack".to_string()
        }
    }

    fn achieved(&self) -> Option<i64> {
        Some(self.free - self.start_free.unwrap_or(self.free))
    }

    fn step(&mut self, ctx: &mut Ctx) -> Step {
        self.free = ctx.world.free_slots();
        self.start_free.get_or_insert(self.free);
        if let Some(wait) = busy(ctx.world) {
            return wait;
        }
        let trash = self.keep.trash(ctx.world);
        if !trash.is_empty() && self.trashes < 3 {
            self.trashes += 1;
            return Step::act("trash", json!({ "slots": trash }));
        }
        let chest = match self.chest {
            Some(c) => c,
            None => {
                let c = farm_chest(ctx);
                self.chest = Some(c);
                c
            }
        };
        // (away from the farm an errand's "make room" is no reason to walk home while a slot is free: bait that stacks
        // on the bait carried was walked home for from the town square, an hour each way, and Willy had shut. At home
        // the bin and the chest are a few steps off, and the usual room is made)
        let home = crate::world::at_home(&ctx.world.player.location);
        let room = self.room.unwrap_or(if self.evening {
            ROOM + 2
        } else if home {
            ROOM
        } else {
            1
        });
        if self.stage.is_none() && !self.stored {
            if !self.evening && ctx.world.free_slots() >= room {
                return Step::Done;
            }
            let held = chest.and_then(|_| ctx.game.chests().ok()).and_then(|v| Storage::parse(&v));
            // a crowded chest is cleared out first, once
            if let (Some(_), Some(storage), false) = (chest, held.as_ref(), self.cleared) {
                self.cleared = true;
                let crowded = storage.chests.iter().copied().find(|c| storage.used(*c) >= CHEST_CROWDED && !Keep::chest_junk(ctx.world, storage, *c).is_empty());
                if let Some(at) = crowded {
                    self.stage = Some(Stage::Clear(ClearChest { at, goto: None, sent: false }));
                    return Step::Wait(0.0);
                }
            }
            let keep = self.keep.clone();
            // with no chest, or a full one, what can best be spared is sold
            let spare = chest.is_none() || held.is_some_and(|s| s.chests.iter().all(|c| s.used(*c) >= CHEST_SLOTS));
            let packed = if self.evening { Vec::new() } else { packed_today(ctx) };
            self.stage = Some(Stage::Ship(Ship::new(Box::new(move |w| {
                let mut out = keep.sell(w);
                out.retain(|(slot, _)| !is_packed(w, *slot, &packed));
                if spare {
                    let more: Vec<(i64, i64)> = keep.spare(w, room).into_iter().filter(|(s, _)| !out.iter().any(|(t, _)| t == s)).collect();
                    out.extend(more);
                }
                out
            }))));
        }
        match self.stage.as_mut() {
            Some(Stage::Clear(clear)) => match clear.step(ctx) {
                Step::Done => {
                    self.stage = None;
                    Step::Wait(0.0)
                }
                other => other,
            },
            Some(Stage::Ship(ship)) => match ship.step(ctx) {
                Step::Done => {
                    self.stage = None;
                    self.stored = true;
                    if let Some(first) = chest {
                        // in the evening everything the chest can hold for the pack goes into it (tools, seeds, bait
                        // and food stay): a pack that starts the day half empty is not walked home at two in the
                        // afternoon to be emptied, and what an errand needs it fetches as it sets off
                        let room = if self.evening { room.max(ctx.world.player.backpack - EVENING_CARRIED) } else { room };
                        if ctx.world.free_slots() < room {
                            let mut slots = self.keep.store_slots(ctx.world, room);
                            if !self.evening {
                                let packed = packed_today(ctx);
                                slots.retain(|slot| !is_packed(ctx.world, *slot, &packed));
                            }
                            // each with its own kind, a chest at a time
                            let storage = ctx.game.chests().ok().and_then(|v| Storage::parse(&v));
                            self.stores = storage.map_or_else(|| vec![(first, slots.clone())], |s| s.put_away(ctx.world, &slots));
                            self.next_store();
                        }
                    }
                    Step::Wait(0.0)
                }
                other => other,
            },
            Some(Stage::Store(store)) => match store.step(ctx) {
                Step::Done => {
                    self.next_store();
                    Step::Wait(0.0)
                }
                other => other,
            },
            None => Step::Done,
        }
    }
}

/// What was packed this morning for the day's errands and visits (the wood for a bridge, a board's things, the
/// day's gifts): it stays in the pack until the evening. (Three hundred wood packed at seven were put back in the
/// chest by the next "make room" at eight, and the errand they were for found no room to fetch them again.)
fn packed_today(ctx: &Ctx) -> Vec<String> {
    ctx.mem.today.iter().filter_map(|k| k.strip_prefix("packed:")).map(str::to_string).collect()
}

/// Is the item in this slot among those packed this morning?
fn is_packed(w: &World, slot: i64, packed: &[String]) -> bool {
    w.items().any(|i| i.slot == slot && packed.iter().any(|p| i.is(p) || p.parse::<i64>().is_ok_and(|c| c < 0 && c == i.category)))
}

/// Take things out of the storage chest: (qualified id, how many).
pub struct Withdraw {
    /// the chest's tile
    pub at: Pos,
    /// qualified item id and how many of each to take
    pub items: Vec<(String, i64)>,
    /// the walk to the chest, while it lasts
    goto: Option<GoTo>,
    /// the taking was sent
    pub sent: bool,
    /// the best of each thing is taken (a bundle's gold-starred crops), not the plainest
    pub best: bool,
}

impl Withdraw {
    /// Take `items` out of the chest at `at`.
    pub fn new(at: Pos, items: Vec<(String, i64)>) -> Withdraw {
        Withdraw { at, items, goto: None, sent: false, best: false }
    }
}

impl Task for Withdraw {
    fn place(&self) -> Option<String> {
        Some("Farm".to_string())
    }

    fn name(&self) -> String {
        let what: Vec<String> = self.items.iter().map(|(id, n)| format!("{id} x{n}")).collect();
        format!("take {} from the chest", what.join(", "))
    }

    fn step(&mut self, ctx: &mut Ctx) -> Step {
        if let Some(wait) = busy(ctx.world) {
            return wait;
        }
        if self.sent || self.items.is_empty() {
            return Step::Done;
        }
        let w = ctx.world;
        if w.player.location == "Farm" && distance(w.player.pos(), self.at) <= 1 {
            self.sent = true;
            let items: Vec<serde_json::Value> = self.items.iter().map(|(id, n)| json!([id, n])).collect();
            return Step::act("withdraw", json!({"x": self.at.0, "y": self.at.1, "items": items, "best": self.best}));
        }
        let at = self.at;
        walk(&mut self.goto, ctx, || GoTo::next_to("Farm", at)).unwrap_or(Step::Wait(0.0))
    }
}

/// What the chest holds towards each of `needs` (bare id or negative category, count) not already carried.
pub fn shortfall(world: &World, storage: &Storage, needs: &[(String, i64)]) -> Vec<(String, i64)> {
    let mut out: Vec<(String, i64)> = Vec::new();
    for (id, n) in needs {
        // (an object named with its "(O)": the same thing)
        let id = id.strip_prefix("(O)").unwrap_or(id);
        let mut short = n - Recipe::have(world, id);
        for item in &storage.items {
            if short <= 0 {
                break;
            }
            if Recipe::matches(id, &item.id, item.category) {
                let take = item.stack.min(short);
                out.push((item.id.clone(), take));
                short -= take;
            }
        }
    }
    out
}

/// Fetch from the chest what an errand needs. What to take is worked out when it runs, not when the day was planned:
/// making room may have put things away since.
pub struct Fetch {
    /// what is needed: bare item id or negative category, and how many
    needs: Vec<(String, i64)>,
    /// the withdrawal in hand, from one chest at a time
    inner: Option<Withdraw>,
    /// what follows goes ahead without it when there is no room
    optional: bool,
    /// chests visited so far
    passes: i64,
    /// only when the farmer is at home as it begins: no walk back to the chest from wherever the day has got to
    at_home: bool,
    /// the best quality of each thing is taken
    best: bool,
    /// room being made in a full pack before the fetch (once): the least wanted things go into the chests
    tidy: Option<Box<Tidy>>,
    /// room in the backpack has been made once already
    tidied: bool,
}

impl Fetch {
    /// A fetch of `needs` that fails when the chests fall short.
    pub fn new(needs: Vec<(String, i64)>) -> Fetch {
        Fetch { needs, inner: None, optional: false, passes: 0, at_home: false, best: false, tidy: None, tidied: false }
    }

    /// The best of each thing, not the plainest (for a bundle that asks for gold-starred crops).
    pub fn best(mut self) -> Fetch {
        self.best = true;
        self
    }

    /// A fetch the errand can do without.
    pub fn optional(needs: Vec<(String, i64)>) -> Fetch {
        Fetch { needs, inner: None, optional: true, passes: 0, at_home: false, best: false, tidy: None, tidied: false }
    }

    /// An optional fetch made only from home: begun anywhere else it is passed over. (An afternoon's round of
    /// deliveries walked from the museum back to the farm for one more quest's item, an hour, and then found the one
    /// villager it had come out for behind a shut door.)
    pub fn at_home(needs: Vec<(String, i64)>) -> Fetch {
        Fetch { needs, inner: None, optional: true, passes: 0, at_home: true, best: false, tidy: None, tidied: false }
    }
}

impl Task for Fetch {
    fn place(&self) -> Option<String> {
        Some("Farm".to_string())
    }

    fn name(&self) -> String {
        "fetch from the chest".to_string()
    }

    fn wants(&self) -> Vec<(String, i64)> {
        self.needs.clone()
    }

    fn on_menu(&mut self, ctx: &mut Ctx) -> Option<Step> {
        self.tidy.as_mut().and_then(|t| t.on_menu(ctx))
    }

    fn step(&mut self, ctx: &mut Ctx) -> Step {
        if self.at_home && self.inner.is_none() && self.passes == 0 && !crate::world::at_home(&ctx.world.player.location) {
            return Step::Done;
        }
        if let Some(tidy) = self.tidy.as_mut() {
            match tidy.step(ctx) {
                Step::Done | Step::Fail(_) => {
                    crate::log_info!(crate::logging::Logger::new("sdvbot.fetch"), "room made: {} slots free", ctx.world.free_slots());
                    self.tidy = None;
                }
                other => return other,
            }
        }
        if self.inner.is_none() {
            let storage = ctx.game.chests().ok().and_then(|v| Storage::parse(&v));
            let Some(storage) = storage else {
                crate::log_info!(crate::logging::Logger::new("sdvbot.fetch"), "the chests could not be read: the fetch of {:?} ends (pass {})", self.needs, self.passes);
                return Step::Done;
            };
            let take = shortfall(ctx.world, &storage, &self.needs);
            if take.is_empty() {
                if self.passes == 0 {
                    crate::log_debug!(crate::logging::Logger::new("sdvbot.fetch"), "nothing to fetch for {:?}", self.needs);
                }
                return Step::Done;
            }
            // a full pack takes nothing that does not stack onto what it carries: the game refuses the withdrawal (and the
            // errand would walk to the chest, then on to its work, without the item)
            let stacks = take.iter().any(|(id, _)| ctx.world.items().any(|i| i.id == *id));
            // (filled by an earlier chest's share: the errand goes on with what it has; an optional fetch into a pack
            // full from the start makes room once first, as any fetch does: it took nothing, and the raccoons' dried
            // mushrooms were "not carried" with five in the chest)
            if ctx.world.free_slots() == 0 && !stacks && (self.passes > 0 || self.optional && self.tidied) {
                return Step::Done;
            }
            // (the chest is walked to anyway: the least wanted things carried go into it first, once. A full pack
            // gave up the museum's donations, the axe's ore and a quest's item where it stood, day after day)
            if ctx.world.free_slots() == 0 && !stacks && !self.tidied {
                crate::log_info!(crate::logging::Logger::new("sdvbot.fetch"), "the pack is full for {:?}: room is made first", take);
                self.tidied = true;
                let keep = crate::plan::keep::Keep::build(ctx.world, ctx.data, ctx.progress, true);
                self.tidy = Some(Box::new(Tidy::with_room(keep, (take.len() as i64).clamp(1, 6))));
                return Step::Wait(0.0);
            }
            if ctx.world.free_slots() == 0 && !stacks {
                // remembered by id: the planner sets such a thing aside for a few days rather than fetch it every morning
                let id = crate::world::item::bare(&take[0].0).to_string();
                let mut full = ctx.mem.recall("no_room").as_object().cloned().unwrap_or_default();
                full.insert(id, serde_json::json!(ctx.world.clock.days_played));
                ctx.mem.note("no_room", serde_json::Value::Object(full));
                return Step::Fail(format!("no room in the backpack for {}", take[0].0));
            }
            // (and a full pack asked twice already: what "stacks" is of another quality and does not, the game
            // refuses it, and six refusals in a row dropped the whole round of the machines for five grapes)
            if ctx.world.free_slots() == 0 && self.passes >= 2 {
                return Step::Done;
            }
            // one chest at a time: what the others hold is taken on the next pass
            let at = storage.home_of(&take[0].0);
            let here: Vec<(String, i64)> = take.iter().filter(|(id, _)| storage.home_of(id) == at).cloned().collect();
            crate::log_info!(crate::logging::Logger::new("sdvbot.fetch"), "pass {}: {here:?} from the chest at {at:?} ({} free; still short {:?})", self.passes + 1, ctx.world.free_slots(), take);
            self.passes += 1;
            let mut take = Withdraw::new(at, here);
            take.best = self.best;
            self.inner = Some(take);
        }
        match self.inner.as_mut().map_or(Step::Done, |w| w.step(ctx)) {
            Step::Done if self.passes < FETCH_PASSES => {
                if let Some(w) = self.inner.as_ref().filter(|w| !w.sent) {
                    crate::log_info!(
                        crate::logging::Logger::new("sdvbot.fetch"),
                        "pass {} ended without reaching the chest at {:?} (now at {} {:?})",
                        self.passes,
                        w.at,
                        ctx.world.player.location,
                        ctx.world.player.pos()
                    );
                }
                self.inner = None;
                Step::Wait(0.0)
            }
            // (a fetch the errand cannot do without, still short when it ends, stops the errand: the steel
            // pickaxe's trip set off from Pierre's, was talked out of its walk home, and walked to Clint's without
            // the bars, an hour each way for "could not buy")
            Step::Done if !self.optional => {
                let storage = ctx.game.chests().ok().and_then(|v| Storage::parse(&v));
                let short = storage.map(|s| shortfall(ctx.world, &s, &self.needs)).unwrap_or_default();
                if short.is_empty() {
                    Step::Done
                } else {
                    Step::Fail(format!("fetched too little: still short {short:?}"))
                }
            }
            other => other,
        }
    }
}
