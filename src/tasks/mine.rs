//! Going down the Mines: the elevator to the deepest floor it knows (every fifth), then floor by floor: fight what comes
//! close, take a ladder as soon as one shows, otherwise break the nearest stones (ore first when ore is wanted) until a
//! ladder appears. Eats when hurt; leaves when out of time, energy or food, ideally on a floor the elevator remembers.

use std::collections::HashSet;

use serde_json::json;

use crate::nav::{Avoid, Distances};
use crate::tasks::{busy, interact, use_tool, Ctx, GoTo, Step, Task};
use crate::world::map::distance;
use crate::world::{Pos, Thing, Tool, World};

/// How far out of the way something lying on a floor is fetched from.
const FIND_REACH: i64 = 14;
/// Health share below which the bot eats (or leaves, with nothing to eat).
pub const HURT: f64 = 0.5;
pub const TIRED: f64 = 0.1;
/// Real seconds a staircase set down is given to show its ladder before another is tried.
const STAIR_SECONDS: f64 = 4.0;
/// Game minutes a floor with nothing to break is waited on for its last monsters to come (a floor that opens only when
/// all are slain; the flying ones cannot be walked up to).
const INFESTED_WAIT: i64 = 30;
/// Staircases are not set down for the elevator's next floor after this (hhmm): bed comes first.
const FLEE_LATEST: i64 = 2400;
/// The least energy worked down to (below nothing the farmer crawls, and soon after passes out).
pub const EXHAUSTED: f64 = 0.03;
/// A meal takes seconds and a blow during it leaves the farmer stuck: eaten only with no monster this close (tiles).
pub const MEAL_ROOM: i64 = 4;
/// Tiles within which a monster is fought rather than walked past.
pub const FIGHT_RANGE: i64 = 2;
/// Blows that take nothing off a monster before the sword is given up on it (a crab in its shell takes none), blows of
/// the pickaxe tried on a crab's shell then, and looks spent waiting for one that never comes.
const SHRUGGED: i64 = 4;
const SHELL_BLOWS: i64 = 6;
const WAITED: i64 = 20;

/// Stones that hold more than stone, by their ids: (node, what it gives). The game names every one of them "Stone":
/// a list of names ("Copper", "Iron" ...) matched none of them, "ore first" never happened, and iron stayed scarce.
const NODES: [(&str, &str); 27] = [
    ("751", "378"),
    ("849", "378"),
    ("290", "380"),
    ("850", "380"),
    ("764", "384"),
    ("VolcanoGoldNode", "384"),
    ("765", "386"),
    ("95", "909"),
    ("BasicCoalNode0", "382"),
    ("BasicCoalNode1", "382"),
    ("VolcanoCoalNode0", "382"),
    ("VolcanoCoalNode1", "382"),
    ("2", "72"),
    ("4", "64"),
    ("6", "70"),
    ("8", "66"),
    ("10", "68"),
    ("12", "60"),
    ("14", "62"),
    ("44", "gem"),
    ("46", "mystic"),
    ("75", "535"),
    ("76", "536"),
    ("77", "537"),
    ("819", "749"),
    ("843", "848"),
    ("844", "848"),
];
/// Stone itself (the board asks for it too: every rock gives it).
const STONE: &str = "390";
/// Steps out of the way a node is gone to before a ladder in sight is taken, when ore is wanted.
const ORE_REACH: i64 = 15;
/// The same for the ore a quest asks for: wherever on the floor it lies.
const GATHER_REACH: i64 = 80;

/// What a stone gives beside stone, when it is a node.
fn node(stone: &Thing) -> Option<&'static str> {
    let id = stone.id.trim_start_matches("(O)");
    NODES.iter().find(|(n, _)| *n == id).map(|(_, gives)| *gives)
}

/// The nearest node worth leaving the way for: of the ore `asked` for wherever it is, any other when near.
fn next_node<'a>(w: &'a World, dist: &Distances, skip: &HashSet<Pos>, asked: Option<&str>) -> Option<&'a Thing> {
    let nodes = w.here.objects.iter().filter(|o| o.kind == "stone" && !skip.contains(&(o.x, o.y)));
    nodes
        .filter_map(|o| {
            let gives = node(o)?;
            let d = dist.next_to((o.x, o.y))?;
            (d <= if asked == Some(gives) { GATHER_REACH } else { ORE_REACH }).then_some((d, o))
        })
        .min_by_key(|(d, _)| *d)
        .map(|(_, o)| o)
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Phase {
    Down,
    Leave,
}

/// Waits for monsters to come within reach, a floor at most.
const FLOOR_WAITS: i64 = 30;
/// Blows one tile is given before it is left alone (a barrel takes three, an ore node a few more).
const TILE_BLOWS: i64 = 12;
/// Walks after monsters on a floor with nothing left to break (one that opens when they are slain).
const HUNT_WALKS: i64 = 80;
/// A sword whose mean blow is at least this is worth seeking fights with: a monster slain leaves a ladder one time in
/// seven (a stone broken one in fifty, three times that once no monster is left on the floor), and the slayer goals
/// and the combat levels come of it. Monsters no further than `HUNT_REACH` steps are gone after before the stones.
const KEEN: i64 = 6;
const HUNT_REACH: i64 = 12;
/// Blows of the sword a monster may take to be worth walking up to.
const HUNT_SWINGS: i64 = 5;
/// Below this share of energy the hunt reaches five times as far.
const HUNT_FAR_BELOW: f64 = 0.4;
/// A trip given back its walk ends by this (hhmm) at the latest.
const TRIP_LATEST: i64 = 2200;
/// Game minutes a floor is given by the sword alone (too tired for the pickaxe) before the trip is called off.
const SWORD_ONLY: i64 = 120;
/// Of them, those waited for monsters that cannot be walked up to.
const SWORD_WAIT: i64 = 40;

/// A staircase, and the game minutes on a Skull Cavern floor before one is used.
pub const STAIRCASE: &str = "(BC)71";
/// Bombs, the smallest first. A mummy struck down lies crumbled for ten seconds and rises again whole: no blade
/// touches it meanwhile (the farmer was seen striking one over and over for nothing, and felling it again each time
/// it rose), only a blast ends it, and a fuse burns for under three seconds. How near the pile must lie (in tiles,
/// cornerwise too) for a bomb to be set down, and the game's ticks before another is lit for the same pile.
pub const BOMBS: [&str; 3] = ["(O)286", "(O)287", "(O)288"];
const BOMB_NEAR: i64 = 2;
const FUSE_TICKS: i64 = 240;
/// The cavern by the bomb: one is set where at least so many stones lie within its blast, no farther off than so
/// many steps, while more bombs are carried than are kept back for mummies.
const BLAST_STONES: usize = 10;
const BLAST_REACH: i64 = 25;
const MUMMY_BOMBS: i64 = 3;
pub const STAIRCASE_AFTER: i64 = 20;
/// Above this floor of the cavern (its fortieth) a staircase is set down the moment the floor is reached, while
/// more than so many are carried (those are for a way out when hurt).
const RUSH_FLOOR: i64 = 160;
const RUSH_KEPT: i64 = 2;

