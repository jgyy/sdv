//! Turning what Perfection still needs into a day. The morning is fixed (mail, the Queen of Sauce, farm chores, machines,
//! seeds and planting, errands); after it the planner picks one activity block at a time, the best one an hour of play
//! can buy right now ([`activities`]), until it is time to ship, store and go to bed. Each block is planned from a fresh
//! look at the game, so a block that ends early or a full backpack changes the next choice.

pub mod activities;
pub mod economy;
pub mod farming;
pub mod goals;
pub mod herd;
pub mod irrigation;
pub mod keep;
pub mod life;
pub mod milestones;
pub mod money;
pub mod quests;
pub mod speed;

pub use farming::{farm_grass, farm_junk, junk_now, FarmRest, FARM_REST};

use std::collections::{HashMap, HashSet};

use crate::data::calendar;
use crate::data::perfection::Progress;
use crate::data::GameData;
use crate::learn::Knobs;
use crate::tasks::craft::Machines;
use crate::tasks::farm::Chores;
use crate::tasks::fish::Fishing;
use crate::tasks::forage::{Forage, Lumber};
use crate::tasks::mine::Mining;
use crate::tasks::social::Social;
use crate::tasks::upkeep::{Fetch, Mailbox, Sleep, Tidy, WatchTv};
use crate::tasks::{Memory, Sequence, Task};
use crate::world::{minutes_of, time_of, Grid, Storage, Tool, World};
use activities::{Activity, Kind};
use keep::Keep;

/// No new activity starts after this (hhmm): the walk home and bed come first.
pub const LAST_START: i64 = 2200;
/// Activities end by this, wherever the bot is.
pub const HOME_TIME: i64 = 2300;
/// The morning's chores are cut off here, done or not.
pub const CHORES_BY: i64 = 1200;
/// A second block of the same activity in a day is worth this much of the first, a third this squared ...
pub const REPEAT: f64 = 0.6;

/// What the planner reads.
pub struct Inputs<'a> {
    /// the world as the bridge last reported it
    pub world: &'a World,
    /// the farm's chest, as it was this morning
    pub storage: Option<&'a Storage>,
    /// what the game knows of items, recipes, bundles and the rest
    pub data: &'a GameData,
    /// what the farmer has done so far
    pub progress: &'a Progress,
    /// the tunable weights of the planner
    pub knobs: &'a Knobs,
}

/// The day's plan so far: which activities ran (for diminishing returns), which found nothing left to do, and
/// whether the evening has begun.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct DayLog {
    /// the day number
    pub day: i64,
    /// blocks run today by activity label
    pub blocks: HashMap<String, i64>,
    /// labels of the activities that found nothing left to do
    pub exhausted: HashSet<String>,
    /// the evening has begun
    pub evening: bool,
    /// no storage chest yet: wood for one is worth going for
    pub want_chest: bool,
    /// a scarecrow is known but not up: crows eat the crops until the fiber for it is in
    pub want_scarecrow: bool,
    /// a furnace is known but not up: no bars until its ore and stone are in
    pub want_furnace: bool,
    /// the last block picked
    pub last: String,
    /// times making room has left the backpack full
    pub stayed_full: i64,
    /// blocks run today by kind
    pub kinds: HashMap<&'static str, i64>,
    /// the farm's junk: (when first counted, what of it can be cleared now)
    pub junk: (i64, i64),
    /// the kinds of block begun today ahead of the errands, for quests off the board
    pub urgent: Vec<&'static str>,
    /// only blocks of these kinds worth a quest are picked (the morning's block for a quest off the board)
    pub only: Vec<&'static str>,
    /// game minutes the walk from where the farmer stands takes to each place a block may be at (looked up before a
    /// block is chosen; none known: nothing is counted)
    pub walks: HashMap<String, i64>,
    /// ... and from each of those places home to the farm
    pub home: HashMap<String, i64>,
}

/// The evening's round of the machines is not begun after this (hhmm), and no errand away from home after that.
pub const MACHINES_EVENING_BY: i64 = 2130;
/// No errand away from home is begun after this (hhmm).
pub const LAST_ERRAND: i64 = 2030;
/// The farmer is home by this (hhmm): a bed found after midnight gives back less of the next day's strength.
pub const HOME_BY: i64 = 2200;

/// The places a block may be at, for [`DayLog::walks`].
pub const BLOCK_PLACES: [&str; 9] = ["Farm", "Town", "Beach", "Mountain", "Forest", "Woods", "Mine", "Saloon", "BathHouse_Entry"];
/// A block is not begun for less than this many minutes at its place once the walk there is done.
const WORTH_THE_WALK: i64 = 60;

/// The morning's clearing of a cluttered farm ends by then (hhmm).
pub const CLEAN_MORNING_UNTIL: i64 = 1200;
/// ... and by then on a day the board's order must be hunted for.
pub const CLEAN_RUSHED_UNTIL: i64 = 900;
/// The share of the day's strength the morning's clearing leaves for the rest of the day. (A quarter: the trees are
/// what the strength is for while they stand, hundreds of them seeding more each night; the rod runs on what the
/// Saloon sells, which pays for itself four times over.)
pub const CLEAN_MORNING_RESERVE: f64 = 0.25;
/// The evening's cutting of the farm's grass and weeds (scythe only), and its hours.
pub const EVENING_CLEAN: &str = "cut the farm's grass and weeds";
/// Earliest time (hhmm) the evening's clearing begins.
const EVENING_CLEAN_FROM: i64 = 1800;
/// Time (hhmm) the evening's clearing of grass and weeds ends.
const EVENING_CLEAN_UNTIL: i64 = 2330;
/// A reserve of strength no farmer has: the clearing goes on only with the scythe.
const SCYTHE_ONLY: f64 = 1.01;

/// What a block of clearing the farm is worth while it is cluttered and the farmer at home: ahead of most else.
pub const CLEAN_VALUE: f64 = 3.0;
/// On a season's first days the seeds are bought by this hour (hhmm) and in the ground by that; and the slots made
/// free for them (a kind of seed each).
pub const SEEDS_BY: i64 = 1130;
/// The morning's chores must have the seeds sown by this (hhmm).
pub const SOWN_BY: i64 = 1500;
/// Slots made free for the seeds before the morning's sowing.
pub const SEED_ROOM: i64 = 8;
/// Slots made free before the farm is left for the day.
pub const DAY_ROOM: i64 = 9;
/// Field snacks made of a morning for the clearing, at most (with those carried over).
pub const SNACKS_A_DAY: i64 = 6;
/// Item id of the field snack eaten for strength while the farm is cleared.
pub const FIELD_SNACK: &str = "(O)403";
/// What is eaten for strength while the farm is cleared costs no more than this to sell (a field snack is 20g).
pub const FUEL_PRICE: i64 = 30;
/// The evening's clearing, once the day's goods are put away, ends by then (hhmm), and leaves this share of strength.
pub const CLEAN_EVENING_UNTIL: i64 = 2330;
/// Share of strength the evening's clearing leaves.
pub const CLEAN_EVENING_RESERVE: f64 = 0.04;
/// Pieces of junk on the farm below which no round is walked to clear them. (At one, the round ran three hundred times,
/// on winter nights too, walking the farm for a seedling or a tuft and clearing nothing: "got 0".)
pub const CLUTTER_LEAST: i64 = 12;

impl DayLog {
    /// Is there junk enough on the farm, that can be cleared now, to be worth a round?
    pub fn cluttered(&self) -> bool {
        self.junk.1 >= CLUTTER_LEAST
    }
}

