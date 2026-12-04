//! The farming plan: how big the plot should be, where it grows next, and which seeds to buy for the tiles that stand
//! empty. Crops are chosen by profit per tile over the days left, with a bonus for a harvest the shipping collection or
//! a bundle still needs (a few of each such crop are planted even when they earn less).

use std::collections::HashSet;

use crate::data::bundles;
use crate::data::calendar::{self, Shop};
use crate::data::perfection::Progress;
use crate::data::GameData;
use crate::learn::Knobs;
use crate::plan::keep::Keep;
use crate::tasks::farm::FREE_TILES;
use crate::tasks::plot;
use crate::tasks::shop::{Shopping, Want};
use crate::tasks::upkeep::Tidy;
use crate::tasks::{Ctx, Memory, Sequence, Step, Task};
use crate::world::{Grid, Pos, World};

/// The smallest plot (the 15 parsnip seeds the game starts with).
pub const MIN_PLOT: usize = 15;
/// From this much gold on, a few tiles are added for each crop the collection still wants.
pub const RICH: i64 = 25_000;
/// The least the hand-watered plot's cap falls to beside a field of sprinklers.
pub const RICH_PLOT: usize = 24;
/// Tiles of a needed crop planted even when another crop pays better.
pub const SAMPLE: i64 = 5;
/// A seed this cheap is bought by the bundle's count even when gold is short (the fodder bundle's ten wheat).
const CHEAP_SEED: i64 = 20;
/// The share of the purse that goes on seeds while the farm is short of gold.
const POOR_BUDGET: f64 = 0.9;
/// The days of a season in which the purse goes into the ground as if short of gold.
pub const SOWING_DAYS: i64 = 5;
/// Tiles watered by hand at the very most.
const HAND_MOST: f64 = 60.0;
/// What a crop must earn a day, a tile, to be worth watering by hand, once the farmer fishes at this level.
const HAND_WORTH: f64 = 12.0;
/// Fishing level from which tiles are watered by hand only if the crop is worth it.
const HAND_SKILL: i64 = 5;
/// Crops on a trellis planted at most (for a bundle; they take corners of the plot).
pub const TRELLIS_MOST: i64 = 2;
/// Grape vines planted on trellises for a bundle.
const RAISIN_VINES: i64 = 6;
/// Plants sown over what the odds of a gold star ask for, for a bundle of gold-starred crops.
const STAR_MARGIN: f64 = 1.6;

/// How many plot tiles the farm should water by hand now, beside the `fed` tiles its sprinklers water.
/// `had`: the tiles watered by hand so far (kept while the cap allows).
pub fn plot_target(world: &World, knobs: &Knobs, fed: usize, had: usize) -> usize {
    // a tile for every hundred gold on hand: seeds cost 20g to 100g, and a crop pays them back several times over
    let by_money = MIN_PLOT as f64 + world.player.money as f64 / 100.0 * knobs.get("plot_growth");
    let by_skill = MIN_PLOT as f64 + world.player.skills.farming as f64 * 6.0;
    // the field the sprinklers water earns the gold: beside a big one, a morning's watering by hand adds little
    // (gold in the purse is no reason to farm less: the gold clock alone costs ten million)
    // (never more than sixty by hand, whatever the season's setting: at two minutes a tile that is two hours)
    let cap = (knobs.get("hand_water_cap").min(HAND_MOST) - fed as f64 / 2.0).max(RICH_PLOT as f64);
    by_money.min(by_skill * 2.0).max(had as f64).min(cap).max(MIN_PLOT as f64) as usize
}

/// Grow the remembered plot to `target` tiles (a new rectangle next to it), or shrink it to that; returns the plot.
pub fn ensure_plot(mem: &mut Memory, farm: &Grid, target: usize) -> Vec<Pos> {
    let mut tiles = plot::from_json(mem.recall("plot"));
    // tiles the farm has since covered (a building, a tree that grew) leave the plot
    tiles.retain(|&(x, y)| farm.diggable(x, y) && !matches!(farm.at(x, y), crate::world::Tile::Object | crate::world::Tile::Tree | crate::world::Tile::Clump | crate::world::Tile::Wall));
    // (and the Junimo huts' sites: kept bare for the huts, never planted)
    let huts: HashSet<Pos> = crate::plan::life::junimo::sites(mem).into_iter().flat_map(crate::plan::life::junimo::footprint).collect();
    tiles.retain(|p| !huts.contains(p));
    // the hand-watering takes the morning: tiles over the target are given up (crops on them are still watered)
    tiles.truncate(target);
    if tiles.len() < target {
        let anchor = farm.spot("bin").or_else(|| farm.doors.iter().find(|d| d.to == "FarmHouse").map(|d| (d.x, d.y))).unwrap_or((farm.w / 2, farm.h / 2));
        let anchor = (anchor.0, anchor.1 + 4);
        let mut clear = plot::keep_clear(farm);
        clear.extend(huts.iter().copied());
        // a cluttered farm may have no one field that size: it grows by what patches there are
        let mut size = target - tiles.len();
        while tiles.len() < target && size >= PATCH {
            let taken: HashSet<Pos> = tiles.iter().copied().collect();
            let more = plot::choose(farm, anchor, size.min(target - tiles.len()), &taken, &clear);
            if more.is_empty() {
                size /= 2;
            } else {
                tiles.extend(more);
            }
        }
    }
    mem.note("plot", plot::to_json(&tiles));
    tiles
}

