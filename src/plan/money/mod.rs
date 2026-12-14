//! The money phase: with Perfection whole, the farm's gold is all that is left to grow, and the day is planned for
//! nothing else. The fields go over to ancient fruit (it bears every week and is planted once: its fruit goes through
//! the seed makers until every field is full of it), the fruit is made into wine and jelly in halls of machines (the
//! cellar, then sheds Robin raises one after another, a hundred and thirty machines each), and the rest of the old
//! day (the visits, the quests, the dives in the cavern) is left out: a day with nothing ripe is slept through.

pub mod sheds;

use std::collections::HashMap;

use crate::data::extra::Hall;
use crate::data::perfection::Progress;
use crate::plan::keep::{Keep, ANCIENT_FRUIT, ANCIENT_SEEDS};
use crate::plan::Inputs;
use crate::tasks::craft::Craft;
use crate::tasks::shop::{Shopping, Want};
use crate::tasks::upkeep::{Fetch, Tidy};
use crate::tasks::works::{Furnish, Tend, ROOM};
use crate::tasks::{plot, Memory, Sequence, Task};
use crate::world::{Grid, Season, World};

/// The log of the money phase.
const LOG: crate::logging::Logger = crate::logging::Logger::new("sdvbot.money");

/// Is gold all that is left to play for? (Perfection whole: the collections, the friends and the clock are done.)
pub fn on(progress: &Progress) -> bool {
    progress.breakdown().percent() >= 99.99
}

/// The old morning's errands that still earn their time, by how their names begin: the animals, the field and the
/// machines standing on the farm, the greenhouse and the tappers.
const KEPT: [&str; 9] = [
    "tend the animals",
    "chores on the",
    "tend the machines",
    "empty the Junimo huts",
    "tend the greenhouse's ancient fruit",
    "set a tapper on a tree",
    "shop at AnimalShop",
    "buy coal for the furnaces",
    "make room",
];

/// Is this errand of the old morning kept in the money phase?
pub fn keeps(name: &str) -> bool {
    KEPT.iter().any(|k| name.starts_with(k)) || name == ISLE
}

/// The island's day in the money phase: its field of ancient fruit alone.
pub const ISLE: &str = "a day on the island";
/// Where the day the island's field was last gone to is noted.
pub const ISLE_DAY: &str = "money_isle_day";
/// Days between two visits to the island's field (its fruit bears every seventh).
pub const ISLE_EVERY: i64 = 7;

/// What is never sold in the money phase: the ancient fruit (the machines' and the seed makers') and its seeds.
pub fn keep(counts: &mut HashMap<String, i64>, for_machines: &mut HashMap<String, i64>, progress: &Progress) {
    if on(progress) {
        counts.insert(ANCIENT_FRUIT.to_string(), ALL);
        for_machines.insert(ANCIENT_FRUIT.to_string(), ALL);
        counts.insert(ANCIENT_SEEDS.to_string(), ALL);
        // (and the speed-gro bought for the sowing: two thousand of it, bought in winter, went into the bin that evening)
        counts.insert(SPEED_GRO.to_string(), ALL);
    }
}

/// "All of it", as a count kept.
const ALL: i64 = 1_000_000;

/// A machine the halls are filled with.
struct Make {
    /// its recipe
    recipe: &'static str,
    /// its qualified item id
    item: &'static str,
}

/// The seed maker: an ancient fruit into one to three seeds.
const SEED_MAKER: Make = Make { recipe: "Seed Maker", item: "(BC)25" };
/// The keg: a fruit into wine, three times its price, in a week.
const KEG: Make = Make { recipe: "Keg", item: "(BC)12" };
/// The preserves jar: a fruit into jelly, twice its price and fifty, in under three days.
const JAR: Make = Make { recipe: "Preserves Jar", item: "(BC)15" };

