//! Routes between locations. `/graph` gives every location's exits (warps walked onto, doors used); a route is the
//! cheapest chain of exits, costed by the steps between where the player arrives and the next exit.

use std::cmp::Reverse;
use std::collections::{BinaryHeap, HashMap};

use serde::{Deserialize, Deserializer, Serialize};
use serde_json::Value;

use crate::base::{lenient, JsonExt};
use crate::data::calendar;
use crate::world::map::distance;
use crate::world::{Clock, Pos};

/// One way out of a location.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Link {
    /// the location it leads out of
    pub from: String,
    /// the exit tile's column in `from`
    pub x: i64,
    /// the exit tile's row in `from`
    pub y: i64,
    /// the location it leads to
    pub to: String,
    /// the column the player arrives at in `to`
    pub tx: i64,
    /// the row the player arrives at in `to`
    pub ty: i64,
    /// a door is used with the action button; a warp is walked onto
    pub door: bool,
    /// opening time (hhmm)
    pub open: i64,
    /// closing time (hhmm)
    pub close: i64,
    /// what to answer when using it asks where to (a minecart: the stop's name)
    pub answer: Option<String>,
}

/// An exit as `/graph` sends it.
#[derive(Default, Deserialize)]
#[serde(default)]
struct Exit {
    /// the exit tile's column
    #[serde(deserialize_with = "lenient::int")]
    x: i64,
    /// the exit tile's row
    #[serde(deserialize_with = "lenient::int")]
    y: i64,
    /// the location it leads to
    #[serde(deserialize_with = "lenient::text")]
    to: String,
    /// the column arrived at
    #[serde(deserialize_with = "lenient::int")]
    tx: i64,
    /// the row arrived at
    #[serde(deserialize_with = "lenient::int")]
    ty: i64,
    /// a door (used with the action button)
    #[serde(deserialize_with = "lenient::flag")]
    door: bool,
    /// opening time (hhmm)
    #[serde(deserialize_with = "lenient::int")]
    open: i64,
    /// closing time (hhmm)
    #[serde(default = "lenient::n::<2600>", deserialize_with = "lenient::int")]
    close: i64,
    /// what to answer when it asks where to
    #[serde(deserialize_with = "lenient::string_opt")]
    answer: Option<String>,
}

/// `/graph` as the bridge sends it.
#[derive(Default, Deserialize)]
#[serde(default)]
struct Graph {
    /// each location's exits, by the location's name
    #[serde(deserialize_with = "exits")]
    locations: Vec<(String, Vec<Exit>)>,
}

/// Each location's exits, in the order sent.
fn exits<'de, D: Deserializer<'de>>(d: D) -> Result<Vec<(String, Vec<Exit>)>, D::Error> {
    let v = Value::deserialize(d)?;
    Ok(v.entries().map(|(from, list)| (from.clone(), lenient::list(list).unwrap_or_default())).collect())
}

impl Link {
    /// The exit tile.
    pub fn exit(&self) -> Pos {
        (self.x, self.y)
    }

    /// The tile arrived at.
    pub fn arrival(&self) -> Pos {
        (self.tx, self.ty)
    }

    /// Is it open at this time (hhmm)?
    pub fn open_at(&self, time: i64) -> bool {
        time >= self.open && time < self.close
    }
}

/// Every location's exits.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct WorldGraph {
    /// each location's ways out, by the location's name
    pub links: HashMap<String, Vec<Link>>,
}

/// Locations the bot never routes through on its own (they need a ticket, a boat or a key it plans for separately).
/// (Not the sewer: its grate in town is a door only for the holder of its key, and the bug lair lies beyond it.
/// Listed here, "no route from the Woods to the bug lair" was all the talisman's errand ever got.)
pub const SPECIAL: [&str; 4] = ["Desert", "Club", "SkullCave", "WitchSwamp"];

/// May a route to `goal` pass through the special location `through`? (The witch's hut stands in her swamp and has
/// no other door: with the swamp never passed through, "no route to WitchHut" was all the magic ink's errand got,
/// day after day, with the henchman long gone.)
pub fn leads_on(goal: &str, from: &str, through: &str) -> bool {
    // (and out of the hut again by the same swamp; and Sandy's shop, the cavern's mouth and the casino stand in the
    // desert: from one to another, or out of one to the bus, the way is the desert's own sand. With the desert never
    // passed through, every walk begun in Sandy's shop had "no way out" and was left to the game's path follower)
    const IN_DESERT: [&str; 3] = ["SandyHouse", "SkullCave", "Club"];
    !SPECIAL.contains(&through)
        || through == "WitchSwamp" && (goal == "WitchHut" || from == "WitchHut")
        || through == "Desert" && (IN_DESERT.contains(&from) || IN_DESERT.contains(&goal) && from == "Desert")
}