/// Plot tiles with nothing growing on them.
pub fn free_tiles(world: &World, plot_tiles: &[Pos]) -> usize {
    plot_tiles.iter().filter(|(x, y)| world.here.dirt_at(*x, *y).is_none_or(|d| d.crop.is_none())).count()
}

/// Buy seeds for the plot tiles the morning's chores saw standing empty. (They are planted when the farmer is next
/// home, in the evening at the latest: the walk back to plant at once cut the town's errands in two.)
pub struct SeedRun {
    /// the walk to buy the seeds, once begun
    inner: Option<Sequence>,
    /// the seed shop
    shop: &'static Shop,
    /// what to keep when making room for the packets
    keep: Keep,
}

impl SeedRun {
    /// Begin a seed run, when the seed shop is known.
    pub fn new(keep: Keep) -> Option<SeedRun> {
        Some(SeedRun { inner: None, shop: calendar::shop("SeedShop")?, keep })
    }
}

impl Task for SeedRun {
    fn place(&self) -> Option<String> {
        Some("SeedShop".to_string())
    }

    fn name(&self) -> String {
        "buy seeds".to_string()
    }

    fn not_before(&self) -> Option<i64> {
        Some(self.shop.open)
    }

    fn deadline(&self) -> Option<i64> {
        self.inner.as_ref().map_or(Some(self.shop.close), |s| s.deadline())
    }

    fn on_menu(&mut self, ctx: &mut Ctx) -> Option<Step> {
        self.inner.as_mut().and_then(|s| s.on_menu(ctx))
    }

    /// Once the morning's chores have counted the empty tiles: is there nothing to buy for them?
    fn pointless(&self, ctx: &mut Ctx) -> bool {
        let seen = ctx.mem.recall(FREE_TILES);
        if self.inner.is_some() || seen[0].as_i64() != Some(ctx.mem.day) {
            return false;
        }
        let (free, fed) = (seen[1].as_u64().unwrap_or(0) as usize, seen[2].as_u64().unwrap_or(0) as usize);
        let growing: Vec<String> = ctx.mem.recall(GROWING).as_array().map(|a| a.iter().filter_map(|s| s.as_str().map(str::to_string)).collect()).unwrap_or_default();
        seeds_to_buy(ctx.world, ctx.data, ctx.progress, ctx.knobs, "SeedShop", free, fed, &growing).is_empty()
    }

    fn step(&mut self, ctx: &mut Ctx) -> Step {
        if self.inner.is_none() {
            let seen = ctx.mem.recall(FREE_TILES);
            // (a count of the last few days will do: the chores note it only on a day they finish the whole plot, and
            // with two thousand bare tiles of a spring they did not, so not a seed was bought for a week)
            let today = seen[0].as_i64().is_some_and(|d| ctx.mem.day - d <= FREE_TILES_DAYS);
            let (free, fed) = if today { (seen[1].as_u64().unwrap_or(0) as usize, seen[2].as_u64().unwrap_or(0) as usize) } else { (0, 0) };
            let growing: Vec<String> = ctx.mem.recall(GROWING).as_array().map(|a| a.iter().filter_map(|s| s.as_str().map(str::to_string)).collect()).unwrap_or_default();
            // (no more than an evening can put in the ground: two thousand bare tiles are not two thousand seeds)
            let wants = seeds_to_buy(ctx.world, ctx.data, ctx.progress, ctx.knobs, "SeedShop", free.min(sown_a_day(ctx.world)), fed.min(sown_a_day(ctx.world)), &growing);
            let Some(shop) = Shopping::new("SeedShop", wants).filter(|s| !s.wants.is_empty()) else { return Step::Done };
            // each kind of packet wants a slot, and the harvest just in may have taken them all
            let tidy = Box::new(Tidy::new(self.keep.clone(), false));
            self.inner = Some(Sequence { label: self.name(), tasks: vec![tidy, Box::new(shop)] });
        }
        self.inner.as_mut().map_or(Step::Done, |s| s.step(ctx))
    }
}

/// Days a count of the plot's empty tiles is good for when the seeds are bought.
const FREE_TILES_DAYS: i64 = 3;
/// Seeds bought for a day at the most.
pub const SOWN_A_DAY: usize = 240;
/// Gold at which a farm is rich: the summer field is then Sandy's starfruit, bought by the thousand.
const RICH_ENOUGH: i64 = 2_000_000;

/// Seeds for so many bare tiles are bought, and so much ground broken ahead of them, in a day. (Once rich it was a
/// patch of forty, the rest of the day for the collections; with them done the farm's gold is what is left to grow,
/// and the whole field is sown again.)
pub fn sown_a_day(_world: &World) -> usize {
    SOWN_A_DAY
}

