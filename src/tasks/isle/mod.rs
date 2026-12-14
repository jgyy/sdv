//! Ginger Island. Willy's boat (in the back room of his shop, once its hull, anchor and ticket machine are mended)
//! sails there for a thousand gold; the island's own dock asks "leave?" of whoever steps onto its end.
//!
//! The island's golden walnuts pay its parrots, each of which opens a part of it: the hut in the jungle (1), the
//! turtle to the west (10), the farmhouse there (20) and its mailbox (5), the bridge to the dig site (10), the trader
//! (10), the farm's obelisk (20), the resort (20), the parrot express (10). A walnut hangs in some bushes and lies
//! buried at some spots; and the golden parrot in the island's north finds every walnut still missing for ten
//! thousand gold each, overnight.

pub mod digsite;
pub mod stall;
pub mod volcano;

use std::collections::HashSet;

use serde_json::json;

use crate::base::lenient;
use crate::tasks::{busy, interact, use_tool, Ctx, GoTo, Step, Task};
use crate::world::map::distance;
use crate::world::{Pos, Tool};

/// The log of the island tasks.
const LOG: crate::logging::Logger = crate::logging::Logger::new("sdvbot.isle");

/// What the boat's ticket costs.
pub const FARE: i64 = crate::data::almanac::island::BOAT_FARE;
/// The back room of Willy's shop, where the boat lies, and the island's dock.
pub const BOAT_ROOM: &str = "BoatTunnel";
/// The island's dock.
pub const DOCK: &str = "IslandSouth";
/// The tile beside the dock that asks "leave the island?" when stepped onto (from the planks east of it).
pub const LEAVE_TILE: Pos = (19, 43);
/// Willy's shop opens then (hhmm).
const SHOP_OPENS: i64 = 900;
/// The game's ticks the boat is given to sail once its question is answered.
const SAIL_TICKS: i64 = 3600;
/// Tries at the ticket machine (or the dock's end) before the crossing is given up.
const TRIES: i64 = 4;
/// The island is left by this hour (hhmm): the boat, the walk home from Willy's and bed come after.
pub const LEAVE_BY: i64 = 2000;
/// A day there is not set out on after this (hhmm).
pub const LATEST_START: i64 = 1500;
/// What the golden parrot asks for each walnut still missing, and how many there are in all.
pub const PARROT_GOLD: i64 = 10_000;
/// The number of golden walnuts on the island.
pub const WALNUTS: i64 = 130;
/// The golden parrot's name among the perches.
pub const GOLDEN: &str = "GoldenParrot";
/// The parrots' perches in the order they are paid: each opens what the next ones stand in.
pub const PERCH_ORDER: [&str; 9] = ["Hut", "Turtle", "House", "House_Mailbox", "Bridge", "Trader", "Obelisk", "Resort", "ParrotPlatforms"];

/// Is this one of the island's own places?
pub fn on_island(location: &str) -> bool {
    location.starts_with("Island") || matches!(location, "CaptainRoom" | "QiNutRoom" | "Caldera" | "VolcanoEntrance") || location.starts_with("VolcanoDungeon")
}

/// The boat: to the island from Willy's back room, or home from the island's dock.
pub struct Boat {
    /// going home from the island (false: going to it)
    pub home: bool,
    /// the walk to the next place
    goto: Option<GoTo>,
    /// tries at the ticket machine or the dock's end
    asked: i64,
    /// the game tick the boat's question was answered at
    answered_at: Option<i64>,
    /// what the wait on the beach for Willy's door is spent on (the beach's finds, then the rod), and how many of
    /// those fillers were begun
    filler: Option<Box<dyn Task>>,
    /// fillers begun
    fillers: i64,
}

impl Boat {
    /// A crossing by boat, home or to the island.
    pub fn new(home: bool) -> Boat {
        Boat { home, goto: None, asked: 0, answered_at: None, filler: None, fillers: 0 }
    }
}

/// When Willy's shop opens today (hhmm), as the beach's door to it says (eight once he has said so in his letter).
fn shop_opens(ctx: &mut Ctx) -> i64 {
    ctx.grid("Beach").ok().and_then(|g| g.doors.iter().find(|d| d.to == "FishShop").map(|d| d.open)).filter(|o| *o > 0 && *o < 2400).unwrap_or(SHOP_OPENS)
}

/// Minutes before the shop opens that the beach's fillers end (the walk to its door is a few steps).
const FILL_ENDS: i64 = 10;

