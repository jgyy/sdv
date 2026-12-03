//! Making and placing things: crafting and cooking recipes (cooking needs the farmhouse kitchen), placing crafted items
//! on the farm, and tending machines (collect what is ready, load what is empty with an input it takes).

use std::collections::HashSet;

use serde_json::json;

use crate::nav::{Avoid, Distances};
use crate::tasks::{busy, interact, place, Ctx, GoTo, Step, Task};
use crate::world::item::category;
use crate::world::map::distance;
use crate::world::{Item, Pos, Thing, World};

/// Make `count` of a recipe.
pub struct Craft {
    /// the recipe's name
    pub recipe: String,
    /// a cooking recipe (made in the farmhouse kitchen), not a crafting one
    pub cooking: bool,
    /// how many to make
    pub count: i64,
    /// the walk to the kitchen, while it lasts
    goto: Option<GoTo>,
    /// the craft was sent and its result is waited for
    sent: bool,
    /// what was carried of the product when the craft was sent, and the looks since
    before: Option<(String, i64)>,
    /// what was carried of its first ingredient then
    spent: Option<(String, i64)>,
    /// looks at the pack since the craft was sent
    looks: i64,
}

impl Craft {
    /// Make `count` of a recipe, cooked when `cooking` is set.
    pub fn new(recipe: &str, cooking: bool, count: i64) -> Craft {
        Craft { recipe: recipe.to_string(), cooking, count, goto: None, sent: false, before: None, spent: None, looks: 0 }
    }
}

impl Task for Craft {
    fn place(&self) -> Option<String> {
        self.cooking.then(|| "FarmHouse".to_string())
    }

    fn name(&self) -> String {
        format!("{} {} x{}", if self.cooking { "cook" } else { "craft" }, self.recipe, self.count)
    }

    fn step(&mut self, ctx: &mut Ctx) -> Step {
        if self.sent {
            // the game refuses quietly: see that something was made
            // (or that its first ingredient went: what is made may be thrown away at once, as signs and paths are)
            let spent = self.spent.as_ref().is_some_and(|(id, had)| crate::data::recipes::Recipe::have(ctx.world, id) < *had);
            let made = spent || self.before.as_ref().is_none_or(|(product, had)| ctx.world.count(product) > *had);
            if made {
                return Step::Done;
            }
            self.looks += 1;
            if self.looks > 3 {
                // (what was short, for the log: a fetch cut off by a full pack, a pantry trip that failed)
                let short = ctx.data.recipes.get(&self.recipe, self.cooking).map(|r| r.missing(ctx.world)).unwrap_or_default();
                return Step::Fail(format!("nothing was made (short of {short:?}, {} slots free)", ctx.world.free_slots()));
            }
            return Step::Wait(0.3);
        }
        if let Some(wait) = busy(ctx.world) {
            return wait;
        }
        if self.cooking {
            if ctx.world.player.house < 1 {
                return Step::Fail("no kitchen until the house is upgraded".to_string());
            }
            if ctx.world.player.location != "FarmHouse" {
                let goto = self.goto.get_or_insert_with(|| GoTo::location("FarmHouse"));
                return match goto.step(ctx) {
                    Step::Done => {
                        self.goto = None;
                        Step::Wait(0.0)
                    }
                    other => other,
                };
            }
        }
        // short of something (spent on another errand since the morning): say what, rather than send a craft the game
        // refuses (a kitchen also draws on its fridge, which cannot be seen from here)
        if let Some(r) = ctx.data.recipes.get(&self.recipe, self.cooking).filter(|_| !self.cooking) {
            for (id, n) in &r.ingredients {
                let have = crate::data::recipes::Recipe::have(ctx.world, id);
                if have < n * self.count {
                    return Step::Fail(format!("{} of the {} {id} it takes", have, n * self.count));
                }
            }
        }
        // room for what it makes: a free slot, or one the recipe will empty
        let empties = ctx
            .data
            .recipes
            .get(&self.recipe, self.cooking)
            .is_some_and(|r| r.ingredients.iter().any(|(id, n)| ctx.world.items().any(|i| crate::data::recipes::Recipe::matches(id, &i.id, i.category) && i.stack <= *n)));
        if ctx.world.free_slots() == 0 && !empties {
            // remembered by recipe: the planner leaves it alone for a while rather than plan it again every morning
            let mut full = ctx.mem.recall("no_room_recipes").as_object().cloned().unwrap_or_default();
            full.insert(self.recipe.clone(), json!(ctx.world.clock.days_played));
            ctx.mem.note("no_room_recipes", serde_json::Value::Object(full));
            return Step::Fail("no room in the backpack for what it makes".to_string());
        }
        self.sent = true;
        self.spent = ctx.data.recipes.get(&self.recipe, self.cooking).and_then(|r| r.ingredients.first().map(|(id, _)| (id.clone(), crate::data::recipes::Recipe::have(ctx.world, id))));
        self.before = ctx.data.recipes.get(&self.recipe, self.cooking).map(|r| (r.product(), ctx.world.count(&r.product())));
        // (what the journal's quests wait for is held aside: a recipe for "any fish" would take the quest's fish)
        let protect: Vec<String> = ctx
            .progress
            .quests
            .kept()
            .into_iter()
            .map(|(id, _)| id)
            .filter(|id| !ctx.data.recipes.get(&self.recipe, self.cooking).is_some_and(|r| r.ingredients.iter().any(|(i, _)| crate::world::item::bare(i) == id)))
            .collect();
        Step::act("craft", json!({"name": self.recipe, "cooking": self.cooking, "count": self.count, "protect": protect}))
    }
}