pub struct Mining {
    pub until: i64,
    /// the floor to reach (the bot goes no deeper today)
    pub target: i64,
    /// break ore nodes before plain stones
    pub want_ore: bool,
    /// a quest asks for an ore, and this trip is after it
    gathering: bool,
    /// when the farmer last stepped off a monster's tile
    stepped_off: f64,
    /// when a reward chest was last opened
    chest_opened: f64,
    /// swings begun at a monster two tiles off: (where it stood, how many)
    pre: Option<(Pos, i64)>,
    /// too tired for the pickaxe: on by the sword alone, on (this floor, since this minute of the day)
    by_sword: Option<(i64, i64)>,
    /// the lift is ridden no deeper than this (what lies on the floors above the target is wanted too)
    pub lift_to: Option<i64>,
    /// the Skull Cavern: in by the door in the cave behind the desert's skull (floor 121 on), staircases when no ladder
    pub skull: bool,
    phase: Phase,
    goto: Option<GoTo>,
    skip: HashSet<Pos>,
    /// monsters left alone on this floor (by where they sit)
    inert: HashSet<Pos>,
    /// the monster being hit: where, its health, blows since that changed
    struck: Option<(Pos, i64, i64)>,
    /// the monster being waited for: where, looks so far
    awaited: Option<(Pos, i64)>,
    floor: i64,
    pub floors: i64,
    pub kills: i64,
    /// when the trip set off (game minutes), and whether its time was put back for the walk there
    began: Option<i64>,
    extended: bool,
    /// on the floor now: when it was reached (game minutes), stones struck, failed walks, waits for monsters
    since: i64,
    struck_stones: i64,
    lost_walks: i64,
    waits: i64,
    /// the mummy's pile a bomb was last set down by, and the game's tick then
    bombed: Option<(Pos, i64)>,
    /// a bomb burning among the stones: where, since which tick, how far it reaches; and bombs so set this trip
    blasting: Option<(Pos, i64, i64)>,
    blasts: i64,
    /// the tile being broken and the blows it has taken; walks after monsters on this floor
    breaking: (Pos, i64),
    hunts: i64,
    /// the trip ended on a floor with nothing to break and no way down
    dead_end: bool,
    /// hurt with nothing to eat, and staircases carried: down by them to the next floor the elevator knows
    fleeing: bool,
    /// ... which is this one
    flee_to: Option<i64>,
    /// the staircase last set down: the floor, how many were carried, when, and on which tile
    stair_set: Option<(i64, i64, f64, Pos)>,
    /// tiles of this floor the game took no staircase on
    no_stairs: HashSet<Pos>,
    /// when this floor was first seen with nothing left on it (its ladder shows a moment after the last monster falls)
    bare_since: Option<f64>,
    /// things thrown away on this floor to make room for a reward chest's
    made_room: i64,
}

impl Mining {
    pub fn new(until: i64, target: i64, want_ore: bool) -> Mining {
        Mining { until, target, want_ore, lift_to: None, skull: false, phase: Phase::Down, goto: None, skip: HashSet::new(), inert: HashSet::new(), struck: None, awaited: None, floor: -1, floors: 0, kills: 0, began: None, extended: false, since: 0, struck_stones: 0, lost_walks: 0, waits: 0, breaking: ((0, 0), 0), hunts: 0, dead_end: false, fleeing: false, flee_to: None, stair_set: None, no_stairs: HashSet::new(), bare_since: None, made_room: 0, by_sword: None, gathering: false, stepped_off: 0.0, pre: None, chest_opened: -100.0, bombed: None, blasting: None, blasts: 0 }
    }

    /// A bomb among the cavern's stones. A floor of the Skull Cavern is wide, the pickaxe takes a stone at a time
    /// and a ladder shows under one in forty: at twenty minutes a floor, twenty floors a dive never reached where
    /// the iridium lies. A bomb breaks every stone within five tiles at once, and what they held lies where they
    /// stood. It is set where it breaks the most, the farmer stands off until it has gone, and the floor is looked
    /// at again.
    fn blast(&mut self, ctx: &mut Ctx, w: &World, grid: &crate::world::Grid, dist: &Distances) -> Option<Step> {
        let (here, me) = (w.player.location.clone(), w.player.pos());
        let apart = |a: Pos, b: Pos| (a.0 - b.0).abs().max((a.1 - b.1).abs());
        if let Some((at, tick, radius)) = self.blasting {
            if (w.tick - tick).abs() >= FUSE_TICKS {
                self.blasting = None;
                ctx.maps.touch(&here);
                return Some(Step::Wait(0.1));
            }
            // (out of the blast, by the shortest way; with none, it is stood through)
            if apart(at, me) > radius || self.goto.is_some() {
                return Some(match self.goto.take() {
                    Some(goto) => self.walk(ctx, goto),
                    None => Step::Wait(0.2),
                });
            }
            let away = dist.reachable().filter(|(p, _)| apart(at, **p) > radius).min_by_key(|(_, d)| **d).map(|(p, _)| *p);
            return Some(away.map_or(Step::Wait(0.2), |to| self.walk(ctx, GoTo::tile(&here, to))));
        }
        if !w.here.ladders.is_empty() || !w.here.shafts.is_empty() || BOMBS.iter().map(|id| w.count(id)).sum::<i64>() <= MUMMY_BOMBS {
            return None;
        }
        let item = w.items().find(|i| i.id == BOMBS[1] || i.id == BOMBS[2])?;
        let radius = if item.id == BOMBS[2] { 7 } else { 5 };
        let stones: Vec<Pos> = w.here.objects.iter().filter(|o| o.kind == "stone").map(|o| (o.x, o.y)).collect();
        let breaks = |p: Pos| stones.iter().filter(|s| apart(**s, p) < radius).count();
        let (stand, n) = dist.reachable().filter(|(_, d)| **d <= BLAST_REACH).map(|(p, d)| (*p, breaks(*p), *d)).max_by_key(|(_, n, d)| (*n, -*d)).map(|(p, n, _)| (p, n))?;
        if n < BLAST_STONES {
            return None;
        }
        if me != stand {
            return Some(self.walk(ctx, GoTo::tile(&here, stand)));
        }
        let taken = |p: &Pos| w.here.objects.iter().any(|o| (o.x, o.y) == *p) || w.here.monsters.iter().any(|m| (m.x, m.y) == *p);
        let to = [(me.0 + 1, me.1), (me.0 - 1, me.1), (me.0, me.1 + 1), (me.0, me.1 - 1)].into_iter().find(|p| grid.passable(p.0, p.1) && !taken(p))?;
        self.blasting = Some((to, w.tick, radius));
        self.blasts += 1;
        crate::log_info!(crate::logging::Logger::new("sdvbot.mine"), "a {} at {to:?} on floor {}: {n} stones in its blast ({} bombs set this trip)", item.name, w.here.mine_level, self.blasts);
        Some(crate::tasks::place(item.slot, to))
    }

