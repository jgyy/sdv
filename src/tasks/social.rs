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
        .map(|i| (i, data.social.taste(npc, &i.id, &data.objects)))
        .filter(|(_, t)| *t >= Taste::Like)
        .max_by_key(|(i, t)| (*t, -i.price))
}

pub struct Social {
    pub visits: Vec<Visit>,
    pub until: i64,
    goto: Option<GoTo>,
    tries: i64,
    pub talks: i64,
    pub gifts: i64,
}

impl Social {
    pub fn new(visits: Vec<Visit>, until: i64) -> Social {
        Social { visits, until, goto: None, tries: 0, talks: 0, gifts: 0 }
    }

    fn next_visit(&mut self) {
        if !self.visits.is_empty() {
            self.visits.remove(0);
        }
        self.goto = None;
        self.tries = 0;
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
        let Some(visit) = self.visits.first().cloned() else { return Step::Done };
        if self.tries > 4 {
            self.next_visit();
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
            self.next_visit();
            return Step::Wait(0.0);
        }
        let Ok(Some((location, at))) = ctx.npc_at(&visit.npc) else {
            self.next_visit();
            return Step::Wait(0.0);
        };
        let w = ctx.world;
        if w.player.location == location && distance(w.player.pos(), at) <= 1 {
            self.goto = None;
            self.tries += 1;
            // the talk first, with a tool in hand (holding an object would give it); then the gift
            if !talked {
                self.talks += 1;
                let tool = w.items().find(|i| i.tool.is_some()).map(|i| i.slot);
                ctx.maps.forget_npcs();
                return interact(at, tool);
            }
            self.gifts += 1;
            ctx.maps.forget_npcs();
            return interact(at, gift_slot);
        }
        let goto = self.goto.get_or_insert_with(|| GoTo::npc(&visit.npc));
        match goto.step(ctx) {
            Step::Done => {
                self.goto = None;
                Step::Wait(0.0)
            }
            Step::Fail(_) => {
                self.next_visit();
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
