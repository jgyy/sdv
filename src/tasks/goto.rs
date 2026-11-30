//! Walking somewhere: across locations by the world graph (walking onto warps, using doors), then to a tile or next
//! to one. The bridge walks each path with the game's own path follower; this task picks the paths and notices when
//! the player stops getting anywhere.

use std::collections::HashSet;

use serde_json::json;

use crate::base;
use crate::data::calendar;
use crate::nav::{self, Avoid};
use crate::tasks::{interact, use_tool, Ctx, Step, Task};
use crate::world::map::{distance, facing, Grid, Tile};
use crate::world::{Pos, Tool};

/// Where to go.
#[derive(Clone, Debug, PartialEq)]
pub enum Target {
    /// stand on this tile
    Tile(String, Pos),
    /// stand next to this tile (to act on it)
    Next(String, Pos),
    /// stand next to a villager, wherever they are
    Npc(String),
    /// anywhere in this location
    Location(String),
}

impl Target {
    pub fn location(&self) -> Option<&str> {
        match self {
            Target::Tile(l, _) | Target::Next(l, _) | Target::Location(l) => Some(l),
            Target::Npc(_) => None,
        }
    }
}

impl std::fmt::Display for Target {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Target::Tile(l, (x, y)) => write!(f, "{l} ({x}, {y})"),
            Target::Next(l, (x, y)) => write!(f, "next to {l} ({x}, {y})"),
            Target::Npc(n) => write!(f, "{n}"),
            Target::Location(l) => write!(f, "{l}"),
        }
    }
}

pub const STUCK_REPLAN: i64 = 2; // walks that got nowhere before the map is read again and the blocked tile avoided
pub const STUCK_GAME_PATH: i64 = 4; // ... before the game's own pathfinder is asked instead
pub const STUCK_GIVE_UP: i64 = 7;
/// The floor inside the Hospital's front door, and how often the game's walker is asked for it.
const HOSPITAL_DOOR: Pos = (10, 19);
const HOSPITAL_TRIES: i64 = 4;
/// Walks after which a target is given up, however much ground each covered (a way in and out of the same place).
pub const TOO_MANY_WALKS: i64 = 250;

/// Seconds a walk may stand on one tile before it is given up and planned again (the game's path follower pushes on
/// against whatever is in its way for good).
pub const WALK_PATIENCE: f64 = 1.5;
/// The most tool swings spent clearing a way in one walk.
pub const CLEAR_SWINGS: i64 = 40;
/// Tries at a door that changes nothing before it counts as shut, and the seconds each is given to let one through.
const DOOR_TRIES: i64 = 3;
const DOOR_PATIENCE: f64 = 0.7;

pub struct GoTo {
    pub target: Target,
    /// where the player stood when the last walk was sent
    last: Option<(String, Pos)>,
    stuck: i64,
    avoid: Avoid,
    /// the location `avoid` was worked out in (it starts afresh in another)
    avoid_at: String,
    /// the tile the walk is finally for, with its location: a route must come in where that tile can be reached
    goal_tile: Option<(String, Pos)>,
    /// walks sent (for the log)
    pub walks: i64,
    swings: i64,
    /// the path last sent
    path: Vec<Pos>,
    /// where a walk was last seen to be, and since when
    standing: Option<(Pos, f64)>,
    /// the door being tried: (location and tile, when last, how many times)
    knock: Option<((String, Pos), f64, i64)>,
    /// leaving a location to come back in by another entrance: the location left for
    around: Option<(String, String)>,
    /// times that was done
    rounds: i64,
    /// the tiles kept out of were given up once already
    forgave: bool,
}

impl GoTo {
    pub fn new(target: Target) -> GoTo {
        GoTo { target, last: None, stuck: 0, avoid: Avoid::none(), avoid_at: String::new(), goal_tile: None, walks: 0, swings: 0, path: Vec::new(), standing: None, knock: None, around: None, rounds: 0, forgave: false }
    }

    pub fn tile(location: &str, at: Pos) -> GoTo {
        GoTo::new(Target::Tile(location.to_string(), at))
    }

    pub fn next_to(location: &str, at: Pos) -> GoTo {
        GoTo::new(Target::Next(location.to_string(), at))
    }

    pub fn npc(name: &str) -> GoTo {
        GoTo::new(Target::Npc(name.to_string()))
    }

    pub fn location(name: &str) -> GoTo {
        GoTo::new(Target::Location(name.to_string()))
    }