    /// A bomb set down by a mummy lying struck down, if one is carried: beside the farmer, on the pile's side.
    fn bomb(&mut self, w: &World, grid: Option<&crate::world::Grid>) -> Option<Step> {
        let me = w.player.pos();
        let apart = |p: Pos| (p.0 - me.0).abs().max((p.1 - me.1).abs());
        let pile = w.here.monsters.iter().filter(|m| m.downed && apart((m.x, m.y)) <= BOMB_NEAR).map(|m| (m.x, m.y)).min_by_key(|p| apart(*p))?;
        let item = BOMBS.iter().find_map(|id| w.items().find(|i| i.id == *id))?;
        if self.bombed.is_some_and(|(at, tick)| distance(at, pile) <= 1 && (w.tick - tick).abs() < FUSE_TICKS) {
            return None;
        }
        if w.player.using_tool || !w.player.can_move {
            return Some(Step::Wait(0.05));
        }
        let grid = grid?;
        let taken = |p: &Pos| w.here.objects.iter().any(|o| (o.x, o.y) == *p) || w.here.monsters.iter().any(|m| (m.x, m.y) == *p);
        let to = [(me.0 + 1, me.1), (me.0 - 1, me.1), (me.0, me.1 + 1), (me.0, me.1 - 1)].into_iter().filter(|p| grid.passable(p.0, p.1) && !taken(p)).min_by_key(|p| distance(*p, pile))?;
        self.bombed = Some((pile, w.tick));
        crate::log_info!(crate::logging::Logger::new("sdvbot.mine"), "a {} set down at {to:?} by the mummy lying at {pile:?} on floor {}", item.name, w.here.mine_level);
        Some(crate::tasks::place(item.slot, to))
    }

    /// A staircase set down beside the farmer (it is a ladder down the moment it lands), if one is carried.
    fn staircase(&mut self, w: &World) -> Option<Step> {
        // the ladder shows a moment after the staircase is set down: one set down and not yet seen is waited for (four
        // went down on one floor in a fifth of a second, each asked for because the last had "done nothing")
        let carried: i64 = w.items().filter(|i| i.id == STAIRCASE).map(|i| i.stack).sum();
        let now = crate::base::clock();
        if let Some((floor, stock, at, tile)) = self.stair_set {
            if floor == w.here.mine_level && carried < stock {
                if now - at < STAIR_SECONDS {
                    return Some(Step::Wait(0.2));
                }
            } else if floor == w.here.mine_level {
                // (the game took none there: that tile is not tried again on this floor. Never a tile it did take:
                // the ladder stands on it, and a ladder on a tile to keep off was walked past)
                self.no_stairs.insert(tile);
            }
        }
        let item = w.items().find(|i| i.id == STAIRCASE)?;
        let pos = w.player.pos();
        let at = [(0, 1), (1, 0), (0, -1), (-1, 0)].iter().map(|(dx, dy)| (pos.0 + dx, pos.1 + dy)).find(|p| !self.no_stairs.contains(p))?;
        self.stair_set = Some((w.here.mine_level, carried, now, at));
        crate::log_info!(crate::logging::Logger::new("sdvbot.mine"), "a staircase down from floor {} at {at:?}", w.here.mine_level);
        Some(crate::tasks::place(item.slot, at))
    }

    /// Game minutes spent on this floor so far.
    fn floor_minutes(&self, w: &World) -> i64 {
        crate::world::minutes_of(w.clock.time) - self.since
    }

    /// Turn back, saying why (once).
    fn turn_back(&mut self, why: &str, w: &World) {
        if self.phase != Phase::Leave {
            self.phase = Phase::Leave;
            crate::log_info!(crate::logging::Logger::new("sdvbot.mine"), "leaving the Mines from floor {}: {why}", w.here.mine_level);
        }
    }

    /// A blow of the pickaxe at `at`; a tile that takes too many without breaking is left alone on this floor.
    fn strike(&mut self, ctx: &mut Ctx, slot: i64, at: Pos) -> Step {
        let blows = if self.breaking.0 == at { self.breaking.1 + 1 } else { 1 };
        self.breaking = (at, blows);
        if blows >= TILE_BLOWS {
            self.skip.insert(at);
        }
        ctx.maps.touch(&ctx.world.player.location);
        self.struck_stones += 1;
        use_tool(slot, at)
    }

    fn walk(&mut self, ctx: &mut Ctx, target: GoTo) -> Step {
        let goto = self.goto.get_or_insert(target);
        match goto.step(ctx) {
            Step::Done => {
                self.goto = None;
                Step::Wait(0.0)
            }
            Step::Fail(why) => {
                match &goto.target {
                    crate::tasks::Target::Next(_, p) | crate::tasks::Target::Tile(_, p) => {
                        self.skip.insert(*p);
                    }
                    // the Mines themselves cannot be reached
                    _ => return Step::Fail(why),
                }
                self.goto = None;
                self.lost_walks += 1;
                crate::log_debug!(crate::logging::Logger::new("sdvbot.mine"), "{why}");
                Step::Wait(0.0)
            }
            other => other,
        }
    }
}

impl Mining {
    /// The blow (or the turn towards it) for the nearest monster within reach.
    fn fight(&mut self, w: &World, grid: Option<&crate::world::Grid>) -> Option<Step> {
        if let Some(step) = self.bomb(w, grid) {
            return Some(step);
        }
        let weapon = w.weapon()?;
        let m = w.here.monsters.iter().filter(|m| m.health > 0 && !self.inert.contains(&(m.x, m.y))).min_by_key(|m| distance(w.player.pos(), (m.x, m.y)))?;
        let (at, d) = ((m.x, m.y), distance(w.player.pos(), (m.x, m.y)));
        // (a blade's arc takes in the three tiles before the farmer: a monster cornerwise is within it, and the bridge
        // turns the swing to where the monster really stands)
        let apart = (m.x - w.player.x).abs().max((m.y - w.player.y).abs());
        let close = apart <= 1;
        let free = !w.player.using_tool && w.player.can_move;
        // a monster on the farmer's own tile is thrown nowhere by a blow, and its next touch lands: a sludge sat there
        // through five swings and took sixty points of health for its two hundred. A step off its tile first, and the
        // blow from arm's length throws it back
        let now = crate::base::clock();
        if apart == 0 && free && now - self.stepped_off > STEP_OFF_EVERY {
            if let Some(to) = grid.and_then(|g| step_off(w, g)) {
                self.stepped_off = now;
                return Some(Step::act("walk", json!({"path": [[to.0, to.1]]})));
            }
        }
        // walking up to something with a monster two tiles off: the swing begins now, and lands as it comes (walked
        // into, its touch came first). Twice for where it stands: one that stays there is walked up to
        if apart == 2 && free && self.goto.is_some() && !m.name.contains("Crab") {
            let swings = self.pre.filter(|(p, _)| *p == at).map_or(0, |(_, n)| n);
            if swings < PRE_SWINGS {
                self.pre = Some((at, swings + 1));
                // (at the tile next to the farmer on the monster's side: a blow at a tile two off is "out of reach",
                // and six of those in a row had the whole trip dropped on floor 91)
                let toward = (w.player.x + (m.x - w.player.x).signum(), w.player.y + (m.y - w.player.y).signum());
                return Some(use_tool(weapon.slot, toward));
            }
        }
        if close && free {
            let blows = match self.struck {
                Some((p, health, n)) if p == at && health == m.health => n,
                _ => 0,
            };
            self.struck = Some((at, m.health, blows + 1));
            if blows < SHRUGGED {
                self.kills += 1;
                return Some(use_tool(weapon.slot, at));
            }
            // nothing comes off: the pickaxe breaks a crab's shell, anything else is left to itself
            if blows < SHRUGGED + SHELL_BLOWS && m.name.contains("Crab") {
                if let Some(pick) = w.tool(Tool::Pickaxe) {
                    return Some(use_tool(pick.slot, at));
                }
            }
            self.inert.insert(at);
            self.struck = None;
            return None;
        }
        // (waited for by where it stands, a monster that shuffles about is never given up on: so many waits a floor)
        if d <= FIGHT_RANGE && !self.fleeing && self.waits < FLOOR_WAITS && self.goto.is_none() && !w.player.walking && w.player.can_move && !w.player.using_tool {
            let looks = match self.awaited {
                Some((p, n)) if p == at => n,
                _ => 0,
            };
            if looks >= WAITED {
                self.inert.insert(at);
                return None;
            }
            self.awaited = Some((at, looks + 1));
            self.waits += 1;
            // let it come; turn to face it
            return Some(Step::act("face", json!({"x": m.x, "y": m.y})));
        }
        None
    }
}

