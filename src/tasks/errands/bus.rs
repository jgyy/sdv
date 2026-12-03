//! The bus to the Calico Desert (running once the Vault is done, while Pam is at the wheel): the ticket machine at the
//! Bus Stop asks "buy a ticket?", and the bus in the desert asks "back to Pelican Town?". Both are the game's own
//! questions, answered yes; the bus drives off by itself.
//!
//! A day in the desert: Sandy (a talk and a gift she loves), her seeds the shipping collection still lacks, the desert's
//! forage (coconuts, cactus fruit) and its pond's fish (sandfish, scorpion carp), then the bus home.

use serde_json::json;

use crate::tasks::forage::Forage;
use crate::tasks::shop::{Shopping, Want};
use crate::tasks::social::{Social, Visit};
use crate::tasks::upkeep::Fetch;
use crate::tasks::{busy, interact, Ctx, GoTo, Step, Task};
use crate::world::map::distance;

/// What the ticket costs.
pub const TICKET: i64 = 500;
/// Pam drives the bus between these hours (hhmm).
pub const BUS_FROM: i64 = 1000;
/// The bus stops running at this hour (hhmm).
pub const BUS_UNTIL: i64 = 1700;
/// The desert bus's door (asked from the tile below it), and looks at the game while the bus drives.
pub const DESERT_BUS_DOOR: crate::world::Pos = (18, 26);
/// A dive in the Skull Cavern turns back by then (hhmm): the bus home and the walk to bed come after.
pub const DIVE_UNTIL: i64 = 2400;
/// Slots made free before a dive's day sets out.
pub const DIVE_ROOM: i64 = 10;
/// A day in the desert is not set out on after this (hhmm).
pub const TRIP_LATEST_START: i64 = 1530;
/// The game's ticks the bus is given to drive off once its question is answered, and the farmer to be set down
/// once it is there; and how near its door (in steps) the farmer stands when set down. (Counted in looks, both ran
/// out in a moment once a look came to be answered at every change in whether the farmer can move: the bus was
/// "there" with the farmer still in its seat, half a map from the door, and Sandy, the cavern and the bus home were
/// all "no route" from there. Four days in the desert of five ended at the bus stop.)
const RIDE_TICKS: i64 = 2400;
/// The game's ticks the farmer is given to be set down once the bus has arrived.
const ARRIVAL_TICKS: i64 = 1800;
/// How near the bus door, in steps, the farmer stands when set down.
const SET_DOWN: i64 = 4;
/// A day in the desert starts by this (hhmm): it is the day's main errand.
pub const TRIP_START_BY: i64 = 1200;
/// Out of the desert by this (hhmm): the pond's fish and the forage end then, and the bus goes home.
pub const TRIP_UNTIL: i64 = 1900;
/// Where Pam stands when she drives: the ticket machine sells nothing unless she is on this very tile (the game's
/// own check; with her still walking up to it, the machine answered "no driver" and the day's trip was given up).
const PAM_POST: crate::world::Pos = (21, 10);
/// Waited for Pam at the bus until this (hhmm).
const PAM_LATE: i64 = 1300;
/// The desert's warp totem: the way there when Pam does not drive.
pub const DESERT_TOTEM: &str = "(O)261";
/// Desert totems kept by, made when fewer lie by.
pub const DESERT_TOTEMS: i64 = 3;
/// Tries at the ticket machine (or the bus) before giving up for the day.
const TRIES: i64 = 4;

/// A ride on the bus, to the desert or back home.
pub struct TakeBus {
    /// going to the desert, not home
    pub to_desert: bool,
    /// the walk to the bus or ticket machine, while it lasts
    goto: Option<GoTo>,
    /// how many times the ticket machine or the bus has been asked
    asked: i64,
    /// the game's question has been answered yes
    answered: bool,
    /// the game's tick when the question was answered, and when the bus was first seen to have arrived
    answered_at: Option<i64>,
    /// the game's tick when the bus was first seen to have arrived
    arrived_at: Option<i64>,
}

impl TakeBus {
    /// A ride to the desert when `to_desert` is set, else the ride home.
    pub fn new(to_desert: bool) -> TakeBus {
        TakeBus { to_desert, goto: None, asked: 0, answered: false, answered_at: None, arrived_at: None }
    }

    /// Where the ride starts and where it ends, as location names.
    fn ends(&self) -> (&'static str, &'static str) {
        if self.to_desert {
            ("BusStop", "Desert")
        } else {
            ("Desert", "BusStop")
        }
    }
}

impl Task for TakeBus {
    fn stands_by(&self) -> bool {
        true
    }

