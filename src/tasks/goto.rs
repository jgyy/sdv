//! Walking somewhere: across locations by the world graph (walking onto warps, using doors), then to a tile or next
//! to one. The bridge walks each path with the game's own path follower; this task picks the paths and notices when
//! the player stops getting anywhere.

use serde_json::json;

use crate::base;
use crate::data::calendar;
use std::collections::HashSet;

use crate::nav::travel::Goal;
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
    /// The location the target is in, if it is a place (a villager has none until looked up).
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

/// Walks that got nowhere before the map is read again and the blocked tile avoided.
pub const STUCK_REPLAN: i64 = 2; // walks that got nowhere before the map is read again and the blocked tile avoided
/// Walks that got nowhere before the game's own pathfinder is asked instead.
pub const STUCK_GAME_PATH: i64 = 4; // ... before the game's own pathfinder is asked instead
/// Walks that got nowhere before the walk is given up.
pub const STUCK_GIVE_UP: i64 = 7;
/// The floor inside the Hospital's front door, and how often the game's walker is asked for it.
const HOSPITAL_DOOR: Pos = (10, 19);
/// Tries at the Hospital's front door by the game's walker before the walk goes on another way.
const HOSPITAL_TRIES: i64 = 4;
/// Times a walk asks the game's own path follower for the way out of a place its map shuts it in.
const RESCUE_TRIES: i64 = 6;
/// Walks after which a target is given up, however much ground each covered (a way in and out of the same place).
pub const TOO_MANY_WALKS: i64 = 250;

/// Seconds a walk may stand on one tile before it is given up and planned again (the game's path follower pushes on
/// against whatever is in its way for good). A running farmer crosses a tile in a tenth of a second at twice the
/// normal speed, a fifth at normal speed.
pub const WALK_PATIENCE: f64 = 0.6;
/// The most tool swings spent clearing a way in one walk.
pub const CLEAR_SWINGS: i64 = 40;
/// Steps a piece of debris counts as when weighing a shortcut through it (a swing or two, and the walk on), and how
/// much shorter than the way round the shortcut must be.
pub const CUT_COST: i64 = 5;
/// Steps a shortcut through debris must be shorter by than the way round.
pub const CUT_MARGIN: i64 = 4;
/// Tries at a door that changes nothing before it counts as shut, and the seconds each is given to let one through.
/// (Twice: a third knock is the same "It's locked" a third time, which is going round in circles.)
const DOOR_TRIES: i64 = 2;
/// Seconds a closed door is given to let the player through on each try.
const DOOR_PATIENCE: f64 = 0.7;

/// A walk to a `Target`: the plan for the way, and what has been seen of how it goes.
pub struct GoTo {
    /// what the walk is for
    pub target: Target,
    /// where the player stood when the last walk was sent
    last: Option<(String, Pos)>,
    /// walks that got nowhere in a row
    stuck: i64,
    /// the tiles to keep out of (blocked ones found on the way)
    avoid: Avoid,
    /// the location `avoid` was worked out in (it starts afresh in another)
    avoid_at: String,
    /// the tile the walk is finally for, with its location and whether it is stood next to: a route must come in
    /// where that tile can be reached
    goal_tile: Option<(String, Pos, bool)>,
    /// walks sent (for the log)
    pub walks: i64,
    /// rescues by the game's path follower tried so far
    rescues: i64,
    /// tool swings spent clearing the way so far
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
    /// the steps the way was priced at when first planned, and the game time then (to see how walks measure up)
    planned: Option<(i64, i64)>,
    /// the exit the walk is heading for (location, tile)
    exit: Option<(String, Pos)>,
    /// the exit tile the warp was last asked for from (once a tile)
    hurried: Option<(String, Pos)>,
    /// the location the walk was last in
    seen: Option<String>,
    /// the one before it (no turning straight back into it)
    came_from: Option<String>,
    /// the horse: looked at for this walk (in this location), and tries at getting on
    ride_checked: Option<String>,
    /// the times getting on the horse was tried
    ride_tries: i64,
}