impl WorldGraph {
    /// Every location's exits as `/graph` sends them.
    pub fn parse(v: &Value) -> WorldGraph {
        let mut links: HashMap<String, Vec<Link>> = HashMap::new();
        for (from, exits) in lenient::model::<Graph>(v).locations {
            let list = links.entry(from.clone()).or_default();
            for e in exits {
                // (the minecart's stop in the quarry sets the farmer down in a pocket the quarry's stones wall in:
                // "the Mountain" reached that way had no water to fish in and no way on, three days of four)
                if e.answer.as_deref() == Some("Quarry") {
                    continue;
                }
                // (the desert's bus home is asked, like a door, not walked into)
                let door = e.door || (from == "Desert" && e.to == "BusStop");
                list.push(Link { from: from.clone(), x: e.x, y: e.y, to: e.to, tx: e.tx, ty: e.ty, door, open: e.open, close: e.close, answer: e.answer });
            }
        }
        // the island's dock: its end asks "leave?" of whoever steps onto it, and the boat sails home to the back
        // room of Willy's shop. (No way leads the other way but the ticket bought there: the boat is a task.)
        if links.contains_key(crate::tasks::isle::DOCK) {
            let (x, y) = crate::tasks::isle::LEAVE_TILE;
            links.entry(crate::tasks::isle::DOCK.to_string()).or_default().push(Link {
                from: crate::tasks::isle::DOCK.to_string(),
                x,
                y,
                to: crate::tasks::isle::BOAT_ROOM.to_string(),
                tx: 6,
                ty: 12,
                door: true,
                open: 0,
                close: 2600,
                answer: None,
            });
        }
        WorldGraph { links }
    }

    /// Add a way out of a location.
    pub fn add(&mut self, link: Link) {
        self.links.entry(link.from.clone()).or_default().push(link);
    }

    /// Does the exit at `exit` in `location` lead onto a festival's ground?
    pub fn leads_to_festival(&self, location: &str, exit: Pos, clock: &Clock) -> bool {
        self.links.get(location).into_iter().flatten().any(|l| l.exit() == exit && calendar::festival_at(clock, &l.to))
    }

    /// Does the graph have this location (as a start or as a place led to)?
    pub fn knows(&self, location: &str) -> bool {
        self.links.contains_key(location) || self.links.values().flatten().any(|l| l.to == location)
    }

    /// The cheapest chain of exits from `start` (at tile `pos`) to `goal`, using only doors open at `time`.
    /// Empty when already there; `None` when there is no way.
    pub fn route(&self, start: &str, pos: Pos, goal: &str, time: i64) -> Option<Vec<Link>> {
        self.route_within(start, pos, goal, time, &|_, _, _| true)
    }

    /// [`route`](Self::route), leaving each location only by exits `reaches(location, from, exit)` says can be walked
    /// to from where the player is in it (a location may be split into areas with no way between them).
    pub fn route_within(&self, start: &str, pos: Pos, goal: &str, time: i64, reaches: &dyn Fn(&str, Pos, Pos) -> bool) -> Option<Vec<Link>> {
        if start == goal {
            return Some(Vec::new());
        }
        // Dijkstra over (location, arrival tile); each state remembers the link that led to it
        let mut best: HashMap<(String, Pos), i64> = HashMap::new();
        let mut back: HashMap<(String, Pos), (String, Pos, Link)> = HashMap::new();
        let mut heap = BinaryHeap::new();
        best.insert((start.to_string(), pos), 0);
        heap.push(Reverse((0i64, start.to_string(), pos)));
        while let Some(Reverse((cost, here, at))) = heap.pop() {
            if here == goal {
                let mut out = Vec::new();
                let mut key = (here, at);
                while let Some((prev, prev_at, link)) = back.get(&key) {
                    out.push(link.clone());
                    key = (prev.clone(), *prev_at);
                }
                out.reverse();
                return Some(out);
            }
            if cost > *best.get(&(here.clone(), at)).unwrap_or(&i64::MAX) {
                continue;
            }
            for link in self.links.get(&here).into_iter().flatten() {
                if link.door && !link.open_at(time) {
                    continue;
                }
                if link.to != goal && !leads_on(goal, &here, &link.to) {
                    continue;
                }
                if !reaches(&here, at, link.exit()) {
                    continue;
                }
                let next_cost = cost + distance(at, link.exit()) + 2;
                let key = (link.to.clone(), link.arrival());
                if next_cost < *best.get(&key).unwrap_or(&i64::MAX) {
                    best.insert(key.clone(), next_cost);
                    back.insert(key.clone(), (here.clone(), at, link.clone()));
                    heap.push(Reverse((next_cost, link.to.clone(), link.arrival())));
                }
            }
        }
        None
    }