impl Task for Boat {
    fn name(&self) -> String {
        if self.home { "take the boat home" } else { "take the boat to the island" }.to_string()
    }

    fn stands_by(&self) -> bool {
        true
    }

    fn fishes(&self) -> bool {
        self.filler.as_ref().is_some_and(|f| f.fishes())
    }

    fn place(&self) -> Option<String> {
        Some(if self.home { DOCK } else { BOAT_ROOM }.to_string())
    }

    fn on_menu(&mut self, ctx: &mut Ctx) -> Option<Step> {
        // (the filler's menus are its own only while it runs, out on the beach: left set past the door's opening, it
        // was handed the ticket machine's question, which went unanswered three times, and the island's day was
        // dropped as a dialogue loop)
        let at_boat = matches!(ctx.world.player.location.as_str(), BOAT_ROOM | DOCK);
        if let Some(filler) = self.filler.as_mut().filter(|_| !at_boat) {
            return filler.on_menu(ctx);
        }
        let menu = ctx.world.menu.as_ref()?;
        if menu.kind != "DialogueBox" || menu.responses.is_empty() {
            return None;
        }
        let key = menu.responses.iter().find(|r| r.key.eq_ignore_ascii_case("Yes") || r.key.ends_with("_Yes")).map(|r| r.key.clone())?;
        self.answered_at = Some(ctx.world.tick);
        crate::log_info!(LOG, "{}: answering {key}", self.name());
        Some(Step::act("answer", json!({ "key": key })))
    }