    fn name(&self) -> String {
        if self.to_desert { "take the bus to the desert" } else { "take the bus home" }.to_string()
    }

    fn place(&self) -> Option<String> {
        Some(self.ends().0.to_string())
    }

    fn not_before(&self) -> Option<i64> {
        self.to_desert.then_some(BUS_FROM)
    }

    fn deadline(&self) -> Option<i64> {
        self.to_desert.then_some(BUS_UNTIL)
    }

    fn on_menu(&mut self, ctx: &mut Ctx) -> Option<Step> {
        let menu = ctx.world.menu.as_ref()?;
        // (a notice after the answer is the machine's refusal: asked again once it is gone)
        if menu.kind == "DialogueBox" && menu.responses.is_empty() && self.answered && self.to_desert && ctx.world.player.location == "BusStop" {
            crate::log_info!(crate::logging::Logger::new("sdvbot.bus"), "the ticket machine said: {}", menu.text.chars().take(80).collect::<String>());
            self.answered = false;
            self.answered_at = None;
            return None;
        }
        if menu.kind != "DialogueBox" || menu.responses.is_empty() || self.answered {
            return None;
        }
        let key = menu.responses.iter().find(|r| r.key.starts_with("Yes") || r.key.ends_with("_Yes")).map(|r| r.key.clone())?;
        self.answered = true;
        self.answered_at = Some(ctx.world.tick);
        crate::log_info!(crate::logging::Logger::new("sdvbot.bus"), "{}: answering {key}", self.name());
        Some(Step::act("answer", json!({ "key": key })))
    }

    fn step(&mut self, ctx: &mut Ctx) -> Step {
        let (from, to) = self.ends();
        if ctx.world.player.location == to {
            // (there, but still on the bus as it drives in: off the map or not yet let go. A walk planned from that
            // seat found "no route from Desert to SandyHouse", and the day in the desert was over in twenty minutes)
            let (at, tick) = (ctx.world.player.pos(), ctx.world.tick);
            let since = *self.arrived_at.get_or_insert(tick);
            let door = if to == "Desert" { Some(DESERT_BUS_DOOR) } else { ctx.grid(to).ok().and_then(|g| g.spot("bus")) };
            let down = at.0 >= 0 && at.1 >= 0 && ctx.world.player.can_move && door.is_none_or(|d| distance(at, d) <= SET_DOWN);
            if !down && (tick - since).abs() < ARRIVAL_TICKS {
                return Step::Wait(0.5);
            }
            return Step::Done;
        }
        // the question answered: the farmer boards and the bus drives off (off the map meanwhile, however long)
        if self.answered {
            let (x, y) = ctx.world.player.pos();
            if x < 0 || y < 0 {
                return Step::Wait(0.5);
            }
            if (ctx.world.tick - self.answered_at.unwrap_or(ctx.world.tick)).abs() > RIDE_TICKS {
                self.answered = false;
                return Step::Fail("the bus did not leave".to_string());
            }
            return Step::Wait(0.5);
        }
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
        if w.player.location != from {
            // (home by the bus only from the desert: from Sandy's or the Skull Cavern out to it first; from anywhere
            // else there is nothing to do)
            if !self.to_desert && !matches!(w.player.location.as_str(), "SandyHouse" | "SkullCave") {
                return Step::Done;
            }
            self.goto = Some(GoTo::location(from));
            return Step::Wait(0.0);
        }
        if self.to_desert && w.player.money < TICKET {
            return Step::Fail("no money for a ticket".to_string());
        }
        // (the bus runs while Pam is at the wheel: before ten, or while she is not there yet, wait for her)
        if self.to_desert && !self.answered {
            let pam_here = ctx.npc_at("Pam").ok().flatten().is_some_and(|(l, at)| l == from && at == PAM_POST);
            let now = w.clock.time;
            if now >= BUS_UNTIL {
                return Step::Fail("the bus has stopped for the day".to_string());
            }
            if now < BUS_FROM || !pam_here {
                // (with Pam not at the wheel today by her schedule, or not by one o'clock, a desert totem carried takes
                // the farmer there: the bus was waited for until one, and the day's dive dropped, twice in a row)
                let scheduled = ctx.maps.npcs(ctx.game, 60.0).ok().and_then(|n| n.get("Pam").map(|p| p.schedule.iter().any(|(_, l, at)| l == from && *at == PAM_POST))).unwrap_or(true);
                if !pam_here && now >= BUS_FROM && (now >= PAM_LATE || !scheduled) {
                    if let Some(totem) = ctx.world.items().find(|i| i.id == DESERT_TOTEM) {
                        crate::log_info!(crate::logging::Logger::new("sdvbot.bus"), "Pam is not at the bus{}: a desert totem instead", if scheduled { "" } else { " today" });
                        return Step::act("use", json!({ "slot": totem.slot }));
                    }
                }
                if now >= PAM_LATE && !pam_here {
                    return Step::Fail("Pam is not at the bus".to_string());
                }
                return Step::Wait(1.0);
            }
        }
        let grid = match ctx.here() {
            Ok(g) => g,
            Err(e) => return Step::Fail(e.0),
        };
        // (the desert's bus has no ticket machine: its door is asked "back to Pelican Town?")
        let Some(bus) = grid.spot("bus").or_else(|| (from == "Desert").then_some(DESERT_BUS_DOOR)) else {
            return Step::Fail(format!("no bus at {from}"));
        };
        if distance(w.player.pos(), bus) > 1 {
            self.goto = Some(GoTo::next_to(from, bus));
            return Step::Wait(0.0);
        }
        self.asked += 1;
        if self.asked > TRIES {
            return Step::Fail("no ticket (is Pam at the bus?)".to_string());
        }
        // the desert's bus asks its question when the farmer steps onto its door, not when the door is clicked: onto it
        // (off it and back on, when the farmer stands there already)
        if from == "Desert" {
            let off = (bus.0, bus.1 + 1);
            let path = if w.player.pos() == bus { vec![[off.0, off.1], [bus.0, bus.1]] } else { vec![[bus.0, bus.1]] };
            return Step::act("walk", json!({ "path": path }));
        }
        // (a tool in hand: an object held would be offered to the machine)
        let tool = w.items().find(|i| i.tool.is_some()).map(|i| i.slot);
        interact(bus, tool)
    }
}

