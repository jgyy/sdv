//! The Night Market's submarine (winter 15 to 17, from five in the afternoon): a ride down to three fish found nowhere
//! else. Boarding is free. The lever by the door asks whether to dive, for a thousand gold; the boat sinks for twenty
//! seconds, and from that moment its door is shut (the game ignores the map's warp). On the bottom a curtain draws
//! back from the pool in the floor, and only then can a line be cast. The lever asks again, to rise: twenty seconds
//! more, and the door opens.
//!
//! One task for the whole ride, because whoever dives must also come up. The first ride was a list of steps: its
//! fishing found no water on the bot's map of the boat and failed, the steps after it (the lever, the door) were
//! dropped with it, and the farmer stood shut in below until two in the morning, two nights running. Here every way
//! out of the fishing leads to the lever, the boat's own state (as the bridge reports it) says what comes next, and a
//! farmer found in the boat by any other task is brought up and out first ([`shut_in`]).

use crate::tasks::fish::Fishing;
use crate::tasks::town::Press;
use crate::tasks::{Ctx, GoTo, Step, Task};
use crate::world::World;

/// The log of the submarine errand.
const LOG: crate::logging::Logger = crate::logging::Logger::new("sdvbot.town");

/// The map that stands in the Beach's stead on the market's days, and the boat's own.
pub const MARKET: &str = "BeachNightMarket";
/// The boat's own map.
pub const BOAT: &str = "Submarine";
/// What a dive costs, and when the market opens.
pub const FARE: i64 = 1000;
/// The hour (hhmm) the market opens.
pub const OPENS: i64 = 1700;
/// The ride is begun by this hour or not at all (the evening's last errands are home ones).
const BOARD_BY: i64 = 2000;
/// Looks (half a game second each) the boat is given to sink and draw its curtain before the ride is called off, and
/// walks out of a boat that has risen before the task gives up.
const SINKING: i64 = 240;
/// Walks out of a boat that has risen before the task gives up.
const WAYS_OUT: i64 = 40;

/// The stages of a ride.
#[derive(Clone, Copy, Debug, PartialEq)]
enum Stage {
    /// Walking on board.
    Board,
    /// Pressing the lever to dive.
    Dive,
    /// Fishing in the pool on the bottom.
    Fish,
    /// Pressing the lever to rise.
    Rise,
    /// Walking out of the boat.
    Leave,
}

/// One ride in the submarine, from the boarding to the way out.
pub struct Ride {
    /// where the ride has got to
    stage: Stage,
    /// the fish it dives for, and the hour the rod is put up
    wanted: Vec<String>,
    /// the hour (hhmm) the rod is put up
    until: i64,
    /// the lever press in hand
    press: Option<Press>,
    /// the fishing on the bottom
    fishing: Option<Fishing>,
    /// the walk in hand
    goto: Option<GoTo>,
    /// looks spent in the stage in hand
    waited: i64,
    /// walks out of the boat so far
    walks: i64,
    /// casts of the rod so far
    casts: i64,
}

impl Ride {
    /// A ride to fish for `wanted` until `until` (hhmm).
    pub fn new(wanted: Vec<String>, until: i64) -> Ride {
        Ride { stage: Stage::Board, wanted, until, press: None, fishing: None, goto: None, waited: 0, walks: 0, casts: 0 }
    }

    /// For a farmer found in the boat with no ride in hand: up and out.
    pub fn out() -> Ride {
        Ride { stage: Stage::Rise, ..Ride::new(Vec::new(), 0) }
    }

    /// The lever pressed and its question answered. (Whether anything came of it the boat itself says, at the next
    /// look: a press that did nothing is simply made again.)
    fn lever(&mut self, ctx: &mut Ctx, label: &str) -> Step {
        let press = self.press.get_or_insert_with(|| Press::new(label, BOAT, (0, 0), "Yes").at_spot("lever"));
        match press.step(ctx) {
            Step::Done | Step::Fail(_) => {
                self.press = None;
                Step::Wait(0.5)
            }
            other => other,
        }
    }

    /// Go on to `stage` and start its count of looks afresh.
    fn to(&mut self, stage: Stage) -> Step {
        self.stage = stage;
        self.press = None;
        self.waited = 0;
        Step::Wait(0.0)
    }
}

/// The way out for a farmer standing in the boat while the task in hand is not its ride (the ride was dropped at
/// midnight, the bot was started anew below): no other task can walk out of a boat that is under water.
pub fn shut_in(world: &World, current: Option<&dyn Task>) -> Option<Box<dyn Task>> {
    if world.player.location != BOAT || current.is_some_and(|t| t.name().contains("submarine")) {
        return None;
    }
    crate::log_info!(LOG, "in the submarine with {}: up and out first", current.map_or("nothing in hand".to_string(), |t| format!("\"{}\" in hand", t.name())));
    Some(Box::new(Ride::out()))
}

impl Task for Ride {
    fn name(&self) -> String {
        if self.wanted.is_empty() { "leave the submarine" } else { "ride the Night Market's submarine" }.to_string()
    }

    fn place(&self) -> Option<String> {
        Some(MARKET.to_string())
    }

    fn not_before(&self) -> Option<i64> {
        (self.stage == Stage::Board).then_some(OPENS)
    }