/// Swings of the scythe spent baring the ground for a sapling at most.
const GRASS_CUTS: i64 = 20;

/// Farm tiles the game would take nothing on.
pub const BAD_SPOTS: &str = "bad_spots";

/// Place the first item matching `id` on a tile of a location.
pub struct Place {
    /// the id of the item to set down
    pub id: String,
    /// the location it goes in
    pub location: String,
    /// the tile it goes on
    pub at: Pos,
    /// the name the bot remembers this place by, once the thing is there
    pub remember: Option<String>,
    /// what is set down grows into a fruit tree
    pub sapling: bool,
    /// scythe swings spent on the grass about the tile so far
    cuts: i64,
    /// the walk to the tile, while it lasts
    goto: Option<GoTo>,
    /// times the placing was sent
    tries: i64,
}

impl Place {
    /// Place the first item matching `id` on the tile `at` of `location`.
    pub fn new(id: &str, location: &str, at: Pos) -> Place {
        Place { id: id.to_string(), location: location.to_string(), at, remember: None, sapling: false, cuts: 0, goto: None, tries: 0 }
    }
}

impl Task for Place {
    fn place(&self) -> Option<String> {
        Some(self.location.clone())
    }

    fn name(&self) -> String {
        format!("place {} at {} {:?}", self.id, self.location, self.at)
    }

