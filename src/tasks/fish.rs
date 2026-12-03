//! Fishing in one location until a set time: walk to a tile facing deep water, cast at full power, hook the bite, play
//! the minigame frame by frame ([`super::fishing_bar::Controller`]) and dismiss the catch. Treasure chests open as a menu that
//! the menu handling empties.

use serde_json::json;

use crate::nav::{Avoid, Distances};
use crate::tasks::fishing_bar::Controller;
use crate::tasks::{busy, Ctx, GoTo, Step, Task};
use crate::world::item::category;
use crate::world::map::{distance, step as step_dir, Grid};
use crate::world::{Pos, Tool};

/// The log of fishing.
const LOG: crate::logging::Logger = crate::logging::Logger::new("sdvbot.fish");
/// The wait between looks while the line is out and nothing new has happened (the bridge wakes the look sooner).
const LINE_WAIT: f64 = 1.0;

/// The catch bar's fill at the minigame's last look from which the fish counts as landed.
const LANDED: f64 = 0.9;

/// The catch's progress from which the bar leaves the fish for a treasure chest, and below which it goes back.
const TREASURE_GO: f64 = 0.8;
/// The catch's progress below which the bar goes back from a treasure chest to the fish.
const TREASURE_LEAVE: f64 = 0.45;
/// Stamina share below which no new cast is made.
pub const TIRED: f64 = 0.08;
/// Casts at one spot with nothing hooked before another is tried.
pub const CASTS_A_SPOT: i64 = 6;

/// How many tiles out a full-power cast lands, at a fishing level.
pub fn reach(level: i64) -> i64 {
    4 + match level {
        15.. => 4,
        8.. => 3,
        4.. => 2,
        1.. => 1,
        _ => 0,
    }
}

/// A place to fish from.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Spot {
    /// the tile to stand on
    pub stand: Pos,
    /// the direction faced to cast
    pub dir: i64,
    /// how hard to cast so the bobber lands on the water chosen
    pub power: f64,
    /// water on the landing tile's four sides (4: open water, the better fish)
    pub depth: i64,
    /// where the bobber comes down
    pub land: Pos,
    /// a tile beyond the reckoned reach: a guess, tried only for a fish that bites nowhere else
    pub guess: bool,
}

/// Every tile to fish from. The bobber flies over the shore (cliff edges are walls to walk into, not to cast over), so
/// what counts is where it lands: the farthest water within reach.
pub fn spots(grid: &Grid, level: i64) -> Vec<Spot> {
    let mut out = Vec::new();
    for y in 0..grid.h {
        for x in 0..grid.w {
            // (never from a way out: the witch's swamp sets whoever comes by the cave's rune down on the rune home,
            // a line was cast from it, and the way out was then "no warp here" for the rest of the day)
            if !grid.passable(x, y) || grid.warps.iter().any(|w| (w.x, w.y) == (x, y)) {
                continue;
            }
            for dir in 0..4 {
                // casts up and down fall a tile short of casts to the sides
                let max = reach(level) - if dir % 2 == 0 { 1 } else { 0 };
                let mut landing = None;
                let mut at = (x, y);
                for k in 1..=max {
                    at = step_dir(at, dir);
                    if k >= 2 && grid.water(at.0, at.1) {
                        landing = Some((k, at));
                    }
                }
                // (a cast straight down with nothing in reach by that reckoning: a full one may come down a tile
                // farther, on the water beyond. Whether "a tile short" holds for casts down as it does for casts up
                // has never been seen: the pool under the forest's falls, the goby's only water, is exactly that tile
                // from the one place to stand. Tried at full power; ground there shows as casts without a bite)
                let beyond = step_dir(at, dir);
                let guess = landing.is_none();
                let landing = landing.or_else(|| (dir == 2 && grid.water(beyond.0, beyond.1)).then_some((max, beyond)));
                let Some((k, at)) = landing else { continue };
                let depth = grid.neighbours(at).filter(|n| grid.water(n.0, n.1)).count() as i64;
                if depth >= 1 {
                    out.push(Spot { stand: (x, y), dir, power: (k as f64 / max as f64).min(1.0), depth, land: at, guess });
                }
            }
        }
    }
    out
}