/// Sandy's seeds for crops the collection still lacks: (seed name, harvest id, the season it grows in).
pub const OASIS_SEEDS: [(&str, &str, crate::world::Season); 3] =
    [("Rhubarb Seeds", "252", crate::world::Season::Spring), ("Starfruit Seeds", "268", crate::world::Season::Summer), ("Beet Seeds", "284", crate::world::Season::Fall)];
/// How many seeds of a crop the collection lacks are bought from Sandy.
pub const SEED_SAMPLE: i64 = 12;
/// ... and of a crop of which fifteen are to be shipped.
pub const SEED_POLY: i64 = 18;

/// A day out in the desert, until `until` (hhmm): the gift fetched first, the bus, Sandy, her seeds, forage, fishing in
/// the pond, the bus home. Each step ends by its own time; the bus home always comes last, whatever happened before.
pub struct DesertTrip {
    /// the day's steps in order, each with the hour (hhmm) it is cut short at, if any
    steps: Vec<(Box<dyn Task>, Option<i64>)>,
    /// the trip never got to the desert: nothing more to do there
    gave_up: bool,
    /// a dive into the Skull Cavern is part of it: the day's great errand, begun as soon as the animals are seen to
    diving: bool,
    /// a desert totem goes first: the trip begins at seven, not with the bus
    early: bool,
}

impl DesertTrip {
    /// `tidy`: room made in the pack first (there is no chest in the desert for what is bought and found there).
    pub fn new(tidy: Option<Box<dyn Task>>, gift: Option<String>, seeds: Vec<Want>, until: i64, fish: bool) -> DesertTrip {
        let mut steps: Vec<(Box<dyn Task>, Option<i64>)> = Vec::new();
        if let Some(t) = tidy {
            steps.push((t, None));
        }
        if let Some(g) = gift.clone() {
            steps.push((Box::new(Fetch::optional(vec![(g, 1)])), None));
        }
        steps.push((Box::new(TakeBus::new(true)), Some(BUS_UNTIL)));
        steps.push((Box::new(Social::new(vec![Visit::new("Sandy", gift)], until)), Some(until)));
        if let Some(shop) = Shopping::new("Sandy", seeds).filter(|s| !s.wants.is_empty()) {
            steps.push((Box::new(shop), Some(until)));
        }
        let forage_until = if fish { crate::world::time_of((crate::world::minutes_of(until) - 120).max(crate::world::minutes_of(1200))) } else { until };
        steps.push((Box::new(Forage::new(vec!["Desert".to_string()], forage_until)), Some(forage_until)));
        if fish {
            steps.push((Box::new(crate::tasks::fish::Fishing::new("Desert", until)), Some(until)));
        }
        steps.push((Box::new(TakeBus::new(false)), None));
        DesertTrip { steps, gave_up: false, diving: false, early: false }
    }