/// Starfruit seeds the summer field is sown with at most.
const STAR_FIELD: i64 = 2_000;
/// The starfruit seed's id, and its name on Sandy's shelf.
const STAR_SEED: (&str, &str) = ("486", "Starfruit Seeds");
/// What a starfruit seed costs at Sandy's.
const STAR_PRICE: i64 = 400;
/// The last summer day a starfruit sown still ripens by the season's end (thirteen days).
const STAR_LAST_DAY: i64 = 15;
/// Starfruit seeds bought in one trip at least (a bus ride for fewer is not worth its morning).
const STAR_TRIP: i64 = 200;
/// The hour (hhmm) the trip for them is over by: the bus, Sandy's shelf and the bus home. (At one o'clock the trip,
/// begun after the morning's round, was "out of time" at Sandy's counter with 1,988 seeds to buy.)
const STAR_TRIP_UNTIL: i64 = 1700;

/// The ancient fruit's seed: the greenhouse's own fruit through the seed makers, two a fruit.
const ANCIENT_SEED: &str = "499";
/// Ancient seeds kept back for the greenhouse's bed (the room its lower rows give).
const ANCIENT_GLASS: i64 = 60;

/// The field sown with ancient fruit from spring to the end of summer (it bears every week from four weeks on, until
/// the winter kills it): the seeds beyond what the greenhouse's bed takes, a day's sowing at a time.
pub fn ancient_field(world: &World, storage: Option<&crate::world::Storage>, mem: &Memory, all: bool) -> Option<Box<dyn Task>> {
    let season = world.clock.season;
    if !matches!(season, crate::world::Season::Spring | crate::world::Season::Summer) {
        return None;
    }
    // (every seed, with gold alone left to grow: the greenhouse's bed has long been full)
    let seeds = world.with_stored(storage).count(ANCIENT_SEED) - if all { 0 } else { ANCIENT_GLASS };
    let free = mem.recall(FREE_TILES)[1].as_i64().unwrap_or(0);
    let n = seeds.min(free).min(SOWN_A_DAY as i64);
    if n <= 0 || world.count(ANCIENT_SEED) >= n {
        return None;
    }
    let fetch = Box::new(crate::tasks::upkeep::Fetch::new(vec![(ANCIENT_SEED.to_string(), n)]));
    Some(Box::new(Sequence { label: format!("sow the field with {n} ancient fruit"), tasks: vec![fetch, Box::new(crate::tasks::farm::Chores::new(LAST_PLANTING))] }))
}

/// Ancient fruit wanted standing (the farm's field, the island's and the greenhouse's), seeds in hand counted: while
/// fewer, every ancient fruit goes to the seed makers (two seeds a fruit), not to a jar or a keg. A field of ancient
/// fruit bears every week from its fourth to the end of the fall; a seed sown in spring is a dozen fruit by winter.
/// (Counted by the seeds in stock alone, it never ended: each seed went into the ground the day it was made.)
const ANCIENT_WANTED: i64 = 2_400;

/// The seed makers' share of the machines' round: the ancient fruit, while the plants and seeds are short.
pub fn seeds_first(stocked: &World, mem: &Memory) -> Vec<(String, String)> {
    let field = mem.recall(GROWING).as_array().map_or(0, |a| a.iter().filter(|s| s.as_str() == Some(ANCIENT_SEED)).count() as i64);
    let isle = mem.recall("isle_field_plants").as_i64().unwrap_or(0);
    let glass = mem.recall(crate::tasks::town::glass::ANCIENT_KEY).as_i64().unwrap_or(0);
    let had = field + isle + glass + stocked.count(ANCIENT_SEED);
    // (and only while a seed sown still pays: on the farm's field until the summer's middle, three harvests or more
    // before the winter; past it only for the island's room, where the year round is its season)
    let season = stocked.clock.season;
    let field_pays = season == crate::world::Season::Spring || season == crate::world::Season::Summer && stocked.clock.day <= SEEDS_UNTIL_DAY;
    let isle_room = (crate::plan::goals::isle::ISLE_FIELD_TILES - isle - stocked.count(ANCIENT_SEED)).max(0);
    (had < ANCIENT_WANTED && (field_pays || isle_room > 0)).then(|| ("Seed Maker".to_string(), crate::plan::keep::ANCIENT_FRUIT.to_string())).into_iter().collect()
}

/// The summer day after which ancient fruit goes to the seed makers only for the island's field.
const SEEDS_UNTIL_DAY: i64 = 14;

/// Starfruit seeds the summer field still has a use for (sown by the fifteenth, they ripen by the twenty-eighth):
/// kept, not sold as more than a few of a kind.
pub fn field_starfruit(world: &World) -> i64 {
    let summer = world.clock.season == crate::world::Season::Summer && world.clock.day <= STAR_LAST_DAY;
    let spring_end = world.clock.season == crate::world::Season::Spring && world.clock.day >= 22;
    if (summer || spring_end) && world.player.money.max(world.player.purse) >= RICH_ENOUGH {
        STAR_FIELD
    } else {
        0
    }
}