/// Walks at least this long are worth a speed buff first.
pub const BOOST_STEPS: usize = 20;
/// Ways at least this many steps long are ridden when the horse stands near.
pub const RIDE_STEPS: i64 = 60;
/// The horse is walked to when it stands no further than this many steps.
pub const HORSE_NEAR: usize = 15;
/// Where a horse goes: the outdoors (a building's door is taken on foot, the horse waits outside).
/// (Not the farm itself, where the horse stands: among its sprinklers a rider two tiles wide jammed at the second
/// step of every ride, three stalls a day, and walked on anyway.)
pub const RIDEABLE: [&str; 10] = ["Town", "Forest", "Mountain", "Beach", "BusStop", "Backwoods", "Railroad", "Woods", "Desert", "Summit"];

impl GoTo {
    /// A walk to a target.
    pub fn new(target: Target) -> GoTo {
        GoTo {
            target,
            last: None,
            stuck: 0,
            avoid: Avoid::none(),
            avoid_at: String::new(),
            goal_tile: None,
            walks: 0,
            rescues: 0,
            swings: 0,
            path: Vec::new(),
            standing: None,
            knock: None,
            around: None,
            rounds: 0,
            forgave: false,
            planned: None,
            exit: None,
            hurried: None,
            seen: None,
            came_from: None,
            ride_checked: None,
            ride_tries: 0,
        }
    }

    /// A walk to stand on a tile of a location.
    pub fn tile(location: &str, at: Pos) -> GoTo {
        GoTo::new(Target::Tile(location.to_string(), at))
    }

    /// A walk to stand next to a tile of a location.
    pub fn next_to(location: &str, at: Pos) -> GoTo {
        GoTo::new(Target::Next(location.to_string(), at))
    }

    /// A walk to stand next to a villager, wherever they are.
    pub fn npc(name: &str) -> GoTo {
        GoTo::new(Target::Npc(name.to_string()))
    }

    /// The tile it walks to (or next to), if it walks to one.
    pub fn goal(&self) -> Option<Pos> {
        match &self.target {
            Target::Tile(_, p) | Target::Next(_, p) => Some(*p),
            _ => None,
        }
    }

