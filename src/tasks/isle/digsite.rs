//! The island's dig site, across the bridge in the north: its bone nodes, struck open with the pickaxe for the bone
//! fragments Gunther's order asks a hundred of (and the bone mill ten, the ostrich incubator fifty) and for the
//! fossils the field office wants. New nodes come up there every night.

use std::collections::HashSet;

use crate::nav::{Avoid, Distances};
use crate::tasks::{busy, use_tool, Ctx, GoTo, Step, Task};
use crate::world::{Pos, Tool};

/// The log of the island tasks.
const LOG: crate::logging::Logger = crate::logging::Logger::new("sdvbot.isle");

/// The island's northern part, where the dig site is.
pub const PLACE: &str = "IslandNorth";
/// The site's bone nodes.
/// (and the site's clay and plain stones with them: it holds sixty things at most, eight more are tried for each
/// night, three in ten of those a bone node, and with only the bone nodes broken the rest filled it up until no
/// bone node came any more)
const NODES: [&str; 8] = ["(O)816", "(O)817", "(O)818", "(O)819", "(O)32", "(O)38", "(O)40", "(O)42"];
/// The site's own ground (the game's rectangle for it).
const SITE: (i64, i64, i64, i64) = (4, 47, 26, 67);
/// The mussel stones of the island's west shore (seventy-five mussels buy the trader's mango sapling).
pub const SHORE: &str = "IslandWest";
/// The object ids of the mussel stones.
const MUSSEL_NODES: [&str; 1] = ["(O)25"];
/// Blows at one node before it is left.
const TRIES: i64 = 8;

/// Breaking the nodes of a place (the dig site's bone nodes or the shore's mussel stones) with the pickaxe.
pub struct Digsite {
    /// the location worked
    place: &'static str,
    /// the object ids of the nodes to break
    ids: &'static [&'static str],
    /// the game time (hhmm) to stop by
    until: i64,
    /// the walk to the next node
    goto: Option<GoTo>,
    /// nodes given up on
    skip: HashSet<Pos>,
    /// the node being struck and the blows struck at it
    trying: Option<(Pos, i64)>,
    /// nodes broken
    pub broken: i64,
    /// nodes seen at the first look
    seen: Option<usize>,
    /// nodes walked towards from beyond the look round
    far: HashSet<Pos>,
    /// looks that showed no node
    looks: i64,
}

impl Digsite {
    /// Breaking the dig site's bone nodes until a game time (hhmm).
    pub fn new(until: i64) -> Digsite {
        Digsite { place: PLACE, ids: &NODES, until, goto: None, skip: HashSet::new(), trying: None, broken: 0, seen: None, far: HashSet::new(), looks: 0 }
    }
}

impl Digsite {
    /// The west shore's mussel stones instead.
    pub fn mussels(until: i64) -> Digsite {
        Digsite { place: SHORE, ids: &MUSSEL_NODES, ..Digsite::new(until) }
    }
}

impl Task for Digsite {
    fn name(&self) -> String {
        if self.place == PLACE {
            "break the dig site's bone nodes".to_string()
        } else {
            "break the shore's mussel stones".to_string()
        }
    }

    fn place(&self) -> Option<String> {
        Some(self.place.to_string())
    }

    fn deadline(&self) -> Option<i64> {
        Some(self.until)
    }

    fn achieved(&self) -> Option<i64> {
        Some(self.broken)
    }