    /// And a dive in the Skull Cavern down to `target` (a mine floor: 145 is its 25th) before the bus home, with
    /// `staircases` crafted first from the chest's stone.
    pub fn dive(mut self, target: Option<i64>, staircases: i64) -> DesertTrip {
        /// Staircases taken along at most (all there are, for the Cryptic Note's hundred floors).
        const STAIRS_CARRIED: i64 = 999;
        let Some(target) = target else { return self };
        if staircases > 0 {
            let craft = crate::plan::milestones::fetching(vec![("390".to_string(), staircases * 99)], Box::new(crate::tasks::craft::Craft::new("Staircase", false, staircases)));
            // (after the pack is tidied: made first of all, thirteen staircases found "no room in the backpack for
            // what it makes", and the whole day in the desert was skipped with them)
            let at = self.steps.iter().position(|(t, _)| t.name().starts_with("make room")).map_or(0, |i| i + 1);
            self.steps.insert(at, (craft, None));
        }
        self.diving = true;
        // (and food that heals, from the chests, taken just before the bus: see `TRIP_DISHES`; and every staircase made
        // before and put away, which only the day's new ones were: ninety-four lay in a chest while the dive turned back
        // at the fifteenth floor, "no way down")
        let bus = self.steps.iter().position(|(t, _)| t.name().contains("the bus")).unwrap_or(0);
        let take = vec![(crate::plan::keep::RICH_DISH.to_string(), crate::plan::keep::TRIP_DISHES), (crate::tasks::mine::STAIRCASE.to_string(), STAIRS_CARRIED)];
        self.steps.insert(bus, (Box::new(Fetch::optional(take)), None));
        let mut mining = crate::tasks::mine::Mining::new(DIVE_UNTIL, target, true);
        mining.skull = true;
        // (right after Sandy: the dive is the day, the shopping and foraging fit round it or not at all)
        // (her seeds before it too: they are a step from where she stands, and after the dive they were "out of time"
        // or refused to a pack full of the cavern's stones, so no beet was ever grown)
        let after = |prefix: &str| self.steps.iter().position(|(t, _)| t.name().starts_with(prefix)).map(|i| i + 1);
        let at = after("shop at Sandy").or_else(|| after("visit")).unwrap_or(self.steps.len() - 1);
        self.steps.insert(at, (Box::new(mining), Some(DIVE_UNTIL + 100)));
        self
    }

    /// And bombs for the dive (its mummies, and the stones of a farm that blasts its way down: see
    /// [`crate::tasks::mine::BOMBS`]): `carry` taken from the chests, `craft` more made first of `ore` by `recipe`
    /// (four ore and a lump of coal each), both just before the bus (after the pack was tidied).
    pub fn bombs(mut self, carry: i64, craft: i64, recipe: &str, ore: &str) -> DesertTrip {
        let at = self.steps.iter().position(|(t, _)| t.name().contains("the bus")).unwrap_or(0);
        if craft > 0 {
            let made = crate::plan::milestones::fetching(vec![(ore.to_string(), craft * 4), ("382".to_string(), craft)], Box::new(crate::tasks::craft::Craft::new(recipe, false, craft)));
            self.steps.insert(at, (made, None));
        }
        // (by their bare ids, as a fetch names things: asked for as "(O)287" nothing matched, no bomb was ever taken
        // along, and every mummy struck down rose again)
        if carry > 0 {
            self.steps.insert(at, (Box::new(Fetch::optional(crate::tasks::mine::BOMBS.iter().map(|id| (crate::world::item::bare(id).to_string(), carry)).collect())), None));
        }
        self
    }

    /// And a desert totem carried, for a day Pam does not drive (made first, of what the recipe takes, while fewer
    /// than [`DESERT_TOTEMS`] lie by and the recipe is known).
    pub fn totems(mut self, all: &crate::world::World, progress: &crate::data::perfection::Progress) -> DesertTrip {
        // (two hardwood, a coconut and four iridium ore: with one hardwood counted, the craft fell short "3 of the 6")
        let makings = [("709", 2), ("88", 1), ("386", 4)];
        let have = all.count(DESERT_TOTEM);
        let can_make = makings.iter().map(|(id, n)| all.count(id) / n).min().unwrap_or(0).min(DESERT_TOTEMS - have);
        let bus = self.steps.iter().position(|(t, _)| t.name().contains("the bus")).unwrap_or(0);
        if can_make > 0 && progress.known_crafting.iter().any(|r| r == "Warp Totem: Desert") {
            let needs = makings.iter().map(|(id, n)| (id.to_string(), n * can_make)).collect();
            self.steps.insert(bus, (crate::plan::milestones::fetching(needs, Box::new(crate::tasks::craft::Craft::new("Warp Totem: Desert", false, can_make))), None));
        } else if have > 0 {
            self.steps.insert(bus, (Box::new(Fetch::optional(vec![(crate::world::item::bare(DESERT_TOTEM).to_string(), 1)])), None));
        }
        // (a dive's day goes by totem first thing: by the ten o'clock bus and Sandy's counter the cavern was reached at
        // noon, and the Cryptic Note's hundredth floor was out of time at the sixty-third)
        if self.diving && (can_make > 0 || have > 0) {
            let bus = self.steps.iter().position(|(t, _)| t.name().contains("the bus")).unwrap_or(0);
            self.steps.insert(bus, (Box::new(TotemWarp { used: 0 }), None));
            self.early = true;
        }
        self
    }