/// A block that ends this soon (game minutes) found nothing to do: it is not tried again today.
pub const EMPTY_BLOCK: i64 = 10;
/// The block that makes room in a full backpack.
pub const TIDY: &str = "make room";
/// Wood a storage chest takes, and what gathering it is worth while there is none (the backpack fills up without one).
pub const CHEST_WOOD: i64 = 50;
/// What gathering wood for a storage chest is worth while there is none.
pub const CHEST_VALUE: f64 = 2.5;
/// The fiber a scarecrow takes, and what clearing the farm for it is worth while there is none.
pub const SCARECROW_FIBER: i64 = 20;
/// What clearing the farm for a scarecrow's fiber is worth while there is none.
pub const SCARECROW_VALUE: f64 = 1.1;
/// The stone a furnace takes (clearing the farm for it is worth as much as for a scarecrow).
pub const FURNACE_STONE: i64 = 25;
/// What the day's first round of visits is worth at least.
pub const SOCIAL_DAILY: f64 = 1.8;
/// ... and what each gift carried on it adds, up to so many gifts.
pub const SOCIAL_GIFT: f64 = 0.4;
/// Gifts carried that count towards the value of a round of visits, at most.
pub const SOCIAL_GIFTS_MOST: usize = 8;
/// Slots a round of visits wants free for its gifts.
pub const GIFT_SLOTS: usize = 8;
/// What the bot remembers placing that wants tending (besides the processing machines).
pub const MACHINE_KEYS: [&str; 2] = ["furnace", crate::tasks::tapper::KEY];

