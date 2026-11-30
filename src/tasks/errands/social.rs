//! Visiting villagers: walk up to each (they move about on their schedules), talk, and give the gift chosen for them.
//! Whether a talk or a gift landed is read back from `/npcs` (talked today, gifted today).

use crate::base::JsonExt;
use crate::data::social::Taste;
use crate::data::GameData;
use crate::tasks::{busy, interact, Ctx, GoTo, Step, Task};
use crate::world::item::bare;
use crate::world::map::distance;
use crate::world::{Item, World};

#[derive(Clone, Debug, PartialEq)]
pub struct Visit {
    pub npc: String,
    /// the bare id of the gift to give, if any
    pub gift: Option<String>,
}

/// The best gift for `npc` among the items carried that are not `kept`: (item, taste). Loved and liked gifts only;
/// among equals the cheapest goes first.
pub fn best_gift<'a>(world: &'a World, data: &GameData, npc: &str, kept: &dyn Fn(&Item) -> bool) -> Option<(&'a Item, Taste)> {
    world
        .items()
        .filter(|i| i.kind == crate::world::ItemKind::Object && i.tool.is_none() && !kept(i))
        // (a book is no present)
        .filter(|i| !i.bare_id().starts_with("Book"))
        .map(|i| (i, data.social.taste(npc, &i.id, &data.objects)))
        .filter(|(_, t)| *t >= Taste::Like)
        .max_by_key(|(i, t)| (*t, -i.price))
}

pub struct Social {
    pub visits: Vec<Visit>,
    pub until: i64,
    goto: Option<GoTo>,
    tries: i64,
    sorted: bool,
    pub talks: i64,
    pub gifts: i64,
}

impl Social {
    pub fn new(visits: Vec<Visit>, until: i64) -> Social {
        Social { visits, until, goto: None, tries: 0, sorted: false, talks: 0, gifts: 0 }
    }

    fn next_visit(&mut self, why: &str, world: &World) {
        if !self.visits.is_empty() {
            let v = self.visits.remove(0);
            crate::log_info!(crate::logging::Logger::new("sdvbot.social"), "{}: {why} [{} {:?}, {} walks]", v.npc, world.player.location, world.player.pos(), self.goto.as_ref().map_or(0, |g| g.walks));
        }
        self.goto = None;
        self.tries = 0;
        self.sorted = false;
    }

    /// The visit reached soonest from here goes next (those behind a shut door go last).
    fn nearest_first(&mut self, ctx: &mut Ctx) {
        let Ok(graph) = ctx.graph() else { return };
        let here = ctx.world.player.location.clone();
        let (pos, time) = (ctx.world.player.pos(), ctx.world.clock.time);
        let mut costed: Vec<(i64, Visit)> = std::mem::take(&mut self.visits)
            .into_iter()
            .map(|v| {
                let cost = ctx.npc_at(&v.npc).ok().flatten().filter(|(l, _)| !ctx.maps.barred(l)).and_then(|(l, p)| graph.route_cost(&here, pos, &l, p, time));
                (cost.unwrap_or(i64::MAX), v)
            })
            .collect();
        costed.sort_by_key(|(c, _)| *c);
        self.visits = costed.into_iter().map(|(_, v)| v).collect();
    }
}

impl Task for Social {
    fn name(&self) -> String {
        let names: Vec<&str> = self.visits.iter().map(|v| v.npc.as_str()).collect();
        format!("visit {}", names.join(", "))
    }

    fn deadline(&self) -> Option<i64> {
        Some(self.until)
    }

    fn achieved(&self) -> Option<i64> {
        Some(self.talks + self.gifts)
    }

