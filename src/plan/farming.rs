//! The farming plan: how big the plot should be, where it grows next, and which seeds to buy for the tiles that stand
//! empty. Crops are chosen by profit per tile over the days left, with a bonus for a harvest the shipping collection or
//! a bundle still needs (a few of each such crop are planted even when they earn less).

use std::collections::HashSet;

use crate::data::bundles;
use crate::data::calendar::{self, Shop};
use crate::data::perfection::Progress;
use crate::data::GameData;
use crate::learn::Knobs;
use crate::tasks::farm::FREE_TILES;
use crate::tasks::plot;
use crate::plan::keep::Keep;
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
/// Tiles watered by hand at the very most.
const HAND_MOST: f64 = 60.0;
/// What a crop must earn a day, a tile, to be worth watering by hand, once the farmer fishes at this level.
const HAND_WORTH: f64 = 12.0;
const HAND_SKILL: i64 = 5;
/// Crops on a trellis planted at most (for a bundle; they take corners of the plot).
pub const TRELLIS_MOST: i64 = 2;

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
    // the hand-watering takes the morning: tiles over the target are given up (crops on them are still watered)
    tiles.truncate(target);
    if tiles.len() < target {
        let anchor = farm.spot("bin").or_else(|| farm.doors.iter().find(|d| d.to == "FarmHouse").map(|d| (d.x, d.y))).unwrap_or((farm.w / 2, farm.h / 2));
        let anchor = (anchor.0, anchor.1 + 4);
        let clear = plot::keep_clear(farm);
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
    inner: Option<Sequence>,
    shop: &'static Shop,
    /// what to keep when making room for the packets
    keep: Keep,
}

impl SeedRun {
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
            let today = seen[0].as_i64() == Some(ctx.mem.day);
            let (free, fed) = if today { (seen[1].as_u64().unwrap_or(0) as usize, seen[2].as_u64().unwrap_or(0) as usize) } else { (0, 0) };
            let growing: Vec<String> = ctx.mem.recall(GROWING).as_array().map(|a| a.iter().filter_map(|s| s.as_str().map(str::to_string)).collect()).unwrap_or_default();
            let wants = seeds_to_buy(ctx.world, ctx.data, ctx.progress, ctx.knobs, "SeedShop", free, fed, &growing);
            let Some(shop) = Shopping::new("SeedShop", wants).filter(|s| !s.wants.is_empty()) else { return Step::Done };
            // each kind of packet wants a slot, and the harvest just in may have taken them all
            let tidy = Box::new(Tidy::new(self.keep.clone(), false));
            self.inner = Some(Sequence { label: self.name(), tasks: vec![tidy, Box::new(shop)] });
        }
        self.inner.as_mut().map_or(Step::Done, |s| s.step(ctx))
    }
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

