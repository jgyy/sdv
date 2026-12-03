//! The raccoon family in the Forest's mended stump (Good Neighbors: nine requests filled, a week apart). Mr. Raccoon
//! (a Forest character named "Raccoon") is talked to; once a week he opens a note of the Community Center's kind with
//! his family's wants, and what is carried of them goes into it (the bridge's `bundle_deposit`, as at the Center).
//! Mrs. Raccoon keeps a shop once two requests are filled (the Raccoon Journal, for 999 fiber).

use serde_json::json;

use crate::tasks::{busy, interact, Ctx, GoTo, Step, Task};
use crate::world::map::distance;

/// The log of the raccoon errands.
const LOG: crate::logging::Logger = crate::logging::Logger::new("sdvbot.raccoon");

/// The raccoons' place, and Mr. Raccoon's name there.
pub const FOREST: &str = "Forest";
/// Mr. Raccoon's name in the Forest.
pub const MR: &str = "Raccoon";
/// Presses of Mr. Raccoon that open nothing before the errand is left for the day.
const PRESSES: i64 = 4;

/// Talk to Mr. Raccoon and put what is carried of his request into his note.
pub struct Request {
    /// the walk to Mr. Raccoon
    goto: Option<GoTo>,
    /// presses of Mr. Raccoon so far
    presses: i64,
    /// whether what is carried has been put in the note
    deposited: bool,
    /// whether the note has been closed
    closed: bool,
    /// looks at the note so far
    looked: i64,
    /// looks given the note after the deposit, for a finished request's swipe to run
    waited: i64,
}

/// Looks the note is left open after the deposit: a request filled runs its swipe and closes the note itself (the
/// fed count, the day of the filling, and the raccoons' gift come with it); one filled in part is closed after these.
const SWIPE_LOOKS: i64 = 12;

impl Request {
    /// The errand with nothing deposited yet.
    pub fn new() -> Request {
        Request { goto: None, presses: 0, deposited: false, closed: false, looked: 0, waited: 0 }
    }
}

impl Default for Request {
    fn default() -> Self {
        Request::new()
    }
}

impl Task for Request {
    fn name(&self) -> String {
        "answer the raccoons' request".to_string()
    }

    fn place(&self) -> Option<String> {
        Some(FOREST.to_string())
    }

    fn deadline(&self) -> Option<i64> {
        Some(1900)
    }

    fn on_menu(&mut self, ctx: &mut Ctx) -> Option<Step> {
        let menu = ctx.world.menu.as_ref()?;
        if menu.kind != "JunimoNoteMenu" {
            return None;
        }
        if !self.deposited {
            self.deposited = true;
            crate::log_info!(LOG, "the raccoons' note is open: putting in what is carried");
            return Some(Step::act("bundle_deposit", json!({})));
        }
        if self.waited < SWIPE_LOOKS {
            self.waited += 1;
            return Some(Step::Wait(0.3));
        }
        self.closed = true;
        Some(Step::act("menu_close", json!({})))
    }

    fn step(&mut self, ctx: &mut Ctx) -> Step {
        if let Some(wait) = busy(ctx.world) {
            return wait;
        }
        // (the note gone by itself after the deposit: the request was filled, and its swipe ran)
        if self.closed || self.deposited && ctx.world.menu.is_none() {
            return Step::Done;
        }
        let w = ctx.world;
        if w.player.location == FOREST {
            match w.here.npcs.iter().find(|n| n.name == MR) {
                Some(mr) => {
                    let at = (mr.x, mr.y);
                    if distance(w.player.pos(), at) <= 1 {
                        self.presses += 1;
                        if self.presses > PRESSES {
                            // (talked to and no note: the week is not up, or the dialogue was all there was)
                            crate::log_info!(LOG, "Mr. Raccoon opened no note");
                            return Step::Done;
                        }
                        return interact(at, None);
                    }
                    let stale = self.goto.as_ref().is_none_or(|g| g.goal() != Some(at));
                    if stale {
                        self.goto = Some(GoTo::next_to(FOREST, at));
                    }
                }
                None => {
                    self.looked += 1;
                    if self.looked > 5 {
                        return Step::Fail("Mr. Raccoon is not in the Forest".to_string());
                    }
                    return Step::Wait(0.3);
                }
            }
        } else if self.goto.is_none() {
            self.goto = Some(GoTo::location(FOREST));
        }
        let Some(goto) = self.goto.as_mut() else { return Step::Wait(0.0) };
        match goto.step(ctx) {
            Step::Done => {
                self.goto = None;
                Step::Wait(0.0)
            }
            other => other,
        }
    }
}