/// Starfruit seeds kept the year round once rich (bought for a summer and not all sown, they wait for the next, not
/// the bin's half price: 1,631 were left over the summer they were bought).
pub fn starfruit_kept(world: &World) -> i64 {
    if world.player.money.max(world.player.purse) >= RICH_ENOUGH {
        STAR_FIELD
    } else {
        0
    }
}

/// The summer field of starfruit, once the farm is rich: Sandy's seeds bought by the thousand in a short trip, and a
/// day's sowing fetched from the chest each morning. (Forty tiles a day of what Pierre sold, on a farm of eighteen
/// million gold, made fifty thousand a day: a starfruit is 950 gold raw, 1,580 dried, 2,170 in a jar.)
pub fn starfruit_field(world: &World, storage: Option<&crate::world::Storage>, mem: &Memory) -> Vec<Box<dyn Task>> {
    let want = field_starfruit(world);
    if want == 0 {
        return Vec::new();
    }
    let all = world.with_stored(storage);
    let seeds = all.count(STAR_SEED.0);
    let seen = mem.recall(FREE_TILES);
    let free = seen[1].as_i64().unwrap_or(0).min(want);
    let growing = mem.recall(GROWING).as_array().map_or(0, |a| a.iter().filter(|s| s.as_str() == Some(STAR_SEED.0)).count() as i64);
    let mut out: Vec<Box<dyn Task>> = Vec::new();
    // (bought ahead from the spring's last week: the trip is a morning, the summer's first day is for sowing)
    let short = (free.max(want - growing).min(want) - seeds).min((world.player.money - RICH_ENOUGH) / STAR_PRICE);
    if short >= STAR_TRIP && world.clock.time < 1000 {
        let wants = vec![Want::named(STAR_SEED.1, short, short * STAR_PRICE)];
        out.push(Box::new(crate::tasks::bus::DesertTrip::new(None, None, wants, STAR_TRIP_UNTIL, false)));
    }
    if world.clock.season == crate::world::Season::Summer && seeds > 0 && free > 0 && world.count(STAR_SEED.0) < seeds.min(free).min(SOWN_A_DAY as i64) {
        let n = seeds.min(free).min(SOWN_A_DAY as i64);
        let fetch = Box::new(crate::tasks::upkeep::Fetch::new(vec![(STAR_SEED.0.to_string(), n)]));
        let sow = Box::new(crate::tasks::farm::Chores::new(LAST_PLANTING));
        out.push(Box::new(Sequence { label: format!("sow the summer field with {n} starfruit"), tasks: vec![fetch, sow] }));
    }
    out
}
/// Planting goes on until then.
pub const LAST_PLANTING: i64 = 2330;

/// Does the pack hold seeds that can still ripen this season if they go into the ground today?
pub fn seeds_to_plant(world: &World, data: &GameData) -> bool {
    world.items().filter(|i| i.is_seed()).any(|i| data.crops.by_seed(&i.id).is_some_and(|c| c.harvests(c.days_available(world.clock.season, world.clock.day), 0.0) > 0))
}

/// The smallest patch added to the plot.
const PATCH: usize = 2;
/// Where the seeds of the crops seen growing are noted by the chores.
pub const GROWING: &str = "growing";
/// The most tiles the plot is widened by for crops the collection still wants.
pub const SAMPLE_ROOM: usize = 24;

/// Seeds Pierre puts on his shelf only from the second year: garlic, rice shoots, red cabbage, artichoke. (The crop
/// table knows his price, not his calendar: a morning was walked to his counter for garlic every day of a first spring.)
const SECOND_YEAR: [&str; 4] = ["476", "273", "485", "489"];

/// What `shop` sells today that can still be harvested this season, best profit per tile first.
fn on_sale<'a>(world: &World, data: &'a GameData, shop: &str, quality: f64) -> Vec<(&'a crate::data::crops::CropInfo, f64)> {
    let mut options = data.crops.plantable(shop, world.clock.season, world.clock.day, 0.0, quality);
    options.retain(|(c, _)| world.clock.year >= 2 || shop != "SeedShop" || !SECOND_YEAR.contains(&c.seed.as_str()));
    options
}

/// Tiles wanted on top of the plot for a few of each crop on sale this season that has never been shipped.
pub fn sample_tiles(world: &World, data: &GameData, progress: &Progress) -> usize {
    let options = on_sale(world, data, "SeedShop", 1.0);
    let wanted = options.iter().filter(|(c, _)| !c.trellis && progress.shipped.is_missing(&c.harvest)).count();
    (wanted * SAMPLE as usize).min(SAMPLE_ROOM)
}

/// A crop to fill tiles with: what its seed costs, what a tile of it earns a day, and the most tiles it may take.
#[derive(Clone, Copy, Debug)]
struct Choice {
    /// gold a seed costs
    price: i64,
    /// gold a tile of the crop earns a day
    a_day: f64,
    /// tiles of the crop that can be had at most
    most: i64,
}