/// The morning: mail, TV, chores, machines, seeds, errands.
pub fn morning(i: &Inputs, mem: &mut Memory, farm: Option<&Grid>) -> Vec<Box<dyn Task>> {
    // the Vault's bundle, the morning the purse can pay it: its gold is held back from everything planned below
    let (held_world, vault) = goals::pay_vault(i, mem).map_or((None, None), |(world, errand)| (Some(world), Some(errand)));
    let held;
    let i = match &held_world {
        Some(world) => {
            held = Inputs { world, storage: i.storage, data: i.data, progress: i.progress, knobs: i.knobs };
            &held
        }
        None => i,
    };
    let w = i.world;
    let mut out: Vec<Box<dyn Task>> = Vec::new();
    let mut keep = Keep::build(w, i.data, i.progress, i.storage.is_some());
    keep.discount(i.storage);
    if w.free_slots() < keep::ROOM {
        out.push(Box::new(Tidy::new(keep.clone(), false)));
    }
    if w.player.has("mail_waiting") {
        out.push(Box::new(Mailbox::new()));
    }
    // the gift box the farmhouse came with, while it stands there unopened (seen from inside, on waking)
    // (the only chest ever inside the house: the bot's own stand on the farm. Remembered once seen: a day planned
    // again from outside the house still knows of it)
    if w.player.location == "FarmHouse" {
        match w.here.objects.iter().find(|o| o.kind == crate::tasks::quest::GIFT_BOX) {
            Some(gift) => mem.note(crate::tasks::quest::GIFT_KEY, serde_json::json!([gift.x, gift.y])),
            None => mem.forget(crate::tasks::quest::GIFT_KEY),
        }
    }
    if let Some(at) = mem.recall_tile(crate::tasks::quest::GIFT_KEY).as_ref().filter(|_| w.free_slots() > 0) {
        out.push(Box::new(crate::tasks::quest::OpenGift::new(*at)));
    }
    let watched = mem.recall(crate::tasks::upkeep::WATCHED).as_i64() == Some(mem.day);
    if calendar::queen_of_sauce(&w.clock) && !watched && i.progress.known_cooking.len() < i.progress.cooking.total() as usize {
        out.push(Box::new(WatchTv::new()));
    }
    // the farm's debris, counted every morning against the first count
    if let Some(farm) = farm {
        let junk = farm_junk(farm);
        if mem.recall("farm_junk_start").is_null() {
            mem.note("farm_junk_start", serde_json::json!(junk));
        }
        mem.note("farm_junk", serde_json::json!(junk));
    }
    // the plot: as big as the money and the watering allow
    if let Some(farm) = farm {
        // (the tiles the sprinklers water come first and on top: the hand-watered part stays as big as before)
        let fed = irrigation::reconcile(mem, farm);
        // (a purse emptied by a purchase is no reason to give up tilled ground: the plot shrinks only as sprinklers take over)
        let had = crate::tasks::plot::from_json(mem.recall("plot")).len().saturating_sub(fed);
        // (and a tile for every seed carried that can still ripen and has none: the samples bought on the first of
        // fall, one of each crop the collection wants and the amaranth Marnie asked for, sat in the pack for a week
        // because the plot was full)
        let sown = |it: &crate::world::Item| {
            it.is_seed() && i.data.crops.by_seed(it.bare_id()).is_some_and(|c| !c.trellis && c.grows_in(w.clock.season) && c.harvests(c.days_available(w.clock.season, w.clock.day), 0.0) > 0)
        };
        let carried: usize = w.items().filter(|it| sown(it)).map(|it| it.stack.max(0) as usize).sum();
        let empty = mem.recall(crate::tasks::farm::FREE_TILES)[1].as_u64().unwrap_or(0) as usize;
        let seeds = carried.saturating_sub(empty).min(farming::SAMPLE_ROOM);
        let target = fed + farming::plot_target(w, i.knobs, fed, had) + seeds + if w.player.money >= farming::RICH { farming::sample_tiles(w, i.data, i.progress) } else { 0 };
        let plot = farming::ensure_plot(mem, farm, target);
        // the tappers' grove, laid out once (off the field and the sprinklers' blocks)
        if !plot.is_empty() {
            let mut taken: std::collections::HashSet<crate::world::Pos> = plot.iter().copied().collect();
            for make in irrigation::MAKES {
                for b in make.placed(mem) {
                    taken.extend(make.watered(b));
                    taken.insert(b);
                }
            }
            let (sx, sy) = plot.iter().fold((0, 0), |a, p| (a.0 + p.0, a.1 + p.1));
            taken.extend(crate::tasks::tapper::lay_grove(mem, farm, (sx / plot.len() as i64, sy / plot.len() as i64), &taken));
            // (and the sap row beside it, while the statue of blessings waits for sap)
            if goals::fiber::sap_short(&w.with_stored(i.storage), i.progress) {
                taken.extend(crate::tasks::tapper::lay_sap_row(mem, farm, (sx / plot.len() as i64, sy / plot.len() as i64), &taken));
            }
            // the orchard's row, laid out once (by the house)
            goals::orchard::lay_row(mem, farm, farm.spot("house_door").unwrap_or((farm.w / 2, farm.h / 2)), &taken);
            goals::orchard::move_shut(mem, farm, &taken);
        }
    }
    // a day planned anew part way through (the bot was restarted) with the farm's morning round done already: the
    // farmer is not walked home from wherever the day had got to, to find nothing to do there
    let tended = mem.recall(crate::tasks::farm::FREE_TILES)[0].as_i64() == Some(mem.day) && !matches!(w.player.location.as_str(), "Farm" | "FarmHouse");
    if !tended {
        // (with the seeds for it out of the chests first: put away in the fall as out of season, forty strawberry
        // seeds and a packet of ancient seeds lay in a chest through the springs they were for, the field bare)
        let stored = stored_seeds(w, i.data, i.storage);
        if stored.is_empty() {
            out.push(Box::new(Chores::new(CHORES_BY)));
        } else {
            let chores = Chores::new(CHORES_BY);
            out.push(Box::new(Sequence { label: chores.name(), tasks: vec![Box::new(Fetch::optional(stored)), Box::new(chores)] }));
        }
    }
    // a cluttered farm: the morning on it after the chores goes on clearing (the farmer is there anyway, and the
    // shops are shut till nine)
    if junk_now(mem, w).1 >= CLUTTER_LEAST && w.clock.time < CLEAN_MORNING_UNTIL && !(quests::rushed(i.progress) && w.clock.time >= CLEAN_RUSHED_UNTIL) {
        // fuel for it out of what the felled trees leave: an acorn, a maple seed and a pine cone make a field snack,
        // forty-five points of strength, some twenty-eight blows of the axe (two of each seed are kept by)
        let all = w.with_stored(i.storage);
        // (seven, while the mystic tree's syrup was never shipped: its seed is five of each, and the snacks ate
        // every acorn down to two for years)
        let by = if i.progress.shipped.is_missing("MysticSyrup") { 7 } else { 2 };
        let sets = ["309", "310", "311"].iter().map(|id| all.count(id) - by).min().unwrap_or(0);
        let snacks = sets.min(SNACKS_A_DAY - all.count(FIELD_SNACK));
        if snacks > 0 && i.progress.known_crafting.iter().any(|r| r == "Field Snack") {
            let needs: Vec<(String, i64)> = ["309", "310", "311"].iter().map(|id| (id.to_string(), snacks)).collect();
            // (with slots for the three kinds of seed and for the snacks: after the morning's harvest the craft
            // found "no room in the backpack", twice)
            out.push(Box::new(Tidy::with_room(keep.clone(), DAY_ROOM)));
            out.push(milestones::fetching(needs, Box::new(crate::tasks::craft::Craft::new("Field Snack", false, snacks))));
        }
        // (a short morning of it while the board's order is in its last days: the hunt wants the day)
        // (and on a festival's day: the Fair is walked into by early afternoon at the latest)
        let festival = crate::data::calendar::big_festival(&w.clock).is_some_and(|f| f.open < 1700);
        let until = if quests::rushed(i.progress) || festival { CLEAN_RUSHED_UNTIL } else { CLEAN_MORNING_UNTIL };
        out.push(Box::new(Lumber::clean("Farm", until, CLEAN_MORNING_RESERVE)));
        // (and what it filled the pack with, wood and sap and hardwood, is put away before the farm is left: the
        // full pack was noticed in town at noon, and walked home with; room for the whole day is made while the
        // chests are at hand)
        out.push(Box::new(Tidy::with_room(keep.clone(), DAY_ROOM)));
    }
    // the farm's grass and weeds, every evening the farmer is home for it: the scythe costs no strength (a clearing
    // with a reserve beyond the whole of it swings nothing else). The morning's clearing, put off behind the day's
    // trips to the island, the desert and the town, ran at half past midnight and cut nothing, and the grass spread
    // over the farm by the hundred tufts
    if farm.is_some_and(|f| farm_grass(f) > 0) && w.clock.time < EVENING_CLEAN_UNTIL - 100 {
        let scythe = Lumber::clean("Farm", EVENING_CLEAN_UNTIL, SCYTHE_ONLY);
        let evening = Sequence { label: EVENING_CLEAN.to_string(), tasks: vec![Box::new(scythe)] };
        out.push(Box::new(crate::tasks::quest::Between { from: EVENING_CLEAN_FROM, to: EVENING_CLEAN_UNTIL, task: Box::new(evening) }));
    }
    // a lost fishing rod is bought again before any seeds
    let mut spent = 0;
    if let Some(rod) = milestones::rod_to_buy(w, i.progress) {
        spent = milestones::ROD_PRICE;
        out.push(Box::new(rod));
    }
    if !tended {
        // (the keep undiscounted: the refill draws on the chests, and the fruit salad's one stored apricot went to a jar)
        out.extend(tend_machines(i, mem, &Keep::build(w, i.data, i.progress, i.storage.is_some())));
    }
    // seeds for the empty plot tiles, then plant them (once the chores have seen which are empty)
    if w.clock.season != crate::world::Season::Winter {
        let open_today = |s: &farming::SeedRun| {
            s.not_before().is_some_and(|t| crate::data::calendar::shop("SeedShop").is_some_and(|p| p.open_at(&crate::world::Clock { time: t.max(w.clock.time), ..w.clock.clone() })))
        };
        // money set aside for a rod to be bought again is not spent on seeds
        if let Some(run) = farming::SeedRun::new(keep.clone()).filter(|r| open_today(r) && w.player.money > spent) {
            // a season's first days: the seeds are bought as the shop opens, with slots made for every kind of them
            // (a pack with one slot free was sold ninety-eight pumpkin seeds and refused the cranberries, the yams
            // and three kinds more), and sown at once, not at eleven at night
            if w.clock.day <= farming::SOWING_DAYS && w.clock.time < SEEDS_BY - 200 {
                let early = Sequence { label: run.name(), tasks: vec![Box::new(Tidy::with_room(keep.clone(), SEED_ROOM)), Box::new(run)] };
                out.push(Box::new(crate::tasks::town::Early { task: Box::new(early), by: SEEDS_BY }));
                out.push(Box::new(crate::tasks::Waits { at: 900, task: Box::new(Chores::new(SOWN_BY)) }));
                // (and the usual run after it, for what the early one was too late or too poor for)
                out.extend(farming::SeedRun::new(keep.clone()).map(|again| Box::new(again) as Box<dyn Task>));
            } else {
                out.push(Box::new(run));
            }
        }
    }
    out.extend(milestones::errands(w, i.data, i.progress, i.storage, mem, farm));
    // the bridge on the beach, the travelling cart, the pendant; and the Vault's bundle when it can be paid
    // (out of what is not put by for the theater)
    let mut saving = w.clone();
    saving.player.money = life::spendable(i.progress, w.player.money);
    out.extend(goals::errands(&saving, i.data, i.progress, i.storage, mem));
    // the pet and the children; Joja's route and the movie theater
    out.extend(life::errands(w, i.data, i.progress, i.storage, mem, farm));
    // (gifts chosen from what the chests hold too, as the blocks' rounds choose them: from the pack alone, none of
    // the round's five visits had one)
    out.extend(activities::friends_round(w, &w.with_stored(i.storage), i.data, i.progress, i.storage, &keep));
    out.extend(vault);
    // (and neither while Mr. Qi's floor of the Mines is to be reached: his week is short, and a trip is the whole day)
    if i.progress.quests.orders.iter().any(|o| o.objectives.iter().any(|ob| ob.kind == "ReachMineFloorObjective" && !ob.complete)) {
        // (nor a hunt: the quarry mine's took the Luau's morning in the eleventh year)
        out.retain(|t| t.name() != "a day in the desert" && t.name() != "a day on the island" && !t.name().starts_with("hunt "));
    }
    // (a day on the island is the whole day: the desert waits for another one)
    if out.iter().any(|t| t.name() == "a day on the island") {
        out.retain(|t| t.name() != "a day in the desert");
    }
    // the animals first thing: at six they are still indoors, where a round of sixteen is a walk along two walls; by
    // ten they are all over a farm with nothing left on it to stop them, and the same round took an hour and fifty
    // minutes of an afternoon
    if let Some(n) = out.iter().position(|t| t.name() == "tend the animals") {
        let round = out.remove(n);
        out.insert(0, round);
    }
    out.retain(|t| !t.shut_today(&w.clock));
    out.extend(quests::drops_hunt(w, i.data, i.progress));
    // the Fair: the best the farm has to show goes along for the grange display, and the day is spent there (its
    // prize counter has a stardrop)
    // (not once its stardrop is eaten and its scarecrow stands: the day is the farm's and the Mines' then)
    // (nor while its blue ribbon, an achievement of its own, is still to be won with the grange display)
    let ribbon = i.progress.achievements.iter().any(|a| a.name == "Blue Ribbon" && a.earned);
    let fair_done = i.progress.stardrop("CF_Fair") && !mem.recall("rarecrow_110").is_null() && ribbon;
    if !fair_done && crate::data::calendar::big_festival(&w.clock).is_some_and(|f| f.name == "Stardew Valley Fair") {
        let all = w.with_stored(i.storage);
        let asked = i.progress.quests.kept();
        let picks = crate::tasks::fest::grange_picks(all.items(), &|item| asked.iter().any(|(id, _)| id == item.bare_id()));
        let fetch = Box::new(Fetch::optional(picks.iter().map(|item| (item.bare_id().to_string(), 1)).collect()));
        let fair = Box::new(Sequence { label: crate::tasks::fest::FAIR.to_string(), tasks: vec![fetch, Box::new(crate::tasks::fest::Fair::default())] });
        // (the day's great errand: left to take its turn among the day's others, the Luau's soup was walked to at
        // ten past two, its pot cleared)
        out.push(Box::new(crate::tasks::town::Foremost(Box::new(crate::tasks::quest::Between { from: 900, to: 1400, task: fair }))));
    }
    // the Luau: a gold-starred thing to eat worth a hundred and sixty gold into its soup, for the governor's best
    // word (an achievement), while that is still to be had
    let soup = i.progress.achievements.iter().any(|a| a.name == "An Unforgettable Soup" && a.earned);
    if let Some(f) = crate::data::calendar::big_festival(&w.clock).filter(|f| f.name == "Luau" && !soup) {
        let all = w.with_stored(i.storage);
        if let Some(item) = all.items().filter(|it| crate::tasks::fest::luau::fit(it)).max_by_key(|it| it.price) {
            let fetch = Box::new(Fetch::optional(vec![(item.bare_id().to_string(), 1)]));
            let luau = Box::new(Sequence { label: crate::tasks::fest::luau::LUAU.to_string(), tasks: vec![fetch, Box::new(crate::tasks::fest::luau::Luau::new(f))] });
            let timed = crate::tasks::quest::Between { from: f.open, to: crate::world::time_of(crate::world::minutes_of(f.close) - 20), task: luau };
            out.push(Box::new(crate::tasks::town::Foremost(Box::new(timed))));
        }
    }
    // a festival with a booth that sells what the collections ask for (a recipe, a scarecrow of the set): walked into
    // in its hours, with gold for at least the recipe
    use crate::tasks::fest::booth::{Booth, BOOTHS, PURSE};
    if let Some(f) = crate::data::calendar::big_festival(&w.clock).filter(|f| BOOTHS.iter().any(|(name, _)| *name == f.name) && w.player.money >= PURSE) {
        let all = w.with_stored(i.storage);
        let wants: Vec<String> =
            economy::RARECROWS.iter().filter(|id| all.count(id) == 0 && mem.recall(&format!("rarecrow_{}", crate::world::item::bare(id))).is_null()).map(|id| id.to_string()).collect();
        // (and what a stall sells by the dozen: the Egg Festival's strawberry seeds)
        let growing: Vec<String> = mem.recall(farming::GROWING).as_array().map(|a| a.iter().filter_map(|v| v.as_str().map(str::to_string)).collect()).unwrap_or_default();
        let bulk = goals::seasons::stall_wants(f.name, &all, i.progress, &growing);
        let timed = crate::tasks::quest::Between { from: f.open, to: crate::world::time_of(crate::world::minutes_of(f.close) - 20), task: Box::new(Booth::new(f, wants).buying(bulk)) };
        out.push(Box::new(crate::tasks::town::Foremost(Box::new(timed))));
    }
    // the town's rounds that can wait (the museum, Clint's geodes and ore, the Community Center's boards) are walked
    // on the town's days only: every morning one or another of them was due, and with them all a day's errands ran
    // from nine to seven, with not a floor of the Mines in it
    if !town_day(&w.clock) {
        out.retain(|t| !TOWN_ROUNDS.iter().any(|round| t.name().starts_with(round)));
    }
    // no trip to the island or the desert on a festival's day with an errand at it: the Luau fell on a day in the
    // desert two years running, the trip left at eleven and came home at eleven, and the soup was never made. (Here,
    // after the festival's errands are planned: asked before they were, the rule found none and did nothing)
    let at_festival = |t: &dyn Task| {
        t.name() == crate::tasks::fest::luau::LUAU
            || t.name() == crate::tasks::fest::FAIR
            || t.name().starts_with(crate::tasks::fest::booth::BOOTH)
            || t.name() == crate::plan::goals::books::SQUID_FEST
    };
    // (nor on the bookseller's day with books of his to buy: he comes two days a season, and on the third year's fall
    // 19th the island took the day while 369,000 gold waited for him; "out of time" at six)
    let at_bookseller = |t: &dyn Task| t.name() == crate::plan::goals::books::BUY;
    // (nor in the week of an order that wants a hundred of a monster's leavings: its hunt is begun by eleven, and
    // the island's morning made Gunther's and Willy's hunts "too late" day after day)
    let hunting = |t: &dyn Task| t.name().starts_with(quests::DROPS_HUNT);
    if out.iter().any(|t| at_festival(t.as_ref()) || at_bookseller(t.as_ref()) || hunting(t.as_ref())) {
        out.retain(|t| t.name() != "a day in the desert" && t.name() != "a day on the island");
    }
    money::morning(i, mem, farm, out)
}