    fn step(&mut self, ctx: &mut Ctx) -> Step {
        if let Some(wait) = busy(ctx.world) {
            return wait;
        }
        let w = ctx.world;
        // (a sapling stands as a tree once planted)
        let there = w.here.object_at(self.at.0, self.at.1).is_some_and(|o| crate::world::item::same(&o.id, &self.id))
            || self.sapling && w.here.trees.iter().any(|t| (t.x, t.y) == self.at && t.kind == "fruit")
            // (a wild tree's seed stands as a tree; and what was set down and is carried no more went into the
            // ground or onto what stands there, as a tree's fertilizer does)
            || self.id.ends_with(crate::tasks::tapper::MYSTIC_SEED) && w.here.trees.iter().any(|t| (t.x, t.y) == self.at && t.species == "13")
            || self.tries > 0 && w.slot_of(&self.id).is_none();
        if w.player.location == self.location && there {
            if let Some(key) = &self.remember {
                ctx.mem.note(key, json!([self.at.0, self.at.1]));
                ctx.mem.save();
            }
            return Step::Done;
        }
        let Some(slot) = w.slot_of(&self.id) else { return Step::Fail(format!("no {} carried", self.id)) };
        // the spot was taken since the morning's plan (two errands planned apart chose the same ground, and the first
        // one's chest stands there): a chest or machine goes on the nearest free one instead
        if w.player.location == self.location && self.location == "Farm" && self.id.starts_with("(BC)") && w.here.object_at(self.at.0, self.at.1).is_some() {
            let grid = match ctx.here() {
                Ok(g) => g,
                Err(e) => return Step::Fail(e.0),
            };
            let mut avoid: std::collections::HashSet<Pos> = crate::tasks::plot::from_json(ctx.mem.recall("plot")).into_iter().collect();
            avoid.extend(crate::tasks::plot::from_json(ctx.mem.recall(BAD_SPOTS)));
            avoid.extend(crate::plan::goals::orchard::grounds(ctx.mem));
            avoid.insert(self.at);
            let Some(at) = crate::plan::milestones::free_spot(&grid, self.at, &avoid) else { return Step::Fail(format!("{:?} is taken and no free spot is near", self.at)) };
            crate::log_info!(crate::logging::Logger::new("sdvbot"), "{:?} is taken: the {} goes to {at:?}", self.at, self.id);
            self.at = at;
            self.goto = None;
            self.tries = 0;
            return Step::Wait(0.0);
        }
        // a sapling grows only with the ground about it bare, and nothing is set down on grass: grass there is cut first
        if w.player.location == self.location && self.cuts < GRASS_CUTS {
            let grid = match ctx.here() {
                Ok(g) => g,
                Err(e) => return Step::Fail(e.0),
            };
            let (x, y) = self.at;
            let reach = if self.sapling { 1 } else { 0 };
            let grass = (-reach..=reach).flat_map(|dx| (-reach..=reach).map(move |dy| (x + dx, y + dy))).find(|p| grid.at(p.0, p.1) == crate::world::map::Tile::Grass);
            if let (Some(tuft), Some(blade)) = (grass, crate::tasks::farm::scythe(w).map(|s| s.slot)) {
                if distance(w.player.pos(), tuft) == 1 {
                    self.cuts += 1;
                    ctx.maps.touch(&self.location);
                    return crate::tasks::use_tool(blade, tuft);
                }
                let location = self.location.clone();
                let goto = self.goto.get_or_insert_with(|| GoTo::next_to(&location, tuft));
                return match goto.step(ctx) {
                    Step::Done => {
                        self.goto = None;
                        Step::Wait(0.0)
                    }
                    other => other,
                };
            }
        }
        if w.player.location == self.location && distance(w.player.pos(), self.at) == 1 {
            self.tries += 1;
            if self.tries > 3 {
                // the game takes nothing there: another spot next time
                if self.location == "Farm" {
                    let mut bad = crate::tasks::plot::from_json(ctx.mem.recall(BAD_SPOTS));
                    bad.push(self.at);
                    ctx.mem.note(BAD_SPOTS, crate::tasks::plot::to_json(&bad));
                    ctx.mem.save();
                }
                return Step::Fail(format!("{} would not go down at {:?}", self.id, self.at));
            }
            ctx.maps.touch(&self.location);
            return place(slot, self.at);
        }
        let goto = self.goto.get_or_insert_with(|| GoTo::next_to(&self.location, self.at));
        match goto.step(ctx) {
            Step::Done => {
                self.goto = None;
                Step::Wait(0.0)
            }
            other => other,
        }
    }
}

/// What a machine takes, by the machine's name: categories and item ids. (The game has the last word: an input it
/// refuses is skipped.)
pub fn takes(machine: &str, item: &Item) -> bool {
    let id = item.bare_id();
    match machine {
        "Keg" => matches!(item.category, category::FRUIT | category::VEGETABLE) || matches!(id, "340" | "433" | "262" | "304" | "815"),
        "Preserves Jar" => matches!(item.category, category::FRUIT | category::VEGETABLE) || id == "812",
        "Furnace" => matches!(id, "378" | "380" | "384" | "386" | "80" | "82" | "909"),
        "Cheese Press" => matches!(id, "184" | "186" | "436" | "438"),
        "Mayonnaise Machine" => matches!(id, "176" | "180" | "174" | "182" | "442" | "305" | "107"),
        "Loom" => id == "440",
        "Oil Maker" => matches!(id, "430" | "270" | "421" | "431"),
        "Recycling Machine" => matches!(id, "168" | "169" | "170" | "171" | "172"),
        "Charcoal Kiln" => id == "388" && item.stack >= 10,
        "Crystalarium" => item.category == category::GEM && id != "74",
        "Fish Smoker" | "Bait Maker" => item.category == category::FISH,
        "Dehydrator" => (item.category == category::FRUIT || matches!(id, "404" | "257" | "281" | "420" | "422" | "851")) && item.stack >= 5,
        // (ancient fruit only: one makes one to three ancient seeds, the farm's best crop, found nowhere for sale)
        "Seed Maker" => id == crate::plan::keep::ANCIENT_FRUIT,
        _ => false,
    }
}