/// How many of which crops (index into `choices`, count) earn the most a day on `tiles` tiles for `gold`. With two
/// limits (tiles and gold) the best plan never needs more than two crops, so every pair is tried.
fn mix(choices: &[Choice], tiles: i64, gold: i64) -> Vec<(usize, i64)> {
    let mut best: (f64, Vec<(usize, i64)>) = (0.0, Vec::new());
    for (i, a) in choices.iter().enumerate() {
        for x in 0..=tiles.min(a.most).min(gold / a.price) {
            let (room, left) = (tiles - x, gold - x * a.price);
            // the tiles and gold left over go to the one other crop that makes the most of them
            let other = choices
                .iter()
                .enumerate()
                .filter(|(j, _)| *j != i)
                .map(|(j, b)| (j, room.min(b.most).min(left / b.price)))
                .max_by(|p, q| (p.1 as f64 * choices[p.0].a_day).total_cmp(&(q.1 as f64 * choices[q.0].a_day)));
            let (j, y) = other.unwrap_or((i, 0));
            let earns = x as f64 * a.a_day + y as f64 * choices[j].a_day;
            if earns > best.0 {
                best = (earns, [(i, x), (j, y)].into_iter().filter(|(_, n)| *n > 0).collect());
            }
        }
    }
    best.1
}