    fn step(&mut self, ctx: &mut Ctx) -> Step {
        let w = ctx.world;
        let here = w.player.location.as_str();
        // there: on the island's sand (or back in the valley), and let go of
        if on_island(here) != self.home && (self.home || here == DOCK) {
            if !w.player.can_move {
                return Step::Wait(0.5);
            }
            return Step::Done;
        }
        // the question answered: the boat sails by itself, however the farmer is shown meanwhile
        if let Some(at) = self.answered_at {
            if (w.tick - at).abs() < SAIL_TICKS {
                return Step::Wait(0.5);
            }
            self.answered_at = None;
        }
        // the filler's line, before anything that waits for a free farmer: a line out counts as a tool in use, and
        // stepped only after that wait, the rod was never tended again once cast (bites went unhooked, the line stayed
        // out past the door's opening, and the morning ran on to "too late for the island", every island day). Its
        // own wait is over: the line is reeled in and the filler dropped
        if self.filler.is_some() && !w.fishing.phase.is_empty() {
            let over = self.home || w.clock.time >= crate::world::time_of(crate::world::minutes_of(shop_opens(ctx)) - FILL_ENDS);
            match w.fishing.phase.as_str() {
                "waiting" if over => return Step::act("fish_stop", json!({})),
                "caught" if over => return Step::act("fish_ok", json!({})),
                _ => {
                    if let Some(filler) = self.filler.as_mut() {
                        return match filler.step(ctx) {
                            Step::Done | Step::Fail(_) => {
                                self.filler = None;
                                Step::Wait(0.0)
                            }
                            other => other,
                        };
                    }
                }
            }
        }
        if let Some(wait) = busy(w) {
            return wait;
        }
        if let Some(goto) = self.goto.as_mut() {
            match goto.step(ctx) {
                Step::Done => self.goto = None,
                other => return other,
            }
        }
        let w = ctx.world;
        let (from, stand, press) = if self.home {
            // (from the dock's planks to the east of it: the tile above is the boat's own rail)
            (DOCK, (LEAVE_TILE.0 + 1, LEAVE_TILE.1), None)
        } else {
            let Some(machine) = ctx.grid(BOAT_ROOM).ok().and_then(|g| g.actions.iter().find(|(_, _, a)| a.starts_with("BoatTicket")).map(|(x, y, _)| (*x, *y))) else {
                return Step::Fail("no ticket machine in the boat's room".to_string());
            };
            (BOAT_ROOM, (machine.0, machine.1 + 1), Some(machine))
        };
        if !self.home && w.player.money < FARE {
            return Step::Fail("no gold for the boat".to_string());
        }
        // (Willy's shop, the way to the boat, opens at nine: set out for earlier, the walk had "no route" through
        // its shut door and the day on the island was given up at twenty to nine. To the beach meanwhile)
        let opens = shop_opens(ctx);
        let w = ctx.world;
        if !self.home && w.clock.time < opens && !matches!(w.player.location.as_str(), "FishShop" | "BoatTunnel") {
            if w.player.location != "Beach" {
                self.goto = Some(GoTo::location("Beach"));
                return Step::Wait(0.0);
            }
            // (and the wait there put to use: the beach's finds, then the rod, until just before the door opens.
            // Stood at the beach's top for twenty minutes and more every island morning, twenty-three times in a day
            // and a half of the log)
            if let Some(filler) = self.filler.as_mut() {
                match filler.step(ctx) {
                    Step::Done | Step::Fail(_) => self.filler = None,
                    other => return other,
                }
            }
            let until = crate::world::time_of(crate::world::minutes_of(opens) - FILL_ENDS);
            let w = ctx.world;
            if w.clock.time < until && self.fillers < 2 {
                self.fillers += 1;
                let rod = w.tool(Tool::FishingRod).is_some() && w.free_slots() >= 2 && w.player.energy() > 0.3;
                self.filler = match self.fillers {
                    1 if w.free_slots() >= 1 => Some(Box::new(crate::tasks::forage::Forage::new(vec!["Beach".to_string()], until))),
                    _ if rod => Some(Box::new(crate::tasks::fish::Fishing::new("Beach", until))),
                    _ => None,
                };
                if let Some(f) = &self.filler {
                    crate::log_info!(LOG, "Willy's door opens at {opens}: {} until {until}", f.name());
                }
                return Step::Wait(0.0);
            }
            // (the last minutes by the door itself)
            let door = ctx.grid("Beach").ok().and_then(|g| g.doors.iter().find(|d| d.to == "FishShop").map(|d| (d.x, d.y)));
            if let Some(door) = door.filter(|d| distance(ctx.world.player.pos(), *d) > 2) {
                self.goto = Some(GoTo::next_to("Beach", door));
                return Step::Wait(0.0);
            }
            return Step::Wait(1.0);
        }
        // (the wait is over: the filler with it)
        self.filler = None;
        let w = ctx.world;
        // (straight to the very tile, from wherever on the island: sent to "the dock's place" first, the farmer
        // came down from the north by its nearest way in, onto a ledge with no way to the dock)
        if w.player.location != from || w.player.pos() != stand && !(self.home && w.player.pos() == LEAVE_TILE) {
            self.goto = Some(GoTo::tile(from, stand));
            return Step::Wait(0.0);
        }
        self.asked += 1;
        if self.asked > TRIES {
            return Step::Fail(if self.home { "the dock would not let the farmer leave" } else { "the ticket machine sold nothing" }.to_string());
        }
        match press {
            // (a tool in hand: a thing held would be offered to the machine)
            Some(machine) => interact(machine, w.items().find(|i| i.tool.is_some()).map(|i| i.slot)),
            // the dock's end asks when stepped onto (off it and on again, when stood on already)
            None => {
                let path = if w.player.pos() == LEAVE_TILE { vec![[stand.0, stand.1], [LEAVE_TILE.0, LEAVE_TILE.1]] } else { vec![[LEAVE_TILE.0, LEAVE_TILE.1]] };
                Step::act("walk", json!({ "path": path }))
            }
        }
    }
}

/// The island's places beyond its two turtles: the north (the volcano, the dig site, the golden parrot) opens with
/// the hut's parrot, the west (the farm) with the turtle's.
const NORTH: [&str; 5] = ["IslandNorth", "IslandFieldOffice", "IslandNorthCave1", "Caldera", "VolcanoEntrance"];
/// The west of the island: the farm, the captain's room and the nut room.
const WEST: [&str; 6] = ["IslandWest", "IslandFarmHouse", "IslandFarmCave", "IslandWestCave1", "CaptainRoom", "QiNutRoom"];
/// And the south-east (the pirates' cove beyond it) with the resort's: its mending clears the shallows at the south
/// beach's east end, the only way there.
pub const SOUTH_EAST: [&str; 2] = ["IslandSouthEast", "IslandSouthEastCave"];
/// The places looked over for walnuts, in this order.
const ROUND: [&str; 6] = ["IslandEast", "IslandShrine", "IslandSouth", "IslandNorth", "IslandWest", "IslandSouthEast"];