/// Seed makers kept in all while the fields are short of seed.
const SEED_MAKERS: i64 = 36;
/// Machines made and set down in a day at most (a shed's worth).
const MAKE_A_DAY: i64 = 140;
/// Gold never spent on machines and their materials.
const RESERVE: i64 = 300_000;
/// What a preserves jar's wood, stone and coal cost at Robin's and Clint's, about.
const JAR_GOLD: i64 = 9_000;
/// Free machine tiles guessed for a hall not yet walked: the cellar, a big shed.
const GUESS: [(&str, i64); 2] = [("Cellar", 60), ("Big Shed", 120)];
/// Tiles of the greenhouse's bed of ancient fruit.
const GLASS_TILES: i64 = 114;
/// Rounds of the seed makers in a day at most.
const SEED_ROUNDS: i64 = 6;
/// A seed maker is a round of twenty minutes: the hall's are gone round again while they are this close to done.
const SEED_ROUND: i64 = 30;

/// The halls machines go in: Robin's big sheds, finished. (Not the cellar yet: the farmhouse's door "stays shut" to
/// a farmer come with machines for it, five afternoons of five, for a reason still to be found.)
pub fn halls(progress: &Progress) -> Vec<&Hall> {
    progress.extra.works.halls.iter().filter(|h| h.days == 0 && h.building == "Big Shed").collect()
}

/// Free machine tiles of a hall: as its last visit counted them, else a guess by its kind.
fn room(mem: &Memory, hall: &Hall) -> i64 {
    let noted = mem.recall(ROOM)[hall.location.as_str()].as_i64();
    let kind = if hall.building.is_empty() { hall.location.as_str() } else { hall.building.as_str() };
    noted.unwrap_or_else(|| (GUESS.iter().find(|(k, _)| *k == kind).map_or(0, |(_, n)| *n) - hall.standing()).max(0))
}

/// Ancient fruit standing: on the farm's field, on the island's and under the glass.
pub fn plants(mem: &Memory) -> (i64, i64, i64) {
    let field = mem.recall(crate::plan::farming::GROWING).as_array().map_or(0, |a| a.iter().filter(|s| s.as_str() == Some(ANCIENT_SEEDS)).count() as i64);
    // (each bed's note counts every plant of the crop standing on the island when it was tended: the last says it)
    let isle = crate::plan::goals::isle::MONEY_BEDS.iter().map(|(_, plants, _)| mem.recall(plants).as_i64().unwrap_or(0)).max().unwrap_or(0);
    let glass = mem.recall(crate::tasks::town::glass::ANCIENT_KEY).as_i64().unwrap_or(0);
    (field, isle, glass)
}

/// Ancient seeds the fields still want beyond those in stock: the farm's plot (all of it again each spring: the
/// winter kills what stands there), the island's field and the greenhouse's bed.
pub fn seeds_short(stocked: &World, mem: &Memory) -> i64 {
    let (field, isle, glass) = plants(mem);
    let plot = plot::from_json(mem.recall("plot")).len() as i64;
    // (from the fall on the field's seeds are next spring's: what stands now dies with the first frost)
    let farm = match stocked.clock.season {
        Season::Spring | Season::Summer => (plot - field).max(0),
        _ => plot,
    };
    let isle_tiles: i64 = crate::plan::goals::isle::MONEY_BEDS.iter().map(|(bed, _, _)| crate::plan::goals::isle::bed_tiles(bed)).sum();
    let isle_room = (isle_tiles - isle).max(0);
    let glass_room = (GLASS_TILES - glass).max(0);
    (farm + isle_room + glass_room - stocked.count(ANCIENT_SEEDS)).max(0)
}

/// The seed makers' share of the farm's own round of machines: the ancient fruit, while seeds are short.
pub fn seeds_first(stocked: &World, mem: &Memory) -> Vec<(String, String)> {
    (seeds_short(stocked, mem) > 0).then(|| ("Seed Maker".to_string(), ANCIENT_FRUIT.to_string())).into_iter().collect()
}

/// The seed makers' share of the farm's round of machines, in the money phase or before it.
pub fn seeds_for(progress: &Progress, stocked: &World, mem: &Memory) -> Vec<(String, String)> {
    if on(progress) {
        seeds_first(stocked, mem)
    } else {
        crate::plan::farming::seeds_first(stocked, mem)
    }
}