/// Seeds to buy at `shop` for `free` empty tiles: the best crop for most of them, a few of each needed one.
/// `fed`: how many of the empty tiles a sprinkler waters.
pub fn seeds_to_buy(world: &World, data: &GameData, progress: &Progress, knobs: &Knobs, shop: &str, free: usize, fed: usize, growing: &[String]) -> Vec<Want> {
    // (only seeds that will go into the ground count as carried: last season's take no room in the plot, and neither
    // does a packet that is no crop at all. Three mossy tree seeds and six packets of flowers, never sown, stood for
    // nine seeds "in hand" and nine tilled tiles lay bare for days)
    let (season, day) = (world.clock.season, world.clock.day);
    let sown = |i: &crate::world::Item| {
        data.crops.by_seed(i.bare_id()).is_some_and(|c| c.grows_in(season) && c.harvests(c.days_available(season, day), 0.0) > 0)
            || (crate::tasks::farm::MIXED_SEEDS.contains(&i.id.as_str()) && crate::tasks::farm::mixed_grow(&world.clock))
    };
    let carried: i64 = world.items().filter(|i| i.is_seed() && sown(i)).map(|i| i.stack).sum();
    // (carried seeds fill tiles, but a crop the collection still wants is bought even so: it goes in first)
    let mut free = free as i64;
    let mut room = free - carried;
    // (not out of what a bigger backpack is about to cost)
    // (nor out of what a sword about to be bought costs: it is what lets the Mines be walked at all)
    // (what is put by for the theater is not kept from the seeds: they double it by the season's end)
    let spare = world.player.money - crate::plan::milestones::backpack_due(world).unwrap_or(0) - crate::plan::milestones::sword_to_buy(world).map_or(0, |(_, price)| price);
    // (short of gold, nearly all of it goes into the ground: nothing else doubles it in a week)
    let poor = crate::plan::activities::poor(world);
    // (and in a season's first days whatever the purse: a seed in the ground on the first pays back three times over
    // by the last, and one bought a week late half of that; just over the line of "poor", half the purse stayed home)
    let sowing = world.clock.day <= SOWING_DAYS;
    let budget = (spare as f64 * if poor || sowing { knobs.get("seed_budget").max(POOR_BUDGET) } else { knobs.get("seed_budget") }) as i64;
    let quality = 1.0 + world.player.skills.farming as f64 * 0.03;
    let options = on_sale(world, data, shop, quality);
    if options.is_empty() {
        return Vec::new();
    }
    let bundle_wants = bundles::wanted_items(&bundles::states(&data.bundles, &progress.center.bundles));
    // (and what a dish still to cook is made with: kale, red cabbage, eggplant ...)
    let dish_wants: Vec<String> = progress
        .cooking
        .missing
        .iter()
        .filter(|n| progress.known_cooking.contains(n))
        .filter_map(|n| data.recipes.get(n, true))
        // (and what a thing known and never crafted is made of: the fairy dust's fairy rose)
        .chain(progress.crafting.missing.iter().filter(|n| progress.known_crafting.contains(n)).filter_map(|n| data.recipes.get(n, false)))
        .flat_map(|r| r.ingredients.iter().map(|(id, _)| id.clone()))
        .filter(|id| world.count(id) == 0)
        .collect();
    // (and what a quest asks for: Jodi's cauliflower, Demetrius's melon; hops for Pam's pale ale)
    let mut quest_wants: Vec<String> = progress.quests.kept().into_iter().filter(|(id, n)| world.count(id) < *n).map(|(id, _)| id).collect();
    if quest_wants.iter().any(|id| id == "303") {
        quest_wants.push("304".to_string());
    }
    // (and a crop of which fewer than fifteen have been shipped: "Polyculture" counts them all, and five samples a
    // year of each never got there. Plants enough to make up the count, a few over)
    let poly = |harvest: &str| progress.crops_shipped.get(harvest).map_or(0, |n| if *n < crate::plan::goals::honours::POLYCULTURE { crate::plan::goals::honours::POLYCULTURE + 3 - n } else { 0 });
    // (and grapes while no raisins were ever shipped: five of them dried are the bin's, and the vine is fall's)
    let raisins = |harvest: &str| harvest == "398" && progress.shipped.is_missing("Raisins");
    let needed = |harvest: &str| {
        raisins(harvest)
            || progress.shipped.is_missing(harvest)
            || bundle_wants.contains_key(harvest)
            || dish_wants.iter().any(|d| d == harvest)
            || quest_wants.iter().any(|q| q == harvest)
            // (and what the raccoons' request is made of: the last of the nine asked for bok choy juice, and no bok
            // choy was sown)
            || crate::tasks::home::raccoon::reserved(&progress.extra, harvest, 1) > world.count(harvest)
            || poly(harvest) > 0
    };
    let mut out = Vec::new();
    let mut left = budget;
    // a few of each crop something still needs
    let holds = |seed: &str| world.items().any(|i| i.bare_id() == seed);
    // (bought even with the plot full: regrowing crops hold their tiles all season, and the plot is widened for these)
    // (a crop on a trellis only for a bundle, and only a couple: it goes in a corner of the plot)
    let bundle_trellis = |c: &crate::data::crops::CropInfo| c.trellis && (raisins(&c.harvest) || bundle_wants.contains_key(&c.harvest) || quest_wants.contains(&c.harvest) || poly(&c.harvest) > 0);
    // a bundle of gold-starred crops: a plant in five bears a gold star at best (farming ten, no fertilizer), so five
    // of them take some forty plants of a crop picked once, and far fewer of one that bears again (corn, into the
    // fall). Five samples a season never gave the five stars
    let standing = |seed: &str| growing.iter().filter(|g| g.as_str() == seed).count() as i64 + world.count(seed);
    let starred = |c: &crate::data::crops::CropInfo| -> i64 {
        let Some((n, _, _)) = bundle_wants.get(&c.harvest).filter(|(_, quality, _)| *quality >= 2) else { return 0 };
        let chance = 0.2 * (world.player.skills.farming as f64 / 10.0) + 0.01;
        let picks = c.harvests(c.days_available(season, day), 0.0).max(1) as f64;
        ((*n as f64 / (chance * picks) * STAR_MARGIN).ceil() as i64).max(*n) - standing(&c.seed)
    };
    for (crop, _) in options.iter().filter(|(c, _)| !c.trellis && starred(c) > 0) {
        let price = crop.shops.get(shop).copied().unwrap_or(0).max(1);
        let n = starred(crop).min(left / price);
        if n > 0 {
            out.push(Want::id(&format!("(O){}", crop.seed), n, n * price));
            free = (free - n).max(0);
            room -= n;
            left -= n * price;
        }
    }
    let bought = |seed: &str, out: &[Want]| out.iter().any(|w| w.id.as_deref() == Some(format!("(O){seed}").as_str()));
    for (crop, _) in options.iter().filter(|(c, _)| needed(&c.harvest) && (!c.trellis || bundle_trellis(c)) && !holds(&c.seed) && !growing.contains(&c.seed)) {
        if bought(&crop.seed, &out) {
            continue;
        }
        let price = crop.shops.get(shop).copied().unwrap_or(0).max(1);
        // (as many as a bundle asks for: the fodder bundle's ten wheat)
        // (short of gold, one plant of each: it ships its first fruit as well as five do, and the gold goes to the
        // crop that pays)
        // (a crop that bears again makes up the count from a third as many plants)
        let poly_plants = if crop.regrow > 0 { (poly(&crop.harvest) + 2) / 3 } else { poly(&crop.harvest) };
        let wanted = bundle_wants.get(&crop.harvest).map_or(0, |(n, _, _)| *n).max(if poor { 1 } else { SAMPLE }).max(poly_plants);
        // (and one only of any that is not cheap, whatever a bundle counts: six corn and six melons for the bundles of
        // gold-starred crops took two thirds of a first summer's purse, and left ten tiles of the crop that pays)
        let wanted = if poor && price > CHEAP_SEED { 1 } else { wanted };
        // (six vines while the raisins wait: two gave four grapes a fall, and the villagers were given those)
        let wanted = if raisins(&crop.harvest) {
            RAISIN_VINES
        } else if crop.trellis {
            wanted.min(TRELLIS_MOST)
        } else {
            wanted
        };
        let n = wanted.min(left / price);
        if n > 0 {
            out.push(Want::id(&format!("(O){}", crop.seed), n, n * price));
            free = (free - n).max(0);
            room -= n;
            left -= n * price;
        }
    }
    // the rest of the tiles: the crop that pays best a tile where the gold fills them all with it, else the two crops
    // that together make the most of both (thirty-three tiles of cranberries and sixty-seven bare ones, seen, earn
    // less than half of what ninety pumpkins do for the same gold). Not on a trellis: the plot is walked through.
    // (a tile watered by hand takes a minute or two of every morning and two points of energy: a rod's worth of
    // a dozen gold a day, once the farmer can fish. A crop that earns less goes only where a sprinkler waters it:
    // a hundred and ten tiles by hand were three hours and half the day's strength, for corn at six gold a day)
    let tiles = free.min(room).max(0);
    let fed = (fed as i64).min(tiles);
    let choices: Vec<Choice> = options
        .iter()
        .filter(|(c, p)| !c.trellis && *p > 0.0)
        .map(|(c, a_day)| {
            let by_hand = *a_day >= HAND_WORTH || world.player.skills.fishing < HAND_SKILL;
            Choice { price: c.shops.get(shop).copied().unwrap_or(0).max(1), a_day: *a_day, most: if by_hand { tiles } else { fed } }
        })
        .collect();
    let seeds: Vec<&str> = options.iter().filter(|(c, p)| !c.trellis && *p > 0.0).map(|(c, _)| c.seed.as_str()).collect();
    for (i, n) in mix(&choices, tiles, left) {
        let id = format!("(O){}", seeds[i]);
        let cost = n * choices[i].price;
        match out.iter_mut().find(|w| w.id.as_deref() == Some(&id)) {
            Some(w) => {
                w.count += n;
                w.budget += cost;
            }
            None => out.push(Want::id(&id, n, cost)),
        }
    }
    out
}