/// Machines on a location that want attention: ready to collect, or empty and fed by something carried.
/// How many of what a machine is fed first are fetched for it: five for a dehydrator, a batch for the seed makers (the
/// ancient fruit, while the field's seeds are short), one otherwise.
pub fn first_batch(machine: &str) -> i64 {
    match machine {
        "Dehydrator" => 5,
        "Seed Maker" => 24,
        _ => 1,
    }
}

/// `first`: (machine name, bare id) pairs fed before anything else, kept or not (what the raccoons' request is made
/// of: the last request's bok choy waited while every keg was refilled with starfruit each morning).
pub fn machine_jobs<'a>(world: &'a World, keep: &dyn Fn(&Item) -> bool, first: &[(String, String)]) -> Vec<(&'a Thing, Option<&'a Item>)> {
    world
        .here
        .objects
        .iter()
        .filter(|o| o.kind == "machine")
        .filter_map(|m| {
            if m.ready {
                return Some((m, None));
            }
            if m.held.is_some() || m.minutes > 0 {
                return None;
            }
            // the most valuable input it takes. (Ore is kept only to be smelted: a furnace gets it, five and a coal.)
            let wanted_first = |i: &Item| first.iter().any(|(machine, id)| *machine == m.name && id == i.bare_id());
            // (and to no other kind of machine: with every keg busy, a jar took the bok choy the raccoons' juice waited
            // for, the cart's at 700 gold)
            let wanted_elsewhere = |i: &Item| first.iter().any(|(machine, id)| *machine != m.name && id == i.bare_id());
            let fits = |i: &Item| {
                wanted_first(i) && takes(&m.name, i)
                    || match m.name.as_str() {
                        // (a fire quartz makes three refined quartz)
                        "Furnace" => (matches!(i.bare_id(), "378" | "380" | "384" | "386" | "909") && i.stack >= 5 || matches!(i.bare_id(), "80" | "82")) && world.count("382") > 0,
                        // (the volcano's magma caps are kept by for this: five of them dried are the bin's "dried mushrooms")
                        // (and the five grapes kept by for raisins)
                        "Dehydrator" => takes(&m.name, i) && (!keep(i) || matches!(i.bare_id(), "851" | "398")),
                        // (and the roe kept by for the bin's aged roe, the dinosaur egg for its mayonnaise)
                        "Preserves Jar" => takes(&m.name, i) && (!keep(i) || i.bare_id() == ROE),
                        "Mayonnaise Machine" => takes(&m.name, i) && (!keep(i) || i.bare_id() == crate::tasks::mine::DINO_EGG),
                        // (the ancient fruit is kept for it)
                        "Seed Maker" => takes(&m.name, i),
                        _ => !keep(i) && takes(&m.name, i),
                    }
            };
            // (a furnace smelts ore before it refines quartz: quartz is the dearer of the two, and a pack that picked
            // some up every day in the Mines kept the ore, and the journal's copper bar, waiting for good; copper first
            // while no copper bar is carried)
            let rank = |i: &Item| match (m.name.as_str(), i.bare_id()) {
                _ if wanted_first(i) => 5,
                // (the five radioactive ore carried for the bin's one bar go in before any other ore: ranked with
                // the quartz they waited behind the gold ore in every furnace for a season)
                ("Furnace", "909") => 3,
                // (and the grapes for raisins before any other fruit: the one dehydrator dried blueberries all fall)
                ("Dehydrator", "398") => 3,
                ("Preserves Jar", ROE) => 3,
                ("Mayonnaise Machine", crate::tasks::mine::DINO_EGG) => 3,
                ("Furnace", "378") if world.count("334") == 0 => 2,
                ("Furnace", "378" | "380" | "384" | "386") => 1,
                _ => 0,
            };
            let input = world.items().filter(|i| fits(i) && !wanted_elsewhere(i)).max_by_key(|i| (rank(i), i.price));
            input.map(|i| (m, Some(i)))
        })
        .collect()
}