    /// Where the target is now: (location, tile, stand next to it).
    fn resolve(&self, ctx: &mut Ctx) -> Result<Option<(String, Option<Pos>, bool)>, String> {
        Ok(match &self.target {
            Target::Tile(l, p) => Some((l.clone(), Some(*p), false)),
            Target::Next(l, p) => Some((l.clone(), Some(*p), true)),
            Target::Location(l) => Some((l.clone(), None, false)),
            Target::Npc(n) => ctx.npc_at(n).map_err(|e| e.0)?.map(|(l, p)| (l, Some(p), true)),
        })
    }

    /// Note a walk was sent from here; count it as stuck if the last one got nowhere.
    fn sent_from(&mut self, at: (String, Pos)) {
        if self.last.as_ref() == Some(&at) {
            self.stuck += 1;
        } else {
            self.stuck = 0;
        }
        self.last = Some(at);
        self.walks += 1;
    }

    /// Debris stands in the only way to `to`: walk up to it and clear it.
    fn clear_a_way(&mut self, grid: &Grid, ctx: &mut Ctx, to: Pos, beside: bool) -> Option<Step> {
        if self.swings >= CLEAR_SWINGS {
            return None;
        }
        let pos = ctx.world.player.pos();
        let (walk, debris) = nav::clear_towards(grid, pos, to, beside)?;
        if !walk.is_empty() {
            return Some(self.walk(walk, ctx));
        }
        let w = ctx.world;
        let tool = match grid.at(debris.0, debris.1) {
            Tile::Stone => w.tool(Tool::Pickaxe).map(|t| t.slot),
            Tile::Twig => w.tool(Tool::Axe).map(|t| t.slot),
            _ => crate::tasks::farm::scythe(w).map(|s| s.slot).or_else(|| w.weapon().map(|t| t.slot)),
        }?;
        self.swings += 1;
        ctx.maps.touch(&ctx.world.player.location);
        Some(use_tool(tool, debris))
    }

    fn walk(&mut self, path: Vec<Pos>, ctx: &mut Ctx) -> Step {
        let here = (ctx.world.player.location.clone(), ctx.world.player.pos());
        self.sent_from(here.clone());
        if self.stuck >= STUCK_REPLAN {
            ctx.maps.touch(&here.0);
            if let Some(first) = path.first() {
                self.avoid.0.insert(*first);
                // the same dead end is not walked into again by the next task that day (a stuck walk has repeated
                // here: a new task would plan the very same path and get stuck the same way, for hours)
                if *first != path.last().copied().unwrap_or(*first) {
                    ctx.maps.avoid_tile(&here.0, *first);
                }
            }
        }
        let goal = *path.last().unwrap_or(&here.1);
        if self.stuck >= STUCK_GAME_PATH {
            return Step::act("walk_to", json!({"x": goal.0, "y": goal.1}));
        }
        let tiles: Vec<[i64; 2]> = path.iter().map(|p| [p.0, p.1]).collect();
        self.path = path;
        self.standing = None;
        Step::act("walk", json!({ "path": tiles }))
    }

    /// Has the walk under way stopped getting anywhere? Then the tile ahead is to be gone round.
    fn jammed(&mut self, pos: Pos) -> bool {
        let now = base::monotonic();
        match self.standing {
            Some((at, since)) if at == pos => {
                if now - since < WALK_PATIENCE {
                    return false;
                }
            }
            _ => {
                self.standing = Some((pos, now));
                return false;
            }
        }
        let ahead = self.path.iter().position(|p| *p == pos).map_or(self.path.first(), |i| self.path.get(i + 1)).copied();
        if let Some(tile) = ahead {
            self.avoid.0.insert(tile);
        }
        crate::log_info!(crate::logging::Logger::new("sdvbot.goto"), "walk jammed at {pos:?} (ahead {ahead:?}) going to {}", self.target);
        self.standing = None;
        self.stuck += 1;
        true
    }
}

/// Do the tiles kept out of leave (next to) no room to move, where the map alone would?
fn boxed_in(grid: &Grid, pos: Pos, avoid: &Avoid) -> bool {
    let room = |a: &Avoid| nav::Distances::new(grid, pos, a).reachable().take(ROOM_TO_MOVE).count();
    room(avoid) < ROOM_TO_MOVE && room(&Avoid::none()) >= ROOM_TO_MOVE
}

/// Tiles reachable that count as free to move.
const ROOM_TO_MOVE: usize = 12;

impl Task for GoTo {
    fn name(&self) -> String {
        format!("go to {}", self.target)
    }