/// The machine a flavoured good is made in, and how many of its makings go in at once.
pub fn machine_for(kind: &str) -> Option<(&'static str, i64)> {
    match kind {
        "SmokedFish" => Some(("Fish Smoker", 1)),
        "DriedFruit" | "DriedMushroom" => Some(("Dehydrator", 5)),
        "Jelly" | "Pickle" => Some(("Preserves Jar", 1)),
        "Juice" | "Wine" => Some(("Keg", 1)),
        _ => None,
    }
}

/// What the raccoons' request is made of, for its machine before anything else, until the good is had: (machine, bare
/// id). (A keg freed each morning was refilled with starfruit, and the last request's bok choy found "no keg free"
/// for days.)
pub fn machines_first(extra: &crate::data::extra::Extra, stocked: &crate::world::World) -> Vec<(String, String)> {
    wants(extra)
        .into_iter()
        .filter_map(|(want, _)| {
            let (kind, of) = want.split_once(':')?;
            let (machine, n) = machine_for(kind)?;
            let had = stocked.items().any(|it| it.matches_want(&want));
            (!had && stocked.count(of) >= n).then(|| (machine.to_string(), of.to_string()))
        })
        .collect()
}

/// How many of a flavoured good's makings go into one.
pub fn inputs_per(kind: &str) -> i64 {
    machine_for(kind).map_or(1, |(_, n)| n)
}

/// Put what a flavoured good the raccoons want is made of into a free machine of its kind on the farm (the good is
/// taken out by the machines' tending, and kept in the pack until the request takes it). A machine done with
/// something else is emptied first.
pub struct Make {
    /// the kind of flavoured good wanted (`Jelly`, `Wine` ...)
    pub kind: String,
    /// the id of what it is made of
    pub of: String,
    /// the name of the machine it is made in
    machine: &'static str,
    /// how many of the makings go in
    inputs: i64,
    /// the walk to the machine
    goto: Option<GoTo>,
    /// whether the machine has been loaded
    loaded: bool,
    /// presses of the machine so far
    presses: i64,
    /// the makings carried when they were put in (the load is checked by their count going down)
    before: i64,
}

impl Make {
    /// The errand to make `kind` from `of`; `None` when no machine makes that kind.
    pub fn new(kind: &str, of: &str) -> Option<Make> {
        let (machine, inputs) = machine_for(kind)?;
        Some(Make { kind: kind.to_string(), of: of.to_string(), machine, inputs, goto: None, loaded: false, presses: 0, before: 0 })
    }
}

impl Task for Make {
    fn name(&self) -> String {
        format!("make the raccoons' {} of {}", self.kind, self.of)
    }

    fn place(&self) -> Option<String> {
        Some("Farm".to_string())
    }