    /// And the sand dragon given its last meal (a step of Mr. Qi's treasure hunt): the essence taken along, and held
    /// up to the dragon's skull before the bus home.
    pub fn dragon(mut self, meal: Option<String>) -> DesertTrip {
        let Some(meal) = meal else { return self };
        let bus = self.steps.iter().position(|(t, _)| t.name().contains("the bus")).unwrap_or(0);
        self.steps.insert(bus, (Box::new(Fetch::new(vec![(meal.clone(), 1)])), None));
        let press = crate::tasks::town::Press::new("give the sand dragon its last meal", "Desert", (0, 0), "").at_action(crate::plan::goals::story::DRAGON_ACTION).holding(&format!("(O){meal}"));
        let last = self.steps.len() - 1;
        self.steps.insert(last, (Box::new(press), Some(TRIP_UNTIL)));
        self
    }

    /// And the desert's own ground looked over before anything else there (its artifact spots give the golden
    /// mask and relic the museum lacks; left for after the dive, the forage was "out of time" every trip).
    pub fn dig_first(mut self, go: bool) -> DesertTrip {
        if go {
            let at = self.steps.iter().position(|(t, _)| t.name().starts_with("visit")).map_or(self.steps.len() - 1, |i| i + 1);
            self.steps.insert(at, (Box::new(Forage::new(vec!["Desert".to_string()], DIG_UNTIL)), Some(DIG_UNTIL)));
        }
        self
    }

    /// And the desert trader's counter on the way to the cavern: an artifact trove for every five omni geodes while
    /// the museum lacks what troves hold (nine of its last sixteen things come out of them and the ground alone),
    /// and the desert's warp totem recipe for ten iridium bars while it is not known.
    pub fn trader(mut self, all: &crate::world::World, progress: &crate::data::perfection::Progress) -> DesertTrip {
        // (and while "Treasure Appraisal Guide" is unread: a trove holds it one time in twenty-eight, the only source
        // but the bookseller's random book of the third year on)
        let book = !progress.has("read:Book_Artifact") && all.count("Book_Artifact") == 0;
        let troves = if book || TROVE_HOLDS.iter().any(|id| progress.museum.is_missing(id)) { all.count(OMNI) / 5 } else { 0 };
        let recipe = !progress.known_crafting.iter().any(|r| r == "Warp Totem: Desert") && all.count(IRIDIUM_BAR) >= 10 + BARS_LEFT;
        let doll = progress.has("secretNote18") && !progress.has("secretNote18_done") && progress.museum.is_missing("127") && all.count("127") == 0;
        // (the trader is away at the town's Night Market: "Closed until the 18th", three times at the counter, and the
        // whole day in the desert was dropped)
        let away = crate::data::calendar::festivals_on(all.clock.season, all.clock.day).any(|f| f.name == "Night Market");
        let (troves, recipe) = if away { (0, false) } else { (troves, recipe) };
        if troves == 0 && !recipe {
            if doll {
                let at = self.steps.iter().position(|(t, _)| t.name().starts_with("visit")).unwrap_or(self.steps.len() - 1);
                self.steps.insert(at, (Box::new(crate::tasks::town::HoeAt::new("dig up the doll a secret note tells of", "Desert", (40, 55))), Some(TRIP_UNTIL)));
            }
            return self;
        }
        let carry: Vec<(String, i64)> = [(OMNI, troves * 5), (IRIDIUM_BAR, if recipe { 10 } else { 0 })].into_iter().filter(|(_, n)| *n > 0).map(|(id, n)| (id.to_string(), n)).collect();
        let bus = self.steps.iter().position(|(t, _)| t.name().contains("the bus")).unwrap_or(0);
        self.steps.insert(bus, (Box::new(Fetch::optional(carry)), None));
        let at = self.steps.iter().position(|(t, _)| t.name().starts_with("visit")).unwrap_or(self.steps.len() - 1);
        // (and the yellow doll under the desert's sand at (40, 55), once its secret note has been read)
        if doll {
            self.steps.insert(at, (Box::new(crate::tasks::town::HoeAt::new("dig up the doll a secret note tells of", "Desert", (40, 55))), Some(TRIP_UNTIL)));
        }
        let wants = if troves > 0 { vec![("(O)275".to_string(), troves)] } else { Vec::new() };
        self.steps
            .insert(at, (Box::new(crate::tasks::isle::stall::Stall::new("barter with the desert's trader", "Desert", crate::tasks::isle::stall::At::Tile(TRADER), wants, recipe)), Some(TRIP_UNTIL)));
        self
    }