    fn step(&mut self, ctx: &mut Ctx) -> Step {
        if let Some(wait) = busy(ctx.world) {
            return wait;
        }
        if let Some(goto) = self.goto.as_mut() {
            match goto.step(ctx) {
                Step::Done => self.goto = None,
                Step::Fail(why) if ctx.world.player.location != self.place => return Step::Fail(why),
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
        if w.player.location != self.place {
            self.goto = Some(GoTo::location(self.place));
            return Step::Wait(0.0);
        }
        let Some(pick) = w.tool(Tool::Pickaxe).map(|t| t.slot) else { return Step::Fail("no pickaxe carried".to_string()) };
        let nodes: Vec<Pos> = w
            .here
            .objects
            .iter()
            .filter(|o| self.ids.contains(&o.id.as_str()) && (self.place != PLACE || (SITE.0..SITE.2).contains(&o.x) && (SITE.1..SITE.3).contains(&o.y)))
            .map(|o| (o.x, o.y))
            .collect();
        // (a first look that shows none is looked at again: twice the site was "empty" from the tile it is entered by)
        if nodes.is_empty() && self.seen.is_none() && self.looks < 4 {
            self.looks += 1;
            ctx.maps.touch(self.place);
            return Step::Wait(0.3);
        }
        if self.seen.is_none() {
            self.seen = Some(nodes.len());
        }
        let me = w.player.pos();
        // the one being struck, while it stands
        if let Some((at, tries)) = self.trying {
            if nodes.contains(&at) && (at.0 - me.0).abs() + (at.1 - me.1).abs() == 1 {
                if tries >= TRIES {
                    self.skip.insert(at);
                    self.trying = None;
                    return Step::Wait(0.0);
                }
                self.trying = Some((at, tries + 1));
                return use_tool(pick, at);
            }
            if !nodes.contains(&at) {
                self.broken += 1;
                ctx.maps.touch(self.place);
            }
            self.trying = None;
        }
        let grid = match ctx.here() {
            Ok(g) => g,
            Err(e) => return Step::Fail(e.0),
        };
        let dist = Distances::new(&grid, me, &Avoid::none());
        let open: Vec<Pos> = nodes.iter().copied().filter(|p| !self.skip.contains(p)).collect();
        match dist.nearest_next_to(&open, |p| *p) {
            Some((&at, _)) if (at.0 - me.0).abs() + (at.1 - me.1).abs() == 1 => {
                self.trying = Some((at, 1));
                use_tool(pick, at)
            }
            Some((&at, _)) => {
                self.goto = Some(GoTo::next_to(self.place, at));
                Step::Wait(0.0)
            }
            // (none within the look round: the nearest as the crow flies is walked to, once, the site being a long
            // way from the dock; one still not to be stood beside after that is left)
            None if !open.is_empty() => {
                let Some(&at) = open.iter().min_by_key(|p| (p.0 - me.0).abs() + (p.1 - me.1).abs()) else { return Step::Wait(0.0) };
                if !self.far.insert(at) {
                    self.skip.insert(at);
                    return Step::Wait(0.0);
                }
                self.goto = Some(GoTo::next_to(self.place, at));
                Step::Wait(0.0)
            }
            None => {
                crate::log_info!(
                    LOG,
                    "{}: {} nodes broken of {} seen ({} left out of reach); carried: {} bone fragments, {} mussels",
                    self.place,
                    self.broken,
                    self.seen.unwrap_or(0),
                    nodes.len(),
                    ctx.world.count("881"),
                    ctx.world.count("719")
                );
                Step::Done
            }
        }
    }
}

/// A call on someone who stands in one place (Birdie, by her hut on the island's west shore): walked up to and
/// spoken to, with a thing held up to her when there is one to give. Her keepsake's errand begins with the first
/// call and ends with the locket held up.
pub struct Call {
    /// what the call is named in the log
    label: String,
    /// the location of the one called on
    place: String,
    /// the tile of the one called on
    at: Pos,
    /// the item held up to them, if any
    held: Option<String>,
    /// the walk to them
    goto: Option<GoTo>,
    /// presses made on them
    presses: i64,
}

/// Calls made before it is left at that.
const CALLS: i64 = 3;

impl Call {
    /// A call on whoever stands at a tile of a place, holding up an item when one is given.
    pub fn new(label: &str, place: &str, at: Pos, held: Option<&str>) -> Call {
        Call { label: label.to_string(), place: place.to_string(), at, held: held.map(str::to_string), goto: None, presses: 0 }
    }
}

impl Task for Call {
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
                other => return other,
            }
        }
        let w = ctx.world;
        let slot = match &self.held {
            Some(id) => match w.slot_of(id) {
                Some(slot) => Some(slot),
                // (given, once it was held up)
                None if self.presses > 0 => return Step::Done,
                None => return Step::Fail(format!("no {id} carried")),
            },
            None => None,
        };
        if self.presses >= CALLS {
            crate::log_info!(LOG, "{}: called {} times at {} {:?}", self.label, self.presses, self.place, self.at);
            return Step::Done;
        }
        let me = w.player.pos();
        if w.player.location != self.place || (me.0 - self.at.0).abs() + (me.1 - self.at.1).abs() != 1 {
            self.goto = Some(GoTo::next_to(&self.place, self.at));
            return Step::Wait(0.0);
        }
        self.presses += 1;
        crate::tasks::interact(self.at, slot)
    }
}

