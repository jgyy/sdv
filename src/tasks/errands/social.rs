//! Visiting villagers: walk up to each (they move about on their schedules), talk, and give the gift chosen for them.
//! Whether a talk or a gift landed is read back from `/npcs` (talked today, gifted today).

use crate::data::social::Taste;
use crate::data::GameData;
use crate::nav::travel::{self, Goal};
use crate::tasks::{busy, interact, Ctx, GoTo, Step, Task};
#[cfg(test)]
use crate::world::item::bare;
use crate::world::map::distance;
use crate::world::Pos;
use crate::world::{Item, World};

/// A call on one villager: a talk and, perhaps, a gift.
#[derive(Clone, Debug, PartialEq)]
pub struct Visit {
    /// the villager's name
    pub npc: String,
    /// the bare id of the gift to give, if any
    pub gift: Option<String>,
    /// the quest this visit is for (a delivery, a lost item carried back): done once the journal says so, whatever
    /// the day's talks and gifts
    pub quest: Option<String>,
}

impl Visit {
    /// A call on `npc` with this gift, if any.
    pub fn new(npc: &str, gift: Option<String>) -> Visit {
        Visit { npc: npc.to_string(), gift, quest: None }
    }

    /// A call on `npc` to hand over `item` for the quest `id`.
    pub fn quest(npc: &str, item: Option<String>, id: &str) -> Visit {
        Visit { npc: npc.to_string(), gift: item, quest: Some(id.to_string()) }
    }
}

