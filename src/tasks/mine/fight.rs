//! The Mines' fights: the blow for the nearest monster, a step off its tile, a swing begun as it comes.

use serde_json::json;

use super::*;

/// Real seconds between two steps off a monster's tile, and swings begun at a monster still two tiles off.
const STEP_OFF_EVERY: f64 = 0.8;
/// Swings begun at a monster still two tiles off.
const PRE_SWINGS: i64 = 2;

/// A tile beside the farmer to step onto, off a monster's: open ground, the farthest from every monster.
fn step_off(w: &World, grid: &crate::world::Grid) -> Option<Pos> {
    let (x, y) = w.player.pos();
    let room = |p: &Pos| w.here.monsters.iter().filter(|m| m.health > 0).map(|m| distance(*p, (m.x, m.y))).min().unwrap_or(9);
    let stone = |p: &Pos| w.here.objects.iter().any(|o| (o.x, o.y) == *p);
    [(x + 1, y), (x - 1, y), (x, y + 1), (x, y - 1)].into_iter().filter(|p| grid.passable(p.0, p.1) && !stone(p)).max_by_key(|p| (room(p), -(p.0 + p.1)))
}

impl Mining {
    /// The blow (or the turn towards it) for the nearest monster within reach.
    pub(super) fn fight(&mut self, w: &World, grid: Option<&crate::world::Grid>) -> Option<Step> {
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