/// The spot reached soonest among those over open water (any, when there is no such spot).
#[cfg(test)]
pub fn best_spot(grid: &Grid, from: Pos, level: i64, taken: &[Pos]) -> Option<Spot> {
    best_spot_in(grid, from, level, taken, None, None)
}

/// ... among those stood on within `zone` (its corners, inclusive), when one is given: a legendary fish bites only
/// for a farmer standing on its own stretch of bank.
/// ... and, for a fish that keeps to one stretch of the place's water (`haunt`), among those whose bobber comes down
/// on it: a goby bites only at the foot of the forest's river, a dorado anywhere in the river and never in the lake,
/// and a morning's casts into the wrong water bring up every fish but the one the rod is out for.
#[cfg(test)]
pub fn best_spot_in(grid: &Grid, from: Pos, level: i64, taken: &[Pos], zone: Option<(Pos, Pos)>, haunt: Option<&crate::data::fish::Haunt>) -> Option<Spot> {
    best_spot_off(grid, from, level, taken, zone, haunt, 0, None)
}

/// Steps of walking a tile of water farther from the shore is worth, in choosing where to fish.
const OPEN_WATER_STEPS: i64 = 15;

/// How far from any land the water at `at` lies, as the game reckons it for a bobber: 0 beside the shore, up to 5 in
/// the open (the rings of tiles round it searched outward for the first that is not water).
pub fn off_shore(grid: &Grid, at: Pos) -> i64 {
    for r in 1..=5 {
        for d in -r..=r {
            let ring = [(at.0 + d, at.1 - r), (at.0 + d, at.1 + r), (at.0 - r, at.1 + d), (at.0 + r, at.1 + d)];
            if ring.iter().any(|p| grid.inside(p.0, p.1) && !grid.water(p.0, p.1)) {
                return r - 1;
            }
        }
    }
    5
}

/// `best_spot_in`, the bobber coming down at least `off` tiles from any shore (the Legend bites four out and more).
/// `open`: the water that far out by the game's own reckoning, when it was asked (a rock drawn over water is water
/// to the game, and a wall on the bot's map: by the map alone the mountain's lake has no such water at all).
pub fn best_spot_off(
    grid: &Grid,
    from: Pos,
    level: i64,
    taken: &[Pos],
    zone: Option<(Pos, Pos)>,
    haunt: Option<&crate::data::fish::Haunt>,
    off: i64,
    open: Option<&std::collections::HashSet<Pos>>,
) -> Option<Spot> {
    let all = spots(grid, level);
    let dist = Distances::new(grid, from, &Avoid::none());
    let within = |p: Pos| zone.is_none_or(|(a, b)| p.0 >= a.0 && p.0 <= b.0 && p.1 >= a.1 && p.1 <= b.1) && haunt.and_then(|h| h.player).is_none_or(|s| crate::data::fish::on(&s, p));
    all.iter()
        .filter(|s| within(s.stand) && haunt.is_none_or(|h| h.lands(s.land)))
        .filter(|s| !s.guess || haunt.is_some_and(|h| h.bobber.is_some()))
        .filter(|s| !taken.iter().any(|t| distance(*t, s.stand) <= 1))
        .filter(|s| open.map_or_else(|| off <= 0 || off_shore(grid, s.land) >= off, |o| o.contains(&s.land)))
        // (ranked by how far out the bobber comes down, as the game reckons it for the catch: by the bank it is
        // mostly what people threw in and the smallest fish, with long waits between bites; a few steps more to open
        // water are worth it. Ranked by the landing's wet neighbours, the rod went out over the shallows)
        .filter_map(|s| dist.to(s.stand).map(|d| ((5 - off_shore(grid, s.land).min(5)) * OPEN_WATER_STEPS + (4 - s.depth) * 4 + d + if s.guess { 100_000 } else { 0 }, -((s.power * 100.0) as i64), s)))
        .min_by_key(|(cost, far, _)| (*cost, *far))
        .map(|(_, _, s)| *s)
}