/// The diamond: what a crystalarium is best set to copy.
const DIAMOND: &str = "(O)72";
/// Roe, aged in a preserves jar.
const ROE: &str = "812";

/// Tend every machine in a location.
pub struct Machines {
    /// the location whose machines are tended
    pub location: String,
    /// the walk to the machine, while it lasts
    goto: Option<GoTo>,
    /// machines already served or given up
    done: HashSet<Pos>,
    /// the machine being walked to
    target: Option<Pos>,
    /// whether an item is kept for something else and so not fed to a machine
    keep: Box<dyn Fn(&Item) -> bool>,
    /// how many of a stored thing are spare for the jars and kegs (beyond what is kept by for something else); the
    /// fetch of them, once a round
    spare: Option<Box<dyn Fn(&Item) -> i64>>,
    /// the fetch of spare produce from the chests, while it runs
    refill: Option<crate::tasks::upkeep::Fetch>,
    /// the chests have been tried for produce this round
    refilled: bool,
    /// what is kept, for making room when the pack fills partway round; the tidy in hand, and how many were begun
    room: Option<crate::plan::keep::Keep>,
    /// the tidy in hand
    tidy: Option<crate::tasks::upkeep::Tidy>,
    /// tidies begun this round
    tidies: i64,
    /// a crystalarium being set to diamonds: its tile, and the looks spent beside it
    reset: Option<(Pos, i64)>,
    /// (machine name, bare id) pairs fed before anything else (see [`machine_jobs`])
    first: Vec<(String, String)>,
}

/// Looks beside a crystalarium being set to diamonds before it is left as it is.
const RESET_LOOKS: i64 = 120;
/// A crystalarium, as a thing carried.
const CRYSTALARIUM: &str = "(BC)21";

/// Tidies a round of the machines may begin when the pack fills partway (thirty jars give thirty flavours of jelly,
/// a slot each: with the pack full the rest fell on the ground, "Inventory Full" twelve hundred times).
const ROUND_TIDIES: i64 = 3;

impl Machines {
    /// Tend the machines in `location`, feeding them nothing that `keep` holds back.
    pub fn new(location: &str, keep: Box<dyn Fn(&Item) -> bool>) -> Machines {
        Machines {
            location: location.to_string(),
            goto: None,
            done: HashSet::new(),
            target: None,
            keep,
            spare: None,
            refill: None,
            refilled: false,
            room: None,
            tidy: None,
            tidies: 0,
            reset: None,
            first: Vec::new(),
        }
    }

    /// A crystalarium copying something less than a diamond, with a diamond carried, is set to diamonds: one that
    /// holds a gem takes no other (the game's "AllowLoadWhenFull" is off for it), so it is picked up (its gem falls out
    /// beside it), set down again on its tile, and given the diamond. Its diamonds sell for three of its rubies, and
    /// ten are the volcano dwarf's price for a book of "Well-read".
    fn reset_crystal(&mut self, ctx: &mut Ctx) -> Option<Step> {
        let w = ctx.world;
        if self.reset.is_none() {
            if w.free_slots() < 2 || w.count(DIAMOND) == 0 || w.tool(crate::world::Tool::Pickaxe).is_none() {
                return None;
            }
            let m = w.here.objects.iter().find(|o| o.name == "Crystalarium" && o.held.as_deref().is_some_and(|h| h != DIAMOND) && !self.done.contains(&(o.x, o.y)))?;
            self.reset = Some(((m.x, m.y), 0));
        }
        let (at, looks) = self.reset?;
        let log = crate::logging::Logger::new("sdvbot.machines");
        // (the walk there counts too: one that cannot be got to is not walked for all day)
        if looks > RESET_LOOKS {
            crate::log_info!(log, "the crystalarium at {at:?} was not set to diamonds: left as it is");
            self.reset = None;
            self.done.insert(at);
            return None;
        }
        self.reset = Some((at, looks + 1));
        if distance(w.player.pos(), at) != 1 {
            self.goto = Some(GoTo::next_to(&self.location, at));
            return Some(Step::Wait(0.0));
        }
        match w.here.objects.iter().find(|o| (o.x, o.y) == at) {
            Some(o) if o.name == "Crystalarium" && o.held.as_deref().is_some_and(|h| h != DIAMOND) => {
                let pick = w.tool(crate::world::Tool::Pickaxe)?;
                crate::log_info!(log, "picking up the crystalarium at {at:?} (copying {}) to set it to diamonds", o.held.as_deref().unwrap_or("?"));
                Some(crate::tasks::use_tool(pick.slot, at))
            }
            Some(o) if o.name == "Crystalarium" && o.held.is_none() => {
                let d = w.items().find(|i| i.id == DIAMOND)?;
                crate::log_info!(log, "the crystalarium at {at:?} set to diamonds");
                self.reset = None;
                self.done.insert(at);
                Some(interact(at, Some(d.slot)))
            }
            Some(_) => {
                self.reset = None;
                self.done.insert(at);
                None
            }
            // gone: set down again once it is back in the pack (it and its gem fly to the farmer beside it)
            None => Some(match w.items().find(|i| i.id == CRYSTALARIUM) {
                Some(c) => place(c.slot, at),
                None => Step::Wait(0.2),
            }),
        }
    }