/// The boulder over the cave mouth north of the dig site (the professor is shut in behind it, and until it is gone
/// the field office stands empty and the island's ground gives up no fossils): a bomb set down beside it, and the
/// farmer well out of its blast before the fuse is burnt.
pub struct OpenCave {
    /// the walk to the bomb's tile or the shelter
    goto: Option<GoTo>,
    /// the bomb was set down
    set: bool,
    /// looks spent waiting for it to go off
    waits: i64,
    /// the bombs carried before the set was tried
    before: Option<i64>,
    /// tries at setting the bomb down
    tries: i64,
}

/// Where the bomb is set (under the boulder, which lies on (21, 47) and (22, 47): the game's test reads y 47, x 21
/// or 22, and a first bomb went to (48, 23), where nothing can be set down), where it is set from, and where it is
/// waited out.
const BOMB_AT: Pos = (22, 48);
/// The tile the bomb is set down from.
const BOMB_FROM: Pos = (22, 49);
/// The tile the farmer waits out the blast on.
const BOMB_SHELTER: Pos = (15, 52);
/// The object ids of the bombs the cave can be blown open with.
pub const CAVE_BOMBS: [&str; 3] = ["287", "288", "286"];

impl OpenCave {
    /// Blowing open the cave by the dig site.
    pub fn new() -> OpenCave {
        OpenCave { goto: None, set: false, waits: 0, before: None, tries: 0 }
    }
}

impl Task for OpenCave {
    fn name(&self) -> String {
        "blow open the cave by the dig site".to_string()
    }

    fn place(&self) -> Option<String> {
        Some(PLACE.to_string())
    }

    fn step(&mut self, ctx: &mut Ctx) -> Step {
        if let Some(wait) = busy(ctx.world) {
            return wait;
        }
        if let Some(goto) = self.goto.as_mut() {
            match goto.step(ctx) {
                Step::Done => self.goto = None,
                other => return other,
            }
        }
        let w = ctx.world;
        let me = w.player.pos();
        if self.set {
            if w.player.location == PLACE && me != BOMB_SHELTER && self.waits == 0 {
                self.goto = Some(GoTo::tile(PLACE, BOMB_SHELTER));
                self.waits = 1;
                return Step::Wait(0.0);
            }
            self.waits += 1;
            if self.waits > 12 {
                crate::log_info!(LOG, "the bomb by the cave mouth has gone off (waited out at {me:?})");
                ctx.maps.touch(PLACE);
                return Step::Done;
            }
            return Step::Wait(0.3);
        }
        let Some(slot) = CAVE_BOMBS.iter().find_map(|id| w.slot_of(id)) else { return Step::Fail("no bomb carried".to_string()) };
        if w.player.location != PLACE || me != BOMB_FROM {
            self.goto = Some(GoTo::tile(PLACE, BOMB_FROM));
            return Step::Wait(0.0);
        }
        // (set once the bomb is seen gone from the pack: a refusal is tried again, three times)
        if self.before.is_some_and(|n| CAVE_BOMBS.iter().map(|id| w.count(id)).sum::<i64>() < n) {
            self.set = true;
            crate::log_info!(LOG, "a bomb set down at {BOMB_AT:?} by the cave mouth");
            return Step::Wait(0.0);
        }
        self.tries += 1;
        if self.tries > 3 {
            return Step::Fail(format!("no bomb could be set down at {BOMB_AT:?}"));
        }
        self.before = Some(CAVE_BOMBS.iter().map(|id| w.count(id)).sum());
        crate::tasks::place(slot, BOMB_AT)
    }
}