/// The nearest place to cast the shortest cast there is from: the bobber on the first water in front of the farmer,
/// hard by the shore, where the game gives the fewest fish and the most of what people threw in (an order of Linus's
/// asks for twenty such things).
pub fn shallow_spot(grid: &Grid, from: Pos, level: i64, taken: &[Pos]) -> Option<Spot> {
    let dist = Distances::new(grid, from, &Avoid::none());
    let mut best: Option<(i64, Spot)> = None;
    for (&stand, &d) in dist.reachable() {
        if taken.iter().any(|t| distance(*t, stand) <= 1) {
            continue;
        }
        for dir in 0..4 {
            let max = reach(level) - if dir % 2 == 0 { 1 } else { 0 };
            // (the first water ahead, within three tiles: a bank's edge is a wall to walk into and no water, and
            // asked for water on the very next tile the town's whole river had "no water to fish")
            let mut at = stand;
            let first = (1..=3.min(max)).find_map(|k| {
                at = step_dir(at, dir);
                grid.water(at.0, at.1).then_some((k, at))
            });
            if let Some((k, land)) = first.filter(|_| best.as_ref().is_none_or(|(b, _)| d < *b)) {
                best = Some((d, Spot { stand, dir, power: (k.max(2) as f64 / max as f64).min(1.0), depth: 1, land, guess: false }));
            }
        }
    }
    best.map(|(_, s)| s)
}

/// Fish at a location until a game time, casting at spots and playing the minigame.
pub struct Fishing {
    /// the location fished
    pub location: String,
    /// the game time (hhmm) to stop by
    pub until: i64,
    /// the spot being fished from
    spot: Option<Spot>,
    /// the walk to the spot
    goto: Option<GoTo>,
    /// the minigame's controller
    controller: Controller,
    /// the bar is on a treasure chest, not the fish
    chasing: bool,
    /// spots given up on (nothing bites, or they could not be reached)
    tried: Vec<Pos>,
    /// casts made at the current spot
    casts_here: i64,
    /// casts made in all
    pub casts: i64,
    /// fish bites played as the minigame
    pub minigames: i64,
    /// the fish on the line: (its id, how hard it fights), and how far the catch had got at the last look
    on_line: Option<(String, f64)>,
    /// how far the catch had got at the last look
    progress: f64,
    /// fish landed and lost this block
    landed: i64,
    /// fish lost this block
    lost: i64,
    /// the fish it is out for: done once one of each is carried (empty: fished until its hour)
    pub wanted: Vec<String>,
    /// fished only from tiles within these corners
    pub zone: Option<(Pos, Pos)>,
    /// the stretch of the place's water the fish it is out for keep to
    pub haunt: Option<crate::data::fish::Haunt>,
    /// the longest it lasts once the first line is cast (game minutes), and where the last one was cast from
    span: Option<i64>,
    /// where the last cast was made from
    stood: Option<Pos>,
    /// the bobber comes down so many tiles from any shore, at least; and the water that far out, as the game has it
    off: i64,
    /// the water tiles that far out from shore
    open: Option<std::collections::HashSet<Pos>>,
    /// the shortest casts only, for what lies by the shore
    shallow: bool,
    /// done once so many more of this fish are carried than at the first look: (bare id, how many, carried then)
    quota: Option<(String, i64, Option<i64>)>,
}