    /// Steps a route takes, roughly (between exits, by straight-line distance).
    pub fn route_cost(&self, start: &str, pos: Pos, goal: &str, goal_pos: Pos, time: i64) -> Option<i64> {
        let route = self.route(start, pos, goal, time)?;
        let mut at = pos;
        let mut cost = 0;
        for link in &route {
            cost += distance(at, link.exit()) + 2;
            at = link.arrival();
        }
        Some(cost + distance(at, goal_pos))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::world::Clock;
    use serde_json::json;

    fn graph() -> WorldGraph {
        WorldGraph::parse(&json!({"locations": {
            "FarmHouse": [{"x": 3, "y": 12, "to": "Farm", "tx": 64, "ty": 15}],
            "Farm": [{"x": 64, "y": 14, "to": "FarmHouse", "tx": 3, "ty": 11, "door": true},
                     {"x": 79, "y": 17, "to": "BusStop", "tx": 0, "ty": 23}],
            "BusStop": [{"x": 0, "y": 23, "to": "Farm", "tx": 78, "ty": 17},
                        {"x": 34, "y": 23, "to": "Town", "tx": 1, "ty": 54}],
            "Town": [{"x": 0, "y": 54, "to": "BusStop", "tx": 33, "ty": 23},
                     {"x": 44, "y": 56, "to": "SeedShop", "tx": 6, "ty": 29, "door": true, "open": 900, "close": 2100}],
            "SeedShop": [{"x": 6, "y": 30, "to": "Town", "tx": 44, "ty": 57}]
        }}))
    }

    #[test]
    fn routes_through_the_town() {
        let g = graph();
        let r = g.route("FarmHouse", (9, 9), "SeedShop", 1000).unwrap();
        let hops: Vec<&str> = r.iter().map(|l| l.to.as_str()).collect();
        assert_eq!(hops, vec!["Farm", "BusStop", "Town", "SeedShop"]);
        assert!(r[3].door);
        assert_eq!(g.route("Farm", (1, 1), "Farm", 1000), Some(vec![]));
    }

    #[test]
    fn exits_out_of_reach_are_left_out() {
        // the Backwoods: arriving from the Mountain, the Bus Stop exit is nearest but in a walled-off strip
        let g = WorldGraph::parse(&json!({"locations": {
            "Mountain": [{"x": -1, "y": 13, "to": "Backwoods", "tx": 49, "ty": 14}],
            "Backwoods": [{"x": 50, "y": 28, "to": "BusStop", "tx": 14, "ty": 8},
                          {"x": 14, "y": 40, "to": "Farm", "tx": 40, "ty": 0}],
            "BusStop": [{"x": 0, "y": 23, "to": "Farm", "tx": 78, "ty": 17}],
        }}));
        let hops = |r: Option<Vec<Link>>| r.unwrap().iter().map(|l| l.to.clone()).collect::<Vec<_>>();
        assert_eq!(hops(g.route("Backwoods", (48, 14), "Farm", 1000)), vec!["BusStop", "Farm"], "straight-line distance alone");
        let woods_only = |loc: &str, _: Pos, exit: Pos| loc != "Backwoods" || exit != (50, 28);
        assert_eq!(hops(g.route_within("Backwoods", (48, 14), "Farm", 1000, &woods_only)), vec!["Farm"]);
        assert_eq!(hops(g.route_within("Mountain", (2, 13), "Farm", 1000, &woods_only)), vec!["Backwoods", "Farm"], "and further along the route");
    }

    #[test]
    fn a_festival_shuts_its_ground() {
        let g = graph();
        // the Egg Festival, in the town, early in the morning: no way through it to the shop
        let egg = Clock { season: crate::world::Season::Spring, day: 13, time: 620, ..Clock::default() };
        assert!(g.leads_to_festival("BusStop", (34, 23), &egg));
        assert!(!g.leads_to_festival("BusStop", (0, 23), &egg));
        let open = |loc: &str, _: Pos, exit: Pos| !g.leads_to_festival(loc, exit, &egg);
        assert!(g.route_within("Farm", (64, 15), "SeedShop", 1000, &open).is_none());
    }

    #[test]
    fn the_witchs_hut_is_reached_through_her_swamp() {
        let g = WorldGraph::parse(&json!({"locations": {
            "Railroad": [{"x": 54, "y": 33, "to": "WitchWarpCave", "tx": 4, "ty": 9}],
            "WitchWarpCave": [{"x": 4, "y": 5, "to": "WitchSwamp", "tx": 20, "ty": 42}, {"x": 4, "y": 10, "to": "Railroad", "tx": 54, "ty": 34}],
            "WitchSwamp": [{"x": 20, "y": 20, "to": "WitchHut", "tx": 7, "ty": 15, "door": true}, {"x": 20, "y": 42, "to": "WitchWarpCave", "tx": 4, "ty": 5}],
            "WitchHut": [{"x": 7, "y": 16, "to": "WitchSwamp", "tx": 20, "ty": 21}],
        }}));
        let hops = |r: Option<Vec<Link>>| r.unwrap().iter().map(|l| l.to.clone()).collect::<Vec<_>>();
        assert_eq!(hops(g.route("Railroad", (44, 40), "WitchHut", 1000)), vec!["WitchWarpCave", "WitchSwamp", "WitchHut"]);
        assert_eq!(hops(g.route("WitchHut", (4, 12), "Railroad", 1000)), vec!["WitchSwamp", "WitchWarpCave", "Railroad"], "and home again");
    }

    #[test]
    fn closed_doors_stop_a_route() {
        let g = graph();
        assert!(g.route("Farm", (64, 15), "SeedShop", 2200).is_none());
        assert!(g.route("Farm", (64, 15), "Nowhere", 1000).is_none());
        assert!(g.route_cost("FarmHouse", (9, 9), "Town", (10, 54), 1000).unwrap() > 20);
    }
}