    fn step(&mut self, ctx: &mut Ctx) -> Step {
        if ctx.world.player.walking && !self.jammed(ctx.world.player.pos()) {
            return Step::Wait(0.15);
        }
        if self.walks >= TOO_MANY_WALKS {
            return Step::Fail(format!("no way found to {} in {} walks", self.target, self.walks));
        }
        if self.stuck >= STUCK_GIVE_UP {
            let here = ctx.world.player.location.clone();
            // before giving up, once: the tiles kept out of may be what bars the way
            if !self.forgave && !(ctx.maps.avoided(&here).is_empty() && self.avoid.0.is_empty()) {
                self.forgave = true;
                self.stuck = 0;
                self.last = None;
                self.around = None;
                self.avoid = Avoid::none();
                ctx.maps.forget_avoided(&here);
                ctx.maps.touch(&here);
                return Step::Wait(0.0);
            }
            let w = ctx.world;
            let near: Vec<String> = w.here.npcs.iter().filter(|n| distance((n.x, n.y), w.player.pos()) <= 2).map(|n| format!("{} {:?}", n.name, (n.x, n.y))).collect();
            let beasts: Vec<(i64, i64)> = w.here.animals.iter().map(|a| (a.x, a.y)).filter(|a| distance(*a, w.player.pos()) <= 2).collect();
            return Step::Fail(format!("stuck at {} {:?} (path {:?}, near {near:?} {beasts:?})", here, w.player.pos(), self.path.iter().take(4).collect::<Vec<_>>()));
        }
        let (location, tile, beside) = match self.resolve(ctx) {
            Ok(Some(t)) => t,
            Ok(None) => return Step::Fail(format!("cannot find {}", self.target)),
            Err(e) => return Step::Fail(e),
        };
        self.goal_tile = tile.map(|t| (location.clone(), t));
        let here = ctx.world.player.location.clone();
        let pos = ctx.world.player.pos();
        // on the way out to come in by another entrance
        if let Some((inside, outside)) = self.around.clone() {
            if here == inside {
                return self.leave_towards(ctx, &here, pos, &outside);
            }
            self.around = None;
        }
        // the tiles the day has taught the bot to keep out of (a private room's door) are kept out of by every walk here
        if self.avoid_at != here {
            self.avoid = Avoid::none();
            self.avoid_at = here.clone();
        }
        self.avoid.0.extend(ctx.maps.avoided(&here));
        // stuck walks mark tiles to keep out of; enough of them around the farmer leave no way anywhere
        if !self.avoid.0.is_empty() {
            if let Ok(grid) = ctx.grid(&here) {
                if boxed_in(&grid, pos, &self.avoid) {
                    crate::log_info!(crate::logging::Logger::new("sdvbot.goto"), "boxed in at {here} {pos:?} by tiles kept out of: they are tried again");
                    ctx.maps.forget_avoided(&here);
                    self.avoid = Avoid::none();
                }
            }
        }
        // in the bed the farmer woke in, or other furniture: out of it first
        if here == "FarmHouse" {
            if let Ok(grid) = ctx.grid(&here) {
                if let Some(path) = nav::way_out(&grid, pos, &self.avoid) {
                    return self.walk(path, ctx);
                }
            }
        }
        if here != location {
            // a floor of the Mines is reached by the elevator at their entrance
            if let Some(floor) = location.strip_prefix("UndergroundMine").and_then(|n| n.parse::<i64>().ok()) {
                return self.take_lift(ctx, &here, pos, floor);
            }
            return self.leave_towards(ctx, &here, pos, &location);
        }
        let Some(tile) = tile else { return Step::Done };
        let grid = match ctx.grid(&here) {
            Ok(g) => g,
            Err(e) => return Step::Fail(e.0),
        };
        if beside {
            if distance(pos, tile) == 1 {
                return Step::Done;
            }
            match nav::path_next_to(&grid, pos, tile, &self.avoid) {
                Some((path, _, _)) if path.is_empty() => Step::Done,
                Some((path, _, _)) => self.walk(path, ctx),
                None => {
                    if let Some(step) = self.clear_a_way(&grid, ctx, tile, true).or_else(|| self.go_round(&grid, ctx, pos, tile)) {
                        return step;
                    }
                    self.stuck += 1;
                    ctx.maps.touch(&here);
                    if self.stuck >= STUCK_GIVE_UP {
                        Step::Fail(format!("no way to {}", self.target))
                    } else {
                        Step::Wait(0.3)
                    }
                }
            }
        } else {
            if pos == tile {
                return Step::Done;
            }
            match nav::path_to(&grid, pos, tile, &self.avoid) {
                Some(path) => self.walk(path, ctx),
                None => {
                    if let Some(step) = self.clear_a_way(&grid, ctx, tile, false).or_else(|| self.go_round(&grid, ctx, pos, tile)) {
                        return step;
                    }
                    self.stuck += 1;
                    ctx.maps.touch(&here);
                    if self.stuck >= STUCK_GIVE_UP {
                        Step::Fail(format!("no way to {}", self.target))
                    } else {
                        Step::Wait(0.3)
                    }
                }
            }
        }
    }
}