/// Errands in town that lose nothing by waiting a few days, by how their names begin.
const TOWN_ROUNDS: [&str; 4] = ["have Clint break geodes", "donate to the museum", "fill bundles", "shop at Blacksmith"];

/// The days the town's rounds are walked: Tuesdays, Fridays and Sundays, and any day of rain (no watering: the
/// morning is free).
/// (Now the day in three with no trip to the island or the desert: by the weekday, the rounds fell on trip days
/// as often as not, were begun at eight in the evening on the way home, and a rusty cog and a golden mask lay in a
/// chest for a week while the museum, a tenth of Perfection, waited for them.)
pub fn town_day(clock: &crate::world::Clock) -> bool {
    clock.day % 3 == 0
}

/// The task an activity runs as, until `until`.
pub fn activity_task(a: &Activity, until: i64, w: &World) -> Box<dyn Task> {
    match &a.kind {
        Kind::Fish(place) => Box::new(Fishing::new(place, until)),
        Kind::Mine { target, want_ore, lift } => {
            let mut mining = Mining::new(until, *target, *want_ore);
            // (the trip for crystals walks down the upper floors; a hunt starts where its monsters do)
            mining.lift_to = *lift;
            Box::new(mining)
        }
        Kind::Social(visits) => Box::new(Social::new(visits.clone(), until)),
        Kind::Desert { gift, seeds, fish, skull, dive } => {
            let wants = seeds.iter().map(|s| crate::tasks::shop::Want::named(s, crate::tasks::bus::SEED_SAMPLE, 3000)).collect();
            Box::new(crate::tasks::bus::DesertTrip::new(None, gift.clone(), wants, until.max(crate::tasks::bus::TRIP_UNTIL), *fish).skull(*skull).dive(*dive, 0))
        }
        Kind::Forage(round) => Box::new(Forage::new(round.clone(), until)),
        Kind::Spa => Box::new(crate::tasks::upkeep::Soak::new(until)),
        Kind::Meal(n) => {
            let mut tasks: Vec<Box<dyn Task>> = Vec::new();
            tasks.extend(crate::tasks::shop::Shopping::new("Saloon", vec![crate::tasks::shop::Want::id(activities::SALAD, *n, n * activities::SALAD_COST)]).map(|s| Box::new(s) as Box<dyn Task>));
            tasks.push(Box::new(crate::tasks::shop::Feast::new(activities::SALAD, activities::SALAD_ENERGY)));
            Box::new(Sequence { label: format!("a meal of {n} at the Saloon"), tasks })
        }
        Kind::Lumber => {
            // while the house needs wood, it comes from the wild woods: the farm's swings go to weeds and stones
            let place = if w.player.house == 0 && w.count("388") < activities::HOUSE_WOOD { "Forest" } else { "Farm" };
            let mut lumber = Lumber::new(place, until, if w.player.energy() > 0.5 { 0.3 } else { 0.15 });
            // a coop or the house wants wood by the hundred: with stone enough in hand, only trees are cut
            lumber.wood_only = w.count("388") < crate::tasks::livestock::BARN_WOOD && w.count("390") >= crate::tasks::livestock::BARN_STONE;
            Box::new(lumber)
        }
    }
}