    /// Room is made in the pack (shipped and stored by `keep`) whenever it is full before a machine with something
    /// ready.
    pub fn making_room(mut self, keep: crate::plan::keep::Keep) -> Machines {
        self.room = Some(keep);
        self
    }

    /// These (machine name, bare id) pairs go in before anything else.
    pub fn feeding_first(mut self, first: Vec<(String, String)>) -> Machines {
        self.first = first;
        self
    }

    /// The jars and kegs left empty are filled from the chests too, with what is spare of their produce.
    pub fn refilling(mut self, spare: Box<dyn Fn(&Item) -> i64>) -> Machines {
        self.spare = Some(spare);
        self
    }

    /// Fruit and vegetables spare in the chests for the jars and kegs standing empty here, the dearest first: (bare
    /// id, count), as many as there are empty machines and free slots.
    fn refill_wants(&self, w: &World, storage: &crate::world::Storage) -> Vec<(String, i64)> {
        let Some(spare) = self.spare.as_ref() else { return Vec::new() };
        // (and a diamond for each crystalarium copying something less, if the chests hold one)
        let crystals = w.here.objects.iter().filter(|o| o.name == "Crystalarium" && o.held.as_deref().is_some_and(|h| h != DIAMOND)).count() as i64;
        let stored: i64 = storage.items.iter().filter(|i| i.id == DIAMOND).map(|i| i.stack).sum();
        let diamonds = crystals.min(stored) - w.count(DIAMOND);
        let mut first: Vec<(String, i64)> = Vec::new();
        if diamonds > 0 && w.free_slots() > 1 {
            first.push((crate::world::item::bare(DIAMOND).to_string(), diamonds));
        }
        // (and a roe for an empty jar, while one is kept by for the bin's aged roe: the pond's roe is put away at once;
        // the dinosaur egg likewise for an empty mayonnaise machine)
        for (machine, id) in [("Preserves Jar", ROE), ("Mayonnaise Machine", crate::tasks::mine::DINO_EGG)] {
            let free = w.here.objects.iter().any(|o| o.name == machine && o.held.is_none() && o.minutes == 0 && !o.ready);
            if free && w.count(id) == 0 && storage.items.iter().any(|i| i.bare_id() == id && (self.keep)(i)) && w.free_slots() > 1 {
                first.push((id.to_string(), 1));
            }
        }
        let mut out = self.refill_produce(w, storage, spare);
        first.append(&mut out);
        first
    }