impl GoTo {
    /// The tile is in a part of this location cut off from here, but another entrance leads into that part (Robin's
    /// counter from the side door of her house): go out, and the route back takes the other way in.
    fn go_round(&mut self, grid: &Grid, ctx: &mut Ctx, pos: Pos, tile: Pos) -> Option<Step> {
        if self.rounds >= 1 {
            return None;
        }
        let here = ctx.world.player.location.clone();
        let graph = ctx.graph().ok()?;
        let outside = graph
            .links
            .values()
            .flatten()
            .filter(|l| l.to == here && l.from != here)
            .find(|l| nav::Distances::new(grid, l.arrival(), &Avoid::none()).next_to(tile).is_some())?
            .from
            .clone();
        crate::log_info!(crate::logging::Logger::new("sdvbot.goto"), "{tile:?} is cut off from {here} {pos:?}: out to {outside} and in by another way");
        self.rounds += 1;
        self.stuck = 0;
        self.around = Some((here.clone(), outside.clone()));
        Some(self.leave_towards(ctx, &here, pos, &outside))
    }

    /// To a Mines floor the elevator knows: to the entrance, to the elevator, down.
    fn take_lift(&mut self, ctx: &mut Ctx, here: &str, pos: Pos, floor: i64) -> Step {
        if here != "Mine" {
            return self.leave_towards(ctx, here, pos, "Mine");
        }
        let grid = match ctx.grid(here) {
            Ok(g) => g,
            Err(e) => return Step::Fail(e.0),
        };
        let Some(lift) = grid.spot("elevator").filter(|_| ctx.world.player.deepest_mine >= floor) else {
            return Step::Fail(format!("the elevator does not go to floor {floor}"));
        };
        if distance(pos, lift) <= 1 {
            self.sent_from((here.to_string(), pos));
            return Step::act("elevator", json!({ "level": floor }));
        }
        match nav::path_next_to(&grid, pos, lift, &self.avoid) {
            Some((path, _, _)) if !path.is_empty() => self.walk(path, ctx),
            _ => {
                self.stuck += 1;
                Step::Wait(0.3)
            }
        }
    }

