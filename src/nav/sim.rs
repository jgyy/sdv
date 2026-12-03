//! `sdvbot route`: walks simulated on the running game's own maps, to see what routing costs and what it saves.
//!
//! ```text
//! sdvbot route                      every pair of the usual stops: steps by the old straight-line routes (walked on
//!                                   the real tiles) against the true-cost routes, and the dead ends the old ones hit
//! sdvbot route FROM TO              one way, hop by hop (a place is a location name, or LOCATION:X,Y)
//! sdvbot route order A B C ...      the stops in the order given against the shortest order, starting at the first
//! ```

use std::collections::HashMap;
use std::rc::Rc;

use crate::client::Game;
use crate::nav::route::{Link, WorldGraph};
use crate::nav::travel::{self, Field, Goal, NO_WAY};
use crate::nav::Areas;
use crate::tasks::Maps;
use crate::world::map::Grid;
use crate::world::Pos;

/// The usual stops of a day.
pub const STOPS: [&str; 16] = [
    "Farm:64,15",
    "SeedShop",
    "Blacksmith",
    "Saloon",
    "AnimalShop",
    "FishShop",
    "ScienceHouse",
    "ArchaeologyHouse",
    "CommunityCenter",
    "Mine",
    "WizardHouse",
    "Hospital",
    "Woods",
    "Beach:30,34",
    "Mountain:50,30",
    "Town:52,68",
];

/// A place: a location, with a tile to stand on or (for a bare location) where its first way in arrives.
#[derive(Clone, Debug, PartialEq)]
pub struct Place {
    /// the location's name
    pub location: String,
    /// the tile to stand on, if it has one
    pub tile: Option<Pos>,
}

impl Place {
    /// A place from text: `Location` or `Location:x,y`.
    pub fn parse(text: &str) -> Place {
        match text.split_once(':') {
            Some((loc, xy)) => {
                let tile = xy.split_once(',').and_then(|(x, y)| Some((x.trim().parse().ok()?, y.trim().parse().ok()?)));
                Place { location: loc.to_string(), tile }
            }
            None => Place { location: text.to_string(), tile: None },
        }
    }

    /// Where a walk from here starts: the tile, or where the location is entered from outside.
    pub fn start(&self, graph: &WorldGraph) -> Option<Pos> {
        self.tile.or_else(|| graph.links.values().flatten().find(|l| l.to == self.location && l.from != self.location).map(|l| l.arrival()))
    }

    /// The goal of walking to this place.
    pub fn goal(&self) -> Goal {
        match self.tile {
            Some(t) => Goal::tile(&self.location, t, false),
            None => Goal::location(&self.location),
        }
    }
}

/// One simulated walk: the old route walked on the real tiles, and the true-cost route.
#[derive(Clone, Debug, Default)]
pub struct Compare {
    /// steps the old route takes on the tiles (`None`: it runs into a dead end and has to be planned again)
    pub old: Option<i64>,
    /// steps the true-cost route takes (`None`: no way)
    pub new: Option<i64>,
    /// the locations the old route goes through
    pub old_hops: Vec<String>,
    /// the locations the true-cost route goes through
    pub new_hops: Vec<String>,
}

/// The game's maps, read once.
pub struct Sim<'a> {
    /// the game the maps are read from
    pub game: &'a mut dyn Game,
    /// the maps read so far
    pub maps: Maps,
    /// the hhmm time the walks are priced for
    pub time: i64,
}