/// The island as `/island` reports it: the walnuts, the golden parrot, and each place's parrots, bushes and buried
/// walnuts.
#[derive(Clone, Debug, Default, PartialEq, serde::Serialize, serde::Deserialize)]
#[serde(default)]
pub struct IslandReport {
    /// golden walnuts in hand
    #[serde(deserialize_with = "lenient::int")]
    pub walnuts: i64,
    /// golden walnuts found in all
    #[serde(deserialize_with = "lenient::int")]
    pub found: i64,
    /// the golden parrot is paid
    #[serde(deserialize_with = "lenient::flag")]
    pub golden_parrot: bool,
    /// each place, by its name, in the order sent
    #[serde(deserialize_with = "lenient::entries")]
    pub places: Vec<(String, IslandPlace)>,
}

/// One place of the island in its report.
#[derive(Clone, Debug, Default, PartialEq, serde::Serialize, serde::Deserialize)]
#[serde(default)]
pub struct IslandPlace {
    /// its parrots' perches
    #[serde(deserialize_with = "lenient::list")]
    pub perches: Vec<crate::data::perfection::Perch>,
    /// bushes with a walnut in them
    #[serde(deserialize_with = "lenient::tiles")]
    pub bushes: Vec<Pos>,
    /// walnuts buried, to be dug up
    #[serde(deserialize_with = "lenient::tiles")]
    pub buried: Vec<Pos>,
}

impl IslandReport {
    /// A place by its name.
    pub fn place(&self, name: &str) -> Option<&IslandPlace> {
        self.places.iter().find(|(n, _)| n == name).map(|(_, p)| p)
    }

    /// Is a parrot's work of this name built or being built?
    pub fn built(&self, name: &str) -> bool {
        self.places.iter().any(|(_, v)| v.perches.iter().any(|p| p.name == name && !p.idle))
    }
}

/// Can `place` be walked to yet, by the parrots the island's report shows as paid?
fn reachable(isle: &IslandReport, place: &str) -> bool {
    open_by(|name| isle.built(name), place)
}

/// Can `place` be walked to, given which of the parrots' works are done (`built`)?
pub fn open_by(built: impl Fn(&str) -> bool, place: &str) -> bool {
    if NORTH.contains(&place) {
        return built("Hut");
    }
    if WEST.contains(&place) {
        return built("Turtle");
    }
    if SOUTH_EAST.contains(&place) {
        return built("Resort");
    }
    true
}

/// The island as the game has it now: (walnuts in hand, walnuts found, the golden parrot paid, its places).
fn report(ctx: &mut Ctx) -> Option<IslandReport> {
    ctx.game.get("/island").ok().filter(|v| !crate::client::failed(v)).map(|v| lenient::model(&v))
}

/// Where the walnuts no way was found to are remembered ("place x y" -> the day), and for how many days they are left.
const UNREACHED: &str = "isle_unreached";
/// Days a walnut no way was found to is left alone.
const UNREACHED_DAYS: i64 = 7;

/// Presses of one bush, blows at one spot, and presses of one perch before it is left for the day.
const PRESSES: i64 = 3;
/// Looks waited after a bush is shaken or a spot dug, for the walnut to fly into the farmer's hands.
const PICK_UP: i64 = 6;
/// Blows at a rock over a buried walnut before it is left for the day, and the strength below which none are struck.
const CLUMP_SWINGS: i64 = 40;
/// The stamina share below which no blow is struck at a rock.
const CLUMP_TIRED: f64 = 0.12;

/// The walnuts to be had for the walking: every bush that still holds one is shaken, every spot where one lies
/// buried is dug up, in the island's places that can be reached, the nearest first.
pub struct Gather {
    /// the game time (hhmm) to stop by
    until: i64,
    /// the walk to the next bush or spot
    goto: Option<GoTo>,
    /// what is left to visit: (place, tile, buried)
    left: Option<Vec<(String, Pos, bool)>>,
    /// the bush or spot being worked: (place, tile, buried)
    target: Option<(String, Pos, bool)>,
    /// presses made at it
    tries: i64,
    /// blows at a rock (or a stump) over a buried walnut
    swings: i64,
    /// looks left to wait for a walnut to fly in
    settle: i64,
    /// walnuts found today
    got: i64,
    /// the walnuts found when the gathering began
    began: Option<i64>,
    /// bushes and spots given up on, with their places
    given_up: HashSet<(String, Pos)>,
}

impl Gather {
    /// A gathering of the island's walnuts until a game time (hhmm).
    pub fn new(until: i64) -> Gather {
        Gather { until, goto: None, left: None, target: None, tries: 0, swings: 0, settle: 0, got: 0, began: None, given_up: HashSet::new() }
    }
}

impl Task for Gather {
    fn name(&self) -> String {
        "gather the island's walnuts".to_string()
    }

