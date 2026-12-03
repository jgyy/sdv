//! Meals: the farmer eats when out of energy or badly hurt.

use super::*;

/// Seconds after ordering a meal before another may be ordered.
const MEAL_SECONDS: f64 = 2.0;
/// A food that heals less than this share of the farmer's health (one in so many) is weak: in a fight it is eaten
/// only when the farmer is all but dead, and not often. (On the volcano's top floor twenty cranberries went down one
/// after another, sixteen points of health each, the monsters' next blows taking it all back between bites.)
const WEAK_SHARE: i64 = 5;
/// The share of health below which a weak food is eaten with a monster near.
const CRITICAL: f64 = 0.1;
/// Seconds between two weak meals with a monster near.
const WEAK_MEAL_SECONDS: f64 = 8.0;

/// Health a food gives back: the game's own reckoning (energy is two and a half times its edibility, health nine
/// twentieths of the energy).
pub(super) fn heals(edibility: i64) -> i64 {
    edibility * 5 / 2 * 9 / 20
}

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
        // (and sowing: the hoe stops at a third of the farmer's strength, and with seeds in hand and no meal taken a
        // field of two thousand tiles took fifty-odd seeds a day; 1,600 starfruit seeds missed their summer)
        let sowing = self.current.as_ref().is_some_and(|t| t.name().starts_with("sow the") || t.name().starts_with("chores on the")) && world.items().any(|i| i.is_seed());
        let low = if clearing {
            plan::CLEAN_MORNING_RESERVE + 0.05
        } else if sowing {
            crate::tasks::farm::BREAK_GROUND + 0.05
        } else {
            EAT_ENERGY
        };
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
        // (what nothing waits for: not a quest's (the cave carrot Marnie asked for was eaten on the walk to her), not
        // the first of its kind (shipped, not eaten), not what is spoken for, not the raccoons' (a smoked bream, a
        // week's request, eaten at eighteen health in the volcano))
        let free = |i: &Item| !keep.for_quest(i) && (i.stack >= 2 || !self.progress.shipped.is_missing(&i.id)) && !spoken_for(i) && !keep.raccoons_want(i);
        let edible = |i: &&Item| i.edibility > 0 && i.kind == ItemKind::Object;
        let cheap = |i: &&Item| {
            i.price
                <= if hurt || below {
                    crate::world::meal_price(p.purse.max(p.money))
                } else if fuel_only {
                    plan::FUEL_PRICE
                } else {
                    SNACK_PRICE.max(crate::world::meal_price(p.purse.max(p.money)) / 10)
                }
        };
        // hurt: what heals most; only tired: what is least missed
        let rank = |i: &&Item| if hurt { (i.edibility, -i.price) } else { (i.edibility * 100 / i.price.max(1), 0) };
        // (dying, whatever the price: but what nothing waits for first, and the rest only when there is nothing else)
        // (dying, the last resort is anything edible but what a quest or the raccoons wait for: a request's purple
        // mushrooms were eaten in the Mines)
        let racc = crate::tasks::home::raccoon::wants(&self.progress.extra);
        let waited_for = |i: &Item| keep.for_quest(i) || racc.iter().any(|(r, _)| r.as_str() == i.bare_id() || r.split_once(':').is_some_and(|(_, of)| of == i.bare_id()));
        let food = match world.items().filter(edible).filter(|i| (dying || cheap(i)) && free(i)).max_by_key(rank) {
            Some(f) => f,
            None if dying => world.items().filter(edible).filter(|i| !waited_for(i)).max_by_key(rank).or_else(|| world.items().filter(edible).max_by_key(rank))?,
            None => return None,
        };
        // a weak food in a fight is no answer to the blows: the fight goes on (or the climb turns back, hurt), and only
        // a farmer all but dead takes a bite now and then
        let fight = world.here.monsters.iter().any(|m| m.health > 0 && distance(p.pos(), (m.x, m.y)) <= MEAL_ROOM);
        if fight && heals(food.edibility) * WEAK_SHARE < p.max_health && (health >= CRITICAL || self.now() - self.ate_at < WEAK_MEAL_SECONDS) {
            return None;
        }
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
    // a ring better than one worn (or for an empty hand), a hat when bareheaded, a trinket when its slot is free
    let mut rings: Vec<&crate::world::Item> = world.items().filter(|i| i.kind == ItemKind::Ring).collect();
    rings.sort_by_key(|i| crate::plan::life::gear::rank(&i.id));
    for ring in rings {
        if let Some(hand) = crate::plan::life::gear::ring_hand(world, ring) {
            log_info!(LOG, "putting the {} on the {hand} hand (worn: {:?})", ring.name, world.player.rings);
            return Some(Step::act("equip", json!({"slot": ring.slot, "on": hand})));
        }
    }
    if world.player.hat.is_empty() {
        if let Some(hat) = world.items().find(|i| i.kind == ItemKind::Hat) {
            log_info!(LOG, "putting on the {}", hat.name);
            return Some(Step::act("equip", json!({"slot": hat.slot})));
        }
    }
    if world.player.trinket_slot && world.player.trinket.is_empty() {
        if let Some(t) = world.items().find(|i| crate::plan::life::gear::trinket(i)) {
            log_info!(LOG, "carrying the {} as a trinket", t.name);
            return Some(Step::act("equip", json!({"slot": t.slot})));
        }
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