/// A round of visits whose gifts wait in the chest fetches them first.
fn with_gifts(a: &Activity, w: &World, storage: Option<&Storage>, keep: &Keep, task: Box<dyn Task>) -> Box<dyn Task> {
    let (Kind::Social(visits), Some(storage)) = (&a.kind, storage) else { return task };
    let mut needs: Vec<(String, i64)> = Vec::new();
    for gift in visits.iter().filter_map(|v| v.gift.as_ref()) {
        match needs.iter_mut().find(|(id, _)| id == gift) {
            Some((_, n)) => *n += 1,
            None => needs.push((gift.clone(), 1)),
        }
    }
    needs.retain(|(id, n)| w.count(id) < *n && storage.items.iter().any(|i| i.is(id)));
    let chosen = visits.iter().filter(|v| v.gift.is_some()).count();
    crate::log_info!(crate::logging::Logger::new("sdvbot.social"), "gifts: {chosen} of {} visits have one; to fetch {needs:?}, {} slots free", visits.len(), w.free_slots());
    if needs.is_empty() {
        return task;
    }
    // each kind of gift wants a slot: room is made first when the pack has too few
    let mut tasks: Vec<Box<dyn Task>> = Vec::new();
    if (w.free_slots().max(0) as usize) < needs.len().min(GIFT_SLOTS) {
        tasks.push(Box::new(Tidy::new(keep.clone(), false)));
    }
    for need in needs.into_iter().take(GIFT_SLOTS) {
        tasks.push(Box::new(Fetch::optional(vec![need])));
    }
    tasks.push(task);
    Box::new(Sequence { label: tasks.last().map_or_else(String::new, |t| t.name()), tasks })
}

/// Furnaces given a quartz to refine in one round, at most; and the refined quartz below which they are.
const QUARTZ_LOADS: usize = 3;
/// Refined quartz kept in stock; furnaces are loaded with quartz only below it.
const QUARTZ_KEPT: i64 = 12;

/// What to have in hand to feed the furnaces: five of an ore and a coal for each, an ore of each kind in turn (the
/// sprinklers want copper, iron and gold alike), then a quartz for one left over.
fn smelting(w: &World, storage: Option<&Storage>, smelting_quest: bool, furnaces: usize) -> Vec<(String, i64)> {
    // copper first while the axe waits for its bars, or the journal's smelting quest is open (copper is what it asks for)
    let all = w.with_stored(storage);
    let copper = smelting_quest || all.count("334") < 5 && all.tool(Tool::Axe).is_some_and(|a| a.level == 0);
    let order = if copper { ["378", "386", "384", "380"] } else { ["386", "384", "380", "378"] };
    let mut needs: Vec<(String, i64)> = Vec::new();
    let mut loads = 0;
    let coal = all.count("382") as usize;
    // the bars the next step of the axe or the pickaxe waits for come first, in every furnace: an ore of each kind
    // in turn made one iron bar a day, and the steel axe (five) waited a week with seventeen ore lying by
    if let Some((bar, wanted)) = economy::tool_bars(&all) {
        let ore = match bar {
            "334" => "378",
            "335" => "380",
            _ => "384",
        };
        let mut short = wanted - all.count(bar);
        while short > 0 && loads < furnaces.min(coal) && all.count(ore) >= (loads as i64 + 1) * 5 {
            match needs.iter_mut().find(|(id, _)| id == ore) {
                Some((_, n)) => *n += 5,
                None => needs.push((ore.to_string(), 5)),
            }
            loads += 1;
            short -= 1;
        }
    }
    // five radioactive ore, once: the bar is one of the shipping collection's last things, and no furnace took the ore
    if all.count("909") >= 5 && all.count("910") == 0 && loads < furnaces.min(coal) {
        needs.push(("909".to_string(), 5));
        loads += 1;
    }
    // refined quartz first while less than a dozen lie by, a furnace or three of it: with ore in the chests by the
    // thousand every furnace was fed ore every day, and for want of one refined quartz the crystal floor and the
    // farm computer (ten of it) stood unmade for years beside four hundred quartz
    if all.count("338") < QUARTZ_KEPT {
        if let Some(quartz) = ["82", "80"].into_iter().find(|q| all.count(q) > 0) {
            // (a furnace in three at most: a farm with one or two still wants its bars first)
            let n = furnaces.min(coal).saturating_sub(loads).min(QUARTZ_LOADS).min(furnaces / 3).min(all.count(quartz) as usize);
            if n > 0 {
                needs.push((quartz.to_string(), n as i64));
                loads += n;
            }
        }
    }
    'feeding: loop {
        let before = loads;
        for ore in order {
            if loads >= furnaces.min(coal) {
                break 'feeding;
            }
            let taken = needs.iter().find(|(id, _)| id == ore).map_or(0, |(_, n)| *n);
            if all.count(ore) >= taken + 5 {
                match needs.iter_mut().find(|(id, _)| id == ore) {
                    Some((_, n)) => *n += 5,
                    None => needs.push((ore.to_string(), 5)),
                }
                loads += 1;
            }
        }
        if loads == before {
            break;
        }
    }
    // and a quartz (a fire quartz gives three), for the refined quartz several recipes want
    // (up to three at a time while under five are by: one a round left the quality sprinklers, a refined quartz each,
    // waiting on it day after day with a hundred quartz in the chest)
    if loads < furnaces.min(coal) && all.count("338") < 5 && !needs.iter().any(|(id, _)| id == "82" || id == "80") {
        if let Some(quartz) = ["82", "80"].into_iter().find(|q| all.count(q) > 0) {
            let n = (furnaces.min(coal) - loads).min(QUARTZ_LOADS).min(all.count(quartz) as usize);
            needs.push((quartz.to_string(), n as i64));
            loads += n;
        }
    }
    if loads > 0 {
        needs.push(("382".to_string(), loads as i64));
    }
    needs
}