    fn place(&self) -> Option<String> {
        Some(DOCK.to_string())
    }

    fn deadline(&self) -> Option<i64> {
        Some(self.until)
    }

    fn achieved(&self) -> Option<i64> {
        Some(self.got)
    }

    fn step(&mut self, ctx: &mut Ctx) -> Step {
        if let Some(wait) = busy(ctx.world) {
            return wait;
        }
        if self.settle > 0 {
            self.settle -= 1;
            return Step::Wait(0.3);
        }
        if self.left.is_none() {
            let Some(isle) = report(ctx) else { return Step::Fail("the island's report could not be had".to_string()) };
            if self.began.is_none() {
                // (the day's gathering remembered: a day after which the count has not grown keeps the boat home)
                let gathered = crate::plan::goals::isle::Gathered { day: ctx.world.clock.days_played, found: isle.found };
                ctx.mem.note_as(crate::plan::goals::isle::GATHERED, &gathered);
            }
            self.began.get_or_insert(isle.found);
            self.got = isle.found - self.began.unwrap_or(0);
            let mut all: Vec<(String, Pos, bool)> = Vec::new();
            for (place, v) in &isle.places {
                all.extend(v.bushes.iter().map(|b| (place.clone(), *b, false)));
                all.extend(v.buried.iter().map(|b| (place.clone(), *b, true)));
            }
            // (and not the walnuts no way was found to lately: behind the volcano's lava, atop it before the way is
            // open. Each was walked for and given up again every island day, twenty minutes of it at one tile)
            let today = ctx.world.clock.days_played;
            let lately = ctx.mem.recall(UNREACHED).clone();
            let unreached = |place: &str, at: Pos| lately[format!("{place} {} {}", at.0, at.1)].as_i64().is_some_and(|d| today - d < UNREACHED_DAYS);
            all.retain(|(place, at, _)| !self.given_up.contains(&(place.clone(), *at)) && reachable(&isle, place) && !unreached(place, *at));
            // (the places in their round; what lies elsewhere, in a cave or a cabin, after them)
            all.sort_by_key(|(place, _, _)| ROUND.iter().position(|r| r == place).unwrap_or(ROUND.len()));
            self.left = Some(all);
        }
        if let Some(goto) = self.goto.as_mut() {
            match goto.step(ctx) {
                Step::Done => self.goto = None,
                Step::Fail(why) => {
                    // (no way there today: the turtle still bars the west, the bridge the dig site)
                    if let Some((place, at, _)) = self.target.take() {
                        crate::log_info!(LOG, "the walnut at {place} {at:?} is left: {why}");
                        if why.starts_with("no route") || why.starts_with("no way") {
                            let mut lately = ctx.mem.recall(UNREACHED).clone();
                            if !lately.is_object() {
                                lately = json!({});
                            }
                            lately[format!("{place} {} {}", at.0, at.1)] = json!(ctx.world.clock.days_played);
                            ctx.mem.note(UNREACHED, lately);
                        }
                        self.given_up.insert((place, at));
                    }
                    self.goto = None;
                    return Step::Wait(0.0);
                }
                other => return other,
            }
        }
        let w = ctx.world;
        let here = w.player.location.clone();
        if self.target.is_none() {
            let Some(left) = self.left.as_mut() else { return Step::Wait(0.0) };
            left.retain(|(place, at, _)| !self.given_up.contains(&(place.clone(), *at)));
            // the nearest in the place the farmer stands in; else the first of another place
            let next = left.iter().filter(|(place, _, _)| *place == here).min_by_key(|(_, at, _)| distance(w.player.pos(), *at)).or(left.first()).cloned();
            let Some(next) = next else {
                crate::log_info!(LOG, "the island's walnuts within reach are gathered: {} today", self.got);
                return Step::Done;
            };
            left.retain(|t| *t != next);
            self.target = Some(next);
            self.tries = 0;
            self.swings = 0;
        }
        let Some((place, at, buried)) = self.target.clone() else { return Step::Wait(0.0) };
        if here != place || distance(w.player.pos(), at) > 1 || w.player.pos() == at {
            self.goto = Some(GoTo::next_to(&place, at));
            return Step::Wait(0.0);
        }
        // a boulder, a stump or a log over a buried walnut is broken first, with the tool its kind takes (the west's
        // last walnut lies under a boulder: the hoe was swung at the rock, three blows and a look round, again and
        // again until the day's gathering ran out)
        if buried {
            if let Some(c) = w.here.clumps.iter().find(|c| at.0 >= c.x && at.0 < c.x + c.w && at.1 >= c.y && at.1 < c.y + c.h) {
                let (tool, level) = crate::tasks::town::gifts::tool_for(&c.kind);
                let slot = w.tool(tool).filter(|t| t.level >= level).map(|t| t.slot);
                self.swings += 1;
                let why = if slot.is_none() {
                    Some(format!("the {} over it takes a better {tool:?}", c.kind))
                } else if self.swings > CLUMP_SWINGS {
                    Some(format!("the {} over it would not break", c.kind))
                } else if w.player.energy() < CLUMP_TIRED {
                    Some(format!("too tired to break the {} over it", c.kind))
                } else {
                    None
                };
                if let Some(why) = why {
                    crate::log_info!(LOG, "the walnut at {place} {at:?} is left: {why}");
                    self.given_up.insert((place, at));
                    self.target = None;
                    return Step::Wait(0.0);
                }
                self.tries = 0;
                ctx.maps.touch(&place);
                if let Some(slot) = slot {
                    return use_tool(slot, at);
                }
                return Step::Wait(0.0);
            }
        }
        self.tries += 1;
        if self.tries > PRESSES {
            // (given up for the day: a walnut that did not come of three presses or blows does not come of three more.
            // Looked at afresh, what was taken is gone from the game's own list anyway)
            self.given_up.insert((place, at));
            self.target = None;
            self.left = None;
            self.settle = PICK_UP;
            return Step::Wait(0.3);
        }
        if buried {
            let Some(hoe) = w.tool(Tool::Hoe).map(|t| t.slot) else {
                self.given_up.insert((place, at));
                self.target = None;
                return Step::Wait(0.0);
            };
            return use_tool(hoe, at);
        }
        interact(at, w.items().find(|i| i.tool.is_some()).map(|i| i.slot))
    }
}