impl Fishing {
    /// A sitting of fishing at a location until a game time.
    pub fn new(location: &str, until: i64) -> Fishing {
        Fishing {
            location: location.to_string(),
            until,
            spot: None,
            goto: None,
            controller: Controller::new(0),
            chasing: false,
            tried: Vec::new(),
            casts_here: 0,
            casts: 0,
            minigames: 0,
            on_line: None,
            progress: 0.0,
            landed: 0,
            lost: 0,
            wanted: Vec::new(),
            zone: None,
            haunt: None,
            span: None,
            stood: None,
            off: 0,
            open: None,
            shallow: false,
            quota: None,
        }
    }
}

impl Fishing {
    /// Out for these fish: the rod is put up once one of each is carried.
    pub fn wanting(mut self, fish: Vec<String>) -> Fishing {
        self.wanted = fish;
        self
    }

    /// Out for so many of one fish (bare id) more than are carried when it begins: the SquidFest's squid.
    pub fn counting(mut self, fish: &str, n: i64) -> Fishing {
        self.quota = Some((fish.to_string(), n, None));
        self
    }

    /// Fished only from tiles within these corners (inclusive).
    pub fn standing(mut self, zone: (Pos, Pos)) -> Fishing {
        self.zone = Some(zone);
        self
    }

    /// Fished only where the fish it is out for bite (see `best_spot_in`).
    pub fn haunting(mut self, haunt: crate::data::fish::Haunt) -> Fishing {
        self.haunt = Some(haunt);
        self
    }

    /// The bobber so many tiles from any shore, at least.
    pub fn off_shore(mut self, tiles: i64) -> Fishing {
        self.off = tiles;
        self
    }

    /// Under what a water with no cast to be had for these fish is remembered (see `goals::errands`).
    pub fn no_water_key(place: &str, wanted: &[String]) -> String {
        format!("no_water:{place}:{}", wanted.join("+"))
    }

    /// For so many game minutes from the first cast, at most (its hour to stop still holds).
    pub fn lasting(mut self, minutes: i64) -> Fishing {
        self.span = Some(minutes);
        self
    }
}

/// What a sitting came to, said when the rod is put up (however that came about: done, out of time, called away).
impl Drop for Fishing {
    fn drop(&mut self) {
        if self.casts > 0 {
            crate::log_info!(
                LOG,
                "fished at {} (last from {:?}): {} casts, {} bites, {} landed, {} lost{}",
                self.location,
                self.stood,
                self.casts,
                self.minigames,
                self.landed,
                self.lost,
                if self.wanted.is_empty() { String::new() } else { format!("; out for {:?}", self.wanted) }
            );
        }
    }
}

impl Task for Fishing {
    fn place(&self) -> Option<String> {
        (!self.wanted.is_empty() || self.quota.is_some()).then(|| self.location.clone())
    }

    fn name(&self) -> String {
        format!("fish at {} until {}", self.location, crate::world::Clock { time: self.until, ..Default::default() }.to_string().split(' ').next_back().unwrap_or(""))
    }

    fn deadline(&self) -> Option<i64> {
        // a fish on the line is finished first: the bot checks the phase before the deadline (see `step`)
        None
    }

    fn achieved(&self) -> Option<i64> {
        Some(self.casts)
    }

    fn fishes(&self) -> bool {
        true
    }

    fn stands_by(&self) -> bool {
        true
    }

    /// The minigame is a menu to the game: it is played, not closed.
    fn on_menu(&mut self, ctx: &mut Ctx) -> Option<Step> {
        let bar = ctx.world.menu.as_ref().is_some_and(|m| m.kind == "BobberBar");
        bar.then(|| self.step(ctx))
    }

