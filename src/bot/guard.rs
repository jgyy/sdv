//! Monsters outside the mines (the slimes of the Secret Woods): whatever the errand in hand, one that comes close is
//! fought off first. (In the mines the mining task fights for itself: it knows the floor.)

use super::*;
use crate::tasks::use_tool;

/// Tiles (cornerwise too) within which a monster is turned on.
const NEAR: i64 = 3;
/// Seconds a monster keeping its distance is stood and waited for, and for how long it is then left be.
const STAND: f64 = 3.0;
/// Real seconds a monster that kept its distance is left be, after it was waited for.
const TRUCE: f64 = 20.0;
/// Blows that take nothing off a monster before it is left be.
const SHRUGGED: i64 = 4;

/// Watches for monsters near the farmer and decides the blow or the turn towards one.
#[derive(Default)]
pub struct Guard {
    /// standing to meet a monster since then
    since: Option<f64>,
    /// until then only a monster upon the farmer is turned on
    truce: f64,
    /// the monster last struck: where, its health then, the blows that took nothing off it
    struck: Option<(Pos, i64, i64)>,
    /// monsters fought off today, for the log
    pub met: i64,
}

impl Guard {
    /// The blow for a monster close by, or the turn towards one coming (`now`: the bot's clock).
    pub fn step(&mut self, world: &World, now: f64) -> Option<Step> {
        let p = &world.player;
        // (nor in the island's volcano, which is climbed by a task that fights its monsters to the end: fended off
        // here, fifty-eight sprites came at the farmer in two climbs and six of them fell)
        if world.here.mine_level != 0 || p.location.starts_with("UndergroundMine") || p.location.starts_with("VolcanoDungeon") {
            return None;
        }
        let weapon = world.weapon()?;
        let apart = |m: &crate::world::Being| (m.x - p.x).abs().max((m.y - p.y).abs());
        let m = world.here.monsters.iter().filter(|m| m.health > 0).min_by_key(|m| apart(m))?;
        let (at, d) = ((m.x, m.y), apart(m));
        if d > NEAR || (d > 1 && now < self.truce) {
            self.since = None;
            return None;
        }
        // a line in the water is pulled in first: the farmer stood fishing in the Woods while the slimes took all but
        // two of a hundred and forty points of health
        match world.fishing.phase.as_str() {
            "" => {}
            "waiting" => return Some(Step::Act(Action::bare("fish_stop"))),
            "caught" => return Some(Step::Act(Action::bare("fish_ok"))),
            _ => return Some(Step::Wait(0.1)),
        }
        let free = !p.using_tool && p.can_move;
        if d <= 1 {
            if !free {
                return Some(Step::Wait(0.05));
            }
            let blows = match self.struck {
                Some((q, health, n)) if q == at && health == m.health => n,
                _ => 0,
            };
            self.struck = Some((at, m.health, blows + 1));
            // (nothing comes off it: left to itself)
            if blows >= SHRUGGED {
                return None;
            }
            if blows == 0 {
                self.met += 1;
                log_info!(LOG, "a {} at {at:?} in {}: fought off (health {})", m.name, p.location, p.health);
            }
            // (the bridge turns the blow to where the monster really stands)
            return Some(use_tool(weapon.slot, at));
        }
        // one that is coming: a walk goes on (it is left behind, or met when it catches up); a farmer standing turns
        // to meet it, the blow begun as it comes within two tiles, for so long
        if p.walking || !free {
            return None;
        }
        let since = *self.since.get_or_insert(now);
        if now - since > STAND {
            self.since = None;
            self.truce = now + TRUCE;
            return None;
        }
        if d == 2 {
            return Some(use_tool(weapon.slot, (p.x + (m.x - p.x).signum(), p.y + (m.y - p.y).signum())));
        }
        Some(Step::act("face", json!({"x": m.x, "y": m.y})))
    }
}

impl Bot {
    /// The blow or turn the guard calls for, if a monster is near.
    pub(super) fn guard(&mut self, world: &World) -> Option<Step> {
        let now = self.now();
        self.guard.step(world, now)
    }

    /// A line left in the water by a task that is gone (a restart, a task dropped): finish with it, or no other task
    /// can move the player.
    pub(super) fn leftover_fishing(&mut self, world: &World) -> Option<Step> {
        if self.current.as_ref().is_some_and(|t| t.fishes()) {
            return None;
        }
        match world.fishing.phase.as_str() {
            "caught" => Some(Step::Act(Action::bare("fish_ok"))),
            "waiting" => Some(Step::Act(Action::bare("fish_stop"))),
            "nibble" => Some(Step::Act(Action::bare("hook"))),
            "timing" | "casting" | "reeling" | "treasure" => Some(Step::Wait(0.5)),
            _ => None,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn world(location: &str, monster: (i64, i64), fishing: &str) -> World {
        World::parse(&json!({
            "player": {"x": 5, "y": 5, "can_move": true, "location": location, "health": 100, "max_health": 100},
            "inventory": [{"slot": 0, "id": "(W)1", "name": "Wooden Blade", "type": "weapon", "category": -98, "min_damage": 3, "max_damage": 7}],
            "fishing": {"phase": fishing},
            "here": {"monsters": [{"name": "Green Slime", "x": monster.0, "y": monster.1, "health": 24}]},
        }))
    }

    #[test]
    fn a_slime_beside_the_farmer_is_struck_outside_the_mines() {
        let w = world("Woods", (6, 5), "");
        assert!(w.weapon().is_some(), "the test's blade is seen as a weapon");
        let mut guard = Guard::default();
        assert_eq!(guard.step(&w, 0.0), Some(use_tool(0, (6, 5))));
        assert_eq!(guard.met, 1);
        // the line comes in first; in the mines the mining task fights
        assert_eq!(Guard::default().step(&world("Woods", (6, 5), "waiting"), 0.0), Some(Step::Act(Action::bare("fish_stop"))));
        assert_eq!(Guard::default().step(&world("UndergroundMine5", (6, 5), ""), 0.0), None);
        // one far off is nobody's business; one coming is faced, then struck at as it comes within two tiles
        assert_eq!(Guard::default().step(&world("Woods", (12, 5), ""), 0.0), None);
        assert_eq!(Guard::default().step(&world("Woods", (8, 5), ""), 0.0), Some(Step::act("face", json!({"x": 8, "y": 5}))));
        assert_eq!(Guard::default().step(&world("Woods", (7, 5), ""), 0.0), Some(use_tool(0, (6, 5))));
    }

    #[test]
    fn a_monster_that_keeps_its_distance_is_left_be_after_a_while() {
        let w = world("Woods", (8, 5), "");
        let mut guard = Guard::default();
        assert!(guard.step(&w, 0.0).is_some());
        assert_eq!(guard.step(&w, STAND + 0.1), None);
        assert_eq!(guard.step(&w, STAND + 1.0), None, "a truce");
        assert!(guard.step(&w, STAND + TRUCE + 1.0).is_some());
        // upon the farmer it is struck, truce or not
        assert!(guard.step(&world("Woods", (5, 6), ""), STAND + 1.0).is_some());
    }
}