/// The field's round goes on until this hour (hhmm) in the money phase: everything ripe is reaped by the farmer.
const CHORES_UNTIL: i64 = 2000;
/// What the day's one errand is called in the money phase.
pub const ROUND: &str = "the day's round";
/// The old morning's errands in the order the round does them, by how their names begin: the animals while they are
/// still indoors; (the shops and the sowing;) the island on its day, the greenhouse (and the field's own round); (the
/// halls' errands;) the huts and the tappers; then the machines standing on the field.
const EARLY: [&str; 1] = ["tend the animals"];
/// ... after the shops and the sowing.
const MID: [&str; 2] = ["empty the Junimo huts", "set a tapper on a tree"];
/// ... after the shops.
const LATE: [&str; 3] = ["shop at AnimalShop", "buy coal for the furnaces", "tend the machines"];

/// Days a crop may stand ripe before it is reaped whatever share of the field is ripe with it.
const RIPE_WAIT: i64 = 2;
/// Things lying on the farm (the pigs' truffles) for which the field's round is made.
const FORAGE_ROUND: i64 = 40;
/// Days without the field's round at most.
const ROUND_EVERY: i64 = 7;
/// Where the day a place's crop was first seen ripe is noted (by the place's name after it).
const RIPE_SINCE: &str = "money_ripe:";
/// Where the day of the field's last round is noted.
const FIELD_DAY: &str = "money_field_day";
/// Where a day of rest is noted (its number): nothing ripe, nothing ready, nothing to buy.
const REST: &str = "money_rest";

/// Is a place's crop to be reaped today? When four fifths of what stands there is ripe, or some of it has stood
/// ripe two days: a field sown over three days is reaped in one, and bears again all together a week on.
pub fn reap_due(works: &crate::data::extra::Works, mem: &mut Memory, place: &str, today: i64) -> bool {
    let ripe = works.ripe.get(place).copied().unwrap_or(0);
    let key = format!("{RIPE_SINCE}{place}");
    if ripe <= 0 {
        mem.forget(&key);
        return false;
    }
    let since = mem.recall(&key).as_i64().filter(|d| *d <= today).unwrap_or(today);
    mem.note(&key, serde_json::json!(since));
    ripe * 5 >= works.crops.get(place).copied().unwrap_or(0) * 4 || today - since >= RIPE_WAIT
}

/// Is today a day of rest (the morning found nothing to do)?
pub fn resting(mem: &Memory) -> bool {
    mem.recall(REST).as_i64() == Some(mem.day)
}

/// The evening as the money phase has it: the day's goods shipped, and bed; on a day of rest, bed alone.
pub fn evening(i: &Inputs, mem: &Memory) -> Option<Vec<Box<dyn Task>>> {
    if !on(i.progress) {
        return None;
    }
    let keep = Keep::build(i.world, i.data, i.progress, i.storage.is_some());
    let mut out: Vec<Box<dyn Task>> = Vec::new();
    if !resting(mem) || !keep.sell(i.world).is_empty() {
        out.push(Box::new(Tidy::new(keep, true)));
    }
    out.push(Box::new(crate::tasks::upkeep::Sleep::new()));
    Some(out)
}