/// The field office's desk: the professor behind it takes the island's fossils into his case and hands out what a
/// skeleton made whole earns (the last of them, the ostrich incubator's recipe).
pub struct Office {
    /// the walk to the desk
    goto: Option<GoTo>,
    /// presses made on the desk
    presses: i64,
    /// the fossils were given
    donated: bool,
    /// rewards collected
    collected: i64,
    /// chest menus seen (a grab, then a close)
    lid: i64,
    /// the visit is over
    over: bool,
}

/// The field office's location.
pub const OFFICE: &str = "IslandFieldOffice";
/// The desk's own tile (pressed from in front of it).
const DESK: Pos = (7, 7);
/// Presses at the desk before the visit is left at that.
const DESK_PRESSES: i64 = 8;

impl Office {
    /// A visit to the field office's desk.
    pub fn new() -> Office {
        Office { goto: None, presses: 0, donated: false, collected: 0, lid: 0, over: false }
    }
}

impl Task for Office {
    fn name(&self) -> String {
        "bring the fossils to the field office".to_string()
    }

    fn place(&self) -> Option<String> {
        Some(PLACE.to_string())
    }

    fn on_menu(&mut self, ctx: &mut Ctx) -> Option<Step> {
        let menu = ctx.world.menu.as_ref()?;
        if menu.kind == "FieldOfficeMenu" {
            if !self.donated {
                self.donated = true;
                return Some(Step::act("office_donate", serde_json::json!({})));
            }
            return Some(Step::act("menu_close", serde_json::json!({})));
        }
        if menu.kind == "ItemGrabMenu" {
            self.lid += 1;
            return Some(if self.lid % 2 == 1 { Step::act("grab_all", serde_json::json!({})) } else { Step::act("menu_close", serde_json::json!({})) });
        }
        let key = |k: &str| menu.responses.iter().find(|r| r.key.eq_ignore_ascii_case(k)).map(|r| r.key.clone());
        if menu.responses.is_empty() {
            return None;
        }
        // what is earned first, then what is carried, then away
        let answer = if let Some(k) = key("Collect").filter(|_| self.collected < 3) {
            self.collected += 1;
            k
        } else if let Some(k) = key("Donate").filter(|_| !self.donated) {
            k
        } else {
            self.over = true;
            key("Leave").or_else(|| menu.responses.last().map(|r| r.key.clone()))?
        };
        Some(Step::act("answer", serde_json::json!({ "key": answer })))
    }

    fn step(&mut self, ctx: &mut Ctx) -> Step {
        if let Some(wait) = busy(ctx.world) {
            return wait;
        }
        if self.over || self.presses >= DESK_PRESSES {
            crate::log_info!(LOG, "the field office: fossils given {}, rewards taken {} times, {} presses", self.donated, self.collected, self.presses);
            return Step::Done;
        }
        if let Some(goto) = self.goto.as_mut() {
            match goto.step(ctx) {
                Step::Done => self.goto = None,
                other => return other,
            }
        }
        let w = ctx.world;
        let me = w.player.pos();
        if w.player.location != OFFICE || (me.0 - DESK.0).abs() + (me.1 - DESK.1).abs() != 1 {
            self.goto = Some(GoTo::next_to(OFFICE, DESK));
            return Step::Wait(0.0);
        }
        self.presses += 1;
        crate::tasks::interact(DESK, None)
    }
}