    fn step(&mut self, ctx: &mut Ctx) -> Step {
        if let Some(wait) = busy(ctx.world) {
            return wait;
        }
        if !self.sorted {
            self.sorted = true;
            self.nearest_first(ctx);
        }
        let Some(visit) = self.visits.first().cloned() else { return Step::Done };
        if self.tries > 4 {
            self.next_visit("would not talk", ctx.world);
            return Step::Wait(0.0);
        }
        // how the visit stands
        let npcs = match ctx.maps.npcs(ctx.game, 2.0) {
            Ok(v) => v,
            Err(e) => return Step::Fail(e.0),
        };
        let me = npcs["npcs"].list().iter().find(|n| n["name"].s() == visit.npc).cloned().unwrap_or_default();
        let talked = me["talked_today"].flag();
        let gift_slot = visit.gift.as_ref().and_then(|g| ctx.world.slot_of(g));
        let gift_due = gift_slot.is_some() && !me["gifted_today"].flag() && (me["gifts_week"].int() < 2 || me["birthday"].flag());
        if talked && !gift_due {
            self.next_visit("seen", ctx.world);
            return Step::Wait(0.0);
        }
        let Ok(Some((location, at))) = ctx.npc_at(&visit.npc) else {
            self.next_visit("not anywhere", ctx.world);
            return Step::Wait(0.0);
        };
        if ctx.maps.barred(&location) {
            self.next_visit("behind a shut door", ctx.world);
            return Step::Wait(0.0);
        }
        let w = ctx.world;
        if w.player.location == location && distance(w.player.pos(), at) <= 1 {
            self.goto = None;
            self.tries += 1;
            // passing through a doorway: a talk aimed there can poke the door instead, whose "not good enough
            // friends" notice stays up
            if ctx.grid(&location).is_ok_and(|g| g.actions.iter().any(|(x, y, a)| (*x, *y) == at && a.starts_with("Door "))) {
                ctx.maps.forget_npcs();
                return Step::Wait(1.0);
            }
            // the talk first, with a tool in hand (holding an object would give it); then the gift
            if !talked {
                self.talks += 1;
                let tool = w.items().find(|i| i.tool.is_some()).map(|i| i.slot);
                ctx.maps.forget_npcs();
                return interact(at, tool);
            }
            self.gifts += 1;
            crate::log_info!(crate::logging::Logger::new("sdvbot.social"), "{}: giving {:?}", visit.npc, visit.gift);
            ctx.maps.forget_npcs();
            return interact(at, gift_slot);
        }
        let goto = self.goto.get_or_insert_with(|| GoTo::npc(&visit.npc));
        match goto.step(ctx) {
            Step::Done => {
                self.goto = None;
                Step::Wait(0.0)
            }
            Step::Fail(why) => {
                // no way in: not tried again today (a walk that merely got stuck may do better later)
                if why.starts_with("no ") {
                    ctx.maps.bar(&location);
                }
                // shut in a room the farmer cannot get into: left for a few days (not one closed door today)
                if why.starts_with("no way to") {
                    let mut known = ctx.mem.recall("unreachable").as_object().cloned().unwrap_or_default();
                    known.insert(visit.npc.clone(), serde_json::json!(ctx.world.clock.days_played));
                    ctx.mem.note("unreachable", serde_json::Value::Object(known));
                }
                self.next_visit(&why, ctx.world);
                Step::Wait(0.0)
            }
            other => other,
        }
    }
}

/// Is this a gift worth giving `npc` (loved or liked)?
pub fn worth_giving(data: &GameData, npc: &str, id: &str) -> bool {
    data.social.taste(npc, bare(id), &data.objects) >= Taste::Like
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::data::social::Social as Tastes;
    use crate::data::Objects;
    use serde_json::json;

    #[test]
    fn picks_a_loved_gift_and_keeps_what_is_kept() {
        let data = GameData {
            objects: Objects::parse(&json!({"66": {"name": "Amethyst", "category": -2, "price": 100}, "24": {"name": "Parsnip", "category": -75, "price": 35}, "60": {"name": "Emerald", "category": -2, "price": 250}})),
            social: Tastes::parse(&json!({"Abigail": {}}), &json!({"Universal_Like": "-2 -75", "Abigail": "/66/"})),
            ..GameData::default()
        };
        let w = World::parse(&json!({"inventory": [
            {"slot": 0, "id": "(O)24", "type": "object", "price": 35},
            {"slot": 1, "id": "(O)66", "type": "object", "price": 100},
            {"slot": 2, "id": "(O)60", "type": "object", "price": 250}
        ]}));
        let (gift, taste) = best_gift(&w, &data, "Abigail", &|_| false).unwrap();
        assert_eq!((gift.slot, taste), (1, Taste::Love));
        let (gift, taste) = best_gift(&w, &data, "Abigail", &|i| i.slot == 1).unwrap();
        assert_eq!((gift.slot, taste), (0, Taste::Like), "the cheaper liked gift");
        assert!(worth_giving(&data, "Abigail", "(O)60"));
    }
}