/// The morning as the money phase has it: one round, in a fixed order, of the old morning's errands that still earn
/// and the phase's own; and only those with something to do today. A field of ancient fruit bears once a week and a
/// jar is three days at its jelly: most days nothing is ripe and nothing ready, and the farmer goes back to bed (the
/// night is four seconds of the wall's clock, a day walked through is thirty).
/// (Left to the day's usual ordering, the things every errand would want from the chests were packed at six, the
/// pack was full until evening, and not a machine was made.)
pub fn morning(i: &Inputs, mem: &mut Memory, farm: Option<&Grid>, mut out: Vec<Box<dyn Task>>) -> Vec<Box<dyn Task>> {
    if !on(i.progress) {
        return out;
    }
    let w = i.world;
    let today = w.clock.days_played;
    let works = &i.progress.extra.works;
    out.retain(|t| keeps(&t.name()) && !t.name().starts_with("chores on the"));
    let isle = out.iter().any(|t| t.name() == ISLE);
    if isle {
        mem.note(ISLE_DAY, serde_json::json!(today));
    }
    // what is ripe: the field's round is made for it, for the pigs' truffles lying about, and once a week whatever
    let glass = reap_due(works, mem, "Greenhouse", today);
    let field_ripe = reap_due(works, mem, "Farm", today);
    let last = mem.recall(FIELD_DAY).as_i64().filter(|d| *d <= today).unwrap_or(0);
    let chores = field_ripe || works.forage >= FORAGE_ROUND || today - last >= ROUND_EVERY;
    let harvest = chores || glass || isle;
    let keep = Keep::build(w, i.data, i.progress, i.storage.is_some());
    let (halls, shops, field) = errands(i, mem, farm, &keep, harvest);
    let mut take = |names: &[&str]| -> Vec<Box<dyn Task>> {
        let mut taken = Vec::new();
        for name in names {
            let (these, rest): (Vec<_>, Vec<_>) = std::mem::take(&mut out).into_iter().partition(|t| t.name().starts_with(name));
            taken.extend(these);
            out = rest;
        }
        taken
    };
    let (animals, island, greenhouse, mid, late) = (take(&EARLY), take(&[ISLE]), take(&["tend the greenhouse's ancient fruit"]), take(&MID), take(&LATE));
    // (the counters are walked to for their own sake only while the halls are short of machines for the fruit;
    // else on a day there is other work)
    let (field_plants, isle_plants, glass_plants) = plants(mem);
    let machines = works.count(KEG.recipe).0 + works.count(JAR.recipe).0;
    let short_of_machines = machines * 2 < field_plants + isle_plants + glass_plants;
    let work = chores || isle || glass || !field.is_empty() || !halls.is_empty() || (!shops.is_empty() && short_of_machines);
    if !work {
        mem.note(REST, serde_json::json!(mem.day));
        crate::log_info!(LOG, "a day of rest: nothing ripe ({:?} of {:?}), nothing ready in the halls, nothing to sow", works.ripe, works.crops);
        return Vec::new();
    }
    let mut round: Vec<Box<dyn Task>> = Vec::new();
    if chores {
        round.extend(animals);
    }
    // (the counters first: Robin's shuts at five and Clint's at four, and a hall's round is hours)
    round.extend(shops);
    // (then the sowing, while there is seed for bare ground: a day in the ground sooner is a seventh of a harvest)
    round.extend(field);
    // (then what is ripe is reaped, on the island, under the glass and on the field, and goes into the halls' machines
    // the same day)
    round.extend(island);
    if glass {
        round.extend(greenhouse);
    }
    if chores {
        mem.note(FIELD_DAY, serde_json::json!(today));
        round.push(Box::new(crate::tasks::farm::Chores::new(CHORES_UNTIL)));
    }
    round.extend(halls);
    if chores {
        round.extend(mid);
        round.extend(late);
        round.extend(out);
    }
    round.retain(|t| !t.shut_today(&w.clock));
    crate::log_info!(LOG, "the round: {}", round.iter().map(|t| t.name()).collect::<Vec<_>>().join("; "));
    vec![Box::new(crate::tasks::works::round::Round::new(ROUND, round))]
}