/// Tufts of grass on the farm, as its map shows them.
pub fn farm_grass(farm: &Grid) -> i64 {
    let mut n = 0;
    for y in 0..farm.h {
        for x in 0..farm.w {
            if farm.at(x, y) == crate::world::map::Tile::Grass {
                n += 1;
            }
        }
    }
    n
}

/// Where the clearing notes what it had to leave standing (a [`FarmRest`]).
pub const FARM_REST: &str = "farm_rest";

/// What the last clearing of the farm had to leave standing, and with which tools (kept under [`FARM_REST`]).
#[derive(Clone, Debug, Default, PartialEq, serde::Serialize, serde::Deserialize)]
#[serde(default)]
pub struct FarmRest {
    /// the pieces of junk left
    pub left: i64,
    /// the axe's upgrade level then (-1: none)
    pub axe: i64,
    /// the pickaxe's upgrade level then (-1: none)
    pub pick: i64,
    /// the day it was noted
    pub day: i64,
}
/// Days the note of what could not be cleared stands before the farm is looked over again.
const REST_DAYS: i64 = 7;

/// The farm's junk, all of it: weeds, stones, twigs, grass, the wild trees whatever their age (a tapped one is no
/// junk), and the big stumps, logs and boulders (four tiles each).
pub fn farm_junk(farm: &Grid) -> i64 {
    use crate::world::map::Tile;
    let mut n = 0;
    let mut clumps = 0;
    for y in 0..farm.h {
        for x in 0..farm.w {
            match farm.at(x, y) {
                Tile::Weed | Tile::Stone | Tile::Twig | Tile::Grass | Tile::Sprout | Tile::Tree => n += 1,
                Tile::Clump => clumps += 1,
                _ => {}
            }
        }
    }
    n + clumps / 4
}

