//! Meals: the farmer eats when out of energy or badly hurt.

use super::*;

/// Seconds after ordering a meal before another may be ordered.
const MEAL_SECONDS: f64 = 2.0;

impl Bot {
    /// Out of energy or badly hurt: eat something cheap that nothing else is waiting for.
    pub(super) fn eat(&mut self, world: &World) -> Option<Step> {
        let p = &world.player;
        let health = p.health as f64 / p.max_health.max(1) as f64;
        let (dying, hurt) = (health < 0.25, health < EAT_HEALTH);
        if !(p.energy() < EAT_ENERGY || hurt) || !world.free() || p.walking || !world.fishing.phase.is_empty() || world.clock.time >= 2300 {
            return None;
        }
        // (a meal takes a moment to begin: the same bite is not ordered twice)
        if self.ate_at > 0.0 && self.now() - self.ate_at < MEAL_SECONDS {
            return None;
        }
        // a monster upon the farmer would only knock the meal away: it is hit first, unless the next blow ends it
        if !dying && world.here.monsters.iter().any(|m| m.health > 0 && distance(p.pos(), (m.x, m.y)) <= MEAL_ROOM) {
            return None;
        }
        // what a bundle, a recipe or a friend is waiting for is not a snack (food for the Mines is)
        let keep = Keep::build(world, self.data.as_ref()?, &self.progress, self.storage.is_some());
        let spoken_for = |i: &Item| !keep.food.iter().any(|f| f == i.bare_id()) && keep.counts.get(i.bare_id()).is_some_and(|n| *n >= i.stack);
        let food = world
            .items()
            .filter(|i| i.edibility > 0 && i.kind == ItemKind::Object && (dying || i.price <= if hurt { MEAL_PRICE } else { SNACK_PRICE }))
            // the first of its kind is shipped, not eaten
            .filter(|i| dying || (i.stack >= 2 || !self.progress.shipped.is_missing(&i.id)) && !spoken_for(i))
            // hurt: what heals most; only tired: what is least missed
            .max_by_key(|i| if hurt { (i.edibility, -i.price) } else { (i.edibility * 100 / i.price.max(1), 0) })?;
        // (the first order only takes the food in hand; the second, with it held, is the meal)
        if p.slot == food.slot {
            self.ate_at = self.now();
        }
        log_info!(LOG, "eating {} x{} (energy {:.0}, health {})", food.name, food.stack, p.stamina, p.health);
        Some(Step::act("eat", json!({"slot": food.slot})))
    }
}