/// The money phase's own errands of a morning: the halls tended and filled, the stock bought, the next shed ordered.
/// (Those done in the halls, those done at the shops' counters, and the field's sowing.)
/// `harvest`: fruit is reaped today, before the halls are gone to.
pub fn errands(i: &Inputs, mem: &mut Memory, farm: Option<&Grid>, keep: &Keep, harvest: bool) -> (Vec<Box<dyn Task>>, Vec<Box<dyn Task>>, Vec<Box<dyn Task>>) {
    let w = i.world;
    let all = w.with_stored(i.storage);
    let works = &i.progress.extra.works;
    let halls = halls(i.progress);
    let short = seeds_short(&all, mem);
    let (field, isle, glass) = plants(mem);
    let fruit = all.count(ANCIENT_FRUIT);
    let mut out: Vec<Box<dyn Task>> = Vec::new();
    // the halls' machines tended: what is ready taken, the empty ones loaded with ancient fruit (the seed makers
    // first while the fields want seed: a fruit there is two plants, a fruit a week each)
    let mut left = fruit;
    for hall in &halls {
        let (makers, _, _) = hall.count(SEED_MAKER.recipe);
        let (_, kegs_ready, kegs_empty) = hall.count(KEG.recipe);
        let (_, jars_ready, jars_empty) = hall.count(JAR.recipe);
        let ready: i64 = hall.machines.iter().map(|(_, m)| m.ready).sum();
        // (the kegs and jars first, a fruit each; the seed makers what is left, a day's rounds of it at most)
        let fruit_id = format!("(O){ANCIENT_FRUIT}");
        let mut feeds: Vec<(String, String)> = vec![(KEG.recipe.to_string(), fruit_id.clone()), (JAR.recipe.to_string(), fruit_id.clone())];
        // (on a day of reaping the fruit is not in stock yet: as much as the hall's machines could take is asked for)
        let (kegs_all, jars_all) = (hall.count(KEG.recipe).0, hall.count(JAR.recipe).0);
        let mut take = if harvest { kegs_all + jars_all } else { left.min(kegs_ready + kegs_empty + jars_ready + jars_empty) };
        let seeding = short > 0 && makers > 0;
        if seeding {
            feeds.push((SEED_MAKER.recipe.to_string(), fruit_id));
            // (two seeds a fruit, about: half as many fruit as seeds wanted, and no more than a day's rounds take)
            take += (left - take).max(0).min(short / 2 + 1).min(makers * SEED_ROUNDS);
        }
        left = (left - take).max(0);
        // (what is ready is taken when there is fruit to put in its place, today's or the stock's: a hall of jars
        // done and no fruit until the week's reaping loses nothing by waiting for it)
        if take == 0 || !(harvest || fruit > 0) {
            continue;
        }
        let _ = ready;
        let mut tasks: Vec<Box<dyn Task>> = vec![Box::new(Tidy::with_room(keep.clone(), 6))];
        if take > 0 {
            tasks.push(Box::new(Fetch::optional(vec![(ANCIENT_FRUIT.to_string(), take)])));
        }
        let tend = Tend::new(&hall.location, feeds);
        tasks.push(Box::new(if seeding { tend.again_within(SEED_ROUND) } else { tend }));
        out.push(Box::new(Sequence { label: format!("tend the hall in {}", hall.location), tasks }));
    }
    // more machines, made of what is in stock and set down where a hall has room: seed makers while seed is short,
    // kegs as the oak resin allows, jars for the fruit the kegs cannot take
    let standing = |kind: &str| works.count(kind).0;
    let mut rooms: Vec<(&Hall, i64)> = halls.iter().map(|h| (*h, room(mem, h))).collect();
    let free: i64 = rooms.iter().map(|(_, n)| n).sum();
    let makers_wanted = if short > 0 { (SEED_MAKERS - standing(SEED_MAKER.recipe)).max(0) } else { 0 };
    let kegs_wanted = all.count("725");
    // (a machine for every plant standing or to be sown: each bears a fruit a week)
    let fruit_a_week = field + isle + glass + all.count(ANCIENT_SEEDS);
    // (a jar is done in under three days: tended as it comes ready, it takes two fruit a week)
    let jars_wanted = ((fruit_a_week - standing(KEG.recipe) - kegs_wanted) / 2 - standing(JAR.recipe)).max(0).min((w.player.money - RESERVE).max(0) / JAR_GOLD);
    let mut spoken: HashMap<String, i64> = HashMap::new();
    let mut made = 0;
    for (make, wanted) in [(&SEED_MAKER, makers_wanted), (&KEG, kegs_wanted), (&JAR, jars_wanted)] {
        let Some(recipe) = i.data.recipes.get(make.recipe, false).filter(|_| i.progress.known_crafting.iter().any(|r| r == make.recipe)) else { continue };
        let mut wanted = wanted.min(MAKE_A_DAY - made);
        for (hall, space) in rooms.iter_mut() {
            // (what the stock makes, less what this morning's other machines are made of)
            let can = recipe.ingredients.iter().map(|(id, per)| (crate::data::recipes::Recipe::have(&all, id) - spoken.get(id).copied().unwrap_or(0)) / (*per).max(1)).min().unwrap_or(0);
            let n = wanted.min(*space).min(can);
            if n <= 0 {
                continue;
            }
            let needs: Vec<(String, i64)> = recipe.ingredients.iter().map(|(id, per)| (id.clone(), per * n)).collect();
            for (id, k) in &needs {
                *spoken.entry(id.clone()).or_insert(0) += k;
            }
            let slots: i64 = needs.iter().map(|(_, k)| (k + 998) / 999).sum::<i64>() + 2;
            crate::log_info!(LOG, "{n} more {} for {} ({space} tiles free there, {wanted} wanted)", make.recipe, hall.location);
            let tasks: Vec<Box<dyn Task>> =
                vec![Box::new(Tidy::with_room(keep.clone(), slots)), Box::new(Fetch::new(needs)), Box::new(Craft::new(make.recipe, false, n)), Box::new(Furnish::new(&hall.location, make.item))];
            out.push(Box::new(Sequence { label: format!("set up {n} {} in {}", make.recipe, hall.location), tasks }));
            *space -= n;
            wanted -= n;
            made += n;
        }
    }
    // the stock for tomorrow's machines and Robin's next shed, bought today; and the shed ordered
    let jars_next = (jars_wanted - made).clamp(0, MAKE_A_DAY).min((free - made).max(0));
    let order = sheds::order(i, mem, farm);
    let (shed_wood, shed_stone) = order.as_ref().map_or((0, 0), |o| (o.wood, o.stone));
    let have = |id: &str| all.count(id) - spoken.get(id).copied().unwrap_or(0);
    let wood = (shed_wood + 50 * jars_next + 30 * kegs_wanted.min(free) + WOOD_BY - have("388")).max(0);
    let stone = (shed_stone + 40 * jars_next + STONE_BY - have("390")).max(0);
    let coal = (8 * jars_next + 10 * makers_wanted + COAL_BY - have("382")).max(0);
    let year2 = w.clock.year >= 2;
    let (wood_price, stone_price, coal_price) = if year2 { (50, 100, 250) } else { (10, 20, 150) };
    let purse = (w.player.money - RESERVE - order.as_ref().map_or(0, |o| o.gold)).max(0);
    let wood = wood.min(STACKS * 999).min(purse / wood_price);
    let stone = stone.min(STACKS * 999).min((purse - wood * wood_price).max(0) / stone_price);
    let wants: Vec<Want> = [("(O)388", wood, wood_price), ("(O)390", stone, stone_price)].into_iter().filter(|(_, n, _)| *n >= LEAST).map(|(id, n, price)| Want::id(id, n, n * price * 2)).collect();
    let mut shops: Vec<Box<dyn Task>> = Vec::new();
    shops.extend(sheds::errand(order, wants, keep, works.robin_busy));
    let coal = coal.min(999).min((purse - wood * wood_price - stone * stone_price).max(0) / coal_price);
    if coal >= LEAST {
        if let Some(shop) = Shopping::new("Blacksmith", vec![Want::id("(O)382", coal, coal * coal_price * 2)]) {
            shops.push(Box::new(Sequence { label: shop.name(), tasks: vec![Box::new(Tidy::with_room(keep.clone(), 2)), Box::new(shop)] }));
        }
    }
    if w.clock.time <= 700 {
        crate::log_info!(
            LOG,
            "ancient fruit: {field} plants on the field, {isle} on the island (its beds are {} of the {} tiles there that take a crop), {glass} under the glass; {fruit} fruit and {} seeds in stock, {short} seeds short; machines: {} kegs, {} jars, {} seed makers; halls {:?}",
            crate::plan::goals::isle::MONEY_BEDS.iter().map(|(bed, _, _)| crate::plan::goals::isle::bed_tiles(bed)).sum::<i64>(),
            crate::data::almanac::island::west_tiles(),
            all.count(ANCIENT_SEEDS),
            standing(KEG.recipe),
            standing(JAR.recipe),
            standing(SEED_MAKER.recipe),
            rooms.iter().map(|(h, n)| (h.location.as_str(), h.standing(), *n)).collect::<Vec<_>>()
        );
    }
    // the field sown with every seed in stock, spring and summer, deluxe speed-gro under each (a quarter off the four
    // weeks to the first fruit: two harvests more in the year); the speed-gro bought at Pierre's from winter's end
    let mut field: Vec<Box<dyn Task>> = Vec::new();
    let seeds = all.count(ANCIENT_SEEDS);
    let sowing = matches!(w.clock.season, Season::Spring | Season::Summer);
    let bare = (plot::from_json(mem.recall("plot")).len() as i64 - plants(mem).0).max(0);
    let to_sow = seeds.min(bare);
    let ahead = w.clock.season == Season::Winter && w.clock.day >= SPEED_GRO_FROM;
    let speed_gro = (to_sow - all.count(SPEED_GRO)).min((w.player.money - RESERVE).max(0) / SPEED_GRO_PRICE);
    if (sowing || ahead) && speed_gro >= LEAST {
        if let Some(shop) = Shopping::new("SeedShop", vec![Want::id(&format!("(O){SPEED_GRO}"), speed_gro, speed_gro * SPEED_GRO_PRICE * 2)]) {
            shops.push(Box::new(Sequence { label: shop.name(), tasks: vec![Box::new(Tidy::with_room(keep.clone(), 4)), Box::new(shop)] }));
        }
    }
    if sowing && to_sow > 0 {
        let fetch = Fetch::optional(vec![(ANCIENT_SEEDS.to_string(), to_sow), (SPEED_GRO.to_string(), to_sow)]);
        let sow = crate::tasks::works::field::Sow::new(&format!("(O){ANCIENT_SEEDS}"), Some(&format!("(O){SPEED_GRO}")), SOW_UNTIL);
        field.push(Box::new(Sequence { label: "sow the field".to_string(), tasks: vec![Box::new(Tidy::with_room(keep.clone(), 5)), Box::new(fetch), Box::new(sow)] }));
    }
    (out, shops, field)
}