    fn step(&mut self, ctx: &mut Ctx) -> Step {
        if let Some(wait) = busy(ctx.world) {
            return wait;
        }
        let w = ctx.world;
        let carried = w.items().filter(|i| i.bare_id() == crate::world::item::bare(&self.of)).map(|i| i.stack).sum::<i64>();
        if self.loaded {
            // (the makings gone from the pack: the machine took them. A fish smoker without its coal had been "loaded"
            // a dozen evenings running and smoked nothing)
            if carried < self.before {
                return Step::Done;
            }
            return Step::Fail(format!("the {} took nothing", self.machine));
        }
        // (the fish smoker burns a coal for each fish, from the pack)
        if self.machine == "Fish Smoker" && w.count("382") == 0 {
            return Step::Fail("no coal carried for the fish smoker".to_string());
        }
        if w.player.location != "Farm" {
            let goto = self.goto.get_or_insert_with(|| GoTo::location("Farm"));
            return match goto.step(ctx) {
                Step::Done => {
                    self.goto = None;
                    Step::Wait(0.0)
                }
                other => other,
            };
        }
        let Some(input) = w.items().find(|i| i.bare_id() == crate::world::item::bare(&self.of) && i.stack >= self.inputs) else {
            return Step::Fail(format!("{} {} not carried", self.inputs, self.of));
        };
        let machines = w.here.objects.iter().filter(|o| o.kind == "machine" && o.name == self.machine);
        let near = |o: &&crate::world::Thing| distance(w.player.pos(), (o.x, o.y));
        let free = machines.clone().filter(|o| !o.ready && o.held.is_none() && o.minutes <= 0).min_by_key(near);
        let done = machines.clone().filter(|o| o.ready).min_by_key(near);
        let Some(m) = free.or(done) else { return Step::Fail(format!("no {} free on the farm", self.machine)) };
        let at = (m.x, m.y);
        if distance(w.player.pos(), at) <= 1 {
            self.presses += 1;
            if self.presses > PRESSES * 2 {
                return Step::Fail(format!("the {} took nothing", self.machine));
            }
            if m.ready {
                // (emptied first; the next look loads it)
                return interact(at, None);
            }
            self.loaded = true;
            self.before = carried;
            crate::log_info!(LOG, "into the {} at {at:?}: {} {} for the raccoons' {}", self.machine, self.inputs, self.of, self.kind);
            return interact(at, Some(input.slot));
        }
        let stale = self.goto.as_ref().is_none_or(|g| g.goal() != Some(at));
        if stale {
            self.goto = Some(GoTo::next_to("Farm", at));
        }
        let Some(goto) = self.goto.as_mut() else { return Step::Wait(0.0) };
        match goto.step(ctx) {
            Step::Done => {
                self.goto = None;
                Step::Wait(0.0)
            }
            other => other,
        }
    }
}

/// What the raccoons' current request still wants, from the bridge's report: (bare id, how many) of the plain things
/// (crab pot catches, slime, geodes...); the flavoured ones (smoked fish, dried fruit, jelly, juice, pickles) as
/// (`"<kind>:<flavour id>"`, how many).
pub fn wants(extra: &crate::data::extra::Extra) -> Vec<(String, i64)> {
    want_list(&extra.raccoons.wants)
}

/// What the next `ahead` requests after the current one will ask for, in the same form as [`wants`].
pub fn upcoming(extra: &crate::data::extra::Extra, ahead: usize) -> Vec<(String, i64)> {
    extra.raccoons.upcoming.iter().take(ahead).flat_map(|r| want_list(&r.wants)).collect()
}

/// How many of a thing (bare id) the current request and the next `ahead` take: the thing itself, or what their
/// flavoured goods are made of (five for a dehydrator's load).
pub fn reserved(extra: &crate::data::extra::Extra, id: &str, ahead: usize) -> i64 {
    wants(extra)
        .into_iter()
        .chain(upcoming(extra, ahead))
        .map(|(want, n)| match want.split_once(':') {
            Some((kind, of)) if of == id => n * inputs_per(kind),
            None if want == id => n,
            _ => 0,
        })
        .sum()
}

/// A request's wants still to be given, as (bare id, how many) or ("kind:made of", how many).
fn want_list(wants: &[crate::data::extra::RaccoonWant]) -> Vec<(String, i64)> {
    wants
        .iter()
        .filter(|w| !w.done)
        .map(|w| {
            // (a want of any thing of a kind: "five eggs", by the game's category alone)
            if w.id.is_empty() && w.category != 0 {
                return (format!("{CATEGORY}{}", w.category), w.stack);
            }
            if w.of.is_empty() {
                (w.id.clone(), w.stack)
            } else {
                (format!("{}:{}", w.id, w.of), w.stack)
            }
        })
        .collect()
}

/// How a want of any thing of a category is written: "cat:-5", any egg.
pub const CATEGORY: &str = "cat:";