/// The parrots paid, as many as the walnuts in hand (and, for the golden one, the gold) allow, in their order; each
/// looked up afresh, since one built opens the next.
pub struct Perches {
    /// the game time (hhmm) to stop by
    until: i64,
    /// the walk to the next perch
    goto: Option<GoTo>,
    /// the perch being paid: (parrot, place, tile)
    target: Option<(String, String, Pos)>,
    /// presses made on it
    presses: i64,
    /// answers given to its question
    answered: i64,
    /// looks left to wait for a building to begin
    settle: i64,
    /// parrots paid
    paid: i64,
    /// parrots given up on
    given_up: HashSet<String>,
    /// gold left in the purse beside the golden parrot's price
    spare: i64,
    /// another parrot could be paid with what is left once the one in hand is: only then is its building waited for
    chained: bool,
}

/// Looks waited after a parrot is paid, for its building to begin and the next to be let.
const BUILD_LOOKS: i64 = 30;

impl Perches {
    /// The paying of the parrots until a game time (hhmm), keeping `spare` gold in the purse.
    pub fn new(until: i64, spare: i64) -> Perches {
        Perches { until, goto: None, target: None, presses: 0, answered: 0, settle: 0, paid: 0, given_up: HashSet::new(), spare, chained: false }
    }
}

impl Task for Perches {
    fn name(&self) -> String {
        "pay the island's parrots".to_string()
    }

    fn place(&self) -> Option<String> {
        Some(DOCK.to_string())
    }

    fn deadline(&self) -> Option<i64> {
        Some(self.until)
    }

    fn achieved(&self) -> Option<i64> {
        Some(self.paid)
    }

    fn stands_by(&self) -> bool {
        self.settle > 0
    }

    fn on_menu(&mut self, ctx: &mut Ctx) -> Option<Step> {
        let menu = ctx.world.menu.as_ref()?;
        if menu.kind != "DialogueBox" || menu.responses.is_empty() || self.target.is_none() {
            return None;
        }
        let key = menu.responses.iter().find(|r| r.key.eq_ignore_ascii_case("Yes") || r.key.ends_with("_Yes")).map(|r| r.key.clone())?;
        self.answered += 1;
        crate::log_info!(LOG, "{}: answering {key} to the parrot of {:?}", self.name(), self.target.as_ref().map(|t| &t.0));
        Some(Step::act("answer", json!({ "key": key })))
    }