    /// The produce part of [`refill_wants`](Self::refill_wants).
    fn refill_produce(&self, w: &World, storage: &crate::world::Storage, spare: &dyn Fn(&Item) -> i64) -> Vec<(String, i64)> {
        let empty = w.here.objects.iter().filter(|o| matches!(o.name.as_str(), "Preserves Jar" | "Keg") && o.held.is_none() && o.minutes == 0 && !o.ready).count() as i64;
        let mut left = empty.min(w.free_slots().saturating_sub(1) * 999);
        if left <= 0 {
            return Vec::new();
        }
        let mut slots = w.free_slots().saturating_sub(1);
        let mut produce: Vec<&Item> = storage.items.iter().filter(|i| matches!(i.category, category::FRUIT | category::VEGETABLE)).collect();
        produce.sort_by_key(|i| -i.price);
        let mut out: Vec<(String, i64)> = Vec::new();
        for i in produce {
            if left <= 0 || slots <= 0 {
                break;
            }
            let n = spare(i).min(i.stack).min(left);
            if n <= 0 || out.iter().any(|(id, _)| id == i.bare_id()) {
                continue;
            }
            out.push((i.bare_id().to_string(), n));
            left -= n;
            slots -= 1;
        }
        out
    }
}

impl Task for Machines {
    fn place(&self) -> Option<String> {
        Some(self.location.clone())
    }

    fn name(&self) -> String {
        format!("tend the machines in {}", self.location)
    }