    fn step(&mut self, ctx: &mut Ctx) -> Step {
        let w = ctx.world;
        // what became of the fish that was on the line (the log's only word on which fish get away, and how hard
        // they fought: a pufferfish never landed looks like a pufferfish never met)
        if w.fishing.phase != "minigame" {
            if let Some((id, difficulty)) = self.on_line.take() {
                let name = ctx.data.objects.name(&id);
                // (by how full the catch bar stood at the last look: the fish is pulled out of the water for a
                // moment before it is "caught", and a phase in between is no escape)
                if self.progress >= LANDED {
                    self.landed += 1;
                    if ctx.progress.fish.is_missing(&id) {
                        crate::log_info!(LOG, "landed a {name} (difficulty {difficulty:.0}): the first of its kind");
                    }
                } else {
                    self.lost += 1;
                    crate::log_info!(LOG, "a {name} (difficulty {difficulty:.0}) got away [{} landed, {} lost this block]", self.landed, self.lost);
                }
            }
        }
        match w.fishing.phase.as_str() {
            "minigame" => {
                return match &w.fishing.bar {
                    Some(bar) => {
                        if !w.fishing.fish.is_empty() {
                            self.on_line = Some((w.fishing.fish.clone(), bar.difficulty));
                            self.progress = bar.progress;
                        }
                        // a treasure chest on the track with the fish as good as landed: the bar goes and sits on
                        // the chest (a second and a quarter fills it, and costs a fifth of the catch's progress), and
                        // back to the fish before that runs low. The chests hold what the museum still lacks (the
                        // dinosaur egg, the strange dolls) and were only ever caught by chance
                        self.chasing = bar.treasure > 0.0 && bar.progress >= if self.chasing { TREASURE_LEAVE } else { TREASURE_GO };
                        let view = if self.chasing { crate::world::Bar { fish: bar.treasure, fish_speed: 0.0, fish_target: bar.treasure, motion: 2, sink: 0.0, ..*bar } } else { *bar };
                        let hold = self.controller.decide(&view);
                        Step::act("fish_hold", json!({ "hold": hold }))
                    }
                    None => Step::Wait(0.0),
                };
            }
            "nibble" => {
                // (one bite, however many looks it is hooked over)
                if self.casts_here > 0 {
                    self.minigames += 1;
                }
                self.casts_here = 0;
                self.controller = Controller::new(0);
                return Step::act("hook", json!({}));
            }
            "caught" => return Step::act("fish_ok", json!({})),
            "timing" | "casting" | "waiting" | "reeling" | "treasure" => {
                if w.clock.time >= self.until && w.fishing.phase == "waiting" {
                    // nothing on the line yet: reel in and stop
                    return Step::act("fish_stop", json!({}));
                }
                // (only the cast's charge is timed by the look; the rest is waited out, the bridge answering the look the
                // moment the line does something new: a bite, the catch. At a twentieth of a second the line was looked
                // at a hundred and sixty times in ten minutes, and the game ran at half its pace by the water)
                return Step::Wait(if w.fishing.phase == "timing" { 0.05 } else { LINE_WAIT });
            }
            _ => {}
        }
        if let Some(wait) = busy(w) {
            return wait;
        }
        // a full backpack does not stop the fishing: the same fish stack, and every new kind counts once caught
        if w.clock.time >= self.until || w.player.energy() < TIRED {
            if w.clock.time < self.until {
                crate::log_info!(LOG, "too tired to cast at {} ({:.0}% of the day's strength left): the rod is put up before its hour ({})", self.location, w.player.energy() * 100.0, self.until);
            }
            return Step::Done;
        }
        if !self.wanted.is_empty() && self.wanted.iter().all(|id| w.count(id) > 0) {
            crate::log_info!(LOG, "what the rod was out for is caught ({:?}): put up after {} casts", self.wanted, self.casts);
            return Step::Done;
        }
        if let Some((id, n, base)) = self.quota.as_mut() {
            let now = w.count(id);
            let from = *base.get_or_insert(now);
            if now - from >= *n {
                crate::log_info!(LOG, "{} more of {id} caught at {}: put up after {} casts", now - from, self.location, self.casts);
                return Step::Done;
            }
        }
        let Some(rod) = w.tool(Tool::FishingRod) else { return Step::Fail("no fishing rod".to_string()) };
        // bait about halves the wait for a bite
        if rod.bait == Some(0) {
            if let Some(bait) = w.items().find(|i| i.category == category::BAIT) {
                return Step::act("attach", json!({"rod": rod.slot, "slot": bait.slot}));
            }
        }
        if w.player.location != self.location {
            let goto = self.goto.get_or_insert_with(|| GoTo::location(&self.location));
            return match goto.step(ctx) {
                Step::Done => {
                    self.goto = None;
                    Step::Wait(0.0)
                }
                other => other,
            };
        }
        let grid = match ctx.here() {
            Ok(g) => g,
            Err(e) => return Step::Fail(e.0),
        };
        // a spot that gave nothing for a few casts: try another
        if self.casts_here >= CASTS_A_SPOT {
            if let Some(spot) = self.spot.take() {
                self.tried.push(spot.stand);
            }
            self.casts_here = 0;
        }
        if self.spot.is_none() {
            if self.off > 0 && self.open.is_none() {
                self.open = ctx
                    .game
                    .get(&format!("/shore?location={}&min={}", crate::base::url_quote(&self.location), self.off))
                    .ok()
                    .filter(|v| !crate::client::failed(v))
                    .map(|v| crate::base::lenient::model::<Shore>(&v).tiles.into_iter().collect());
            }
            self.spot = if self.shallow {
                shallow_spot(&grid, w.player.pos(), w.player.skills.fishing, &self.tried)
            } else {
                best_spot_off(&grid, w.player.pos(), w.player.skills.fishing, &self.tried, self.zone, self.haunt.as_ref(), self.off, self.open.as_ref())
            };
            // (a stretch of bank with every spot tried is fished again from the first: there is no other water for it)
            if self.spot.is_none() && (self.zone.is_some() || self.haunt.is_some() || self.off > 0 || !self.wanted.is_empty()) && !self.tried.is_empty() {
                self.tried.clear();
                self.spot = best_spot_off(&grid, w.player.pos(), w.player.skills.fishing, &self.tried, self.zone, self.haunt.as_ref(), self.off, self.open.as_ref());
            }
        }
        let Some(spot) = self.spot else {
            // (a water with no cast to be had for the fish it was walked to for: remembered, and not walked to again
            // for weeks. The goby's stretch below the forest's falls was a hundred and thirty steps there every
            // morning, for "no water to fish in")
            if !self.wanted.is_empty() {
                ctx.mem.note(&Fishing::no_water_key(&self.location, &self.wanted), json!(w.clock.days_played));
            }
            return Step::Fail(format!("no water to fish in {}", self.location));
        };
        if w.player.pos() != spot.stand {
            let goto = self.goto.get_or_insert_with(|| GoTo::tile(&self.location, spot.stand));
            return match goto.step(ctx) {
                Step::Done => {
                    self.goto = None;
                    Step::Wait(0.0)
                }
                Step::Fail(_) => {
                    self.goto = None;
                    self.tried.push(spot.stand);
                    self.spot = None;
                    Step::Wait(0.0)
                }
                other => other,
            };
        }
        // (the sitting's own length runs from its first cast: the walk to the water is not fishing)
        if let Some(span) = self.span.take() {
            self.until = self.until.min(crate::world::time_of(crate::world::minutes_of(w.clock.time) + span));
        }
        self.casts += 1;
        self.casts_here += 1;
        self.stood = Some(spot.stand);
        Step::act("cast", json!({"slot": rod.slot, "dir": spot.dir, "power": spot.power}))
    }
}

