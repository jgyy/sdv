//! Meals: the farmer eats when out of energy or badly hurt.

use super::*;

/// Seconds after ordering a meal before another may be ordered.
const MEAL_SECONDS: f64 = 2.0;

/// A secret note.
const SECRET_NOTE: &str = "(O)79";
/// A scrap of the island's journal.
const JOURNAL_SCRAP: &str = "(O)842";

impl Bot {
    /// At the bus stop on a day in the desert: the game walks the farmer to the bus's door itself once the ticket
    /// is bought, and anything done meanwhile ends that walk. (A meal ordered then: "the bus did not leave", and
    /// the day's dive with it.)
    pub(super) fn boarding(&self, world: &World) -> bool {
        world.player.location == "BusStop" && self.current.as_ref().is_some_and(|t| t.name() == "a day in the desert" || t.name().starts_with("take the bus"))
    }

    /// Out of energy or badly hurt: eat something cheap that nothing else is waiting for.
    pub(super) fn eat(&mut self, world: &World) -> Option<Step> {
        if self.boarding(world) {
            return None;
        }
        let p = &world.player;
        let health = p.health as f64 / p.max_health.max(1) as f64;
        let (dying, hurt) = (health < 0.25, health < EAT_HEALTH);
        // (clearing the farm, the cheap fuel carried for it is eaten before the axe is put down for want of strength)
        let clearing = self.current.as_ref().is_some_and(|t| t.name().starts_with("clear the debris"));
        let low = if clearing { plan::CLEAN_MORNING_RESERVE + 0.05 } else { EAT_ENERGY };
        // (nor on horseback: a meal begun in the saddle never ends)
        if !(p.energy() < low || hurt) || !world.free() || p.walking || p.riding || !world.fishing.phase.is_empty() || world.clock.time >= 2300 {
            return None;
        }
        let fuel_only = clearing && p.energy() >= EAT_ENERGY && !hurt;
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
        // (down the Mines the food carried for them is eaten for strength too: five bass at a hundred gold each were
        // "no snack", kept from the shipping bin as the Mines' food, and carried out again by a farmer too tired to go on)
        let below = world.here.mine_level > 0;
        let food = world
            .items()
            .filter(|i| i.edibility > 0 && i.kind == ItemKind::Object && (dying || i.price <= if hurt || below { crate::world::meal_price(p.purse.max(p.money)) } else if fuel_only { plan::FUEL_PRICE } else { SNACK_PRICE.max(crate::world::meal_price(p.purse.max(p.money)) / 10) }))
            // (nor what a quest of the journal waits for: the cave carrot Marnie asked for was eaten on the walk to her)
            .filter(|i| dying || !keep.for_quest(i))
            // the first of its kind is shipped, not eaten
            .filter(|i| dying || (i.stack >= 2 || !self.progress.shipped.is_missing(&i.id)) && !spoken_for(i))
            // hurt: what heals most; only tired: what is least missed
            .max_by_key(|i| if hurt { (i.edibility, -i.price) } else { (i.edibility * 100 / i.price.max(1), 0) })?;
        // (the first order only takes the food in hand; the second, with it held, is the meal: logged once)
        if p.slot == food.slot {
            self.ate_at = self.now();
            log_info!(LOG, "eating {} x{} (energy {:.0}, health {})", food.name, food.stack, p.stamina, p.health);
        }
        Some(Step::act("eat", json!({"slot": food.slot})))
    }
}


/// Boots carried that are better than the pair worn (the Mines' chests give some away): put on at once. Every point
/// of defence is a point off every blow taken.
pub(super) fn wear(world: &World) -> Option<Step> {
    if !world.free() || world.player.walking || !world.fishing.phase.is_empty() {
        return None;
    }
    if let Some(boots) = world.items().filter(|i| i.kind == ItemKind::Boots && i.wear > world.player.worn).max_by_key(|i| i.wear) {
        log_info!(LOG, "putting on the {} (worth {}, worn {})", boots.name, boots.wear, world.player.worn);
        return Some(Step::act("equip", json!({"slot": boots.slot})));
    }
    // (the pair taken off, no better than the one worn, is thrown away: it sells nowhere the bot goes, and holds a slot)
    let old = world.items().find(|i| i.kind == ItemKind::Boots && world.player.worn < i64::MAX && i.wear <= world.player.worn)?;
    Some(Step::act("trash", json!({"slots": [old.slot]})))
}

/// The stardrop, as a thing carried.
const STARDROP: &str = "(O)434";

/// The game's categories of books: skill books (experience) and the books of powers.
const BOOKS: [i64; 2] = [-102, -103];

impl Bot {
    /// A book in the pack is read at once: experience for a skill (the farmer's levels count towards Perfection), or
    /// a power kept for good. (One the game will not have read, tried a few times, is left to be sold.)
    pub(super) fn read(&mut self, world: &World) -> Option<Step> {
        if !world.free() || world.player.walking || !world.fishing.phase.is_empty() || world.here.mine_level > 0 || self.boarding(world) {
            return None;
        }
        // (and a stardrop handed over, not eaten where it was found (the statue in the woods holds its one out), is
        // eaten at once: thirty-four points of strength for good, and nothing to leave lying in a pack that is sold from)
        if let Some(star) = world.items().find(|i| i.id == STARDROP && !self.mem.given_up("eat the stardrop")) {
            self.mem.failed("eat the stardrop", 12);
            log_info!(LOG, "eating the Stardrop carried (max energy {})", world.player.max_stamina);
            return Some(Step::act("eat", json!({"slot": star.slot})));
        }
        // (and the secret notes found in the ground and on monsters: each read is a new one, and two of them are what
        // makes the ground give up the museum's strange dolls. One lay in the pack unread for a year)
        // (and the island's journal scraps the same: the tenth of them says where an ostrich egg lies buried)
        if let Some(note) = world.items().find(|i| (i.id == SECRET_NOTE || i.id == JOURNAL_SCRAP) && !self.mem.given_up("read:note")) {
            self.mem.failed("read:note", 8);
            log_info!(LOG, "reading a secret note ({} carried)", note.stack);
            return Some(Step::act("use", json!({"slot": note.slot})));
        }
        let book = world.items().find(|i| BOOKS.contains(&i.category) && !self.mem.given_up(&format!("read:{}", i.id)))?;
        self.mem.failed(&format!("read:{}", book.id), 3);
        log_info!(LOG, "reading {}", book.name);
        Some(Step::act("use", json!({"slot": book.slot})))
    }
}