    /// And the casino behind Sandy's shop (the club card opens it): ten thousand Qi coins bought with gold, a hundred
    /// at a time, and its rarecrow for them, the one of the eight no festival or shop sells for gold.
    pub fn casino(mut self, go: bool) -> DesertTrip {
        if go {
            let at = self.steps.iter().position(|(t, _)| t.name().starts_with("visit")).map_or(self.steps.len() - 1, |i| i + 1);
            let shop = crate::tasks::isle::stall::Stall::new("buy the casino's rarecrow", "Club", crate::tasks::isle::stall::At::Action("ClubShop"), vec![(CASINO_RARECROW.to_string(), 1)], false);
            self.steps.insert(at, (Box::new(shop), Some(TRIP_UNTIL)));
            self.steps.insert(at, (Box::new(ClubCoins::new(CASINO_COINS / 100)), Some(TRIP_UNTIL)));
        }
        self
    }

    /// And a prismatic shard carried between the desert's three pillars, for the galaxy sword: the shard taken
    /// along, the pillars walked to as soon as the bus is there.
    pub fn sword(mut self, go: bool) -> DesertTrip {
        if !go {
            return self;
        }
        let bus = self.steps.iter().position(|(t, _)| t.name().contains("the bus")).unwrap_or(0);
        self.steps.insert(bus, (Box::new(Fetch::new(vec![(SHARD.to_string(), 1)])), None));
        let at = self.steps.iter().position(|(t, _)| t.name().starts_with("visit")).unwrap_or(self.steps.len() - 1);
        self.steps.insert(at, (Box::new(Pillars::default()), Some(TRIP_UNTIL)));
        self
    }

    /// And the Skull Cavern's door opened before the bus home (the Skull Key's quest is done by unlocking it).
    pub fn skull(mut self, go: bool) -> DesertTrip {
        if go {
            let at = self.steps.len() - 1;
            let (cave, door) = crate::tasks::quest::SKULL_DOOR;
            self.steps.insert(at, (Box::new(crate::tasks::quest::Touch::new("open the Skull Cavern's door", cave, door)), Some(TRIP_UNTIL)));
        }
        self
    }
}

/// The desert's ground is looked over until this hour when it comes before the dive.
const DIG_UNTIL: i64 = 1230;
/// The prismatic shard, and the sword the three pillars give for one.
const SHARD: &str = "74";
/// The casino's rarecrow, its price in Qi coins, and what a hundred coins cost in gold.
pub const CASINO_RARECROW: &str = "(BC)126";
/// What the casino's rarecrow costs, in Qi coins.
const CASINO_COINS: i64 = 10_000;
/// What the casino's rarecrow costs, in gold at a thousand gold a hundred coins.
pub const CASINO_GOLD: i64 = 100_000;
/// The casino's coin counter (pressed from below it).
const COIN_COUNTER: crate::world::Pos = (12, 4);

/// Qi coins bought at the casino's counter, a hundred for a thousand gold at each asking.
pub struct ClubCoins {
    /// hundreds of coins to buy
    hundreds: i64,
    /// hundreds of coins bought so far
    bought: i64,
    /// times the counter has been pressed
    presses: i64,
    /// the walk to the counter, while it lasts
    goto: Option<GoTo>,
}

impl ClubCoins {
    /// Buy `hundreds` hundreds of Qi coins.
    pub fn new(hundreds: i64) -> ClubCoins {
        ClubCoins { hundreds, bought: 0, presses: 0, goto: None }
    }
}

impl Task for ClubCoins {
    fn name(&self) -> String {
        "buy Qi coins at the casino".to_string()
    }