/// The pan in the river north of the dig site, for the fossilized tail that comes up there one pan in five: wherever
/// the water glints, from the nearest bank, for so many minutes.
pub struct Panning {
    /// the game minutes the river is panned for
    minutes: i64,
    /// the minutes since 6:00 am panning began at
    began: Option<i64>,
    /// the walk to the bank
    goto: Option<GoTo>,
    /// times the pan was swung
    pub pans: i64,
    /// swings at the current glint
    tries: i64,
    /// glints given up on
    skip: HashSet<Pos>,
    /// banks picked off the map and walked for already
    banks: HashSet<Pos>,
}

/// The pan's item id.
pub const PAN: &str = "(T)Pan";
/// How far from the glint's square the pan still reaches (in tenths of a tile), and swings at one glint before it is left.
const PAN_REACH: i64 = 27;
/// Swings at one glint before it is left.
const PAN_TRIES: i64 = 12;

impl Panning {
    /// Panning the river for so many game minutes.
    pub fn new(minutes: i64) -> Panning {
        Panning { minutes, began: None, goto: None, pans: 0, tries: 0, skip: HashSet::new(), banks: HashSet::new() }
    }
}

impl Task for Panning {
    fn name(&self) -> String {
        "pan the dig site's river".to_string()
    }

    fn place(&self) -> Option<String> {
        Some(PLACE.to_string())
    }

    fn achieved(&self) -> Option<i64> {
        Some(self.pans)
    }

    fn step(&mut self, ctx: &mut Ctx) -> Step {
        if let Some(wait) = busy(ctx.world) {
            return wait;
        }
        if let Some(goto) = self.goto.as_mut() {
            match goto.step(ctx) {
                Step::Done => self.goto = None,
                Step::Fail(why) if ctx.world.player.location != PLACE => return Step::Fail(why),
                Step::Fail(_) => self.goto = None,
                other => return other,
            }
        }
        let w = ctx.world;
        if w.player.location != PLACE {
            self.goto = Some(GoTo::location(PLACE));
            return Step::Wait(0.0);
        }
        let Some(pan) = w.items().find(|i| i.id == PAN || i.name.ends_with("Pan") && i.kind != crate::world::item::ItemKind::Object).map(|i| i.slot) else {
            return Step::Fail("no pan carried".to_string());
        };
        let now = crate::world::minutes_of(w.clock.time);
        let began = *self.began.get_or_insert(now);
        if now - began >= self.minutes || w.count("822") > 0 {
            crate::log_info!(LOG, "the river was panned {} times in {} minutes; fossilized tails carried: {}", self.pans, now - began, w.count("822"));
            return Step::Done;
        }
        let me = w.player.pos();
        // (no glint on the water: the day's other jobs go on. The game sets one down only now and then, on a random
        // tile of the whole map's shallows (eight tries, at even odds, every ten minutes while there is none), and the
        // farmer stood at the north's way in for four hours waiting on one: "panned 0 times in 240 minutes")
        let Some(glint) = w.here.spots.iter().filter(|s| s.kind == "panning").map(|s| (s.x, s.y)).find(|p| !self.skip.contains(p)) else {
            crate::log_info!(LOG, "no glint on the river (panned {} times today): on with the day", self.pans);
            return Step::Done;
        };
        // (the game's own measure: from where the farmer stands to the middle of a square of four tiles laid
        // from one up and left of the glint, three tiles at most; in tenths of a tile here. Stood three tiles
        // off the glint itself the pan was swung a dozen times at nothing)
        let reach = |p: Pos| {
            let (dx, dy) = ((p.0 - glint.0) * 10 - 5, (p.1 - glint.1) * 10 - 5);
            ((dx * dx + dy * dy) as f64).sqrt() as i64
        };
        if reach(me) > PAN_REACH {
            let grid = match ctx.here() {
                Ok(g) => g,
                Err(e) => return Step::Fail(e.0),
            };
            let dist = Distances::new(&grid, me, &Avoid::none());
            // (the look round reaches some twenty tiles: a glint farther off has its bank picked off the map, any
            // ground within the pan's reach of it, and the walk there finds its own way)
            let off_map = || {
                let mut banks: Vec<Pos> = (-3..=4).flat_map(|dx| (-3..=4).map(move |dy| (glint.0 + dx, glint.1 + dy))).filter(|p| grid.at(p.0, p.1).passable() && reach(*p) <= PAN_REACH).collect();
                banks.sort_by_key(|p| reach(*p));
                banks.into_iter().find(|p| !self.banks.contains(p))
            };
            let near = dist.reachable().map(|(p, d)| (*p, *d)).filter(|(p, _)| reach(*p) <= PAN_REACH).min_by_key(|(p, d)| (reach(*p), *d)).map(|(p, _)| p);
            let far = if near.is_none() { off_map() } else { None };
            if let Some(bank) = far {
                self.banks.insert(bank);
            }
            let Some(stand) = near.or(far) else {
                let nearest = dist.reachable().map(|(p, _)| reach(*p)).min();
                crate::log_info!(
                    LOG,
                    "the glint at {glint:?} is out of the pan's reach from any bank ({} tiles in reach of the farmer at {me:?}, the nearest {nearest:?} tenths off)",
                    dist.reachable().count()
                );
                self.skip.insert(glint);
                return Step::Wait(0.0);
            };
            self.goto = Some(GoTo::tile(PLACE, stand));
            return Step::Wait(0.0);
        }
        self.tries += 1;
        if self.tries > PAN_TRIES {
            self.skip.insert(glint);
            self.tries = 0;
            return Step::Wait(0.0);
        }
        self.pans += 1;
        use_tool(pan, glint)
    }
}