impl Sim<'_> {
    /// A location's tiles.
    fn grid(&mut self, name: &str) -> Option<Rc<Grid>> {
        self.maps.grid(self.game, name).ok()
    }

    /// The way the bot planned before true costs: straight lines between exits, exits only where the tiles connect.
    fn old_route(&mut self, graph: &WorldGraph, from: &Place, to: &Place) -> Option<Vec<Link>> {
        let start = from.start(graph)?;
        // every location's areas (as the old walks knew them once seen)
        let mut areas: HashMap<String, Areas> = HashMap::new();
        for name in graph.links.keys() {
            if let Some(g) = self.grid(name) {
                areas.insert(name.clone(), Areas::new(&g));
            }
        }
        graph.route_within(&from.location, start, &to.location, self.time, &|loc, at, exit| areas.get(loc).is_none_or(|a| a.connects(at, exit)))
    }

    /// Steps a chain of links takes on the real tiles, ending at `to`; `None` at a dead end.
    fn walk_links(&mut self, links: &[Link], from: &Place, to: &Place, graph: &WorldGraph) -> Option<i64> {
        let mut at = from.start(graph)?;
        let mut loc = from.location.clone();
        let mut steps = 0;
        for l in links {
            let grid = self.grid(&loc);
            let s = match grid {
                Some(g) => Field::to(&g, l.exit(), l.door).from(at)?,
                None => crate::world::map::distance(at, l.exit()),
            };
            steps += s + travel::HOP;
            at = l.arrival();
            loc = l.to.clone();
        }
        if let Some(t) = to.tile {
            let g = self.grid(&loc)?;
            steps += Field::to(&g, t, false).from(at)?;
        }
        Some(steps)
    }

    /// Walk from one place to another by the old route and the true-cost one, and compare them.
    pub fn compare(&mut self, from: &Place, to: &Place) -> Compare {
        let Ok(graph) = self.maps.graph(self.game) else { return Compare::default() };
        let old_links = self.old_route(&graph, from, to);
        let old = old_links.as_ref().and_then(|l| self.walk_links(l, from, to, &graph));
        let new_way = from.start(&graph).and_then(|p| self.maps.way(self.game, &from.location, p, &to.goal(), self.time, &|_| true).ok().flatten());
        let hops = |links: &[Link]| links.iter().map(|l| l.to.clone()).collect::<Vec<_>>();
        Compare { old, new: new_way.as_ref().map(|w| w.steps), old_hops: old_links.as_deref().map(hops).unwrap_or_default(), new_hops: new_way.as_ref().map(|w| hops(&w.links)).unwrap_or_default() }
    }

    /// Steps between every pair of `places` by the true-cost routes (`NO_WAY` where there is none).
    pub fn matrix(&mut self, places: &[Place]) -> Vec<Vec<i64>> {
        let graph = match self.maps.graph(self.game) {
            Ok(g) => g,
            Err(_) => return Vec::new(),
        };
        let n = places.len();
        let mut m = vec![vec![NO_WAY; n]; n];
        for (a, from) in places.iter().enumerate() {
            let Some(start) = from.start(&graph) else { continue };
            for (b, to) in places.iter().enumerate() {
                if a == b {
                    m[a][b] = 0;
                } else if let Ok(Some(w)) = self.maps.way(self.game, &from.location, start, &to.goal(), self.time, &|_| true) {
                    m[a][b] = w.steps;
                }
            }
        }
        m
    }
}

/// A step count as text, with its minutes.
fn show(steps: Option<i64>) -> String {
    match steps {
        Some(s) if s < NO_WAY => format!("{s} steps (~{} min)", travel::minutes(s)),
        _ => "no way / dead end".to_string(),
    }
}

/// What `sdvbot route` is asked to work out.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum RouteQuery {
    /// Every pair of the usual stops: old routes against true-cost ones.
    All,
    /// One walk, from a place to a place.
    Pair(String, String),
    /// A round of stops from a start (the first): the order given against the shortest.
    Order(Vec<String>),
}