/// `/shore`'s answer: the water tiles far enough from any shore.
#[derive(Default, serde::Deserialize)]
#[serde(default)]
struct Shore {
    /// the tiles
    #[serde(deserialize_with = "crate::base::lenient::tiles")]
    tiles: Vec<Pos>,
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn spots_cast_over_the_shore() {
        // the shore is a wall to walk into; the water starts a tile past it
        let g = Grid::from_rows("Mountain", &["##########", "#........#", "##########", "#~~~~~~~~#", "#~~~~~~~~#", "#~~~~~~~~#", "#~~~~~~~~#", "##########"]);
        let best = best_spot(&g, (4, 1), 0, &[]).unwrap();
        assert_eq!((best.stand, best.dir), ((4, 1), 2), "casting down over the shore");
        assert!(best.depth >= 3 && best.power > 0.9, "{best:?}");
        let other = best_spot(&g, (4, 1), 0, &[(4, 1)]).unwrap();
        assert!(distance(other.stand, (4, 1)) > 1);
        assert_eq!(reach(0), 4);
        assert_eq!(reach(9), 7);
    }

    #[test]
    fn the_submarines_pool_is_fished_from_its_rim() {
        // the Night Market's submarine as the bridge maps it, its pool (water drawn on the buildings' layer) read as
        // water: read as a wall, the boat had "no water to fish in" and the farmer stayed below
        let g = Grid::from_rows(
            "Submarine",
            &[
                ".########.###############",
                ".########################",
                ".########################",
                ".########################",
                ".#######..............###",
                "#######................##",
                "######..##############..#",
                "######..#~~~~~~~~~~~~#..#",
                "######..#~~~~~~~~~~~~#..#",
                "######..#~~~~~~~~~~~~#..#",
                "#.......#~~~~~~~~~~~~#..#",
                "#.......#~~~~~~~~~~~~#..#",
                "######..##############..#",
                "#....#..................#",
                ".....#..................#",
                ".....#########.##########",
                ".............#.#.........",
                ".............###.........",
            ],
        );
        let spot = best_spot(&g, (14, 14), 10, &[]).expect("a place to cast from");
        assert!(g.passable(spot.stand.0, spot.stand.1), "{spot:?}");
        assert!(spot.depth >= 3, "over open water: {spot:?}");
        // (from the lever's corner too, and a second spot when the first gives nothing)
        assert!(best_spot(&g, (2, 10), 10, &[spot.stand]).is_some());
    }