    /// Head for the first exit on the way to `goal`.
    fn leave_towards(&mut self, ctx: &mut Ctx, here: &str, pos: Pos, goal: &str) -> Step {
        // the Mines' floors have no exits on the map: out the way a player leaves them
        if here.starts_with("UndergroundMine") {
            self.sent_from((here.to_string(), pos));
            return Step::act("leave_mine", json!({}));
        }
        let graph = match ctx.graph() {
            Ok(g) => g,
            Err(e) => return Step::Fail(e.0),
        };
        // this location's tiles first: leave only by an exit that can be walked to from here (a location can be split
        // into areas with no way between them), and the same in every location already seen
        let grid = match ctx.grid(here) {
            Ok(g) => g,
            Err(e) => return Step::Fail(e.0),
        };
        let areas = ctx.maps.known_areas();
        let shut = ctx.maps.shut_doors();
        // a festival's ground is out of bounds, to pass through or to go to
        let clock = &ctx.world.clock;
        if calendar::festival_at(clock, goal) {
            return Step::Fail(format!("{goal} is taken over by a festival"));
        }
        let reaches = |location: &str, from: Pos, exit: Pos| {
            areas.get(location).is_none_or(|a| a.connects(from, exit)) && !graph.leads_to_festival(location, exit, clock) && !shut.contains(&(location.to_string(), exit))
        };
        // a way in that cannot reach the goal tile (a shop's upper rooms, cut off from its counter) is left out of this
        // route, and the route is planned again: the walk comes in by another door
        let goal_tile = self.goal_tile.clone().filter(|(l, _)| l == goal);
        let mut blocked: HashSet<(String, Pos)> = HashSet::new();
        let route = loop {
            let reaches_now = |location: &str, from: Pos, exit: Pos| reaches(location, from, exit) && !blocked.contains(&(location.to_string(), exit));
            let Some(route) = graph.route_within(here, pos, goal, clock.time, &reaches_now) else {
                // knocked out in the Mines, the farmer wakes in a Hospital bed the tile map walls in: the game's own
                // path follower finds the way to the front door
                if here == "Hospital" && self.walks < HOSPITAL_TRIES {
                    self.sent_from((here.to_string(), pos));
                    return Step::act("walk_to", json!({"x": HOSPITAL_DOOR.0, "y": HOSPITAL_DOOR.1}));
                }
                return Step::Fail(format!("no route from {here} to {goal}"));
            };
            let Some(last) = route.last().cloned() else { break route };
            let Some((_, tile)) = goal_tile.clone() else { break route };
            let Ok(dest) = ctx.grid(goal) else { break route };
            if nav::Distances::new(&dest, last.arrival(), &Avoid::none()).next_to(tile).is_some() {
                break route;
            }
            crate::log_info!(crate::logging::Logger::new("sdvbot.goto"), "the way in from {} {:?} cannot reach {goal} {tile:?}: another way in is taken", last.from, last.exit());
            blocked.insert((last.from.clone(), last.exit()));
        };
        let Some(link) = route.first() else { return Step::Done };
        let exit = link.exit();
        if link.door {
            if distance(pos, exit) == 1 {
                let door = (here.to_string(), exit);
                let now = base::monotonic();
                let (at, tries) = self.knock.as_ref().filter(|k| k.0 == door).map_or((0.0, 0), |k| (k.1, k.2));
                if tries > 0 && now - at < DOOR_PATIENCE {
                    return Step::Wait(0.1);
                }
                if tries >= DOOR_TRIES {
                    crate::log_info!(crate::logging::Logger::new("sdvbot.goto"), "the door to {} at {here} {exit:?} stays shut", link.to);
                    ctx.maps.shut_door(here, exit);
                    self.knock = None;
                    self.stuck = 0;
                    self.last = None;
                    return Step::Wait(0.0);
                }
                self.knock = Some((door, now, tries + 1));
                self.sent_from((here.to_string(), pos));
                return interact(exit, None);
            }
            return match nav::path_next_to(&grid, pos, exit, &self.avoid) {
                Some((path, _, _)) if !path.is_empty() => self.walk(path, ctx),
                _ => {
                    // weeds can grow up round a building's door
                    if let Some(step) = self.clear_a_way(&grid, ctx, exit, true) {
                        return step;
                    }
                    self.stuck += 1;
                    ctx.maps.touch(here);
                    Step::Wait(0.3)
                }
            };
        }
        // stalled right beside the way out (the farm's cat sits in the doorway): through it from here
        if distance(pos, exit) == 1 && self.stuck >= 2 && self.stuck < STUCK_GIVE_UP - 1 {
            self.sent_from((here.to_string(), pos));
            return Step::act("warp", json!({}));
        }
        if pos == exit {
            // on the warp tile and still here: step off and on again, or ask the bridge to check the warp. A passage
            // that keeps turning the farmer back counts as shut.
            if self.stuck >= DOOR_TRIES {
                crate::log_info!(crate::logging::Logger::new("sdvbot.goto"), "the way to {} at {here} {exit:?} stays shut", link.to);
                ctx.maps.shut_door(here, exit);
                self.stuck = 0;
                self.last = None;
                return Step::Wait(0.0);
            }
            self.sent_from((here.to_string(), pos));
            return Step::act("warp", json!({}));
        }
        match nav::path_to(&grid, pos, exit, &self.avoid) {
            Some(path) => self.walk(path, ctx),
            None => {
                // warps at a map's edge can sit outside the walkable tiles: walk to the nearest tile beside it
                match nav::path_next_to(&grid, pos, exit, &self.avoid) {
                    Some((path, stand, _)) if !path.is_empty() || stand == pos => {
                        if path.is_empty() {
                            self.sent_from((here.to_string(), pos));
                            Step::act("step", json!({"dir": facing(pos, exit)}))
                        } else {
                            self.walk(path, ctx)
                        }
                    }
                    _ => {
                        // weeds or stones between here and the way out
                        if let Some(step) = self.clear_a_way(&grid, ctx, exit, true) {
                            return step;
                        }
                        self.stuck += 1;
                        ctx.maps.touch(here);
                        Step::Wait(0.3)
                    }
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn boxed_in_by_avoided_tiles() {
        let g = Grid::from_rows("Farm", &["#######", "#.....#", "#.....#", "#.....#", "#.....#", "#######"]);
        assert!(!boxed_in(&g, (1, 1), &Avoid::none()));
        let walls = Avoid(HashSet::from([(2, 1), (1, 2)]));
        assert!(boxed_in(&g, (1, 1), &walls));
    }
}