/// `sdvbot route ...`: prints what it finds; the exit code is 0 when the game answered.
pub fn main(game: &mut dyn Game, query: &RouteQuery) -> i32 {
    let time = game.state().ok().map(|s| crate::world::World::parse(&s).clock.time).unwrap_or(1000).clamp(900, 1700);
    let mut sim = Sim { game, maps: Maps::default(), time };
    match query {
        RouteQuery::Order(rest) => {
            let places: Vec<Place> = rest.iter().map(|s| Place::parse(s)).collect();
            if places.len() < 3 {
                eprintln!("route order: give a start and at least two stops");
                return 2;
            }
            let m = sim.matrix(&places);
            // stops 1.. in the order given, from stop 0; the tour's start is index n-1 of the stops
            let stops = places.len() - 1;
            let cost = |a: usize, b: usize| if a == stops { m[0][b + 1] } else { m[a + 1][b + 1] };
            let given: Vec<usize> = (0..stops).collect();
            let best = travel::tour(stops, &cost);
            let name = |i: usize| rest[i + 1].clone();
            println!("as given: {} -> {}", rest[0], given.iter().map(|i| name(*i)).collect::<Vec<_>>().join(" -> "));
            println!("          {}", show(Some(travel::length(&given, stops, &cost))));
            println!("shortest: {} -> {}", rest[0], best.iter().map(|i| name(*i)).collect::<Vec<_>>().join(" -> "));
            println!("          {}", show(Some(travel::length(&best, stops, &cost))));
            0
        }
        RouteQuery::Pair(from, to) => {
            let (from, to) = (Place::parse(from), Place::parse(to));
            let c = sim.compare(&from, &to);
            println!("old (straight lines): {} via {}", show(c.old), c.old_hops.join(" > "));
            println!("new (true steps):     {} via {}", show(c.new), c.new_hops.join(" > "));
            0
        }
        RouteQuery::All => {
            let places: Vec<Place> = STOPS.iter().map(|s| Place::parse(s)).collect();
            let (mut old_sum, mut new_sum, mut dead, mut worse, mut pairs) = (0, 0, 0, 0, 0);
            let mut worst: Vec<(i64, String)> = Vec::new();
            // (every pair is two walks planned on the live maps: a minute or more in all, shown as it goes)
            let bar = indicatif::ProgressBar::new((places.len() * places.len().saturating_sub(1)) as u64);
            bar.set_style(indicatif::ProgressStyle::with_template("{bar:40} {pos}/{len} walks {msg}").unwrap_or_else(|_| indicatif::ProgressStyle::default_bar()));
            for (a, from) in places.iter().enumerate() {
                for (b, to) in places.iter().enumerate() {
                    if a == b {
                        continue;
                    }
                    bar.inc(1);
                    bar.set_message(format!("{} -> {}", STOPS[a], STOPS[b]));
                    let c = sim.compare(from, to);
                    let Some(new) = c.new else { continue };
                    pairs += 1;
                    new_sum += new;
                    match c.old {
                        None => {
                            dead += 1;
                            worst.push((NO_WAY, format!("{} -> {}: old route dead-ends ({}), new {}", STOPS[a], STOPS[b], c.old_hops.join(" > "), show(Some(new)))));
                        }
                        Some(old) => {
                            old_sum += old;
                            if old > new {
                                worse += 1;
                                worst.push((old - new, format!("{} -> {}: old {} via {}, new {} via {}", STOPS[a], STOPS[b], old, c.old_hops.join(" > "), new, c.new_hops.join(" > "))));
                            }
                        }
                    }
                }
            }
            bar.finish_and_clear();
            worst.sort_by_key(|(d, _)| std::cmp::Reverse(*d));
            println!("{pairs} walks between {} stops at {:02}:{:02}", places.len(), time / 100, time % 100);
            println!("old routes: {dead} run into a dead end, {worse} longer than they need be");
            println!("steps (walks the old routes finish): old {old_sum}, new {new_sum}");
            for (_, line) in worst.iter().take(15) {
                println!("  {line}");
            }
            0
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn places_read() {
        assert_eq!(Place::parse("Farm:64,15"), Place { location: "Farm".to_string(), tile: Some((64, 15)) });
        assert_eq!(Place::parse("Saloon"), Place { location: "Saloon".to_string(), tile: None });
    }
}