    /// A walk to anywhere in a location.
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
        self.swing_at(grid, ctx, debris)
    }

    /// Weeds, stones or twigs stand in a way much shorter than the clean one: walk up to the first and cut it.
    fn shortcut(&mut self, grid: &Grid, ctx: &mut Ctx, to: Pos, beside: bool) -> Option<Step> {
        // (also once stuck: the tiles a jam taught it to keep out of, a pet asleep in a gap, are kept out of, and the
        // tree beside the gap is felled instead)
        if self.swings >= CLEAR_SWINGS {
            return None;
        }
        let w = ctx.world;
        let fell = |p: Pos| fellable(w, p);
        let (walk, debris, _) = nav::shortcut(grid, w.player.pos(), to, beside, &self.avoid, CUT_COST, CUT_MARGIN, &fell)?;
        // (only with the tool it takes in the pack)
        self.debris_tool(grid, w, debris)?;
        if !walk.is_empty() {
            return Some(self.walk(walk, ctx));
        }
        self.swing_at(grid, ctx, debris)
    }

    /// Something lying on the floor to be picked up (an egg, wool, a truffle) is all that stands between the farmer
    /// and a way out of here: walk up to it and take it, first making room in a full backpack (a meal, or the cheapest
    /// thing carried thrown away: better than being shut in all day).
    fn unblock(&mut self, grid: &Grid, ctx: &mut Ctx, here: &str) -> Option<Step> {
        let w = ctx.world;
        let lying: HashSet<Pos> = w.here.objects.iter().filter(|o| o.kind == "forage").map(|o| (o.x, o.y)).collect();
        if lying.is_empty() {
            return None;
        }
        let mut open = grid.clone();
        for p in &lying {
            open.set(p.0, p.1, Tile::Weed);
        }
        let graph = ctx.graph().ok()?;
        let pos = w.player.pos();
        let (walk, at) = graph.links.get(here).into_iter().flatten().filter_map(|l| nav::clear_towards(&open, pos, l.exit(), true)).find(|(_, at)| lying.contains(at))?;
        crate::log_info!(crate::logging::Logger::new("sdvbot.goto"), "the way out of {here} is blocked at {at:?} by something lying there: picking it up");
        if !walk.is_empty() {
            return Some(self.walk(walk, ctx));
        }
        if w.free_slots() == 0 {
            if let Some(food) = w.food() {
                return Some(Step::act("eat", json!({"slot": food.slot})));
            }
            let cheapest = w.items().filter(|i| i.kind == crate::world::ItemKind::Object && i.tool.is_none()).min_by_key(|i| i.price * i.stack)?;
            return Some(Step::act("trash", json!({"slots": [cheapest.slot]})));
        }
        self.sent_from((here.to_string(), pos));
        ctx.maps.touch(here);
        Some(interact(at, None))
    }

    /// No way out of an indoor place by the bot's map: walk to its nearest exit by the game's own path follower (a
    /// few times a walk), and say what the map looked like.
    fn rescue(&mut self, grid: &Grid, ctx: &mut Ctx, here: &str, pos: Pos) -> Option<Step> {
        if ctx.world.here.outdoors || self.rescues >= RESCUE_TRIES {
            return None;
        }
        let graph = ctx.graph().ok()?;
        let exit = graph.links.get(here).into_iter().flatten().map(|l| l.exit()).min_by_key(|e| distance(*e, pos))?;
        // (a warp lies on the map's edge or just past it: the tile before it is walked to)
        let door = (exit.0.clamp(0, grid.w - 1), exit.1.clamp(0, grid.h - 1));
        self.rescues += 1;
        if self.rescues == 1 {
            let lying: Vec<String> = ctx.world.here.objects.iter().map(|o| format!("{} {} {:?}", o.kind, o.name, (o.x, o.y))).collect();
            crate::log_warning!(crate::logging::Logger::new("sdvbot.goto"), "no way out of {here} from {pos:?} by the map (exit {exit:?}); objects {lying:?}; the map:\n{}", grid.rows().join("\n"));
        }
        self.sent_from((here.to_string(), pos));
        if pos == door {
            // (a warp just past the map's edge, a barn's doorway, is walked onto: asked for from the tile before it
            // the game answered "no warp here", six times, and the animals' round was dropped)
            if exit != door {
                return Some(Step::act("step", json!({"dir": facing(pos, exit)})));
            }
            // (on a rune: off it and on again, every other try)
            if self.rescues % 2 == 1 {
                if let Some(path) = off_and_on(grid, pos) {
                    return Some(Step::act("walk", path));
                }
            }
            return Some(Step::act("warp", json!({})));
        }
        Some(Step::act("walk_to", json!({"x": door.0, "y": door.1})))
    }

    /// The tool slot that cuts the debris at `at` (a tree only when it is a wild one, never a fruit tree or a tapped one).
    fn debris_tool(&self, grid: &Grid, w: &crate::world::World, at: Pos) -> Option<i64> {
        match grid.at(at.0, at.1) {
            Tile::Stone => w.tool(Tool::Pickaxe).map(|t| t.slot),
            Tile::Twig => w.tool(Tool::Axe).map(|t| t.slot),
            Tile::Tree => w.tool(Tool::Axe).filter(|_| fellable(w, at)).map(|t| t.slot),
            Tile::Wall | Tile::Water | Tile::Object | Tile::Clump | Tile::Bush | Tile::Trellis | Tile::Lava => None,
            _ => crate::tasks::farm::scythe(w).map(|s| s.slot).or_else(|| w.weapon().map(|t| t.slot)),
        }
    }

    /// One swing of the tool that clears this piece of debris.
    fn swing_at(&mut self, grid: &Grid, ctx: &mut Ctx, debris: Pos) -> Option<Step> {
        let tool = self.debris_tool(grid, ctx.world, debris)?;
        self.swings += 1;
        ctx.maps.touch(&ctx.world.player.location);
        Some(use_tool(tool, debris))
    }

    /// A long way outdoors with the horse standing near: walk to it and get on. Riding, a jam or the way into a
    /// building has the farmer get off (the horse stays where it was left, for the next long way from there).
    fn ride(&mut self, ctx: &mut Ctx, here: &str, pos: Pos, location: &str, tile: Option<Pos>, beside: bool) -> Option<Step> {
        let w = ctx.world;
        if w.player.riding {
            let indoors = !RIDEABLE.contains(&here);
            let next_indoors = self.exit.as_ref().is_some_and(|(l, e)| l == here && distance(pos, *e) <= 2)
                && ctx.graph().ok().is_some_and(|g| g.links.get(here).into_iter().flatten().any(|l| self.exit.as_ref().is_some_and(|(_, e)| l.exit() == *e) && !RIDEABLE.contains(&l.to.as_str())));
            if indoors || next_indoors || self.stuck >= 1 {
                crate::log_info!(crate::logging::Logger::new("sdvbot.ride"), "off the horse at {here} {pos:?} (indoors next: {next_indoors}, stuck: {})", self.stuck);
                return Some(Step::act("dismount", json!({})));
            }
            return None;
        }
        if self.ride_tries >= 3 || !RIDEABLE.contains(&here) || self.ride_checked.as_deref() == Some(here) {
            return None;
        }
        let (horse_at, horse, _) = w.player.horse.clone()?;
        if horse_at != here {
            return None;
        }
        // worth it: a long way (looked at once in each location)
        self.ride_checked = Some(here.to_string());
        let goal = match tile {
            Some(t) => Goal::tile(location, t, beside),
            None => Goal::location(location),
        };
        let steps = ctx.way_to(&goal).ok().flatten().map_or(0, |way| way.steps);
        if steps < RIDE_STEPS {
            return None;
        }
        if distance(pos, horse) <= 1 {
            self.ride_tries += 1;
            self.ride_checked = None;
            crate::log_info!(crate::logging::Logger::new("sdvbot.ride"), "on the horse at {here} {pos:?} for {steps} steps to {}", self.target);
            return Some(Step::act("mount", json!({})));
        }
        let grid = ctx.grid(here).ok()?;
        let (path, _, _) = nav::path_next_to(&grid, pos, horse, &self.avoid)?;
        if path.len() > HORSE_NEAR {
            return None;
        }
        // (back here when next to it)
        self.ride_checked = None;
        self.ride_tries += 1;
        Some(self.walk(path, ctx))
    }

    /// There: dismounts, and how the walk measured up against its plan goes to the log (cross-location walks only).
    fn arrived(&mut self, ctx: &mut Ctx) -> Step {
        // (off the horse on arrival: a tool, a talk, a shop's counter all want the farmer on foot)
        if ctx.world.player.riding {
            return Step::act("dismount", json!({}));
        }
        if let Some((steps, at)) = self.planned.take() {
            let took = crate::world::minutes_of(ctx.world.clock.time) - crate::world::minutes_of(at);
            crate::log_info!(
                crate::logging::Logger::new("sdvbot.walk"),
                "to {}: {} steps planned (~{} min), took {took} min, {} walks, {} cuts",
                self.target,
                steps,
                nav::travel::minutes(steps),
                self.walks,
                self.swings
            );
        }
        Step::Done
    }

    /// Sends a walk along the path, after a speed buff first when the way is long, and works out how it is going.
    fn walk(&mut self, path: Vec<Pos>, ctx: &mut Ctx) -> Step {
        // a long walk ahead: a drink or dish for speed first, if one is carried and none is on (never in the middle of
        // something else, where a meal can break it: the bus boarding)
        if path.len() >= BOOST_STEPS {
            if let Some(step) = crate::plan::speed::boost_step(ctx.world) {
                return step;
            }
        }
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
        let now = base::clock();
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

/// A walk off the tile `at` and straight back onto it: a rune on the ground ("TouchAction MagicWarp") carries only
/// whoever steps onto it, never one set down on it by a warp.
fn off_and_on(grid: &Grid, at: Pos) -> Option<serde_json::Value> {
    let off = grid.neighbours(at).find(|n| grid.passable(n.0, n.1) && !grid.warps.iter().any(|w| (w.x, w.y) == *n))?;
    Some(json!({ "path": [[off.0, off.1], [at.0, at.1]] }))
}

/// A wild tree of the player's location that may be felled to open a way: never a fruit tree or a tapped one.
fn fellable(w: &crate::world::World, at: Pos) -> bool {
    w.here.trees.iter().any(|t| (t.x, t.y) == at && t.kind == "tree" && !t.tapped)
}

/// Do the tiles kept out of leave (next to) no room to move, where the map alone would?
fn boxed_in(grid: &Grid, pos: Pos, avoid: &Avoid) -> bool {
    let room = |a: &Avoid| nav::Distances::new(grid, pos, a).reachable().take(ROOM_TO_MOVE).count();
    room(avoid) < ROOM_TO_MOVE && room(&Avoid::none()) >= ROOM_TO_MOVE
}

/// Tiles reachable that count as free to move.
const ROOM_TO_MOVE: usize = 12;
/// The wait between looks during a walk with no monster within [`WALK_MONSTER_NEAR`] tiles.
const WALK_LOOK: f64 = 0.3;
/// A monster this near (tiles) has a walk looked at as often as ever.
const WALK_MONSTER_NEAR: i64 = 6;

impl Task for GoTo {
    fn name(&self) -> String {
        format!("go to {}", self.target)
    }

    fn step(&mut self, ctx: &mut Ctx) -> Step {
        // a villager walked up to on the way: there already, the rest of the walk is stopped (it would push into them)
        if ctx.world.player.walking {
            if let Target::Npc(name) = &self.target {
                if ctx.world.here.npc(name).is_some_and(|n| distance(ctx.world.player.pos(), (n.x, n.y)) <= 1) {
                    self.standing = None;
                    return Step::act("unstick", json!({}));
                }
            }
        }
        // on the way out's own tile with the walk still pushing at the map's edge (it stands there over two seconds
        // before anything gives): through the warp at once, asked once a tile
        if ctx.world.player.walking && ctx.world.player.can_move {
            let at = (ctx.world.player.location.clone(), ctx.world.player.pos());
            if self.exit.as_ref() == Some(&at) && self.hurried.as_ref() != Some(&at) {
                self.hurried = Some(at.clone());
                self.sent_from(at);
                return Step::act("warp", json!({}));
            }
        }
        // (a farmer who cannot move is in a warp's fade or an animation, not in anything's way)
        if ctx.world.player.walking && !ctx.world.player.can_move {
            self.standing = None;
            return Step::Wait(0.1);
        }
        if ctx.world.player.walking && !self.jammed(ctx.world.player.pos()) {
            // (the bridge answers the look the moment the walk ends or a blow lands: looked at less often with no
            // monster near. At a tenth, a walk on the volcano's floors was some thirty looks, the game at half its pace)
            let near = ctx.world.here.monsters.iter().any(|m| m.health > 0 && distance((m.x, m.y), ctx.world.player.pos()) <= WALK_MONSTER_NEAR);
            return Step::Wait(if near { 0.1 } else { WALK_LOOK });
        }
        if self.walks >= TOO_MANY_WALKS {
            return Step::Fail(format!("no way found to {} in {} walks", self.target, self.walks));
        }
        if self.stuck >= STUCK_GIVE_UP {
            let here = ctx.world.player.location.clone();
            // on the way out by an exit someone stands in front of (the farm's pet asleep in a one-tile passage): that
            // way out is shut for the day, and the route goes round by another
            if let Some((loc, exit)) = self.exit.take().filter(|(l, _)| *l == here) {
                let w = ctx.world;
                // (a villager or a pet in the way; farm animals mill about a coop's door all day and move on)
                let crowded = w.here.npcs.iter().any(|n| distance((n.x, n.y), w.player.pos()) <= 2);
                // (and only where there is another way out: a coop's one door shut is a farmer shut in)
                let others = ctx.graph().ok().is_some_and(|g| g.links.get(&loc).into_iter().flatten().any(|l| distance(l.exit(), exit) > 3));
                if crowded && others {
                    crate::log_info!(crate::logging::Logger::new("sdvbot.goto"), "someone stands in the way to the exit at {loc} {exit:?}: another way out");
                    // (every exit side by side into the same place: they share the passage)
                    let to = ctx.graph().ok().and_then(|g| g.links.get(&loc).and_then(|ls| ls.iter().find(|l| l.exit() == exit).map(|l| l.to.clone())));
                    let same: Vec<Pos> = ctx
                        .graph()
                        .ok()
                        .map(|g| g.links.get(&loc).into_iter().flatten().filter(|l| Some(&l.to) == to.as_ref() && distance(l.exit(), exit) <= 3).map(|l| l.exit()).collect())
                        .unwrap_or_default();
                    for e in same.into_iter().chain([exit]) {
                        ctx.maps.shut_door(&loc, e, ctx.world.clock.time);
                    }
                    self.stuck = 0;
                    self.last = None;
                    self.avoid = Avoid::none();
                    return Step::Wait(0.0);
                }
            }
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
        self.goal_tile = tile.map(|t| (location.clone(), t, beside));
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
        if let Some(step) = self.ride(ctx, &here, pos, &location, tile, beside) {
            return step;
        }
        if here != location {
            // a floor of the Mines is reached by the elevator at their entrance
            if let Some(floor) = location.strip_prefix("UndergroundMine").and_then(|n| n.parse::<i64>().ok()) {
                return self.take_lift(ctx, &here, pos, floor);
            }
            return self.leave_towards(ctx, &here, pos, &location);
        }
        let Some(tile) = tile else { return self.arrived(ctx) };
        let grid = match ctx.grid(&here) {
            Ok(g) => g,
            Err(e) => return Step::Fail(e.0),
        };
        if beside {
            if distance(pos, tile) == 1 {
                return self.arrived(ctx);
            }
            if let Some(step) = self.shortcut(&grid, ctx, tile, true) {
                return step;
            }
            match nav::path_next_to(&grid, pos, tile, &self.avoid) {
                Some((path, _, _)) if path.is_empty() => self.arrived(ctx),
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
                return self.arrived(ctx);
            }
            if let Some(step) = self.shortcut(&grid, ctx, tile, false) {
                return step;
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
        let outside = graph.links.values().flatten().filter(|l| l.to == here && l.from != here).find(|l| nav::Distances::new(grid, l.arrival(), &Avoid::none()).next_to(tile).is_some())?.from.clone();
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
        let grid = match ctx.grid(here) {
            Ok(g) => g,
            Err(e) => return Step::Fail(e.0),
        };
        // a festival's ground is out of bounds, to pass through or to go to
        if calendar::festival_at(&ctx.world.clock, goal) && !ctx.maps.to_festival {
            return Step::Fail(format!("{goal} is taken over by a festival"));
        }
        // the way the tiles make shortest: every location's exits priced by the steps really walked to them (a way in
        // that cannot reach the goal tile, a shop's upper rooms cut off from its counter, is never taken)
        let target = match self.goal_tile.clone().filter(|(l, _, _)| l == goal) {
            Some((_, tile, beside)) => Goal::tile(goal, tile, beside),
            None => Goal::location(goal),
        };
        if self.seen.as_deref() != Some(here) {
            self.came_from = self.seen.replace(here.to_string());
        }
        // (not straight back the way it came, unless that is the only way)
        let back = self.came_from.clone().filter(|b| b != goal);
        let way = match ctx.way_except(here, pos, &target, back.as_deref()) {
            Ok(None) if back.is_some() => ctx.way_from(here, pos, &target),
            other => other,
        };
        let way = match way {
            Ok(w) => w,
            Err(e) => return Step::Fail(e.0),
        };
        let Some(way) = way else {
            // knocked out in the Mines, the farmer wakes in a Hospital bed the tile map walls in: the game's own path
            // follower finds the way to the front door
            if here == "Hospital" && self.walks < HOSPITAL_TRIES {
                self.sent_from((here.to_string(), pos));
                return Step::act("walk_to", json!({"x": HOSPITAL_DOOR.0, "y": HOSPITAL_DOOR.1}));
            }
            // an egg (or anything lying to be picked up) in a one-tile doorway shuts the farmer in: pick it up
            if let Some(step) = self.unblock(&grid, ctx, here) {
                return step;
            }
            // shut in by the bot's own map (a whole day was stood through in the coop, every errand given up at
            // once for want of a way out): the game's own path follower is asked for the way to the nearest exit,
            // and the warp there is taken as walking onto it would
            if let Some(step) = self.rescue(&grid, ctx, here, pos) {
                return step;
            }
            return Step::Fail(format!("no route from {here} to {goal}"));
        };
        if self.planned.is_none() {
            self.planned = Some((way.steps, ctx.world.clock.time));
        }
        let Some(link) = way.links.first() else { return Step::Done };
        let exit = link.exit();
        self.exit = Some((here.to_string(), exit));
        if link.door {
            if distance(pos, exit) == 1 {
                let door = (here.to_string(), exit);
                let now = base::clock();
                let (at, tries) = self.knock.as_ref().filter(|k| k.0 == door).map_or((0.0, 0), |k| (k.1, k.2));
                if tries > 0 && now - at < DOOR_PATIENCE {
                    return Step::Wait(0.1);
                }
                if tries >= DOOR_TRIES {
                    crate::log_info!(crate::logging::Logger::new("sdvbot.goto"), "the door to {} at {here} {exit:?} stays shut", link.to);
                    ctx.maps.shut_door(here, exit, ctx.world.clock.time);
                    self.knock = None;
                    self.stuck = 0;
                    self.last = None;
                    return Step::Wait(0.0);
                }
                self.knock = Some((door, now, tries + 1));
                self.sent_from((here.to_string(), pos));
                // the desert's bus home asks its question when stepped on, not when clicked
                // (and so does the island's dock: walked onto as a warp and "asked" at once, it had not yet put its
                // question when the way was written off as shut, and eight errands were dropped for want of a route home)
                if here == "Desert" && exit == crate::tasks::bus::DESERT_BUS_DOOR || here == crate::tasks::isle::DOCK && exit == crate::tasks::isle::LEAVE_TILE {
                    return Step::act("walk", json!({ "path": [[exit.0, exit.1]] }));
                }
                // (a minecart asks where to: the answer is the stop this way goes by)
                if let Some(stop) = &link.answer {
                    ctx.maps.cart = Some((stop.clone(), now));
                }
                return interact(exit, None);
            }
            if let Some(step) = self.shortcut(&grid, ctx, exit, true) {
                return step;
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
            // on the warp tile and still here: step off and on again, then ask the bridge to check the warp. A passage
            // that keeps turning the farmer back counts as shut.
            if self.stuck >= DOOR_TRIES {
                crate::log_info!(crate::logging::Logger::new("sdvbot.goto"), "the way to {} at {here} {exit:?} stays shut", link.to);
                ctx.maps.shut_door(here, exit, ctx.world.clock.time);
                self.stuck = 0;
                self.last = None;
                return Step::Wait(0.0);
            }
            self.sent_from((here.to_string(), pos));
            // (set down on the way out's own tile, the farmer is not carried by it: the witch's swamp lands whoever
            // comes by the cave's rune on the rune home, and a rune carries only who steps onto it. Asked of the
            // bridge as a warp, it was "no warp here" until two in the morning, every errand dropped in turn)
            if self.stuck == 0 {
                if let Some(path) = off_and_on(&grid, pos) {
                    return Step::act("walk", path);
                }
            }
            return Step::act("warp", json!({}));
        }
        if grid.passable(exit.0, exit.1) {
            if let Some(step) = self.shortcut(&grid, ctx, exit, false) {
                return step;
            }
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