/// The farm's junk as the day's planning sees it: (the first count, what can be cleared now). What the last clearing
/// had to leave (a boulder waiting for a better pickaxe, the trees kept for the tappers) is not counted again until
/// the tools are better or a week has gone by.
pub fn junk_now(mem: &Memory, w: &World) -> (i64, i64) {
    let junk = mem.recall("farm_junk").as_i64().unwrap_or(0);
    let level = |t: crate::world::Tool| w.tool(t).map_or(-1, |i| i.level);
    let stands = |r: &FarmRest| r.axe == level(crate::world::Tool::Axe) && r.pick == level(crate::world::Tool::Pickaxe) && mem.day - r.day < REST_DAYS;
    let left = mem.recall_as::<FarmRest>(FARM_REST).filter(stands).map_or(0, |r| r.left);
    (mem.recall("farm_junk_start").as_i64().unwrap_or(0), (junk - left).max(0))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::data::crops::Crops;
    use crate::data::Objects;
    use serde_json::json;

    fn data() -> GameData {
        let objects = Objects::parse(&json!({
            "472": {"name": "Parsnip Seeds"}, "24": {"name": "Parsnip", "price": 35},
            "474": {"name": "Cauliflower Seeds"}, "190": {"name": "Cauliflower", "price": 175},
            "473": {"name": "Bean Starter"}, "188": {"name": "Green Bean", "price": 40}
        }));
        let crops = Crops::parse(
            &json!({
                "472": {"harvest": "24", "seasons": ["spring"], "phases": [1, 1, 1, 1], "shops": {"SeedShop": 20}},
                "474": {"harvest": "190", "seasons": ["spring"], "phases": [1, 2, 4, 4, 1], "shops": {"SeedShop": 80}},
                "473": {"harvest": "188", "seasons": ["spring"], "phases": [1, 1, 1, 3, 4], "regrow": 3, "trellis": true, "shops": {"SeedShop": 60}}
            }),
            &objects,
        );
        GameData { objects, crops, ..GameData::default() }
    }

    #[test]
    fn buys_samples_then_the_best() {
        let d = data();
        let w = World::parse(&json!({"time": {"day": 1, "season": "spring"}, "player": {"money": 2000}}));
        let p = Progress::parse(&json!({"shipped": {"done": ["190"], "missing": ["24", "188"]}}));
        let buy = seeds_to_buy(&w, &d, &p, &Knobs::default(), "SeedShop", 20, 0, &[]);
        // short of gold: one parsnip for the collection, and cauliflower, which pays best, for the other 19 tiles
        assert_eq!(buy[0], Want::id("(O)472", 1, 20));
        assert_eq!(buy[1].id.as_deref(), Some("(O)474"));
        assert_eq!(buy[1].count, 19);
        // with gold to spare: a sample of five parsnips, cauliflower for the other 15
        let rich = World::parse(&json!({"time": {"day": 1, "season": "spring"}, "player": {"money": 20000}}));
        let buy = seeds_to_buy(&rich, &d, &p, &Knobs::default(), "SeedShop", 20, 0, &[]);
        assert_eq!(buy[0], Want::id("(O)472", 5, 100));
        assert_eq!(buy[1].count, 15);
        assert!(!buy.iter().any(|w| w.id.as_deref() == Some("(O)473")), "no trellis crops in the walked plot");
    }

    #[test]
    fn short_of_gold_the_tiles_are_filled_with_a_mix() {
        let dear = Choice { price: 240, a_day: 20.0, most: 100 };
        let mid = Choice { price: 100, a_day: 16.0, most: 100 };
        let cheap = Choice { price: 20, a_day: 10.0, most: 30 };
        // gold for all: the best a tile on every tile
        assert_eq!(mix(&[dear, mid, cheap], 100, 50_000), vec![(0, 100)]);
        // 9,000g: not 37 of the dearest and bare ground, but the two that fill the tiles between them
        let plan = mix(&[dear, mid, cheap], 100, 9000);
        let (tiles, cost): (i64, i64) = plan.iter().fold((0, 0), |a, (i, n)| (a.0 + n, a.1 + n * [dear, mid, cheap][*i].price));
        assert!(tiles >= 95 && cost <= 9000, "{plan:?}");
        // a crop not worth watering by hand stays within the sprinklers' tiles
        assert!(mix(&[cheap], 100, 9000) == vec![(0, 30)]);
        assert!(mix(&[], 10, 100).is_empty() && mix(&[dear], 10, 100).is_empty());
    }

    #[test]
    fn old_seeds_take_no_room() {
        let d = data();
        let w = World::parse(&json!({"time": {"day": 1, "season": "spring"}, "player": {"money": 2000}, "inventory": [
            {"slot": 0, "id": "(O)999", "type": "object", "category": -74, "stack": 3},
            {"slot": 1, "id": "(O)472", "type": "object", "category": -74, "stack": 4}
        ]}));
        let count = |w: &World| seeds_to_buy(w, &d, &Progress::default(), &Knobs::default(), "SeedShop", 10, 0, &[]).iter().map(|w| w.count).sum::<i64>();
        assert_eq!(count(&w), 6, "four seeds in hand will grow; a packet that is no crop takes no tile");
        let summer = World::parse(&json!({"time": {"day": 1, "season": "summer"}}));
        assert!(!d.crops.by_seed("472").unwrap().grows_in(summer.clock.season));
    }

    #[test]
    fn nothing_when_late_or_full() {
        let d = data();
        let p = Progress::default();
        let late = World::parse(&json!({"time": {"day": 26, "season": "spring"}, "player": {"money": 2000}}));
        assert!(seeds_to_buy(&late, &d, &p, &Knobs::default(), "SeedShop", 20, 0, &[]).is_empty());
        let w = World::parse(&json!({"time": {"day": 1, "season": "spring"}, "player": {"money": 2000}}));
        let full = seeds_to_buy(&w, &d, &p, &Knobs::default(), "SeedShop", 0, 0, &[]);
        assert!(full.iter().all(|w| w.count <= SAMPLE), "a full plot: samples of what is wanted, no more: {full:?}");
        assert!(seeds_to_buy(&w, &d, &Progress::default(), &Knobs::default(), "SeedShop", 0, 0, &[]).is_empty());
    }

    #[test]
    fn the_plot_grows_with_money() {
        let poor = World::parse(&json!({"player": {"money": 0}}));
        let rich = World::parse(&json!({"player": {"money": 50000, "skills": {"farming": 10}}}));
        assert_eq!(plot_target(&poor, &Knobs::default(), 0, 0), MIN_PLOT);
        assert_eq!(plot_target(&poor, &Knobs::default(), 0, 39), 39, "an empty purse gives up no tilled ground");
        assert_eq!(plot_target(&poor, &Knobs::default(), 0, 300), 45, "the cap still holds");
        assert_eq!(plot_target(&rich, &Knobs::default(), 0, 0), 45, "gold in the purse is no reason to farm less");
        assert_eq!(plot_target(&rich, &Knobs::default(), 200, 60), RICH_PLOT, "beside a big sprinkled field: a small plot");
        let saving = World::parse(&json!({"player": {"money": 20000, "skills": {"farming": 10}}}));
        assert_eq!(plot_target(&saving, &Knobs::default(), 0, 0), 45, "hand watering caps it");
        assert_eq!(plot_target(&saving, &Knobs::default(), 40, 0), 25, "less by hand as the sprinklers take over");
    }
}