/// Deluxe speed-gro: a quarter off a crop's growing time.
const SPEED_GRO: &str = "466";
/// What Pierre asks for one from the second year.
const SPEED_GRO_PRICE: i64 = 150;
/// The winter day from which next spring's speed-gro is bought.
const SPEED_GRO_FROM: i64 = 20;
/// The hour (hhmm) the day's sowing ends by.
const SOW_UNTIL: i64 = 2300;
/// Wood, stone and coal kept by beyond the day's own needs (a chest, a tapper, a furnace's fire).
const WOOD_BY: i64 = 300;
/// Stone kept by.
const STONE_BY: i64 = 100;
/// Coal kept by.
const COAL_BY: i64 = 60;
/// Stacks of one material bought in a trip at most.
const STACKS: i64 = 8;
/// Fewer than this of a material are not walked to a counter for.
const LEAST: i64 = 50;

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn seeds_are_short_until_every_field_is_sown() {
        let mut mem = Memory::default();
        mem.note("plot", json!([[1, 1], [2, 1], [3, 1], [4, 1]]));
        mem.note(crate::plan::farming::GROWING, json!(["499", "499", "24"]));
        let isle_tiles: i64 = crate::plan::goals::isle::MONEY_BEDS.iter().map(|(bed, _, _)| crate::plan::goals::isle::bed_tiles(bed)).sum();
        mem.note("isle_field_plants", json!(isle_tiles));
        mem.note(crate::tasks::town::glass::ANCIENT_KEY, json!(GLASS_TILES));
        let spring = World::parse(&json!({"time": {"season": "spring", "day": 5}}));
        assert_eq!(seeds_short(&spring, &mem), 2, "two of the plot's four tiles stand in ancient fruit");
        let stocked = World::parse(&json!({"time": {"season": "spring", "day": 5}, "inventory": [{"slot": 0, "id": "(O)499", "stack": 2}]}));
        assert_eq!(seeds_short(&stocked, &mem), 0);
        assert!(seeds_first(&stocked, &mem).is_empty());
        let fall = World::parse(&json!({"time": {"season": "fall", "day": 20}}));
        assert_eq!(seeds_short(&fall, &mem), 4, "next spring's field is sown anew");
        assert_eq!(seeds_first(&fall, &mem), vec![("Seed Maker".to_string(), "454".to_string())]);
    }

    #[test]
    fn only_what_earns_is_kept_of_the_old_morning() {
        assert!(keeps("tend the animals") && keeps("tend the machines") && keeps("empty the Junimo huts"));
        assert!(!keeps("a day in the desert") && !keeps("visit Penny") && !keeps("take the Help Wanted notice") && !keeps("buy seeds"));
    }
}