    fn step(&mut self, ctx: &mut Ctx) -> Step {
        if let Some(wait) = busy(ctx.world) {
            return wait;
        }
        if self.settle > 0 {
            self.settle -= 1;
            return Step::Wait(0.5);
        }
        if let Some(goto) = self.goto.as_mut() {
            match goto.step(ctx) {
                Step::Done => self.goto = None,
                Step::Fail(why) => {
                    if let Some((name, place, at)) = self.target.take() {
                        crate::log_info!(LOG, "the parrot of {name} at {place} {at:?} is left for another day: {why}");
                        self.given_up.insert(name);
                    }
                    self.goto = None;
                    return Step::Wait(0.0);
                }
                other => return other,
            }
        }
        if self.target.is_none() {
            let Some(isle) = report(ctx) else { return Step::Fail("the island's report could not be had".to_string()) };
            let (walnuts, found, golden) = (isle.walnuts, isle.found, isle.golden_parrot);
            let mut open: Vec<(String, String, Pos, i64)> = Vec::new();
            // (and every parrot still idle, let yet or not: one paid lets the next, the turtle's the farmhouse's)
            let mut idle: Vec<(String, i64)> = Vec::new();
            for (place, v) in &isle.places {
                for p in v.perches.iter().filter(|p| p.idle) {
                    idle.push((p.name.clone(), p.nuts));
                }
                for p in v.perches.iter().filter(|p| p.idle && p.available && reachable(&isle, place)) {
                    open.push((p.name.clone(), place.clone(), p.at, p.nuts));
                }
            }
            let purse = ctx.world.player.purse.max(ctx.world.player.money);
            let missing = WALNUTS - found;
            let pick = open
                .iter()
                .filter(|(name, _, _, _)| !self.given_up.contains(name))
                .filter(|(name, _, _, nuts)| if name == GOLDEN { !golden && missing > 0 && purse >= missing * PARROT_GOLD + self.spare } else { walnuts >= *nuts })
                // (the golden parrot before the rest: its walnuts come overnight)
                .min_by_key(|(name, _, _, _)| if name == GOLDEN { 0 } else { 1 + PERCH_ORDER.iter().position(|o| o == name).unwrap_or(PERCH_ORDER.len()) });
            let Some((name, place, at, nuts)) = pick.cloned() else {
                crate::log_info!(
                    LOG,
                    "no parrot left to pay today: {walnuts} walnuts in hand, {found} found, {} paid ({} still idle)",
                    self.paid,
                    open.iter().map(|o| format!("{} {}", o.0, o.3)).collect::<Vec<_>>().join(", ")
                );
                return Step::Done;
            };
            crate::log_info!(LOG, "to the parrot of {name} at {place} {at:?} ({nuts} walnuts; {walnuts} in hand, {found} found)");
            // (is there one more to pay after it, with the walnuts left? Then its building is waited for, as it may
            // open the next; else the job ends with the payment. Thirty looks were stood through after every parrot,
            // twenty minutes on its perch's tile, with nothing left to pay for)
            let left = if name == GOLDEN { walnuts } else { walnuts - nuts };
            self.chained = idle.iter().any(|(n, cost)| *n != name && n != GOLDEN && !self.given_up.contains(n) && *cost <= left);
            self.target = Some((name, place, at));
            self.presses = 0;
            self.answered = 0;
        }
        let Some((name, place, at)) = self.target.clone() else { return Step::Wait(0.0) };
        let w = ctx.world;
        // paid: the answer given (twice for the golden parrot, which asks "are you sure?")
        if self.answered >= if name == GOLDEN { 2 } else { 1 } {
            crate::log_info!(LOG, "the parrot of {name} is paid");
            self.paid += 1;
            self.given_up.insert(name);
            self.target = None;
            if !self.chained {
                return Step::Done;
            }
            self.settle = BUILD_LOOKS;
            return Step::Wait(0.5);
        }
        if w.player.location != place || distance(w.player.pos(), at) > 1 || w.player.pos() == at {
            self.goto = Some(GoTo::next_to(&place, at));
            return Step::Wait(0.0);
        }
        self.presses += 1;
        if self.presses > PRESSES + 2 {
            crate::log_info!(LOG, "the parrot of {name} at {place} {at:?} asked nothing");
            self.given_up.insert(name);
            self.target = None;
            return Step::Wait(0.0);
        }
        interact(at, w.items().find(|i| i.tool.is_some()).map(|i| i.slot))
    }
}

/// A day on the island: the boat, each job by its hour, the boat home whatever came of them.
pub struct Trip {
    /// the steps in order, each with the hour it is given up at
    steps: Vec<(Box<dyn Task>, Option<i64>)>,
    /// a step failed, so the rest is skipped for the way home
    gave_up: bool,
    /// when Willy's shop, the way to the boat, opens today (hhmm)
    opens: i64,
}