    fn on_menu(&mut self, ctx: &mut Ctx) -> Option<Step> {
        let menu = ctx.world.menu.as_ref()?;
        match menu.responses.iter().find(|r| r.key.eq_ignore_ascii_case("Yes") || r.text.contains("Yes")) {
            Some(yes) if self.bought < self.hundreds => {
                self.bought += 1;
                Some(Step::act("answer", json!({ "key": yes.key })))
            }
            Some(_) => menu.responses.last().map(|no| Step::act("answer", json!({ "key": no.key }))),
            None => Some(Step::act("menu_click", json!({}))),
        }
    }

    fn step(&mut self, ctx: &mut Ctx) -> Step {
        if let Some(wait) = busy(ctx.world) {
            return wait;
        }
        if self.bought >= self.hundreds {
            crate::log_info!(crate::logging::Logger::new("sdvbot.bus"), "{} hundreds of Qi coins bought", self.bought);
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
        let near = w.player.location == "Club" && (distance(me, COIN_COUNTER) <= 1 || me == (COIN_COUNTER.0, COIN_COUNTER.1 + 2));
        if !near {
            self.goto = Some(GoTo::next_to("Club", COIN_COUNTER));
            return Step::Wait(0.0);
        }
        self.presses += 1;
        if self.presses > self.hundreds * 3 + 10 {
            return Step::Fail(format!("the casino's counter sold {} hundreds of coins and no more", self.bought));
        }
        interact(COIN_COUNTER, None)
    }
}
/// The desert trader's counter (the game's own tile for it), what is bartered there, and the museum's things an
/// artifact trove may hold. Iridium bars left at home when ten go for the totem's recipe.
const TRADER: crate::world::Pos = (41, 24);
/// The omni geode's item id.
const OMNI: &str = "749";
/// The iridium bar's item id.
const IRIDIUM_BAR: &str = "337";
/// Iridium bars left at home when ten go for the totem's recipe.
const BARS_LEFT: i64 = 15;
/// Ids of the museum's things an artifact trove may hold.
const TROVE_HOLDS: [&str; 9] = ["101", "106", "109", "112", "116", "118", "119", "124", "125"];
/// The galaxy sword's item id.
pub const GALAXY_SWORD: &str = "(W)4";
/// Steps onto the tile between the pillars before it is given up.
const PILLAR_STEPS: i64 = 4;

/// The tile between the desert's three pillars stepped onto with a prismatic shard held up: the shard is taken, and
/// the galaxy sword given.
#[derive(Default)]
pub struct Pillars {
    /// the walk to the pillars, while it lasts
    goto: Option<GoTo>,
    /// steps made onto the tile between the pillars
    steps: i64,
}

impl Task for Pillars {
    fn name(&self) -> String {
        "carry a prismatic shard between the desert's three pillars".to_string()
    }

    fn place(&self) -> Option<String> {
        Some("Desert".to_string())
    }

    fn step(&mut self, ctx: &mut Ctx) -> Step {
        if let Some(wait) = busy(ctx.world) {
            return wait;
        }
        let w = ctx.world;
        if w.items().any(|i| i.id == GALAXY_SWORD) {
            crate::log_info!(crate::logging::Logger::new("sdvbot.bus"), "the galaxy sword is in hand");
            return Step::Done;
        }
        if let Some(goto) = self.goto.as_mut() {
            match goto.step(ctx) {
                Step::Done => self.goto = None,
                other => return other,
            }
        }
        let Some(slot) = w.slot_of(&format!("(O){SHARD}")) else { return Step::Fail("no prismatic shard carried".to_string()) };
        let grid = match ctx.grid("Desert") {
            Ok(g) => g,
            Err(e) => return Step::Fail(e.0),
        };
        let Some(spot) = grid.spot("pillars") else { return Step::Fail("the desert's map shows no pillars".to_string()) };
        let me = w.player.pos();
        if w.player.location != "Desert" || distance(me, spot) > 1 {
            self.goto = Some(GoTo::next_to("Desert", spot));
            return Step::Wait(0.0);
        }
        self.steps += 1;
        if self.steps > PILLAR_STEPS {
            return Step::Fail(format!("nothing came of the tile between the pillars at {spot:?}"));
        }
        // (off it and on again when stood on already: the tile acts when it is stepped onto)
        let off = [(spot.0, spot.1 + 1), (spot.0 - 1, spot.1), (spot.0 + 1, spot.1), (spot.0, spot.1 - 1)].into_iter().find(|p| grid.passable(p.0, p.1)).unwrap_or(me);
        // (stood on it with nothing come of the step: the tile's own action asked for, shard in hand)
        if me == spot && self.steps % 2 == 0 {
            return Step::act("touch", json!({ "slot": slot }));
        }
        let path = if me == spot { vec![[off.0, off.1], [spot.0, spot.1]] } else { vec![[spot.0, spot.1]] };
        Step::act("walk", json!({ "path": path, "hold": slot }))
    }
}

/// The desert reached by a warp totem carried, first thing in the morning; with none carried (or the farmer there
/// already) it is done at once and the bus takes over.
pub struct TotemWarp {
    /// looks since the totem was used
    used: i64,
}

/// The hour (hhmm) a dive's day by totem sets out.
const TOTEM_FROM: i64 = 700;
/// Looks a totem is given to carry the farmer off before the bus is tried instead.
const TOTEM_LOOKS: i64 = 40;

impl Task for TotemWarp {
    fn name(&self) -> String {
        "warp to the desert".to_string()
    }