/// Is this quest still open in the journal? (Asked of the game: a delivery leaves no trace in `/npcs`.)
pub fn quest_open(ctx: &mut Ctx, id: &str) -> bool {
    match ctx.game.get("/quests") {
        Ok(v) => crate::data::quests::QuestLog::parse(&v).has(id),
        Err(_) => true,
    }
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

/// A round of calls on villagers, nearest first, until a given hour.
pub struct Social {
    /// the calls still to make, the one in hand first
    pub visits: Vec<Visit>,
    /// the hour (hhmm) the round ends
    pub until: i64,
    /// the walk to the villager, while it lasts
    goto: Option<GoTo>,
    /// tries at the villager in hand
    tries: i64,
    /// the calls have been put in walking order
    sorted: bool,
    /// talks that landed so far
    pub talks: i64,
    /// gifts that landed so far
    pub gifts: i64,
    /// a quest's item and how many were carried at the last try of handing it over
    handing: Option<(String, i64)>,
}

impl Social {
    /// A round of these visits until `until` (hhmm).
    pub fn new(visits: Vec<Visit>, until: i64) -> Social {
        Social { visits, until, goto: None, tries: 0, sorted: false, talks: 0, gifts: 0, handing: None }
    }

    /// Drop the visit in hand, saying `why` in the log, and start on the next.
    fn next_visit(&mut self, why: &str, world: &World) {
        if !self.visits.is_empty() {
            let v = self.visits.remove(0);
            crate::log_info!(
                crate::logging::Logger::new("sdvbot.social"),
                "{}: {why} [{} {:?}, {} walks]",
                v.npc,
                world.player.location,
                world.player.pos(),
                self.goto.as_ref().map_or(0, |g| g.walks)
            );
        }
        self.goto = None;
        self.tries = 0;
        self.sorted = false;
        self.handing = None;
    }

    /// The visits in the order that walks least, by the steps the tiles really take, each villager met where their
    /// schedule will have taken them by then (those that cannot be reached go last).
    fn nearest_first(&mut self, ctx: &mut Ctx) {
        let start = (ctx.world.player.location.clone(), ctx.world.player.pos());
        let now = ctx.world.clock.time;
        let names: Vec<String> = self.visits.iter().map(|v| v.npc.clone()).collect();
        let here: Vec<Option<(String, Pos)>> = names.iter().map(|n| ctx.npc_at(n).ok().flatten()).collect();
        let plans: Vec<Vec<(i64, String, Pos)>> = names.iter().map(|n| ctx.npc_schedule(n)).collect();
        let barred: Vec<String> = here.iter().flatten().map(|(l, _)| l.clone()).filter(|l| ctx.maps.barred(l)).collect();
        let mut spot = |i: usize, ahead: i64| -> Option<(String, Pos)> {
            let then = if ahead == 0 { here[i].clone() } else { travel::scheduled_at(&plans[i], now, ahead).or_else(|| here[i].clone()) };
            then.filter(|(l, _)| !barred.contains(l))
        };
        let mut way = |a: &(String, Pos), b: &(String, Pos)| ctx.way_from(&a.0, a.1, &Goal::tile(&b.0, b.1, true)).ok().flatten().map(|w| w.steps);
        // (who cannot be got to now at all, shut in a house whose door is locked at this hour, is left for another day)
        let reach: Vec<bool> = (0..names.len()).map(|i| spot(i, 0).is_some_and(|to| way(&start, &to).is_some())).collect();
        let (order, steps) = travel::moving_tour(names.len(), &start, &mut spot, &mut way);
        let mut visits: Vec<Option<Visit>> = std::mem::take(&mut self.visits).into_iter().map(Some).collect();
        let shut: Vec<&str> = (0..names.len()).filter(|i| !reach[*i]).map(|i| names[i].as_str()).collect();
        if !shut.is_empty() {
            crate::log_info!(crate::logging::Logger::new("sdvbot.social"), "no way to {} now: left for another day", shut.join(", "));
        }
        self.visits = order.iter().filter(|i| reach[**i]).filter_map(|i| visits[*i].take()).collect();
        // the one courted first, whatever the walk: a wedding hangs on one villager's hearts, and five rounds running
        // ended on their sixteenth name with hers, the last on the way, not reached
        if let Some(n) = crate::plan::goals::sweetheart(ctx.progress).and_then(|dear| self.visits.iter().position(|v| v.npc == dear)) {
            let dear = self.visits.remove(n);
            self.visits.insert(0, dear);
        }
        crate::log_info!(
            crate::logging::Logger::new("sdvbot.social"),
            "order: {} ({} steps, ~{} min walking)",
            self.visits.iter().map(|v| v.npc.as_str()).collect::<Vec<_>>().join(", "),
            steps,
            travel::minutes(steps)
        );
    }
}

impl Task for Social {
    /// (the villager in hand is passed over: the round goes on with the rest)
    fn skip_one(&mut self) -> bool {
        if self.visits.len() <= 1 {
            return false;
        }
        let v = self.visits.remove(0);
        crate::log_info!(crate::logging::Logger::new("sdvbot.social"), "{}: passed over (the same notice kept coming back)", v.npc);
        self.goto = None;
        self.tries = 0;
        self.sorted = false;
        self.handing = None;
        true
    }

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
        let me = npcs.get(&visit.npc).cloned().unwrap_or_default();
        // (the Dwarf's talk is gibberish without the translation guide: only the gift counts)
        // (but a first talk is what meets him, and nothing counts before that)
        let met = ctx.progress.friend(&visit.npc).is_some_and(|f| f.met);
        let talked = me.talked_today || (visit.npc == "Dwarf" && met && !ctx.world.player.has("dwarvish"));
        // (the pendant is a proposal: never handed to one of the farmer's own sex, whoever chose it as a gift)
        let proposal = |g: &&String| crate::world::item::bare(g) == crate::plan::life::romance::PENDANT;
        let gift_slot = visit.gift.as_ref().filter(|g| !proposal(g) || crate::plan::goals::may_marry(ctx.progress, &visit.npc)).and_then(|g| ctx.world.slot_of(g));
        let gift_due = gift_slot.is_some() && !me.gifted_today && (me.gifts_week < 2 || me.birthday);
        if let Some(id) = visit.quest.clone() {
            // (asked at the start and after each try, not on the way)
            if self.goto.is_none() && !quest_open(ctx, &id) {
                self.next_visit("quest done", ctx.world);
                return Step::Wait(0.0);
            }
            // (the item left the pack at the last try: handed over. A Help Wanted delivery has no quest id to look up,
            // and the visit went on handing Pam her algae: "You've already given Pam a gift today", three times)
            if let Some(item) = &visit.gift {
                let now = ctx.world.count(item);
                if self.handing.as_ref().is_some_and(|(it, before)| it == item && now < *before) {
                    self.next_visit("handed over", ctx.world);
                    return Step::Wait(0.0);
                }
                self.handing = Some((item.clone(), now));
            }
            // a delivery wants the whole count carried (it may have been sold or eaten since the morning)
            let need = ctx.progress.quests.quests.iter().find(|q| q.id == id).and_then(|q| q.wants()).map_or(1, |(_, n)| n);
            if let Some(item) = &visit.gift {
                if ctx.world.count(item) < need {
                    self.next_visit(&format!("{need} of {item} not carried"), ctx.world);
                    return Step::Wait(0.0);
                }
            }
        } else if talked && !gift_due {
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
            // a quest: hand the item over (a delivery); a lost item is given back by a talk while it is carried, and
            // handed over if the talk did not do it
            if let Some(id) = &visit.quest {
                let lost = ctx.progress.quests.quests.iter().any(|q| q.id == *id && q.ask == crate::data::quests::Ask::Lost);
                ctx.maps.forget_npcs();
                crate::log_info!(crate::logging::Logger::new("sdvbot.quests"), "{}: quest {id}, try {} ({:?})", visit.npc, self.tries, visit.gift);
                if lost && self.tries % 2 == 1 || gift_slot.is_none() {
                    let tool = w.items().find(|i| i.tool.is_some()).map(|i| i.slot);
                    return interact(at, tool);
                }
                return interact(at, gift_slot);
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

/// Loved by (nearly) everyone and rare: kept for birthdays, when a gift counts eight times (rabbit's foot, prismatic
/// shard, pearl, golden pumpkin, magic rock candy).
pub const BIRTHDAY_GIFTS: [&str; 5] = ["446", "74", "797", "373", "279"];

/// Villagers within this many tiles of the farmer are stopped for a word on the way (an errand passing through town).
pub const PASSING: i64 = 8;
/// Game minutes a word on the way may take (the villager may walk off).
pub const PASSING_MINUTES: i64 = 30;

/// A villager close by on the way who still wants today's talk, with the gift for them if a fitting one is carried:
/// stopping costs a talk, where a visit later costs a walk. `npcs` is `/npcs`; `skip`: already stopped for today.
pub fn passer_by(world: &World, data: &GameData, progress: &crate::data::perfection::Progress, npcs: &crate::world::Npcs, skip: &std::collections::HashSet<String>) -> Option<Visit> {
    let pos = world.player.pos();
    let mut near: Vec<&crate::world::Being> = world.here.npcs.iter().filter(|b| b.villager && distance((b.x, b.y), pos) <= PASSING && !skip.contains(&b.name)).collect();
    // (the one courted before anyone, then the nearest)
    let dear = crate::plan::goals::sweetheart(progress);
    near.sort_by_key(|b| (dear.as_deref() != Some(b.name.as_str()), distance((b.x, b.y), pos)));
    for b in near {
        if !progress.friends_to_max().any(|f| f.name == b.name && f.met) || b.name == "Dwarf" {
            continue;
        }
        // (Robin on the farm is at a building site: a click on her is a click on the site, "Under construction.")
        if b.name == "Robin" && world.here.farm {
            continue;
        }
        let Some(me) = npcs.get(&b.name) else { continue };
        if me.talked_today {
            continue;
        }
        let bday = me.birthday;
        let giftable = !me.gifted_today && (me.gifts_week < 2 || bday);
        let gift = if giftable {
            let keep = crate::plan::keep::Keep::build(world, data, progress, true);
            best_gift(world, data, &b.name, &|i| {
                // (what was packed this morning as a gift is one, whatever the pack's own count of it says)
                let spare = world.count(i.bare_id()) - keep.counts.get(i.bare_id()).copied().unwrap_or(0);
                !keep.stock.iter().any(|s| s == i.bare_id())
                    // (a material always kept goes only to one who loves it; what is counted for a dish, a bundle or a
                    // quest goes to nobody while there is none spare, loved or not: the one tomato three dishes waited
                    // for went to someone who loves tomatoes)
                    && (crate::plan::keep::Keep::always(i) && data.social.taste(&b.name, &i.id, &data.objects) != Taste::Love || keep.counts.get(i.bare_id()).is_some_and(|n| *n > 0) && spare <= 0)
                    || progress.museum.is_missing(&i.id)
                    || !bday && BIRTHDAY_GIFTS.contains(&i.bare_id())
                    || crate::plan::keep::KEEP_IDS.contains(&i.bare_id())
                    || keep.for_quest(i)
                    || keep.starred.get(i.bare_id()).is_some_and(|quality| i.quality >= *quality)
                    // (nor what the raccoons' request waits for: the last of the nine's bok choy juice went to Penny on
                    // the way past her; nor what a dish still to cook does: the fruit salad's apricot went the same way)
                    || keep.raccoons_want(i)
                    || crate::plan::goals::kitchen::unmade_takes(data, progress, i.bare_id())
            })
            .map(|(i, _)| i.bare_id().to_string())
        } else {
            None
        };
        return Some(Visit::new(&b.name, gift));
    }
    None
}

/// Is this a gift worth giving `npc` (loved or liked)?
#[cfg(test)]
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
            objects: Objects::parse(
                &json!({"66": {"name": "Amethyst", "category": -2, "price": 100}, "24": {"name": "Parsnip", "category": -75, "price": 35}, "60": {"name": "Emerald", "category": -2, "price": 250}}),
            ),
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