/// The next activity block from now, ending by `cap` (hhmm) if given (an errand waits then), or `None` when it is
/// time for the evening.
pub fn next_block(i: &Inputs, log: &mut DayLog, cap: Option<i64>) -> Option<(Box<dyn Task>, String)> {
    let w = i.world;
    // (seeds bought today go in before bed: the day's blocks end an hour sooner for them)
    let early = if farming::seeds_to_plant(w, i.data) { 100 } else { 0 };
    if w.clock.time >= LAST_START - early || log.evening || money::on(i.progress) {
        return None;
    }
    let mut keep = Keep::build(w, i.data, i.progress, i.storage.is_some());
    keep.discount(i.storage);
    // with no room and nothing that can be done about it, only what carries nothing home is left
    let hopeless = w.free_slots() == 0 && log.stayed_full >= 2;
    // the walk to the bin costs hours: only when there is no room at all, or almost none and much to be rid of
    let crowded = w.free_slots() == 0 || (w.free_slots() == 1 && keep.sell(w).len() + keep.trash(w).len() >= 2);
    if crowded && log.last != TIDY && !hopeless && (!log.exhausted.contains(TIDY) || w.free_slots() == 0) {
        log.last = TIDY.to_string();
        return Some((Box::new(Tidy::new(keep, false)), TIDY.to_string()));
    }
    let room_keep = keep.clone();
    let tired = w.player.energy() < 0.2;
    let mut best: Option<(f64, Activity)> = None;
    // (when the block chosen must end for the walk home)
    let mut home_by = minutes_of(HOME_BY);
    // wood in the chest counts: what is gathered for the house need not all be carried
    let all = w.with_stored(i.storage);
    // (not discounted by what the chest holds: a gift is not chosen from what a recipe or bundle waits for there)
    let gift_keep = Keep::build(&all, i.data, i.progress, i.storage.is_some());
    let offered = activities::candidates(&all, i.data, i.progress, i.knobs, &gift_keep);
    let soak = offered.iter().find(|a| a.kind == Kind::Spa && !log.exhausted.contains(&a.label())).cloned();
    for a in offered {
        if w.clock.time < a.from - 100 || w.clock.time >= a.to {
            continue;
        }
        // tired: only what costs no energy
        if tired && !matches!(a.kind, Kind::Social(_) | Kind::Forage(_) | Kind::Spa | Kind::Meal(_)) {
            continue;
        }
        if hopeless && !matches!(a.kind, Kind::Social(_)) {
            continue;
        }
        if log.exhausted.contains(&a.label()) {
            continue;
        }
        if !log.only.is_empty() && !(log.only.contains(&a.kind.name()) && a.value >= quests::QUEST_VALUE) {
            continue;
        }
        // another block of the same kind (fishing anywhere, mining any floor) is worth less than a first
        let repeats = log.kinds.get(a.kind.name()).copied().unwrap_or(0);
        let chest_wood = log.want_chest && a.kind == Kind::Lumber && w.count("388") < CHEST_WOOD;
        // friendship grows only so much a day (a talk, two gifts a week): a day without a round of visits is lost
        // (short of gold, only every third day: the hours fish for the seeds everything else waits on)
        // (from the first fall on, every day whatever the purse: two gifts a week for thirty-odd villagers are ten a
        // day, and a year of every third day left the valley's hearts at three)
        let visits =
            repeats == 0 && matches!(a.kind, Kind::Social(_)) && (!activities::poor(w) || w.clock.day % activities::POOR_VISITS_EVERY == 0 || w.clock.days_played > activities::POOR_VISITS_DAYS);
        // (the more of the round's visits carry a gift, the more it is worth: with six and more, ahead of a hunt or a
        // quest's block, which lose nothing by coming after it; the villagers are out and about only by day)
        let gifts = match &a.kind {
            Kind::Social(round) => round.iter().filter(|v| v.gift.is_some()).count().min(SOCIAL_GIFTS_MOST) as f64,
            _ => 0.0,
        };
        let short = (log.want_scarecrow && all.count("771") < SCARECROW_FIBER) || (log.want_furnace && all.count("390") < FURNACE_STONE);
        let materials = short && a.kind == Kind::Lumber && repeats == 0;
        // a cluttered farm: a block a day goes to clearing it, when the farmer is at home for it (months of trees
        // are not worth a walk home from town and back every day)
        let clean = log.cluttered() && a.kind == Kind::Lumber && repeats < 1 && matches!(w.player.location.as_str(), "Farm" | "FarmHouse");
        let floor = if clean {
            CLEAN_VALUE
        } else if chest_wood {
            CHEST_VALUE
        } else if materials {
            SCARECROW_VALUE
        } else if visits {
            (SOCIAL_DAILY + SOCIAL_GIFT * gifts) * i.knobs.get("social_bias").max(1.0)
        } else {
            0.0
        };
        let v = a.value.max(floor) * REPEAT.powi(repeats as i32);
        // the walk there is time the block does not have: a place an hour off is worth that much less, and not
        // gone to at all for half an hour's work (from the farm at half past eight, "fish at the Mountain until
        // ten" was fifty minutes' walk each way for three casts)
        let walk = a.kind.place().and_then(|p| log.walks.get(p)).copied().unwrap_or(0);
        // (and the walk home after it is the block's too: fishing in town until eleven put the farmer to bed past
        // midnight. A block ends in time to be home by half past eleven)
        // (the walk priced with a fifth more and ten minutes: what is met on the way takes its time too. From the
        // beach at ten to eleven the farmer reached the farm at midnight, and bed at one)
        let back = a.kind.place().and_then(|p| log.home.get(p)).map_or(0, |m| m * 6 / 5 + 10);
        let ends = minutes_of(cap.unwrap_or(HOME_TIME).min(HOME_TIME - early)).min(minutes_of(a.to)).min(minutes_of(w.clock.time) + (a.hours * 60.0) as i64).min(minutes_of(HOME_BY) - back);
        let there = ends - minutes_of(w.clock.time) - walk;
        if (walk > 0 || back > 0) && there < WORTH_THE_WALK {
            continue;
        }
        let v = if walk > 0 { v * there as f64 / (there + walk) as f64 } else { v };
        if best.as_ref().is_none_or(|(b, _)| v > *b) {
            best = Some((v, a));
            home_by = minutes_of(HOME_BY) - back;
        }
    }
    let (_, a) = best?;
    // worn out, and what was chosen is a trip down the Mines: the bathhouse first (it stands beside them, and an hour
    // and a half there fills the bar; the trip is chosen again after). A hunt begun on a quarter of a day's strength
    // was over in two floors.
    let a = match soak {
        Some(soak) if matches!(a.kind, Kind::Mine { .. }) && w.player.energy() < activities::SPA_ENERGY => soak,
        _ => a,
    };
    let end = minutes_of(cap.unwrap_or(HOME_TIME).min(HOME_TIME - early));
    let until = time_of((minutes_of(w.clock.time) + (a.hours * 60.0) as i64).min(minutes_of(a.to)).min(end).min(home_by));
    *log.blocks.entry(a.label()).or_insert(0) += 1;
    *log.kinds.entry(a.kind.name()).or_insert(0) += 1;
    let label = a.label();
    log.last = label.clone();
    let task = if a.kind == Kind::Lumber && log.cluttered() {
        crate::log_info!(crate::logging::Logger::new("sdvbot"), "the farm is cluttered: {} pieces of junk to clear ({} when first counted)", log.junk.1, log.junk.0);
        Box::new(Lumber::clean("Farm", until, if w.player.energy() > 0.5 { 0.25 } else { 0.12 }))
    } else {
        activity_task(&a, until, &all)
    };
    // (down the Mines for a quest with nothing to eat: by the Saloon first, when it is open)
    let task = match activities::provisions(i, activities::PROVISIONS_BY_DAY).filter(|_| matches!(a.kind, Kind::Mine { .. }) && (1130..2000).contains(&w.clock.time)) {
        Some(shop) => Box::new(Sequence { label: task.name(), tasks: vec![shop, task] }) as Box<dyn Task>,
        None => task,
    };
    Some((with_gifts(&a, w, i.storage, &room_keep, task), label))
}

/// The morning's block for a quest off the board ends by then, and is not begun after (hhmm).
const URGENT_UNTIL: i64 = 1600;