    fn step(&mut self, ctx: &mut Ctx) -> Step {
        if ctx.world.player.location == "Desert" || self.used > TOTEM_LOOKS {
            return Step::Done;
        }
        if let Some(wait) = crate::tasks::busy(ctx.world) {
            return wait;
        }
        if self.used > 0 {
            self.used += 1;
            return Step::Wait(0.25);
        }
        let Some(totem) = ctx.world.items().find(|i| i.id == DESERT_TOTEM) else { return Step::Done };
        self.used = 1;
        crate::log_info!(crate::logging::Logger::new("sdvbot.bus"), "a desert totem first thing: the day's dive begins early");
        Step::act("use", json!({ "slot": totem.slot }))
    }
}

impl Task for DesertTrip {
    fn name(&self) -> String {
        "a day in the desert".to_string()
    }

    /// (A dive is twelve hours' work when begun with the first bus, and was four when the farm's round came first.)
    fn foremost(&self) -> bool {
        self.diving
    }

    fn place(&self) -> Option<String> {
        Some("BusStop".to_string())
    }

    /// (A dive's day is begun an hour before the first bus: the staircases and bombs made, the walk to the stop.)
    fn not_before(&self) -> Option<i64> {
        Some(if self.early {
            TOTEM_FROM
        } else if self.diving {
            BUS_FROM - 70
        } else {
            BUS_FROM
        })
    }

    fn start_by(&self) -> Option<i64> {
        Some(TRIP_START_BY)
    }

    fn fishes(&self) -> bool {
        self.steps.first().is_some_and(|(t, _)| t.fishes())
    }

    fn stands_by(&self) -> bool {
        self.steps.first().is_some_and(|(t, _)| t.stands_by())
    }

    fn on_menu(&mut self, ctx: &mut Ctx) -> Option<Step> {
        self.steps.first_mut().and_then(|(t, _)| t.on_menu(ctx))
    }

    fn step(&mut self, ctx: &mut Ctx) -> Step {
        let now = ctx.world.clock.time;
        let in_desert = matches!(ctx.world.player.location.as_str(), "Desert" | "SandyHouse" | "SkullCave");
        // not left yet and the afternoon come (a restart replanned the day, an errand ran long): too late to be worth it
        if !in_desert && now >= TRIP_LATEST_START && self.steps.iter().any(|(t, _)| t.name().contains("to the desert")) {
            crate::log_info!(crate::logging::Logger::new("sdvbot.bus"), "too late in the day for the desert");
            return Step::Done;
        }
        loop {
            let left = self.steps.len();
            let Some((task, until)) = self.steps.first_mut() else { break };
            // (a step past its time is cut short, unless it is the bus home; a fish on the line is landed first)
            let late = until.is_some_and(|u| now >= u) && ctx.world.fishing.phase != "minigame";
            // never got there: the rest is for the desert, and only the way home is left (if it is needed at all)
            let skip = self.gave_up && left > 1;
            if late || skip {
                crate::log_info!(crate::logging::Logger::new("sdvbot.bus"), "{}: {}", task.name(), if skip { "skipped" } else { "out of time" });
                self.steps.remove(0);
                continue;
            }
            let name = task.name();
            match task.step(ctx) {
                Step::Done => {
                    self.steps.remove(0);
                }
                Step::Fail(why) => {
                    crate::log_info!(crate::logging::Logger::new("sdvbot.bus"), "{name} failed: {why}");
                    let last = left == 1;
                    self.steps.remove(0);
                    if last {
                        return Step::Fail(why);
                    }
                    // (a warp totem that could not be made is no reason to stay home: the bus goes instead. One short of
                    // its hardwood, the day's dive was "skipped" with it, three times running)
                    if !in_desert && !name.contains("Warp Totem") {
                        self.gave_up = true;
                    }
                }
                other => return other,
            }
        }
        Step::Done
    }
}
