//! The Mines' fights: the blow for the nearest monster, a step off its tile, a swing begun as it comes; and the bombs,
//! set by a mummy struck down or among a floor's stones.

use serde_json::json;

use super::*;

/// Updates after a bomb is set by which it has left the pack, if the game took it.
const REFUSED_TICKS: i64 = 20;

/// The bombs carried, of every kind.
fn carried(w: &World) -> i64 {
    BOMBS.iter().map(|id| w.count(id)).sum()
}

/// Real seconds between two steps off a monster's tile, and swings begun at a monster still two tiles off.
const STEP_OFF_EVERY: f64 = 0.8;
/// Swings begun at a monster still two tiles off.
const PRE_SWINGS: i64 = 2;
/// Fruitless swings on one floor after which only a monster right beside the farmer is fought there.
const FRUITLESS: i64 = 12;

/// A tile beside the farmer to step onto, off a monster's: open ground, the farthest from every monster.
fn step_off(w: &World, grid: &crate::world::Grid) -> Option<Pos> {
    let (x, y) = w.player.pos();
    let room = |p: &Pos| w.here.monsters.iter().filter(|m| m.health > 0).map(|m| distance(*p, (m.x, m.y))).min().unwrap_or(9);
    let stone = |p: &Pos| w.here.objects.iter().any(|o| (o.x, o.y) == *p);
    [(x + 1, y), (x - 1, y), (x, y + 1), (x, y - 1)].into_iter().filter(|p| grid.passable(p.0, p.1) && !stone(p)).max_by_key(|p| (room(p), -(p.0 + p.1)))
}

impl Mining {
    /// A bomb the game would not take ("cannot place that": the bombs carried are as many as before) has its tile
    /// left alone on this floor, and the fuse that never burned is not waited out. (Set at the same tile again and
    /// again, each refusal waited a whole fuse: twenty game minutes on one tile.)
    pub(super) fn bomb_refused(&mut self, w: &World) {
        let Some((before, at, tick)) = self.bomb_set else { return };
        if (w.tick - tick).abs() < REFUSED_TICKS {
            return;
        }
        self.bomb_set = None;
        if carried(w) >= before {
            self.no_bombs.insert(at);
            if self.blasting.is_some_and(|(b, _, _)| b == at) {
                self.blasting = None;
            }
            self.bombed = None;
        }
    }

    /// A bomb among the cavern's stones. A floor of the Skull Cavern is wide, the pickaxe takes a stone at a time
    /// and a ladder shows under one in forty: at twenty minutes a floor, twenty floors a dive never reached where
    /// the iridium lies. A bomb breaks every stone within five tiles at once, and what they held lies where they
    /// stood. It is set where it breaks the most, the farmer stands off until it has gone, and the floor is looked
    /// at again.
    pub(super) fn blast(&mut self, ctx: &mut Ctx, w: &World, grid: &crate::world::Grid, dist: &Distances) -> Option<Step> {
        let (here, me) = (w.player.location.clone(), w.player.pos());
        let apart = |a: Pos, b: Pos| (a.0 - b.0).abs().max((a.1 - b.1).abs());
        self.bomb_refused(w);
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
        let to = [(me.0 + 1, me.1), (me.0 - 1, me.1), (me.0, me.1 + 1), (me.0, me.1 - 1)].into_iter().find(|p| grid.passable(p.0, p.1) && !taken(p) && !self.no_bombs.contains(p))?;
        self.blasting = Some((to, w.tick, radius));
        self.bomb_set = Some((carried(w), to, w.tick));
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
        self.bomb_refused(w);
        if self.bombed.is_some_and(|(at, tick)| distance(at, pile) <= 1 && (w.tick - tick).abs() < FUSE_TICKS) {
            return None;
        }
        if w.player.using_tool || !w.player.can_move {
            return Some(Step::Wait(0.05));
        }
        let grid = grid?;
        let taken = |p: &Pos| w.here.objects.iter().any(|o| (o.x, o.y) == *p) || w.here.monsters.iter().any(|m| (m.x, m.y) == *p);
        let to = [(me.0 + 1, me.1), (me.0 - 1, me.1), (me.0, me.1 + 1), (me.0, me.1 - 1)]
            .into_iter()
            .filter(|p| grid.passable(p.0, p.1) && !taken(p) && !self.no_bombs.contains(p))
            .min_by_key(|p| distance(*p, pile))?;
        self.bombed = Some((pile, w.tick));
        self.bomb_set = Some((carried(w), to, w.tick));
        crate::log_info!(crate::logging::Logger::new("sdvbot.mine"), "a {} set down at {to:?} by the mummy lying at {pile:?} on floor {}", item.name, w.here.mine_level);
        Some(crate::tasks::place(item.slot, to))
    }