/// A quest off the board runs out in two days, and its fish, its monsters or its ore take a block of the day: that
/// block is begun in the morning, ahead of the town's errands. (Left to the hours the errands leave over, a trip for
/// copper began at three in the afternoon, and the quest ran out eleven ore short.)
/// `shops`: when the first of the errands waiting must be begun (its shop shuts): the block ends in time for it.
pub fn urgent_block(i: &Inputs, log: &mut DayLog, shops: Option<i64>) -> Option<(Box<dyn Task>, String)> {
    use crate::data::quests::Ask;
    if log.evening || i.world.clock.time >= URGENT_UNTIL - 100 {
        return None;
    }
    let kinds: Vec<&'static str> = i
        .progress
        .quests
        .open()
        .filter(|q| q.daily && !q.ready())
        .filter_map(|q| match q.ask {
            Ask::Fish => Some("fish"),
            Ask::Slay => Some("mine"),
            Ask::Gather if q.item.as_deref().is_some_and(|item| quests::MINED.contains(&item)) => Some("mine"),
            Ask::Gather => Some("lumber"),
            _ => None,
        })
        // (and the board's order in its last days, with monsters still to slay: its hunt goes ahead of the errands too)
        .chain(quests::rush_kinds(i.progress))
        // (a block of each kind: with the carp caught, the stone Robin asked for the same day was never dug)
        .filter(|kind| !log.urgent.contains(kind))
        .collect();
    if kinds.is_empty() {
        return None;
    }
    log.only = kinds;
    // (an hour before the errand's time: the walk from the Mines to Clint's counter)
    let until = shops.map_or(URGENT_UNTIL, |by| time_of(minutes_of(by) - 60).min(URGENT_UNTIL));
    let block = next_block(i, log, Some(until));
    log.only.clear();
    // (making room first is no block of the quest's: asked again after it)
    if let Some((_, label)) = block.as_ref().filter(|(_, label)| label != TIDY) {
        log.urgent.push(if label.starts_with("fish") {
            "fish"
        } else if label.starts_with("clear") {
            "lumber"
        } else {
            "mine"
        });
    }
    block
}

/// The machines' round, once there is a machine to tend; ore waiting in the chest goes into the furnace with a lump
/// of coal.
fn tend_machines(i: &Inputs, mem: &Memory, keep: &Keep) -> Option<Box<dyn Task>> {
    if MACHINE_KEYS.iter().chain(milestones::MACHINES.iter().map(|m| &m.0)).all(|k| mem.recall(k).is_null()) {
        return None;
    }
    let keep_room = keep.clone();
    let keep = keep.clone();
    // (a stack beyond what is kept by goes into a machine: one kept egg does not hold back the other nine)
    // (and never what the museum still lacks: the first dinosaur egg ever found went into the mayonnaise machine, and
    // the museum's case stayed empty)
    let lacking: Vec<String> = i.progress.museum.missing.iter().map(|id| crate::world::item::bare(id).to_string()).collect();
    let museum: Vec<String> = lacking.iter().cloned().chain(crate::plan::goals::kitchen::unmade_ingredients(i.data, i.progress)).collect();
    let spare_keep = keep.clone();
    let spare_museum = museum.clone();
    // what the raccoons' request is made of goes into its machine before anything else, until the good is had (a keg
    // freed each morning was refilled with starfruit, and the last request's bok choy found "no keg free" for days)
    // (and the ancient fruit to the seed makers alone while the field's seeds are short: see `farming::seeds_first`)
    let stocked = i.world.with_stored(i.storage);
    let mut first = crate::tasks::home::raccoon::machines_first(&i.progress.extra, &stocked);
    first.extend(money::seeds_for(i.progress, &stocked, mem));
    let machines = Box::new(
        Machines::new("Farm", Box::new(move |item| Keep::always(item) || museum.iter().any(|m| m == item.bare_id()) || keep.held_for_others(item.bare_id()) >= item.stack))
            .refilling(Box::new(move |item| {
                if Keep::always(item) || spare_museum.iter().any(|m| m == item.bare_id()) || spare_keep.raccoons_want(item) {
                    return 0;
                }
                (item.stack - spare_keep.held_for_others(item.bare_id())).max(0)
            }))
            .making_room(keep_room.clone())
            .feeding_first(first.clone()),
    );
    let mut tasks: Vec<Box<dyn Task>> = Vec::new();
    if !first.is_empty() {
        tasks.push(Box::new(Fetch::optional(first.iter().map(|(machine, of)| (of.clone(), crate::tasks::craft::first_batch(machine))).collect())));
    }
    let needs = smelting(i.world, i.storage, i.progress.quests.has(crate::data::quests::SMELTING), economy::furnaces(mem));
    // (what is carried already needs no trip to the chest: the fetch finds nothing to take and is done)
    if milestones::from_chest(i.world, i.storage, &needs).is_some_and(|take| !take.is_empty()) {
        tasks.push(Box::new(Fetch::optional(needs)));
    }
    // the machines load only what is carried: one of each spare input waiting in the chests comes along
    for (id, n) in economy::machine_inputs(i.world, i.storage, mem).into_iter().filter(|(id, _)| !lacking.contains(id)) {
        tasks.push(Box::new(Fetch::optional(vec![(id, n)])));
    }
    // (and five magma caps for the dehydrator, once so many are by and no dried mushrooms were ever shipped)
    let caps = i.world.with_stored(i.storage).count("851");
    if !mem.recall("dehydrator").is_null() && i.progress.shipped.is_missing("DriedMushrooms") && caps >= 5 && i.world.count("851") < 5 {
        tasks.push(Box::new(Fetch::optional(vec![("851".to_string(), 5)])));
    }
    // (and ancient fruit for the seed makers, one each)
    let makers = (3..=economy::MOST).filter(|n| !mem.recall(&format!("seedmaker_extra{n}")).is_null()).count() as i64;
    let fruit = crate::plan::keep::ANCIENT_FRUIT;
    if makers > 0 && i.world.with_stored(i.storage).count(fruit) > i.world.count(fruit) && i.world.count(fruit) < makers {
        tasks.push(Box::new(Fetch::optional(vec![(fruit.to_string(), makers)])));
    }
    // (and five grapes, for raisins)
    if !mem.recall("dehydrator").is_null() && i.progress.shipped.is_missing("Raisins") && i.world.with_stored(i.storage).count("398") >= 5 && i.world.count("398") < 5 {
        tasks.push(Box::new(Fetch::optional(vec![("398".to_string(), 5)])));
    }
    if tasks.is_empty() {
        return Some(machines);
    }
    // (with room for what is fetched: after the morning's harvest the pack is full)
    tasks.insert(0, Box::new(Tidy::with_room(keep_room, economy::MACHINE_ROOM)));
    tasks.push(machines);
    Some(Box::new(Sequence { label: "tend the machines".to_string(), tasks }))
}

