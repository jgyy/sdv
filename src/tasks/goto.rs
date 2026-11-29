//! Walking somewhere: across locations by the world graph (walking onto warps, using doors), then to a tile or next
//! to one. The bridge walks each path with the game's own path follower; this task picks the paths and notices when
//! the player stops getting anywhere.

use serde_json::json;

use crate::data::calendar;
use crate::nav::{self, Avoid};
use crate::tasks::{interact, Ctx, Step, Task};
use crate::world::map::{distance, facing};
use crate::world::Pos;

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

pub struct GoTo {
    pub target: Target,
    /// where the player stood when the last walk was sent
    last: Option<(String, Pos)>,
    stuck: i64,
    avoid: Avoid,
    /// walks sent (for the log)
    pub walks: i64,
}

impl GoTo {
    pub fn new(target: Target) -> GoTo {
        GoTo { target, last: None, stuck: 0, avoid: Avoid::none(), walks: 0 }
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

    fn walk(&mut self, path: Vec<Pos>, ctx: &mut Ctx) -> Step {
        let here = (ctx.world.player.location.clone(), ctx.world.player.pos());
        self.sent_from(here.clone());
        if self.stuck >= STUCK_REPLAN {
            ctx.maps.touch(&here.0);
            if let Some(first) = path.first() {
                self.avoid.0.insert(*first);
            }
        }
        let goal = *path.last().unwrap_or(&here.1);
        if self.stuck >= STUCK_GAME_PATH {
            return Step::act("walk_to", json!({"x": goal.0, "y": goal.1}));
        }
        let tiles: Vec<[i64; 2]> = path.iter().map(|p| [p.0, p.1]).collect();
        Step::act("walk", json!({ "path": tiles }))
    }
}

impl Task for GoTo {
    fn name(&self) -> String {
        format!("go to {}", self.target)
    }

    fn step(&mut self, ctx: &mut Ctx) -> Step {
        if ctx.world.player.walking {
            return Step::Wait(0.15);
        }
        if self.stuck >= STUCK_GIVE_UP {
            return Step::Fail(format!("stuck at {} {:?}", ctx.world.player.location, ctx.world.player.pos()));
        }
        let (location, tile, beside) = match self.resolve(ctx) {
            Ok(Some(t)) => t,
            Ok(None) => return Step::Fail(format!("cannot find {}", self.target)),
            Err(e) => return Step::Fail(e),
        };
        let here = ctx.world.player.location.clone();
        let pos = ctx.world.player.pos();
        if here != location {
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
    /// Head for the first exit on the way to `goal`.
    fn leave_towards(&mut self, ctx: &mut Ctx, here: &str, pos: Pos, goal: &str) -> Step {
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
        let reaches = |location: &str, from: Pos, exit: Pos| areas.get(location).is_none_or(|a| a.connects(from, exit));
        let Some(route) = graph.route_within(here, pos, goal, ctx.world.clock.time, &reaches) else {
            return Step::Fail(format!("no route from {here} to {goal}"));
        };
        let Some(link) = route.first() else { return Step::Done };
        if calendar::festival_at(&ctx.world.clock, &link.to) && link.to != goal {
            return Step::Fail(format!("{} is taken over by a festival", link.to));
        }
        let exit = link.exit();
        if link.door {
            if distance(pos, exit) == 1 {
                self.sent_from((here.to_string(), pos));
                return interact(exit, None);
            }
            return match nav::path_next_to(&grid, pos, exit, &self.avoid) {
                Some((path, _, _)) if !path.is_empty() => self.walk(path, ctx),
                _ => {
                    self.stuck += 1;
                    Step::Wait(0.3)
                }
            };
        }
        if pos == exit {
            // on the warp tile and still here: step off and on again, or ask the bridge to check the warp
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
                        self.stuck += 1;
                        ctx.maps.touch(here);
                        Step::Wait(0.3)
                    }
                }
            }
        }
    }
}