impl Trip {
    /// `before`: what is done at home first (room made in the pack, a gift fetched). `jobs`: what is done there,
    /// each until its own hour.
    pub fn new(before: Vec<Box<dyn Task>>, jobs: Vec<(Box<dyn Task>, i64)>) -> Trip {
        let mut steps: Vec<(Box<dyn Task>, Option<i64>)> = Vec::new();
        steps.extend(before.into_iter().map(|t| (t, None)));
        steps.push((Box::new(Boat::new(false)), Some(LATEST_START + 200)));
        steps.extend(jobs.into_iter().map(|(t, until)| (t, Some(until))));
        // (home by a farm totem when one is carried, by the boat otherwise)
        steps.push((Box::new(volcano::Home::new()), None));
        Trip { steps, gave_up: false, opens: SHOP_OPENS }
    }

    /// Willy's shop opens at this hour today (eight once his letter has said so).
    pub fn opening(mut self, opens: i64) -> Trip {
        self.opens = opens;
        self
    }
}

impl Task for Trip {
    fn name(&self) -> String {
        "a day on the island".to_string()
    }

    fn foremost(&self) -> bool {
        true
    }

    fn place(&self) -> Option<String> {
        Some("Beach".to_string())
    }

    /// (Willy's door, while the boat is still to be taken: the farm's own round is done before the walk there, and
    /// the walk set off for when it ends at the door as it opens. Set out at half past six for a door that opens at
    /// nine, the farmer stood at the beach's top every island morning and the chores were "too late" by evening)
    fn not_before(&self) -> Option<i64> {
        self.steps.iter().any(|(t, _)| t.name() == "take the boat to the island").then_some(self.opens)
    }

    fn fishes(&self) -> bool {
        self.steps.first().is_some_and(|(t, _)| t.fishes())
    }

    /// (Never given up for a standstill: dropped on the island's sand, the farmer was left there with a day's
    /// errands that all had "no route". Each job gives its own walks up.)
    fn stands_by(&self) -> bool {
        true
    }

    fn on_menu(&mut self, ctx: &mut Ctx) -> Option<Step> {
        self.steps.first_mut().and_then(|(t, _)| t.on_menu(ctx))
    }

    fn step(&mut self, ctx: &mut Ctx) -> Step {
        let now = ctx.world.clock.time;
        let there = on_island(&ctx.world.player.location);
        if !there && now >= LATEST_START && self.steps.iter().any(|(t, _)| t.name().contains("to the island")) {
            crate::log_info!(LOG, "too late in the day for the island");
            return Step::Done;
        }
        loop {
            let left = self.steps.len();
            let Some((task, until)) = self.steps.first_mut() else { break };
            let late = until.is_some_and(|u| now >= u) && ctx.world.fishing.phase != "minigame";
            // never got there: only the way home is left (and it is not needed)
            let skip = self.gave_up && left > 1;
            if late || skip {
                crate::log_info!(LOG, "{}: {}", task.name(), if skip { "skipped" } else { "out of time" });
                self.steps.remove(0);
                continue;
            }
            match task.step(ctx) {
                Step::Done => {
                    crate::log_info!(LOG, "{}: done [{} {} {:?}]", task.name(), now, ctx.world.player.location, ctx.world.player.pos());
                    self.steps.remove(0);
                }
                Step::Fail(why) => {
                    crate::log_info!(LOG, "{} failed: {why}", task.name());
                    let last = left == 1;
                    self.steps.remove(0);
                    if last {
                        return Step::Fail(why);
                    }
                    if !there {
                        self.gave_up = true;
                    }
                }
                other => return other,
            }
        }
        Step::Done
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_islands_places() {
        assert!(on_island("IslandSouth") && on_island("IslandFarmHouse") && on_island("VolcanoDungeon3") && on_island("Caldera"));
        assert!(!on_island("FishShop") && !on_island("BoatTunnel") && !on_island("Farm"));
    }

    #[test]
    fn a_trip_ends_with_the_boat_home() {
        let trip = Trip::new(Vec::new(), vec![(Box::new(Gather::new(1800)), 1800)]);
        let names: Vec<String> = trip.steps.iter().map(|(t, _)| t.name()).collect();
        assert_eq!(names, vec!["take the boat to the island", "gather the island's walnuts", "go home from the island"]);
        assert!(trip.foremost());
    }
}