    /// Never cut off by the clock: whoever dives must also come up.
    fn deadline(&self) -> Option<i64> {
        None
    }

    fn start_by(&self) -> Option<i64> {
        Some(BOARD_BY)
    }

    fn fishes(&self) -> bool {
        self.stage == Stage::Fish
    }

    fn stands_by(&self) -> bool {
        true
    }

    fn achieved(&self) -> Option<i64> {
        Some(self.casts)
    }

    fn on_menu(&mut self, ctx: &mut Ctx) -> Option<Step> {
        match self.stage {
            Stage::Fish => self.fishing.as_mut().and_then(|f| f.on_menu(ctx)),
            _ => self.press.as_mut().and_then(|p| p.on_menu(ctx)),
        }
    }

    fn step(&mut self, ctx: &mut Ctx) -> Step {
        let w = ctx.world;
        let inside = w.player.location == BOAT;
        let boat = w.here.boat;
        match self.stage {
            Stage::Board => {
                if inside {
                    return self.to(Stage::Dive);
                }
                if w.clock.time >= BOARD_BY.max(self.until) || w.player.money < FARE {
                    return Step::Done;
                }
                let press = self.press.get_or_insert_with(|| Press::new("board the submarine", MARKET, (0, 0), "").at_spot("submarine").entering(BOAT));
                match press.step(ctx) {
                    Step::Done => {
                        self.press = None;
                        Step::Wait(0.2)
                    }
                    other => other,
                }
            }
            Stage::Dive => {
                if !inside {
                    return Step::Fail("not in the submarine".to_string());
                }
                if boat.submerged {
                    crate::log_info!(LOG, "the submarine dives ({} gold left)", w.player.money);
                    return self.to(Stage::Fish);
                }
                if w.clock.time >= self.until || w.player.money < FARE {
                    return self.to(Stage::Leave);
                }
                self.lever(ctx, "have the submarine dive")
            }
            Stage::Fish => {
                if !inside || !boat.submerged || boat.ascending {
                    return self.to(Stage::Rise);
                }
                // (sinking still, or the curtain not yet drawn back: no line can be cast)
                if !boat.fishable {
                    self.waited += 1;
                    if self.waited > SINKING {
                        crate::log_info!(LOG, "the submarine's pool never opened: up again");
                        return self.to(Stage::Rise);
                    }
                    return Step::Wait(0.5);
                }
                let (wanted, until) = (self.wanted.clone(), self.until);
                let fishing = self.fishing.get_or_insert_with(|| Fishing::new(BOAT, until).wanting(wanted));
                let step = fishing.step(ctx);
                self.casts = fishing.casts;
                match step {
                    Step::Done => {
                        let caught: Vec<&String> = self.wanted.iter().filter(|id| ctx.world.count(id) > 0).collect();
                        crate::log_info!(LOG, "the rod is put up in the submarine after {} casts: of {:?}, caught {caught:?}", self.casts, self.wanted);
                        self.to(Stage::Rise)
                    }
                    Step::Fail(why) => {
                        crate::log_info!(LOG, "no fishing in the submarine ({why}): up again");
                        self.to(Stage::Rise)
                    }
                    other => other,
                }
            }
            Stage::Rise => {
                if !inside {
                    return Step::Done;
                }
                if !boat.submerged {
                    return self.to(Stage::Leave);
                }
                // (on its way up; or not yet on the bottom with its curtain drawn, and the lever asks nothing till then)
                if boat.ascending || !boat.fishable {
                    return Step::Wait(0.5);
                }
                self.lever(ctx, "have the submarine rise")
            }
            Stage::Leave => {
                if !inside {
                    return Step::Done;
                }
                let goto = self.goto.get_or_insert_with(|| GoTo::location(MARKET));
                match goto.step(ctx) {
                    Step::Done => Step::Done,
                    Step::Fail(why) => {
                        self.goto = None;
                        self.walks += 1;
                        if self.walks > WAYS_OUT {
                            return Step::Fail(why);
                        }
                        Step::Wait(0.5)
                    }
                    other => other,
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn a_farmer_found_below_is_brought_up_first() {
        let below = World::parse(&json!({"player": {"location": "Submarine", "x": 14, "y": 16}, "here": {"submarine": {"submerged": true, "ascending": false, "fishable": true}}}));
        assert!(below.here.boat.submerged && below.here.boat.fishable);
        let out = shut_in(&below, None).expect("a way out");
        assert_eq!(out.name(), "leave the submarine");
        // the ride itself, and the way out once begun, are left to get on with it
        assert!(shut_in(&below, Some(&Ride::new(vec!["798".to_string()], 2230))).is_none());
        assert!(shut_in(&below, Some(out.as_ref())).is_none());
        let ashore = World::parse(&json!({"player": {"location": "BeachNightMarket", "x": 5, "y": 35}}));
        assert!(shut_in(&ashore, None).is_none());
    }

    #[test]
    fn the_ride_keeps_no_hour_once_begun() {
        let mut ride = Ride::new(vec!["798".to_string()], 2230);
        assert_eq!((ride.not_before(), ride.deadline(), ride.start_by()), (Some(OPENS), None, Some(BOARD_BY)));
        ride.stage = Stage::Fish;
        assert!(ride.not_before().is_none() && ride.fishes());
    }
}