    fn step(&mut self, ctx: &mut Ctx) -> Step {
        if let Some(wait) = busy(ctx.world) {
            return wait;
        }
        if let Some(goto) = self.goto.as_mut() {
            match goto.step(ctx) {
                Step::Done => self.goto = None,
                Step::Fail(why) if ctx.world.player.location != self.location => return Step::Fail(why),
                Step::Fail(_) => {
                    self.goto = None;
                    // the machine walked to cannot be reached: leave it
                    if let Some(at) = self.target.take() {
                        self.done.insert(at);
                    }
                }
                other => return other,
            }
        }
        if let Some(tidy) = self.tidy.as_mut() {
            match tidy.step(ctx) {
                Step::Done | Step::Fail(_) => {
                    self.tidy = None;
                    return Step::Wait(0.0);
                }
                other => return other,
            }
        }
        let w = ctx.world;
        if w.player.location != self.location {
            self.goto = Some(GoTo::location(&self.location));
            return Step::Wait(0.0);
        }
        if let Some(step) = self.reset_crystal(ctx) {
            return step;
        }
        // (the jars and kegs still empty, once a round: what the chests hold of fruit and vegetables that nothing
        // else waits for comes out for them. Twenty-six of thirty jars stood empty with the chests full of produce)
        if let Some(fetch) = self.refill.as_mut() {
            match fetch.step(ctx) {
                Step::Done | Step::Fail(_) => {
                    self.refill = None;
                    self.done.clear();
                    return Step::Wait(0.0);
                }
                other => return other,
            }
        }
        let jobs: Vec<_> = machine_jobs(w, &*self.keep, &self.first).into_iter().filter(|(m, _)| !self.done.contains(&(m.x, m.y))).collect();
        if jobs.is_empty() {
            if !self.refilled && self.spare.is_some() && self.location == "Farm" {
                self.refilled = true;
                if let Some(storage) = ctx.game.chests().ok().and_then(|v| crate::world::Storage::parse(&v)) {
                    let wants = self.refill_wants(w, &storage);
                    if !wants.is_empty() {
                        crate::log_info!(crate::logging::Logger::new("sdvbot.machines"), "empty jars and kegs: fetching {wants:?} from the chests");
                        self.refill = Some(crate::tasks::upkeep::Fetch::optional(wants));
                        return Step::Wait(0.0);
                    }
                }
            }
            return Step::Done;
        }
        let grid = match ctx.here() {
            Ok(g) => g,
            Err(e) => return Step::Fail(e.0),
        };
        let dist = Distances::new(&grid, w.player.pos(), &Avoid::none());
        let Some((&(machine, input), _)) = dist.nearest_next_to(&jobs, |(m, _)| (m.x, m.y)) else {
            return Step::Done;
        };
        let at = (machine.x, machine.y);
        // (what it holds ready needs a slot: with one or none free, room is made first)
        if machine.ready && w.free_slots() <= 1 && self.tidies < ROUND_TIDIES {
            if let Some(keep) = self.room.clone() {
                self.tidies += 1;
                self.goto = None;
                self.tidy = Some(crate::tasks::upkeep::Tidy::with_room(keep, crate::plan::economy::MACHINE_ROOM));
                return Step::Wait(0.0);
            }
        }
        // (and with no room made after all, a ready machine is left for the evening's round: clicked into a full pack it
        // said "Inventory Full" forty-four times in three days)
        if machine.ready && w.free_slots() == 0 {
            self.done.insert(at);
            return Step::Wait(0.0);
        }
        if distance(w.player.pos(), at) == 1 {
            self.done.insert(at);
            return interact(at, input.map(|i| i.slot));
        }
        self.target = Some(at);
        self.goto = Some(GoTo::next_to(&self.location, at));
        Step::Wait(0.0)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn machines_and_their_inputs() {
        let w = World::parse(&json!({
            "inventory": [
                {"slot": 0, "id": "(O)254", "name": "Melon", "type": "object", "category": -79, "price": 250},
                {"slot": 1, "id": "(O)24", "name": "Parsnip", "type": "object", "category": -75, "price": 35},
                {"slot": 2, "id": "(O)378", "name": "Copper Ore", "type": "object", "category": -15, "stack": 10}
            ],
            "here": {"objects": [
                {"x": 1, "y": 1, "name": "Keg", "kind": "machine"},
                {"x": 2, "y": 1, "name": "Keg", "kind": "machine", "held": "(O)348", "minutes": 300},
                {"x": 3, "y": 1, "name": "Furnace", "kind": "machine", "ready": true},
                {"x": 4, "y": 1, "name": "Chest", "kind": "chest"}
            ]}
        }));
        let jobs = machine_jobs(&w, &|_| false, &[]);
        assert_eq!(jobs.len(), 2);
        assert_eq!(jobs[0].1.unwrap().slot, 0, "the melon, the dearer input");
        assert!(jobs[1].0.ready && jobs[1].1.is_none());
        let jobs = machine_jobs(&w, &|i| i.slot == 0, &[]);
        assert_eq!(jobs[0].1.unwrap().slot, 1, "the melon is kept for something else");
        assert!(takes("Furnace", w.items().nth(2).unwrap()));
        // an empty furnace is fed the ore though ore is kept, but only with coal to burn
        let mut forge = w.clone();
        forge.here.objects = World::parse(&json!({"here": {"objects": [{"x": 1, "y": 1, "name": "Furnace", "kind": "machine"}]}})).here.objects;
        assert!(machine_jobs(&forge, &|_| true, &[]).is_empty(), "no coal");
        forge.inventory.push(crate::world::Item::parse(&json!({"slot": 3, "id": "(O)382", "name": "Coal", "type": "object", "category": -15, "stack": 2})));
        assert_eq!(machine_jobs(&forge, &|_| true, &[])[0].1.unwrap().bare_id(), "378");
        // quartz is dearer than copper ore, but the ore is smelted first
        forge.inventory.push(crate::world::Item::parse(&json!({"slot": 4, "id": "(O)80", "name": "Quartz", "type": "object", "category": -2, "stack": 2, "price": 25})));
        assert_eq!(machine_jobs(&forge, &|_| true, &[])[0].1.unwrap().bare_id(), "378");
    }

    #[test]
    fn what_is_wanted_first_goes_to_its_machine_alone() {
        let w = World::parse(&json!({
            "inventory": [
                {"slot": 0, "id": "(O)278", "name": "Bok Choy", "type": "object", "category": -75, "price": 80},
                {"slot": 1, "id": "(O)24", "name": "Parsnip", "type": "object", "category": -75, "price": 35}
            ],
            "here": {"objects": [
                {"x": 1, "y": 1, "name": "Preserves Jar", "kind": "machine"},
                {"x": 2, "y": 1, "name": "Keg", "kind": "machine"}
            ]}
        }));
        let first = vec![("Keg".to_string(), "278".to_string())];
        let jobs = machine_jobs(&w, &|_| false, &first);
        let fed = |name: &str| jobs.iter().find(|(m, _)| m.name == name).and_then(|(_, i)| i.map(|i| i.bare_id().to_string()));
        assert_eq!(fed("Keg").as_deref(), Some("278"), "the raccoons' bok choy into the keg, though the parsnip is there");
        assert_eq!(fed("Preserves Jar").as_deref(), Some("24"), "and never into a jar");
        // kept, it still goes to its machine
        let jobs = machine_jobs(&w, &|i| i.slot == 0, &first);
        assert!(jobs.iter().any(|(m, i)| m.name == "Keg" && i.is_some_and(|i| i.slot == 0)));
    }
}