/// Real seconds the farmer stands by a reward chest just opened.
const CHEST_SECONDS: f64 = 6.0;
/// Real seconds between two steps off a monster's tile, and swings begun at a monster still two tiles off.
const STEP_OFF_EVERY: f64 = 0.8;
const PRE_SWINGS: i64 = 2;

/// A tile beside the farmer to step onto, off a monster's: open ground, the farthest from every monster.
fn step_off(w: &World, grid: &crate::world::Grid) -> Option<Pos> {
    let (x, y) = w.player.pos();
    let room = |p: &Pos| w.here.monsters.iter().filter(|m| m.health > 0).map(|m| distance(*p, (m.x, m.y))).min().unwrap_or(9);
    let stone = |p: &Pos| w.here.objects.iter().any(|o| (o.x, o.y) == *p);
    [(x + 1, y), (x - 1, y), (x, y + 1), (x, y - 1)].into_iter().filter(|p| grid.passable(p.0, p.1) && !stone(p)).max_by_key(|p| (room(p), -(p.0 + p.1)))
}

/// The highest floor the elevator can take the player to, not past `target`.
pub fn elevator_floor(deepest: i64, target: i64) -> i64 {
    (deepest.min(target.max(1)) / 5) * 5
}

/// The monster nearest by the steps to it (or to beside it), of those not given up on: (steps, where it is).
/// (`bounty`: the monster a quest asks for is hunted however tough.)
fn prey(w: &World, dist: &Distances, inert: &HashSet<Pos>, tough: i64, bounty: Option<&str>) -> Option<(i64, Pos)> {
    w.here.monsters.iter().filter(|m| m.health > 0 && (m.health <= tough || bounty.is_some_and(|b| m.name.contains(b))) && !inert.contains(&(m.x, m.y))).filter_map(|m| dist.next_to((m.x, m.y)).or(dist.to((m.x, m.y))).map(|d| (d, (m.x, m.y)))).min()
}

/// A boulder's tile that can be stood beside, the nearest.
fn next_clump(grid: &crate::world::Grid, dist: &Distances, skip: &HashSet<Pos>) -> Option<Pos> {
    let tiles = (0..grid.h).flat_map(|y| (0..grid.w).map(move |x| (x, y)));
    tiles.filter(|p| grid.at(p.0, p.1) == crate::world::Tile::Clump && !skip.contains(p)).filter_map(|p| dist.next_to(p).map(|d| (d, p))).min().map(|(_, p)| p)
}

/// What bars the way when no stone can be got to: the nearest weed, barrel or crate beside where the farmer can walk
/// (the pickaxe breaks all three). A floor's way in is often one tile wide, and one of these in it shut the whole floor.
fn next_obstacle<'a>(w: &'a World, dist: &Distances, skip: &HashSet<Pos>) -> Option<&'a Thing> {
    let in_the_way = w.here.objects.iter().filter(|o| matches!(o.kind.as_str(), "weed" | "container") && !skip.contains(&(o.x, o.y)));
    in_the_way.filter_map(|o| dist.next_to((o.x, o.y)).map(|d| (d, o))).min_by_key(|(d, _)| *d).map(|(_, o)| o)
}

/// The stone to break next: ore first if wanted, then the nearest.
fn next_stone<'a>(w: &'a World, dist: &Distances, want_ore: bool, skip: &HashSet<Pos>) -> Option<&'a Thing> {
    let stones = w.here.objects.iter().filter(|o| o.kind == "stone" && !skip.contains(&(o.x, o.y)));
    let mut best: Option<(i64, &Thing)> = None;
    for s in stones {
        let Some(d) = dist.next_to((s.x, s.y)) else { continue };
        let cost = d - if want_ore && node(s).is_some() { 12 } else { 0 };
        if best.is_none_or(|(c, _)| cost < c) {
            best = Some((cost, s));
        }
    }
    best.map(|(_, s)| s)
}

impl Task for Mining {
    fn stands_by(&self) -> bool {
        true
    }

    fn name(&self) -> String {
        if self.skull {
            return format!("dive in the Skull Cavern to floor {}", self.target - 120);
        }
        format!("mine down to floor {}", self.target)
    }

    fn achieved(&self) -> Option<i64> {
        // (a trip turned back at once by a floor it could do nothing on got nothing done: not begun again at once)
        if self.dead_end && self.floors <= 2 {
            return Some(0);
        }
        Some(self.floors + self.kills)
    }