    #[test]
    fn a_fish_of_one_stretch_is_cast_for_there() {
        // a lake above and a river below: the nearest water is the lake's
        let g = Grid::from_rows(
            "Forest",
            &["############", "#~~~~~~~~~~#", "#~~~~~~~~~~#", "#..........#", "#..........#", "#..........#", "#..........#", "#~~~~~~~~~~#", "#~~~~~~~~~~#", "############"],
        );
        let near = best_spot(&g, (5, 3), 0, &[]).unwrap();
        assert!(near.land.1 <= 2, "{near:?}");
        // a fish of the river only (everything but the lake's stretch): the cast goes down, however far the walk
        let river = crate::data::fish::Haunt { location: "Forest".to_string(), seasons: Vec::new(), bobber: None, player: None, within: None, outside: vec![(0, 0, 12, 3)] };
        let spot = best_spot_in(&g, (5, 3), 0, &[], None, Some(&river)).unwrap();
        assert!(spot.land.1 >= 7 && river.lands(spot.land), "{spot:?}");
        // one that bites only with the bobber on a few tiles of it
        let foot = crate::data::fish::Haunt { bobber: Some((8, 7, 3, 2)), outside: Vec::new(), ..river.clone() };
        let spot = best_spot_in(&g, (2, 3), 0, &[], None, Some(&foot)).unwrap();
        assert!((8..=10).contains(&spot.land.0) && spot.land.1 >= 7, "{spot:?}");
        // and none where it never comes
        let nowhere = crate::data::fish::Haunt { bobber: Some((30, 30, 2, 2)), ..river };
        assert!(best_spot_in(&g, (2, 3), 0, &[], None, Some(&nowhere)).is_none());
    }

    #[test]
    fn no_water_no_spot() {
        let g = Grid::from_rows("Town", &["#####", "#...#", "#####"]);
        assert!(best_spot(&g, (1, 1), 0, &[]).is_none());
    }
}