/// A want of a category made a want of the thing of it the farm holds most of (any egg: the chickens' brown ones),
/// so that it is fetched and put in like any other; left as it is when nothing of the kind is had.
pub fn resolve(want: &str, all: &crate::world::World) -> String {
    let Some(cat) = want.strip_prefix(CATEGORY).and_then(|c| c.parse::<i64>().ok()) else { return want.to_string() };
    let mut counts: std::collections::HashMap<&str, i64> = std::collections::HashMap::new();
    for i in all.items().filter(|i| i.category == cat && i.of.is_empty()) {
        *counts.entry(i.bare_id()).or_insert(0) += i.stack;
    }
    counts.into_iter().max_by_key(|(id, n)| (*n, std::cmp::Reverse(id.to_string()))).map_or(want.to_string(), |(id, _)| id.to_string())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_next_requests_are_read_ahead() {
        let extra = crate::base::lenient::model::<crate::data::extra::Extra>(&json!({"raccoons": {"fed": 2, "wants": [], "upcoming": [
            {"wants": [{"id": "722", "stack": 5, "of": ""}, {"id": "Jelly", "of": "400", "stack": 1}]},
            {"wants": [{"id": "136", "stack": 3, "of": ""}]},
            {"wants": [{"id": "999", "stack": 1, "of": ""}]}
        ]}}));
        assert_eq!(upcoming(&extra, 2), vec![("722".to_string(), 5), ("Jelly:400".to_string(), 1), ("136".to_string(), 3)]);
    }

    #[test]
    fn flavoured_goods_match_by_what_they_are_made_of() {
        let item = |id: &str, of: &str| crate::world::Item::parse(&json!({"slot": 0, "id": id, "name": "x", "type": "object", "of": of})).unwrap();
        assert!(item("(O)SmokedFish", "136").matches_want("SmokedFish:136"));
        assert!(!item("(O)SmokedFish", "132").matches_want("SmokedFish:136"), "another fish's");
        assert!(item("(O)722", "").matches_want("722"), "a plain want");
        // the older preserves are items of their own number: a wild plum jelly is item 344 of 406
        assert!(item("(O)344", "406").matches_want("Jelly:406"));
        assert!(!item("(O)344", "613").matches_want("Jelly:406"), "an apple's");
        assert!(item("(O)DriedMushrooms", "404").matches_want("DriedMushroom:404"));
        assert_eq!(machine_for("DriedMushroom"), Some(("Dehydrator", 5)));
        assert_eq!(inputs_per("Jelly"), 1);
        assert_eq!(machine_for("Moss"), None);
    }

    #[test]
    fn the_request_s_wants_are_read_plain_and_flavoured() {
        let read = |v: serde_json::Value| crate::base::lenient::model::<crate::data::extra::Extra>(&v);
        let extra = read(
            json!({"raccoons": {"wants": [{"id": "722", "stack": 5, "done": false, "of": ""}, {"id": "SmokedFish", "stack": 1, "of": "136", "done": false}, {"id": "766", "stack": 99, "done": true, "of": ""}]}}),
        );
        assert_eq!(wants(&extra), vec![("722".to_string(), 5), ("SmokedFish:136".to_string(), 1)]);
        // five of any egg: by the category, then by the egg most of which is had
        let eggs = read(json!({"raccoons": {"wants": [{"id": null, "stack": 5, "category": -5, "of": "", "done": false}]}}));
        assert_eq!(wants(&eggs), vec![("cat:-5".to_string(), 5)]);
        let w = crate::world::World::parse(&json!({"inventory": [
            {"slot": 0, "id": "(O)176", "name": "Egg", "type": "object", "stack": 3, "category": -5},
            {"slot": 1, "id": "(O)180", "name": "Brown Egg", "type": "object", "stack": 9, "category": -5}
        ]}));
        assert_eq!(resolve("cat:-5", &w), "180");
        assert_eq!(resolve("cat:-81", &w), "cat:-81", "nothing of the kind");
        assert_eq!(resolve("722", &w), "722");
    }
}