    fn step(&mut self, ctx: &mut Ctx) -> Step {
        let w = ctx.world;
        let level = w.here.mine_level;
        // the hours of the trip start in the Mines: the walk there (across the valley, round a sleeping pet) is given back
        let now = crate::world::minutes_of(w.clock.time);
        let began = *self.began.get_or_insert(now);
        if level > 0 && !self.extended {
            self.extended = true;
            let back = (now - began).max(0);
            self.until = crate::world::time_of((crate::world::minutes_of(self.until) + back).min(crate::world::minutes_of(TRIP_LATEST)));
        }
        // fighting comes before waiting out a swing: monsters do not wait
        if level > 0 {
            let grid = ctx.here().ok();
            if let Some(step) = self.fight(w, grid.as_deref()) {
                return step;
            }
        }
        if let Some(wait) = busy(w) {
            return wait;
        }
        let health = w.player.health as f64 / w.player.max_health.max(1) as f64;
        let crowded = w.here.monsters.iter().any(|m| m.health > 0 && !self.inert.contains(&(m.x, m.y)) && distance(w.player.pos(), (m.x, m.y)) <= MEAL_ROOM);
        // hurt or worn out with nothing to eat between two floors the elevator knows: a trip that ends there keeps none
        // of its floors, so staircases, when carried, take the farmer down to the next one before the way out
        // (only when they reach it: three staircases from the first floor of five end on the fourth, with nothing kept)
        let stairs: i64 = w.items().filter(|i| i.id == STAIRCASE).map(|i| i.stack).sum();
        let to_lift = (5 - level % 5) % 5;
        let energy = w.player.energy();
        // (one floor short of reaching it, the last of the farmer's strength goes on this floor's ladder)
        let tired = energy < if stairs > 0 && stairs + 1 == to_lift && health >= HURT { EXHAUSTED } else { TIRED };
        // (tired at all means the bot's own snack rule, which eats sooner, found nothing it may eat)
        let spent = health < HURT && w.food().is_none() || tired;
        // (out of time counts too: two floors short of the elevator's with three staircases in hand, a trip once
        // climbed out "out of time")
        let late = w.clock.time >= self.until && w.clock.time < FLEE_LATEST;
        // (decided once, for the floor it is to end on: asked again after the first staircase was set down, "two
        // floors to go, one staircase left" called it off, and the trip climbed out a floor short)
        // (and only for a floor the elevator does not know yet: on a trip for copper a staircase, ninety-nine stones
        // of it, was spent to "keep" floor 25 with the elevator long since at 75)
        let banks = level + to_lift > w.player.deepest_mine / 5 * 5;
        if self.flee_to.is_none() && (spent || late) && level > 0 && !self.skull && to_lift > 0 && stairs >= to_lift && banks {
            self.flee_to = Some(level + to_lift);
        }
        // (the last staircase gone astray, or the floor reached: the usual rules again)
        let waiting = self.stair_set.is_some_and(|(floor, _, at, _)| floor == level && crate::base::clock() - at < STAIR_SECONDS);
        if self.flee_to.is_some_and(|goal| level >= goal || level == 0 || (stairs == 0 && !waiting)) {
            if self.flee_to.is_some_and(|goal| level >= goal) {
                self.turn_back("spent: out by a floor the elevator knows", w);
            }
            self.flee_to = None;
        }
        self.fleeing = self.flee_to.is_some();
        if health < HURT && !(crowded && health >= HURT / 2.0) {
            match w.food() {
                Some(food) => return Step::act("eat", json!({"slot": food.slot})),
                None if self.fleeing => {}
                None => self.turn_back("hurt, with nothing to eat", w),
            }
        }
        // (worn out between two floors the elevator knows, with a sword that bites: a blade costs no strength, and a
        // monster slain leaves a ladder one time in seven. The trip goes on by the sword alone while the floor has
        // anything to hunt, and takes what ladders show: three trips running were given up on floors 76 to 79, a
        // few kills short of the elevator's floor 80, and each next one began again at 75)
        let hunts = if level == self.floor { self.hunts } else { 0 };
        // (minutes by the sword alone on this floor so far)
        let sword_minutes = self.by_sword.filter(|(floor, _)| *floor == level).map(|(_, since)| now - since);
        let by_sword = tired
            && !self.skull
            && self.phase != Phase::Leave
            && level % 5 != 0
            && banks
            && health >= HURT
            && w.weapon().is_some_and(|sword| sword.damage >= KEEN)
            && hunts < HUNT_WALKS
            && sword_minutes.is_none_or(|m| m < SWORD_ONLY)
            && (!w.here.ladders.is_empty() || w.here.monsters.iter().any(|m| m.health > 0));
        if by_sword && sword_minutes.is_none() {
            crate::log_info!(crate::logging::Logger::new("sdvbot.mine"), "too tired for stones on floor {level}: on by the sword alone ({} monsters about)", w.here.monsters.iter().filter(|m| m.health > 0).count());
            self.by_sword = Some((level, now));
        }
        // (a full backpack is no reason to turn back: what stacks is still picked up, and the way down is the point)
        if w.clock.time >= self.until && !self.fleeing {
            self.turn_back("out of time", w);
        } else if tired && !self.fleeing && !by_sword {
            self.turn_back("too tired", w);
        }
        if level != self.floor {
            // how the floor left went, for the log: where a hunt's hours go
            let now = crate::world::minutes_of(w.clock.time);
            if self.floor > 0 {
                crate::log_info!(crate::logging::Logger::new("sdvbot.mine"), "floor {}: {} min, {} stones, {} blows, {} lost walks, {} waits; on to {level}", self.floor, now - self.since, self.struck_stones, self.kills, self.lost_walks, self.waits);
            }
            self.since = now;
            self.struck_stones = 0;
            self.lost_walks = 0;
            self.waits = 0;
            self.hunts = 0;
            self.breaking = ((0, 0), 0);
            self.no_stairs.clear();
            self.bare_since = None;
            self.made_room = 0;
            // (a way down found after all, on the way out of a floor given up as a dead end: the trip goes on)
            if self.dead_end && level > 0 && self.phase == Phase::Leave {
                self.dead_end = false;
                self.phase = Phase::Down;
            }
            self.floor = level;
            self.skip.clear();
            self.inert.clear();
            self.goto = None;
            if level > 0 {
                self.floors += 1;
            }
        }
        // outside the Mines
        if level == 0 {
            if self.phase == Phase::Leave {
                return Step::Done;
            }
            // the Skull Cavern: its door (the key unlocked it) leads to its first floor
            if self.skull {
                let (cave, door) = crate::tasks::quest::SKULL_DOOR;
                if w.player.location != cave {
                    return self.walk(ctx, GoTo::location(cave));
                }
                if distance(w.player.pos(), door) <= 1 {
                    return interact(door, w.items().find(|i| i.tool.is_some()).map(|i| i.slot));
                }
                return self.walk(ctx, GoTo::next_to(cave, door));
            }
            if w.player.location != "Mine" {
                return self.walk(ctx, GoTo::location("Mine"));
            }
            let grid = match ctx.here() {
                Ok(g) => g,
                Err(e) => return Step::Fail(e.0),
            };
            let floor = elevator_floor(w.player.deepest_mine, self.lift_to.unwrap_or(self.target));
            if floor >= 5 {
                if let Some(lift) = grid.spot("elevator") {
                    if distance(w.player.pos(), lift) <= 1 {
                        return Step::act("elevator", json!({ "level": floor }));
                    }
                    return self.walk(ctx, GoTo::next_to("Mine", lift));
                }
            }
            let Some(ladder) = grid.spot("ladder").or_else(|| w.here.ladders.first().copied()) else {
                // the entrance's ladder goes to floor 1; the bridge takes that request as using it
                return Step::act("elevator", json!({ "level": 1 }));
            };
            if distance(w.player.pos(), ladder) <= 1 {
                return interact(ladder, None);
            }
            return self.walk(ctx, GoTo::next_to("Mine", ladder));
        }
        let here = w.player.location.clone();
        // a reward chest on floors 10, 20 ... (and the stardrop on 100): opened before anything else, the ladder and the
        // way out included
        if let Some(chest) = w.here.objects.iter().find(|o| o.kind == "chest" && !self.skip.contains(&(o.x, o.y))) {
            let at = (chest.x, chest.y);
            // room for what it holds (boots, a blade: a full pack left the slingshot of floor 40 behind): the cheapest
            // thing carried makes way
            if w.free_slots() == 0 && self.made_room < 2 {
                self.made_room += 1;
                if let Some(cheap) = w.items().filter(|i| i.kind == crate::world::ItemKind::Object && i.tool.is_none() && i.price > 0).min_by_key(|i| i.price * i.stack) {
                    crate::log_info!(crate::logging::Logger::new("sdvbot.mine"), "a reward chest and a full pack: the {} x{} makes way", cheap.name, cheap.stack);
                    return Step::act("trash", json!({"slots": [cheap.slot]}));
                }
            }
            if distance(w.player.pos(), at) <= 1 {
                self.skip.insert(at);
                self.chest_opened = crate::base::clock();
                crate::log_info!(crate::logging::Logger::new("sdvbot.mine"), "opening the reward chest of floor {level} at {at:?}");
                return interact(at, None);
            }
            return self.walk(ctx, GoTo::next_to(&here, at));
        }
        // what the chest gives comes a moment after the click (a stardrop is eaten there and then): the farmer stands
        // still for it. Walked on to the ladder meanwhile, the stardrop of floor 100 was never finished, three times
        if crate::base::clock() - self.chest_opened < CHEST_SECONDS {
            return Step::Wait(0.3);
        }
        // quartz, crystals and mushrooms lying on the floor are picked up in passing
        if w.free_slots() > 0 {
            if let Some(find) = w.here.objects.iter().find(|o| o.kind == "forage" && !self.skip.contains(&(o.x, o.y)) && distance(w.player.pos(), (o.x, o.y)) <= if o.id.ends_with(")107") { 99 } else { FIND_REACH }) {
                let at = (find.x, find.y);
                if distance(w.player.pos(), at) <= 1 {
                    self.skip.insert(at);
                    return interact(at, None);
                }
                return self.walk(ctx, GoTo::next_to(&here, at));
            }
        }
        let at_goal = level >= self.target && level % 5 == 0;
        // (the goal reached ends the trip: back at the entrance it is over, not begun again by the elevator)
        if at_goal {
            self.turn_back(&format!("reached floor {level}"), w);
        }
        let leaving = self.phase == Phase::Leave;
        // leaving from a floor the elevator does not remember: one more ladder if it is in sight and it is safe
        let one_more = leaving
            && !at_goal
            && level % 5 != 0
            && health > HURT
            && w.player.energy() > TIRED / 2.0
            && w.clock.time < self.until + 100
            // (one that can be walked to: with the only ladder given up as out of reach, "one more" stood still on
            // floor 82 for five hours of the game, until an hour past the trip's end)
            && w.here.ladders.iter().any(|p| !self.skip.contains(p));
        if leaving && !one_more {
            let grid = match ctx.here() {
                Ok(g) => g,
                Err(e) => return Step::Fail(e.0),
            };
            let Some(up) = grid.spot("ladder_up") else { return Step::act("leave_mine", json!({})) };
            if distance(w.player.pos(), up) <= 1 {
                return interact(up, None);
            }
            return self.walk(ctx, GoTo::next_to(&here, up));
        }
        // ore in sight comes before the ladder (the next floor's has to be found first): the nodes near by when ore is
        // wanted at all, and wherever on the floor they lie those of the ore a quest asks for
        let asked = ctx.progress.quests.open().find(|q| q.ask == crate::data::quests::Ask::Gather && !q.ready() && q.item.as_deref().is_some_and(|i| i == STONE || NODES.iter().any(|(_, gives)| *gives == i))).and_then(|q| q.item.clone());
        if self.gathering && asked.is_none() {
            self.gathering = false;
            self.turn_back("the ore the quest asked for is gathered", w);
            return Step::Wait(0.0);
        }
        self.gathering = asked.is_some();
        if (self.want_ore || asked.is_some()) && !leaving && !self.fleeing && !tired && health >= HURT {
            if let Some(pick) = w.tool(Tool::Pickaxe) {
                let grid = match ctx.here() {
                    Ok(g) => g,
                    Err(e) => return Step::Fail(e.0),
                };
                let dist = Distances::new(&grid, w.player.pos(), &Avoid::none());
                // (asked for stone itself: the rocks of this floor before its ladder)
                let rock = if asked.as_deref() == Some(STONE) { next_stone(w, &dist, false, &self.skip) } else { None };
                if let Some(stone) = rock.or_else(|| next_node(w, &dist, &self.skip, asked.as_deref())) {
                    let at = (stone.x, stone.y);
                    if distance(w.player.pos(), at) == 1 {
                        return self.strike(ctx, pick.slot, at);
                    }
                    return self.walk(ctx, GoTo::next_to(&here, at));
                }
            }
        }
        // the Guild's lists before any way down: a mummy or a pepper rex that can be walked up to, wherever on the
        // floor (dived past by ladder and staircase, five mummies were slain in two seasons of dives)
        if self.skull && !leaving && !self.fleeing && health >= HURT && self.hunts < HUNT_WALKS && w.weapon().is_some() {
            let open = |key: &str| ctx.progress.monsters.iter().any(|m| m.key == key && m.left() > 0);
            let listed = |m: &crate::world::Being| (m.name.contains("Mummy") && open("Mummies") && BOMBS.iter().any(|b| w.count(b) > 0)) || (m.name.contains("Pepper Rex") && open("Dinos"));
            if w.here.monsters.iter().any(|m| m.downed && listed(m) && distance(w.player.pos(), (m.x, m.y)) <= BOMB_NEAR + 4) {
                return Step::Wait(0.2);
            }
            let near = ctx.here().ok().and_then(|g| {
                let dist = Distances::new(&g, w.player.pos(), &Avoid::none());
                w.here.monsters.iter().filter(|m| m.health > 0 && listed(m) && !self.inert.contains(&(m.x, m.y))).filter_map(|m| dist.next_to((m.x, m.y)).map(|d| (d, (m.x, m.y)))).min()
            });
            if let Some((_, at)) = near {
                self.hunts += i64::from(self.goto.is_none());
                return self.walk(ctx, GoTo::next_to(&here, at));
            }
        }
        // a ladder (or, when healthy, a shaft) down
        let ladder = w.here.ladders.iter().copied().filter(|p| !self.skip.contains(p)).min_by_key(|p| distance(w.player.pos(), *p));
        if let Some(ladder) = ladder {
            if distance(w.player.pos(), ladder) <= 1 {
                return interact(ladder, None);
            }
            return self.walk(ctx, GoTo::next_to(&here, ladder));
        }
        if self.fleeing {
            if let Some(step) = self.staircase(w) {
                return step;
            }
        }
        let grid = match ctx.here() {
            Ok(g) => g,
            Err(e) => return Step::Fail(e.0),
        };
        // (a mummy struck down lies where it fell, and is a wall while it lies: walks keep off its tile. Walked
        // into, one in a corridor jammed every walk for as long as it lay)
        for m in w.here.monsters.iter().filter(|m| m.downed) {
            ctx.maps.avoid_tile(&here, (m.x, m.y));
        }
        let dist = Distances::new(&grid, w.player.pos(), &Avoid::none());
        let Some(pick) = w.tool(Tool::Pickaxe) else { return Step::Fail("no pickaxe".to_string()) };
        // the Skull Cavern by the bomb, while there are bombs and stones enough for one
        if self.skull && !leaving && !self.fleeing && health >= HURT {
            if let Some(step) = self.blast(ctx, w, &grid, &dist) {
                return step;
            }
        }
        // the Skull Cavern's floors are wide and its ladders scarce: a staircase carried goes down at once
        // (on its upper floors without a look round: they hold little, and the way down is what they are for)
        let rush = level < RUSH_FLOOR && w.items().filter(|i| i.id == STAIRCASE).map(|i| i.stack).sum::<i64>() > RUSH_KEPT;
        if self.skull && (rush || self.floor_minutes(w) >= STAIRCASE_AFTER) {
            if let Some(step) = self.staircase(w) {
                return step;
            }
        }
        // with a sword that bites, the monsters near by come before the stones
        let keen = w.weapon().is_some_and(|sword| sword.damage >= KEEN) && health >= HURT && self.hunts < HUNT_WALKS;
        // (a blade costs no strength, a pickaxe two points a blow: with little strength left the monsters are gone
        // after wherever on the floor they are, and stones are broken only when none is left to hunt)
        let reach = if energy < HUNT_FAR_BELOW { HUNT_REACH * 5 } else { HUNT_REACH };
        // (only what falls to a few blows: a sludge of two hundred points stands on the farmer through eight swings
        // of the Claymore and takes fifty points of health for its one chance in seven of a ladder. Those are fought
        // when they come, not walked up to)
        let tough = w.weapon().map_or(0, |sword| sword.damage * HUNT_SWINGS);
        let bounty = ctx.progress.quests.open().find(|q| q.ask == crate::data::quests::Ask::Slay && !q.ready() && !q.monster.is_empty()).map(|q| q.monster.clone());
        // (a bounty's monsters wherever on the floor they are)
        let reach = if bounty.as_deref().is_some_and(|b| w.here.monsters.iter().any(|m| m.health > 0 && m.name.contains(b))) { HUNT_REACH * 5 } else { reach };
        if let Some((_, at)) = prey(w, &dist, &self.inert, tough, bounty.as_deref()).filter(|(d, _)| keen && *d <= reach) {
            if self.goto.is_none() {
                self.hunts += 1;
            }
            return self.walk(ctx, GoTo::next_to(&here, at));
        }
        if let Some(stone) = next_stone(w, &dist, self.want_ore, &self.skip).filter(|_| !tired) {
            let at = (stone.x, stone.y);
            if distance(w.player.pos(), at) == 1 {
                return self.strike(ctx, pick.slot, at);
            }
            return self.walk(ctx, GoTo::next_to(&here, at));
        }
        // no stone within reach: weeds, barrels and crates may be what shuts the rest of the floor off
        if let Some(thing) = next_obstacle(w, &dist, &self.skip).filter(|_| !tired) {
            let at = (thing.x, thing.y);
            if distance(w.player.pos(), at) == 1 {
                return self.strike(ctx, pick.slot, at);
            }
            return self.walk(ctx, GoTo::next_to(&here, at));
        }
        // nor those: a boulder (four tiles of rock, no object) may be what walls the rest of the floor off
        if let Some(at) = next_clump(&grid, &dist, &self.skip).filter(|_| !tired) {
            if distance(w.player.pos(), at) == 1 {
                return self.strike(ctx, pick.slot, at);
            }
            return self.walk(ctx, GoTo::next_to(&here, at));
        }
        // nothing to break at all, and monsters about: a floor that opens once they are slain. After the nearest that
        // can be walked up to (it is fought when it comes within reach)
        if w.weapon().is_some() && self.hunts < HUNT_WALKS && health >= HURT {
            if let Some((_, at)) = prey(w, &dist, &self.inert, i64::MAX, None) {
                if self.goto.is_none() {
                    self.hunts += 1;
                }
                return self.walk(ctx, GoTo::next_to(&here, at));
            }
        }
        // monsters left that cannot be walked up to (they fly, or sit in the dirt): they come, given a while
        let lurking = w.here.monsters.iter().any(|m| m.health > 0);
        // (by the sword alone, a shorter while: what is left may be walled in behind stones there is no strength for)
        let patience = if by_sword { sword_minutes.unwrap_or(0) < SWORD_WAIT } else { self.floor_minutes(w) < INFESTED_WAIT };
        if !self.skull && lurking && self.phase != Phase::Leave && patience && health >= HURT {
            // (monsters are given up by the tile they stood on, and slimes hop: on a floor of them the tiles given up
            // soon covered it, and five slimes were "out of reach" on open ground. They are looked at afresh)
            self.inert.clear();
            self.awaited = None;
            return Step::Wait(0.5);
        }
        // nothing left at all: the ladder of a floor cleared of its monsters shows a moment after the last one falls
        // (a staircase was set down in that moment, and the floor given up as a dead end)
        let now = crate::base::clock();
        if now - *self.bare_since.get_or_insert(now) < STAIR_SECONDS && self.phase != Phase::Leave {
            return Step::Wait(0.2);
        }
        // nothing left to break and no ladder: a staircase if one is carried, a shaft if there is one, else leave
        if let Some(step) = self.staircase(w) {
            return step;
        }
        if let Some(shaft) = w.here.shafts.first().copied().filter(|_| health > 0.6) {
            if distance(w.player.pos(), shaft) <= 1 {
                return interact(shaft, None);
            }
            return self.walk(ctx, GoTo::next_to(&here, shaft));
        }
        // (by the sword alone, and nothing left to hunt: that is being tired, not a dead end)
        if tired && self.phase != Phase::Leave {
            self.turn_back("too tired", w);
            return Step::Wait(0.0);
        }
        if self.phase != Phase::Leave {
            let kinds: Vec<String> = w.here.objects.iter().filter(|o| distance(w.player.pos(), (o.x, o.y)) <= 2).map(|o| format!("{} {:?}", o.kind, (o.x, o.y))).collect();
            let monsters: Vec<String> = w.here.monsters.iter().map(|m| format!("{} {:?} {}hp", m.name, (m.x, m.y), m.health)).collect();
            crate::log_info!(crate::logging::Logger::new("sdvbot.mine"), "floor {level} is a dead end from {:?}: {} objects ({} stones), monsters {monsters:?}, {} tiles in reach, ladders {:?}, {} tiles given up, beside the farmer {kinds:?}", w.player.pos(), w.here.objects.len(), w.here.objects.iter().filter(|o| o.kind == "stone").count(), dist.reachable().count(), w.here.ladders, self.skip.len());
            self.dead_end = true;
        }
        self.turn_back("nothing to break and no way down", w);
        Step::Wait(0.0)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::world::Grid;
    use serde_json::json;

    #[test]
    fn the_elevator_stops_every_fifth_floor() {
        assert_eq!(elevator_floor(0, 40), 0);
        assert_eq!(elevator_floor(23, 40), 20);
        assert_eq!(elevator_floor(80, 40), 40);
        assert_eq!(elevator_floor(80, 43), 40);
    }

    #[test]
    fn a_crab_in_its_shell_is_cracked_or_left() {
        let w = World::parse(&json!({"player": {"x": 5, "y": 5, "can_move": true}, "here": {"mine_level": 6, "monsters": [{"name": "Rock Crab", "x": 5, "y": 4, "health": 30}]},
            "inventory": [{"slot": 0, "id": "(W)0", "name": "Rusty Sword", "type": "weapon", "tool": "MeleeWeapon"}, {"slot": 1, "id": "(T)Pickaxe", "type": "tool", "tool": "Pickaxe"}]}));
        let mut task = Mining::new(2200, 10, false);
        let slots: Vec<Option<i64>> = (0..11).map(|_| task.fight(&w, None).map(|s| match s {
            Step::Act(a) => a.params["slot"].as_i64().unwrap(),
            _ => -1,
        })).collect();
        // (a shell takes five blows of the pickaxe: four left every crab one blow short of cracked)
        assert_eq!(slots, vec![Some(0), Some(0), Some(0), Some(0), Some(1), Some(1), Some(1), Some(1), Some(1), Some(1), None]);
        assert!(task.fight(&w, None).is_none(), "left alone from then on");
    }

    #[test]
    fn a_mummy_struck_down_is_bombed_not_struck() {
        let state = |bombs: i64| {
            let mut inventory = vec![json!({"slot": 0, "id": "(W)0", "name": "Rusty Sword", "type": "weapon", "tool": "MeleeWeapon"})];
            if bombs > 0 {
                inventory.push(json!({"slot": 3, "id": "(O)286", "name": "Cherry Bomb", "type": "object", "stack": bombs}));
            }
            World::parse(&json!({"tick": 5000, "player": {"x": 5, "y": 5, "can_move": true}, "inventory": inventory, "here": {"mine_level": 125, "monsters": [
                {"name": "Mummy", "x": 6, "y": 5, "health": 260, "downed": true},
                {"name": "Armored Bug", "x": 4, "y": 5, "health": 1, "immune": true}
            ]}}))
        };
        let grid = Grid::from_rows("UndergroundMine125", &[".........."; 10]);
        // no blade touches either: with no bomb carried they are left alone
        let w = state(0);
        assert!(w.here.monsters.iter().all(|m| m.health == 0) && w.here.monsters[0].downed && !w.here.monsters[1].downed);
        assert!(Mining::new(2200, 150, false).fight(&w, Some(&grid)).is_none());
        // with one, it is set down beside the farmer (not on the pile, nor on the bug), once for a fuse's time
        let w = state(2);
        let mut task = Mining::new(2200, 150, false);
        match task.fight(&w, Some(&grid)) {
            Some(Step::Act(a)) => {
                assert_eq!((a.name.as_str(), a.params["slot"].as_i64()), ("place", Some(3)));
                let at = (a.params["x"].as_i64().unwrap(), a.params["y"].as_i64().unwrap());
                assert!(at == (5, 4) || at == (5, 6), "{at:?}");
            }
            _ => panic!("no bomb set down"),
        }
        assert!(task.fight(&w, Some(&grid)).is_none(), "one fuse at a time");
        let mut later = w.clone();
        later.tick += FUSE_TICKS;
        assert!(task.fight(&later, Some(&grid)).is_some(), "still lying there after the blast's time: another");
    }

    #[test]
    fn a_weed_or_a_barrel_in_the_way_in_is_broken() {
        // the way in is one tile wide and a weed grows in it: no stone can be got to, the weed can
        let w = World::parse(&json!({"player": {"x": 2, "y": 1}, "here": {"objects": [
            {"x": 2, "y": 2, "name": "Weeds", "kind": "weed"},
            {"x": 4, "y": 4, "name": "Barrel", "kind": "container"},
            {"x": 2, "y": 4, "name": "Stone", "kind": "stone"}
        ]}}));
        let g = Grid::from_rows("UndergroundMine11", &["#####", "##.##", "##W##", "#...#", "#.S.O", "#####"]);
        let d = Distances::new(&g, (2, 1), &Avoid::none());
        assert!(next_stone(&w, &d, false, &HashSet::new()).is_none());
        assert_eq!(next_obstacle(&w, &d, &HashSet::new()).map(|o| (o.x, o.y)), Some((2, 2)));
        assert!(next_obstacle(&w, &d, &HashSet::from([(2, 2)])).is_none(), "the barrel is out of reach until the weed is cut");
    }

    #[test]
    fn a_node_near_by_is_worth_leaving_the_way_for() {
        // every node is named "Stone": only the id tells an iron node from a rock
        let w = World::parse(&json!({"here": {"objects": [
            {"x": 3, "y": 1, "id": "(O)48", "name": "Stone", "kind": "stone"},
            {"x": 6, "y": 1, "id": "(O)290", "name": "Stone", "kind": "stone"},
            {"x": 28, "y": 1, "id": "(O)751", "name": "Stone", "kind": "stone"}
        ]}}));
        let g = Grid::from_rows("UndergroundMine45", &["##############################", "#............................#", "##############################"]);
        let d = Distances::new(&g, (1, 1), &Avoid::none());
        assert_eq!(next_node(&w, &d, &HashSet::new(), None).map(|o| o.x), Some(6), "the iron node, not the rock before it");
        assert_eq!(next_node(&w, &d, &HashSet::from([(6, 1)]), None).map(|o| o.x), None, "copper at the far end is too far for its own sake");
        assert_eq!(next_node(&w, &d, &HashSet::from([(6, 1)]), Some("378")).map(|o| o.x), Some(28), "but not when a quest asks for copper");
    }

    #[test]
    fn ore_before_stone_when_wanted() {
        let w = World::parse(&json!({"here": {"objects": [
            {"x": 3, "y": 1, "id": "(O)32", "name": "Stone", "kind": "stone"},
            {"x": 6, "y": 1, "id": "(O)751", "name": "Stone", "kind": "stone"}
        ]}}));
        let g = Grid::from_rows("UndergroundMine1", &["#########", "#..O..O.#", "#.......#", "#########"]);
        let d = Distances::new(&g, (1, 2), &Avoid::none());
        assert_eq!(next_stone(&w, &d, false, &HashSet::new()).unwrap().x, 3);
        assert_eq!(next_stone(&w, &d, true, &HashSet::new()).unwrap().x, 6);
        assert_eq!(next_stone(&w, &d, true, &HashSet::from([(6, 1)])).unwrap().x, 3);
    }
}