/// The field office's two surveys (the professor asks how many purple flowers grow on the island, then how many
/// purple starfish lie on its shores): the board by his desk is pressed and the right count given, which the game's
/// own choices name. With every fossil in the case as well, he hands over the ostrich incubator's recipe.
pub struct Survey {
    /// the walk to the board
    goto: Option<GoTo>,
    /// presses made on the board
    presses: i64,
    /// survey answers given
    pub answered: i64,
}

/// The survey's board (pressed from below it).
const BOARD: Pos = (4, 3);
/// Presses at the board before the survey is left at that.
const SURVEY_PRESSES: i64 = 8;

impl Survey {
    /// The field office's surveys.
    pub fn new() -> Survey {
        Survey { goto: None, presses: 0, answered: 0 }
    }
}

impl Task for Survey {
    fn name(&self) -> String {
        "answer the field office's surveys".to_string()
    }

    fn place(&self) -> Option<String> {
        Some(PLACE.to_string())
    }

    fn on_menu(&mut self, ctx: &mut Ctx) -> Option<Step> {
        let menu = ctx.world.menu.as_ref()?;
        let key = |k: &str| menu.responses.iter().find(|r| r.key.eq_ignore_ascii_case(k)).map(|r| r.key.clone());
        if let Some(right) = key("Correct") {
            self.answered += 1;
            crate::log_info!(LOG, "the field office's survey: answering {:?}", menu.responses.iter().find(|r| r.key == right).map(|r| r.text.clone()));
            return Some(Step::act("answer", serde_json::json!({ "key": right })));
        }
        key("Yes").map(|yes| Step::act("answer", serde_json::json!({ "key": yes })))
    }

    fn step(&mut self, ctx: &mut Ctx) -> Step {
        if let Some(wait) = busy(ctx.world) {
            return wait;
        }
        if self.answered >= 2 || self.presses >= SURVEY_PRESSES {
            crate::log_info!(LOG, "the field office's surveys: {} answered in {} presses", self.answered, self.presses);
            return Step::Done;
        }
        if let Some(goto) = self.goto.as_mut() {
            match goto.step(ctx) {
                Step::Done => self.goto = None,
                other => return other,
            }
        }
        let w = ctx.world;
        let me = w.player.pos();
        if w.player.location != OFFICE || (me.0 - BOARD.0).abs() + (me.1 - BOARD.1).abs() != 1 {
            self.goto = Some(GoTo::next_to(OFFICE, BOARD));
            return Step::Wait(0.0);
        }
        self.presses += 1;
        crate::tasks::interact(BOARD, None)
    }
}