    /// Where to step for a staircase when none of the tiles beside the farmer will take one: the nearest open floor
    /// two to six steps off, while a staircase is carried and a dozen tiles have not yet refused one on this floor.
    pub(super) fn stair_spot(&self, w: &World, grid: &crate::world::Grid) -> Option<Pos> {
        if !w.items().any(|i| i.id == STAIRCASE) || self.no_stairs.len() >= 12 {
            return None;
        }
        let me = w.player.pos();
        let open = |p: Pos| grid.passable(p.0, p.1) && w.here.object_at(p.0, p.1).is_none() && !w.here.ladders.contains(&p) && !w.here.shafts.contains(&p);
        (-6..=6_i64)
            .flat_map(|dx| (-6..=6_i64).map(move |dy| (me.0 + dx, me.1 + dy)))
            .filter(|p| (2..=6).contains(&distance(me, *p)) && open(*p) && !self.no_stairs.contains(p))
            .min_by_key(|p| distance(me, *p))
    }

    /// What a board's order is after, chased wherever on the floor: the Wizard's prismatic slime (one green slime in
    /// eighty turns prismatic on a floor while his order is open: passed by beyond the hunt's reach, it was never
    /// slain), and the monsters whose leavings an order wants a hundred of (a cave fly leaves bug meat nine times in
    /// ten, a bug three in four, a grub three in five: left to the hunt's twelve steps, a day of floors 11 to 29 gave
    /// eleven pieces, and Willy's order ran out twice).
    pub(super) fn chase(&mut self, ctx: &mut Ctx, w: &World, here: &str, level: i64, leaving: bool, health: f64) -> Option<Step> {
        if leaving || health < HURT || w.weapon().is_none() {
            return None;
        }
        let orders = &ctx.progress.quests.orders;
        let prismatic = orders.iter().any(|o| o.objectives.iter().any(|ob| ob.kind == "SlayObjective" && !ob.complete && ob.target.contains("Prismatic")));
        let wanted: &[&str] = match orders.iter().flat_map(|o| o.objectives.iter()).find(|ob| ob.kind == "CollectObjective" && !ob.complete) {
            Some(ob) if ob.tags.iter().any(|t| t.contains("bug_meat")) => &["Fly", "Grub", "Bug"],
            Some(ob) if ob.tags.iter().any(|t| t.contains("bone")) => &["Skeleton"],
            _ => &[],
        };
        let prey = |m: &crate::world::Being| prismatic && m.name.contains("Prismatic") || !self.skull && !self.fleeing && wanted.iter().any(|n| m.name.contains(n));
        if !prismatic && (wanted.is_empty() || self.hunts >= HUNT_WALKS) {
            return None;
        }
        let near = ctx.here().ok().and_then(|g| {
            let dist = Distances::new(&g, w.player.pos(), &Avoid::none());
            w.here.monsters.iter().filter(|m| m.health > 0 && prey(m) && !self.inert.contains(&(m.x, m.y))).filter_map(|m| dist.next_to((m.x, m.y)).map(|d| (d, (m.x, m.y), m.name.clone()))).min()
        })?;
        let (_, at, name) = near;
        if name.contains("Prismatic") {
            crate::log_info!(crate::logging::Logger::new("sdvbot.mine"), "a prismatic slime on floor {level} at {at:?}: after it");
        }
        self.hunts += i64::from(self.goto.is_none());
        Some(self.walk(ctx, GoTo::next_to(here, at)))
    }

    /// The blow (or the turn towards it) for the nearest monster within reach.
    pub(super) fn fight(&mut self, w: &World, grid: Option<&crate::world::Grid>) -> Option<Step> {
        if let Some(step) = self.bomb(w, grid) {
            return Some(step);
        }
        let weapon = w.weapon()?;
        // (swings that took nothing off anything, so many on this floor: only what stands right beside the farmer is
        // fought from here on. A bat over a wall, struck at from below it and moving a tile at every blow, was "shrugged
        // off" afresh at each tile, and the farmer stood swinging at it until midnight, the trip long over)
        let spent = self.fruitless >= FRUITLESS;
        let reach = |m: &&crate::world::Being| !spent || distance(w.player.pos(), (m.x, m.y)) <= 1;
        let m = w.here.monsters.iter().filter(|m| m.health > 0 && !self.inert.contains(&(m.x, m.y))).filter(reach).min_by_key(|m| distance(w.player.pos(), (m.x, m.y)))?;
        let (at, d) = ((m.x, m.y), distance(w.player.pos(), (m.x, m.y)));
        // (the last swing's monster, by name and health: unchanged, that swing was fruitless)
        if let Some((name, health)) = self.last_swing.take() {
            if w.here.monsters.iter().any(|o| o.name == name && o.health == health) && !w.here.monsters.iter().any(|o| o.name == name && o.health < health) {
                self.fruitless += 1;
            }
        }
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
        if apart == 2 && free && self.goto.is_some() && !m.name.contains("Crab") && !spent {
            let swings = self.pre.filter(|(p, _)| *p == at).map_or(0, |(_, n)| n);
            if swings < PRE_SWINGS {
                self.pre = Some((at, swings + 1));
                self.last_swing = Some((m.name.clone(), m.health));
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
                self.last_swing = Some((m.name.clone(), m.health));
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
            return Some(crate::tasks::face_monster(w, at));
        }
        None
    }
}