/// The evening: tend the machines again, ship (and store what crowds the backpack), bed.
pub fn evening(i: &Inputs, mem: &Memory) -> Vec<Box<dyn Task>> {
    if let Some(tasks) = money::evening(i, mem) {
        return tasks;
    }
    let mut keep = Keep::build(i.world, i.data, i.progress, i.storage.is_some());
    let mut out: Vec<Box<dyn Task>> = Vec::new();
    // (a furnace fed twice a day makes two bars; but not begun late: the round of thirty machines is an hour and more,
    // and from half past nine it ended in bed after midnight, night after night; and before the planting, which ran
    // to midnight and sent the round walking the farm in the dark until two)
    if i.world.clock.time < MACHINES_EVENING_BY {
        out.extend(tend_machines(i, mem, &keep));
    }
    // seeds bought today go into the ground (and get their water) before bed, while there is evening left for it
    if i.world.clock.time < farming::LAST_PLANTING && farming::seeds_to_plant(i.world, i.data) {
        out.push(Box::new(Chores::new(farming::LAST_PLANTING)));
    }
    // tomorrow's floors of the Mines are paid for in health: on the way home, salads from the Saloon
    if let Some(shop) = activities::provisions(i, activities::PROVISIONS) {
        out.insert(0, shop);
    }
    // a first one of each thing the chest holds goes out with the day's goods, for the shipping collection
    let mut samples = i.storage.map(|s| keep.samples(i.world, s)).unwrap_or_default();
    // and what the chest holds beyond any use goes with them
    if let Some(s) = i.storage {
        for (id, n) in keep.surplus(i.data, i.progress, i.world.clock.season, s) {
            match samples.iter_mut().find(|(o, _)| *o == id) {
                Some((_, m)) => *m = n,
                None => samples.push((id, n)),
            }
        }
    }
    samples.truncate(i.world.free_slots().max(0) as usize);
    if !samples.is_empty() {
        out.push(Box::new(Fetch::new(samples)));
    }
    keep.discount(i.storage);
    out.push(Box::new(Tidy::new(keep, true)));
    // strength left at bedtime is lost: with the day's goods put away, it goes on the farm's junk
    if junk_now(mem, i.world).1 >= CLUTTER_LEAST && i.world.clock.time < CLEAN_EVENING_UNTIL - 30 && i.world.player.energy() > CLEAN_EVENING_RESERVE * 2.0 {
        out.push(Box::new(Lumber::clean("Farm", CLEAN_EVENING_UNTIL, CLEAN_EVENING_RESERVE)));
    }
    out.push(Box::new(Sleep::new()));
    out
}

/// Seeds lying in the chests that can still ripen if sown today (and are no trellis crop's): what the chores take along.
fn stored_seeds(w: &World, data: &GameData, storage: Option<&Storage>) -> Vec<(String, i64)> {
    let all = w.with_stored(storage);
    let sown = |it: &crate::world::Item| {
        it.is_seed() && data.crops.by_seed(it.bare_id()).is_some_and(|c| !c.trellis && c.grows_in(w.clock.season) && c.harvests(c.days_available(w.clock.season, w.clock.day), 0.0) > 0)
    };
    let mut out: Vec<(String, i64)> = Vec::new();
    for it in all.items().filter(|it| sown(it)) {
        let id = it.bare_id().to_string();
        if w.count(&id) < all.count(&id) && !out.iter().any(|(x, _)| *x == id) {
            out.push((id.clone(), all.count(&id)));
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn inputs_world(time: i64, stamina: f64) -> World {
        World::parse(&json!({
            "ready": true,
            "time": {"time": time, "day": 6, "season": "spring"},
            "player": {"location": "Farm", "stamina": stamina, "max_stamina": 270, "deepest_mine": 0},
            "inventory": [{"slot": 0, "id": "(T)Pickaxe", "type": "tool", "tool": "Pickaxe"}, {"slot": 1, "id": "(T)FishingRod", "type": "tool", "tool": "FishingRod"}]
        }))
    }

    #[test]
    fn blocks_until_the_evening() {
        let data = GameData::default();
        let progress = Progress::parse(&json!({"fish": {"missing": []}, "monsters": [{"key": "Slimes", "count": 1000}]}));
        let knobs = Knobs::default();
        let w = inputs_world(1200, 270.0);
        let i = Inputs { world: &w, storage: None, data: &data, progress: &progress, knobs: &knobs };
        let mut log = DayLog::default();
        let (task, label) = next_block(&i, &mut log, None).unwrap();
        assert!(!task.name().is_empty());
        assert_eq!(log.blocks.get(&label), Some(&1));
        let late = inputs_world(2210, 270.0);
        let i = Inputs { world: &late, storage: None, data: &data, progress: &progress, knobs: &knobs };
        assert!(next_block(&i, &mut log, None).is_none());
    }

    #[test]
    fn tired_means_no_mining() {
        let data = GameData::default();
        let progress = Progress::default();
        let knobs = Knobs::default();
        let w = inputs_world(1200, 20.0);
        let i = Inputs { world: &w, storage: None, data: &data, progress: &progress, knobs: &knobs };
        let mut log = DayLog::default();
        let (_, label) = next_block(&i, &mut log, None).unwrap();
        assert!(label.starts_with("forage") || label.starts_with("visit"), "{label}");
    }

    #[test]
    fn spare_milk_goes_to_the_press() {
        let milk = crate::world::Item::parse(&json!({"id": "(O)184", "type": "object", "stack": 3})).unwrap();
        let chest = Storage { at: (1, 1), items: vec![milk], ..Default::default() };
        let mut mem = Memory::load(None);
        assert!(economy::machine_inputs(&World::default(), Some(&chest), &mem).is_empty(), "no press standing");
        mem.note("cheese_press", json!([1, 2]));
        assert_eq!(economy::machine_inputs(&World::default(), Some(&chest), &mem), vec![("184".to_string(), 1)]);
    }

    #[test]
    fn what_waits_in_the_chest_is_fetched() {
        let w = World::parse(&json!({"player": {"backpack": 12}, "inventory": [{"slot": 0, "id": "(T)Hoe", "type": "tool", "tool": "Hoe"}]}));
        let stored = |id: &str, n: i64| crate::world::Item::parse(&json!({"id": id, "type": "object", "stack": n})).unwrap();
        let chest = Storage { at: (1, 1), items: vec![stored("(O)378", 12), stored("(O)382", 3), stored("(O)66", 2)], ..Default::default() };
        assert_eq!(smelting(&w, Some(&chest), false, 1), vec![("378".to_string(), 5), ("382".to_string(), 1)]);
        assert!(smelting(&w, None, false, 1).is_empty());
        // more furnaces: a load of each ore in turn while there is ore, then a quartz to refine
        let more = Storage { at: (1, 1), items: vec![stored("(O)378", 12), stored("(O)380", 5), stored("(O)382", 9), stored("(O)80", 2)], ..Default::default() };
        assert_eq!(smelting(&w, Some(&more), false, 2), vec![("380".to_string(), 5), ("378".to_string(), 5), ("382".to_string(), 2)]);
        // (with three furnaces and more, one in three refines quartz first while little refined quartz lies by)
        assert_eq!(smelting(&w, Some(&more), false, 3), vec![("80".to_string(), 1), ("380".to_string(), 5), ("378".to_string(), 5), ("382".to_string(), 3)]);
        assert_eq!(smelting(&w, Some(&more), false, 4), vec![("80".to_string(), 1), ("380".to_string(), 5), ("378".to_string(), 10), ("382".to_string(), 4)]);
        let visits = vec![crate::tasks::social::Visit::new("Abigail", Some("66".to_string()))];
        let a = Activity { kind: Kind::Social(visits), value: 1.0, hours: 2.0, from: 900, to: 2000 };
        let task = with_gifts(&a, &w, Some(&chest), &Keep::default(), activity_task(&a, 1200, &w));
        assert_eq!(task.name(), "visit Abigail");
    }

    #[test]
    fn the_evening_ends_in_bed() {
        let data = GameData::default();
        let progress = Progress::default();
        let knobs = Knobs::default();
        let w = inputs_world(2300, 100.0);
        let i = Inputs { world: &w, storage: None, data: &data, progress: &progress, knobs: &knobs };
        let tasks = evening(&i, &Memory::load(None));
        assert_eq!(tasks.last().unwrap().name(), "go to bed");
        assert!(!tasks.iter().any(|t| t.name().starts_with("chores")), "no seeds carried, and too late to plant");
    }
}