/// Seeds to buy at `shop` for `free` empty tiles: the best crop for most of them, a few of each needed one.
/// `fed`: how many of the empty tiles a sprinkler waters.
pub fn seeds_to_buy(world: &World, data: &GameData, progress: &Progress, knobs: &Knobs, shop: &str, free: usize, fed: usize, growing: &[String]) -> Vec<Want> {
    // (last season's seeds in the backpack take no room in the plot)
    let in_season = |seed: &str| data.crops.by_seed(seed).is_none_or(|c| c.grows_in(world.clock.season));
    let carried: i64 = world.items().filter(|i| i.is_seed() && in_season(i.bare_id())).map(|i| i.stack).sum();
    // (carried seeds fill tiles, but a crop the collection still wants is bought even so: it goes in first)
    let mut free = free as i64;
    let mut room = free - carried;
    // (not out of what a bigger backpack is about to cost)
    // (nor out of what a sword about to be bought costs: it is what lets the Mines be walked at all)
    let spare = world.player.money - crate::plan::milestones::backpack_due(world).unwrap_or(0) - crate::plan::milestones::sword_to_buy(world).map_or(0, |(_, price)| price);
    // (short of gold, nearly all of it goes into the ground: nothing else doubles it in a week)
    let poor = crate::plan::activities::poor(world);
    let budget = (spare as f64 * if poor { knobs.get("seed_budget").max(POOR_BUDGET) } else { knobs.get("seed_budget") }) as i64;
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
        .flat_map(|r| r.ingredients.iter().map(|(id, _)| id.clone()))
        .filter(|id| world.count(id) == 0)
        .collect();
    // (and what a quest asks for: Jodi's cauliflower, Demetrius's melon; hops for Pam's pale ale)
    let mut quest_wants: Vec<String> = progress.quests.kept().into_iter().filter(|(id, n)| world.count(id) < *n).map(|(id, _)| id).collect();
    if quest_wants.iter().any(|id| id == "303") {
        quest_wants.push("304".to_string());
    }
    let needed = |harvest: &str| progress.shipped.is_missing(harvest) || bundle_wants.contains_key(harvest) || dish_wants.iter().any(|d| d == harvest) || quest_wants.iter().any(|q| q == harvest);
    let mut out = Vec::new();
    let mut left = budget;
    // a few of each crop something still needs
    let holds = |seed: &str| world.items().any(|i| i.bare_id() == seed);
    // (bought even with the plot full: regrowing crops hold their tiles all season, and the plot is widened for these)
    // (a crop on a trellis only for a bundle, and only a couple: it goes in a corner of the plot)
    let bundle_trellis = |c: &crate::data::crops::CropInfo| c.trellis && (bundle_wants.contains_key(&c.harvest) || quest_wants.contains(&c.harvest));
    for (crop, _) in options.iter().filter(|(c, _)| needed(&c.harvest) && (!c.trellis || bundle_trellis(c)) && !holds(&c.seed) && !growing.contains(&c.seed)) {
        let price = crop.shops.get(shop).copied().unwrap_or(0).max(1);
        // (as many as a bundle asks for: the fodder bundle's ten wheat)
        // (short of gold, one plant of each: it ships its first fruit as well as five do, and the gold goes to the
        // crop that pays)
        let wanted = bundle_wants.get(&crop.harvest).map_or(0, |(n, _, _)| *n).max(if poor { 1 } else { SAMPLE });
        // (and one only of any that is not cheap, whatever a bundle counts: six corn and six melons for the bundles of
        // gold-starred crops took two thirds of a first summer's purse, and left ten tiles of the crop that pays)
        let wanted = if poor && price > CHEAP_SEED { 1 } else { wanted };
        let wanted = if crop.trellis { wanted.min(TRELLIS_MOST) } else { wanted };
        let n = wanted.min(left / price);
        if n > 0 {
            out.push(Want::id(&format!("(O){}", crop.seed), n, n * price));
            free = (free - n).max(0);
            room -= n;
            left -= n * price;
        }
    }
    // the most profitable crop (not on a trellis: the plot is walked through) for the rest
    if let Some((best, a_day)) = options.iter().find(|(c, p)| !c.trellis && *p > 0.0) {
        let price = best.shops.get(shop).copied().unwrap_or(0).max(1);
        // (a tile watered by hand takes a minute or two of every morning and two points of energy: a rod's worth of
        // a dozen gold a day, once the farmer can fish. A crop that earns less goes only where a sprinkler waters it:
        // a hundred and ten tiles by hand were three hours and half the day's strength, for corn at six gold a day)
        let by_hand = *a_day >= HAND_WORTH || world.player.skills.fishing < HAND_SKILL;
        let tiles = if by_hand { free } else { free.min(fed as i64) };
        let n = tiles.min(room).min(left / price);
        if n > 0 {
            match out.iter_mut().find(|w| w.id.as_deref() == Some(&format!("(O){}", best.seed))) {
                Some(w) => {
                    w.count += n;
                    w.budget += n * price;
                }
                None => out.push(Want::id(&format!("(O){}", best.seed), n, n * price)),
            }
        }
    }
    out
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
    fn old_seeds_take_no_room() {
        let d = data();
        let w = World::parse(&json!({"time": {"day": 1, "season": "spring"}, "player": {"money": 2000}, "inventory": [
            {"slot": 0, "id": "(O)999", "type": "object", "category": -74, "stack": 3},
            {"slot": 1, "id": "(O)472", "type": "object", "category": -74, "stack": 4}
        ]}));
        let count = |w: &World| seeds_to_buy(w, &d, &Progress::default(), &Knobs::default(), "SeedShop", 10, 0, &[]).iter().map(|w| w.count).sum::<i64>();
        assert_eq!(count(&w), 3, "seven seeds in hand will grow");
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
