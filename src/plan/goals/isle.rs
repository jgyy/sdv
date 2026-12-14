//! Ginger Island, as a day's plan: once Willy's boat is mended, a day there whenever there is something to be had
//! of it (see [`crate::tasks::isle`]). The first days are the walnuts': those within reach gathered, the golden
//! parrot paid for the rest, and the other parrots paid in their order as the walnuts come in. After that the
//! island's own fish (three the collection counts), and Leo, the boy in the jungle's hut, who is befriended like any
//! villager.

use crate::data::perfection::Progress;
use crate::data::social::Taste;
use crate::data::GameData;
use crate::tasks::isle::stall::{At, Stall};
use crate::tasks::isle::volcano::{Fill, Volcano, FARM_TOTEM};
use crate::tasks::isle::{Gather, Perches, Trip, FARE, GOLDEN, LEAVE_BY, PARROT_GOLD, WALNUTS};
use crate::tasks::social::{best_gift, Social, Visit};
use crate::tasks::upkeep::{Fetch, Tidy};
use crate::tasks::{Sequence, Task};
use crate::world::World;

/// The logger of the island's planning.
const LOG: crate::logging::Logger = crate::logging::Logger::new("sdvbot.isle");
/// Pizzas the volcano is not climbed without (once the farm buys them).
const CLIMB_DISHES: i64 = 8;

/// Gold left in the purse beside the golden parrot's price.
pub const PARROT_SPARE: i64 = 200_000;
/// A day on the island is planned before this hour only (hhmm).
const PLAN_BY: i64 = 1100;
/// The walnuts lying about are gathered until this hour; the parrots are paid after it, until the boat home.
const GATHER_UNTIL: i64 = 1600;
/// Slots made free before the boat is taken (the climb's pizzas, diamonds and totems come along, and with eight a
/// climb went up with a full pack).
const ROOM: i64 = 12;
/// The island's fish the collection counts, and the water each is fished from: the blue discus of the river in the
/// north, the lionfish of the sea off the dock, the stingray of the pirates' cave.
pub const FISH: [(&str, &str); 3] = [("838", "IslandNorth"), ("837", "IslandSouth"), ("836", "IslandSouthEastCave")];
/// The rod is out for one of them so many minutes from its first cast.
const FISH_MINUTES: i64 = 150;
/// Leo, and his hut (he is met by walking in once its parrot is paid), and the hour his visit is given up.
const LEO: &str = "Leo";
/// The hut of Leo's parrot.
const HUT: &str = "IslandHut";
/// Hour (hhmm) Leo's visit is given up.
const LEO_UNTIL: i64 = 1400;
/// The starfruit's seed, where the day it was last sown on the island is noted, and the days it is looked after then.
const STAR_SEEDS: &str = "486";
/// Where the day the starfruit was last sown is noted.
const STAR_SOWN: &str = "isle_starfruit_sown";
/// What the day the fruit salad's seeds were sown on the island is remembered under, by crop: melons, blueberries.
const SALAD_SOWN: [(&str, &str); 2] = [("254", "isle_melons_sown"), ("258", "isle_blueberries_sown")];

/// The key the sowing of the fruit salad's `crop` is remembered under.
fn salad_sown(crop: &str) -> &'static str {
    SALAD_SOWN.iter().find(|(c, _)| *c == crop).map_or("isle_salad_sown", |(_, k)| k)
}
/// Tiles of the island's field of ancient fruit (its rectangle less its sprinklers).
pub const ISLE_FIELD_TILES: i64 = 30 * 10 - 12;
/// Where how many of the island field's sprinklers stand is noted.
const ISLE_FIELD_SPRINKLERS: &str = "isle_field_sprinklers";
/// Where the island field's ancient fruit standing is noted (by its tending).
const ISLE_FIELD_PLANTS: &str = "isle_field_plants";
/// Gold a farm has before the island's field is grown for money.
const ISLE_FIELD_RICH: i64 = 1_000_000;

/// The island's field of ancient fruit, once the farm is rich and the island's farm is open: (seeds to take, sprinklers
/// to take, sprinklers to make first). Every visit picks what is ripe; the seeds the seed makers made go into the free
/// ground first, before the farm's field (here a seed bears every week of the year).
fn isle_field(all: &World, w: &World, mem: &crate::tasks::Memory) -> Option<(i64, i64, i64)> {
    use crate::tasks::town::glass::{ISLE_ANCIENT, ISLE_SPRINKLERS, SPRINKLER};
    if w.player.money < ISLE_FIELD_RICH || w.tool(crate::world::Tool::Hoe).is_none() {
        return None;
    }
    let standing = mem.recall(ISLE_FIELD_SPRINKLERS).as_i64().unwrap_or(0);
    let short = (ISLE_SPRINKLERS.len() as i64 - standing).max(0);
    let sprinklers = all.count(SPRINKLER).min(short);
    let made = [("336", 1), ("337", 1), ("787", 1)].iter().map(|(id, n)| all.count(id) / n).min().unwrap_or(0);
    let craft = (short - sprinklers).min(made).max(0);
    let (x0, y0, x1, y1) = ISLE_ANCIENT.rect;
    let room = (x1 - x0 + 1) * (y1 - y0 + 1) - ISLE_SPRINKLERS.len() as i64 - mem.recall(ISLE_FIELD_PLANTS).as_i64().unwrap_or(0);
    let seeds = all.count(crate::world::item::bare(ISLE_ANCIENT.seed)).min(room.max(0));
    let planted = mem.recall(ISLE_FIELD_PLANTS).as_i64().unwrap_or(0);
    (seeds > 0 || planted > 0).then_some((seeds, sprinklers + craft, craft))
}

/// The island's beds of ancient fruit in the money phase: (the bed, where its plants standing are noted, where its
/// sprinklers standing are).
pub const MONEY_BEDS: [(crate::tasks::town::glass::Bed, &str, &str); 3] = [
    (crate::tasks::town::glass::ISLE_ANCIENT, ISLE_FIELD_PLANTS, ISLE_FIELD_SPRINKLERS),
    (crate::tasks::town::glass::ISLE_NORTH, "isle_north_plants", "isle_north_sprinklers"),
    (crate::tasks::town::glass::ISLE_SOUTH, "isle_south_plants", "isle_south_sprinklers"),
];

/// The tiles of a bed that take a plant.
pub fn bed_tiles(bed: &crate::tasks::town::glass::Bed) -> i64 {
    let (x0, y0, x1, y1) = bed.rect;
    (x1 - x0 + 1) * (y1 - y0 + 1) - bed.sprinklers.len() as i64
}

/// The island's day in the money phase: its beds of ancient fruit reaped, and sown where bare while there is seed for
/// them; every seventh day, and every day while a bed still has room for the seed in stock.
fn money_trip(w: &World, all: &World, progress: &Progress, keep: &crate::plan::keep::Keep, mem: &crate::tasks::Memory) -> Option<Box<dyn Task>> {
    use crate::tasks::town::glass::{Glass, SPRINKLER};
    if w.player.money < ISLE_FIELD_RICH || w.tool(crate::world::Tool::Hoe).is_none() {
        return None;
    }
    let noted = |key: &str| mem.recall(key).as_i64().unwrap_or(0);
    // (each bed's note counts every plant of the crop on the island)
    let standing = MONEY_BEDS.iter().map(|(_, plants, _)| noted(plants)).max().unwrap_or(0);
    let room = (MONEY_BEDS.iter().map(|(bed, _, _)| bed_tiles(bed)).sum::<i64>() - standing).max(0);
    let seeds = all.count(crate::plan::keep::ANCIENT_SEEDS).min(room);
    let short: i64 = MONEY_BEDS.iter().map(|(bed, _, standing)| (bed.sprinklers.len() as i64 - noted(standing)).max(0)).sum();
    let last = mem.recall(crate::plan::money::ISLE_DAY).as_i64().unwrap_or(0);
    // (gone to when its crop is ripe: four fifths of it, or some of it for three days; and to sow it)
    let works = &progress.extra.works;
    let (ripe, crops) = (works.ripe.get("IslandWest").copied().unwrap_or(0), works.crops.get("IslandWest").copied().unwrap_or(0));
    let since = w.clock.days_played - last;
    let due = ripe > 0 && (ripe * 5 >= crops * 4 || since >= 3) || since >= crate::plan::money::ISLE_EVERY * 2 || last > w.clock.days_played;
    if !due && (seeds <= 0 || since < 1) {
        return None;
    }
    let mut before: Vec<Box<dyn Task>> = vec![Box::new(Tidy::with_room(keep.clone(), ROOM))];
    let sprinklers = all.count(SPRINKLER).min(short);
    let craft = (short - sprinklers).min([("336", 1), ("337", 1), ("787", 1)].iter().map(|(id, n)| all.count(id) / n).min().unwrap_or(0)).max(0);
    if craft > 0 {
        let r = [("336", craft), ("337", craft), ("787", craft)].iter().map(|(id, n)| (id.to_string(), *n)).collect();
        before.push(crate::plan::milestones::fetching(r, Box::new(crate::tasks::craft::Craft::new("Iridium Sprinkler", false, craft))));
    }
    let mut take = vec![(crate::plan::keep::ANCIENT_SEEDS.to_string(), seeds)];
    if sprinklers > 0 {
        take.push((crate::world::item::bare(SPRINKLER).to_string(), sprinklers));
    }
    if all.count(FARM_TOTEM) > 0 && w.count(FARM_TOTEM) == 0 {
        take.push((FARM_TOTEM.to_string(), 1));
    }
    before.push(Box::new(Fetch::optional(take)));
    let jobs: Vec<(Box<dyn Task>, i64)> =
        MONEY_BEDS.iter().map(|(bed, plants, standing)| (Box::new(Glass::tend(*bed).noting(plants).noting_sprinklers(standing)) as Box<dyn Task>, LEAVE_BY)).collect();
    let opens = if progress.has("willyHours") || w.player.flags.iter().any(|f| f == "willyHours") { 800 } else { 900 };
    Some(Box::new(Trip::new(before, jobs).opening(opens)))
}

/// Days the sown starfruit is looked after.
const STAR_DAYS: i64 = 30;
/// With the walnuts and parrots done, the island is gone to one day in three (the desert has the day after, the town the third).
const EVERY: i64 = 3;
/// Days after a day's gathering that found no walnut before the gathering alone takes the boat again.
const DRY_WAIT: i64 = 7;
/// What is remembered of the last day's gathering (a [`Gathered`]).
pub const GATHERED: &str = "isle_gather";

/// The last day's gathering of walnuts on the island (kept under [`GATHERED`]).
#[derive(Clone, Debug, Default, PartialEq, serde::Serialize, serde::Deserialize)]
#[serde(default)]
pub struct Gathered {
    /// the day it began (days played)
    pub day: i64,
    /// the walnuts found by then
    pub found: i64,
}
/// The volcano is climbed until this hour, and its job cut off (wherever the farmer then is) at that one.
const CLIMB_UNTIL: i64 = 1700;
/// Hour (hhmm) the volcano's job is cut off.
const CLIMB_CUT: i64 = 2300;
/// The Adventurer's Guild's list the volcano's sprites are on.
const SPRITES: &str = "FlameSpirits";
/// Farm totems made for the way home when fewer than so many are by (a piece of hardwood, a jar of honey and twenty
/// fiber each), and the honey kept by for them.
const TOTEMS: i64 = 2;
/// Fiber left alone by the totems.
const FIBER_KEPT: i64 = 1_100;
/// Honey kept by for the farm totems.
pub const TOTEM_HONEY: i64 = 4;

/// The ginger's round, made after the climb, ends by then.
const GINGER_UNTIL: i64 = 1930;

/// Ginger roots the known recipes never made still take: three for the dwarf's ginger ale, one for the island's warp
/// totem.
fn ginger_wanted(progress: &Progress) -> i64 {
    let cook = |r: &str| progress.cooking.is_missing(r) && progress.known_cooking.iter().any(|k| k == r);
    let craft = |r: &str| progress.crafting.is_missing(r) && progress.known_crafting.iter().any(|k| k == r);
    i64::from(cook("Ginger Ale")) * 3 + i64::from(craft("Warp Totem: Island"))
}
/// Mr. Qi's Walnut Room, where its board hangs, the orders taken off it (those the bot can do: the bottom of the
/// Mines in their dangerous week is five floors from the elevator's last stop), and his recipes with their prices
/// in gems, the cheapest first.
const QI_ROOM: &str = "QiNutRoom";
/// The tile of the board in the Walnut Room.
const QI_BOARD: crate::world::Pos = (2, 4);
// (and "Qi's Kindness", fifty loved gifts in a week: the rounds of visits give them anyway, loved first, and its forty
// gems are two of the recipes)
/// The special orders taken off Mr. Qi's board.
const QI_ORDERS: [&str; 2] = ["QiChallenge9", "QiChallenge7"];
/// The key to the town, as Mr. Qi's gem shop lists it (by name: it has no id of its own), and its price in gems.
const TOWN_KEY: &str = "name:Key To The Town";
/// Gems the key to the town costs.
const TOWN_KEY_GEMS: i64 = 20;

/// Is the key to the town still to buy, with the gems for it in hand?
fn town_key_wanted(progress: &Progress) -> bool {
    progress.qi_gems >= TOWN_KEY_GEMS && progress.extra.powers.iter().any(|p| p.id == "KeyToTheTown" && !p.had)
}

/// Mr. Qi's recipes by name, the cheapest first (the almanac has what each costs in gems).
const QI_RECIPES: [&str; 6] = ["Magic Bait", "Heavy Tapper", "Deluxe Fertilizer", "Hyper Speed-Gro", "Blue Grass Starter", "Hopper"];

/// What one of Mr. Qi's recipes costs in gems (more than any purse holds for one his machine does not sell).
fn qi_recipe_gems(recipe: &str) -> i64 {
    crate::data::almanac::island::recipe_gems(recipe).unwrap_or(i64::MAX)
}
/// A galaxy soul (three forged into the galaxy sword make it the infinity blade), its price in gems, and the swords.
pub const SOUL: &str = "896";
/// Gems a galaxy soul costs.
const SOUL_GEMS: i64 = 40;
/// Item id of the galaxy sword.
pub const GALAXY_SWORD: &str = "(W)4";

/// The mini-forge, as a thing carried.
pub const MINI_FORGE: &str = "(BC)MiniForge";

/// Three galaxy souls bought of Mr. Qi: forged into the galaxy sword at home, with the mini-forge out of the chest
/// and twenty cinder shards a soul (the third makes it the infinity blade, "Infinite Power"). The mini-forge is made
/// again when none is had (the one made for the collection went out with the chest's junk, and the three souls lay
/// in a chest for a year).
pub fn forge(all: &World, data: &GameData, progress: &Progress, keep: &crate::plan::keep::Keep) -> Option<Box<dyn Task>> {
    if all.count(SOUL) < 3 || !all.items().any(|i| i.id == GALAXY_SWORD) || all.count("848") < 60 {
        return None;
    }
    let mut tasks: Vec<Box<dyn Task>> = vec![Box::new(crate::tasks::upkeep::Tidy::with_room(keep.clone(), 4))];
    if !all.items().any(|i| i.id == MINI_FORGE) {
        let r = data.recipes.get("Mini-Forge", false).filter(|r| progress.known_crafting.iter().any(|k| k == "Mini-Forge") && r.ingredients.iter().all(|(id, n)| all.count(id) >= *n))?;
        tasks.push(crate::plan::milestones::fetching(r.ingredients.clone(), Box::new(crate::tasks::craft::Craft::new("Mini-Forge", false, 1))));
    }
    let needs = vec![(MINI_FORGE.to_string(), 1), (SOUL.to_string(), 3), ("848".to_string(), 60)];
    let forge = crate::tasks::town::ForgeSword::new(GALAXY_SWORD, SOUL);
    tasks.push(Box::new(crate::tasks::upkeep::Fetch::new(needs)));
    tasks.push(Box::new(forge));
    Some(Box::new(Sequence { label: "forge the galaxy souls into the sword".to_string(), tasks }))
}

/// Galaxy souls still to buy: up to three in all, as the gems allow, once Mr. Qi's recipes are all known and while
/// the galaxy sword is the best there is.
fn souls_to_buy(all: &World, progress: &Progress) -> Option<i64> {
    let recipes = QI_RECIPES.iter().all(|r| progress.known_crafting.iter().any(|k| k == r));
    let n = (3 - all.count(SOUL)).min(progress.qi_gems / SOUL_GEMS);
    (recipes && all.items().any(|i| i.id == GALAXY_SWORD) && n > 0).then_some(n)
}

/// The island's counters are shopped at until this hour.
const SHOP_UNTIL: i64 = 1500;
/// What the island's trader takes in kind: bone fragments, cinder shards, dragon's teeth, magma caps, mussels.
const BONE: &str = "881";
/// Bone fragments gathered up to this many.
const BONES_WANTED: i64 = 170;
/// Birdie's place by her hut, the locket she waits for, and the chain it comes back by: each thing handed to the
/// villager who gives the next (the rose goes to Sandy with the desert's bus).
const BIRDIE: (i64, i64) = (17, 58);
/// Item id of Birdie's locket.
const LOCKET: &str = "870";
/// Item id of the rose, the last thing of the keepsake chain.
pub const ROSE: &str = "866";
/// The keepsake chain as (item id, villager who gives the next).
const KEEPSAKE: [(&str, &str); 5] = [("864", "Kent"), ("865", "Gus"), ("867", "George"), ("868", "Wizard"), ("869", "Willy")];
/// Id of the quest of the keepsake chain.
const KEEPSAKE_QUEST: &str = "130";

/// The keepsake's chain in the valley: whichever of its things is at hand goes to its villager.
pub fn keepsake(all: &World, progress: &Progress) -> Option<Box<dyn Task>> {
    if progress.has("birdieQuestFinished") {
        return None;
    }
    let (id, npc) = KEEPSAKE.iter().find(|(id, _)| all.count(id) > 0)?;
    let visit = Social::new(vec![Visit::quest(npc, Some(id.to_string()), KEEPSAKE_QUEST)], 2200);
    Some(Box::new(crate::tasks::Sequence { label: format!("carry Birdie's keepsake on to {npc}"), tasks: vec![Box::new(Fetch::optional(vec![(id.to_string(), 1)])), Box::new(visit)] }))
}
/// The jungle's weeds are cut until this hour.
const WEEDS_UNTIL: i64 = 1800;
/// Minutes with the rod at a water that gives up a fossil.
const FOSSIL_MINUTES: i64 = 120;
/// Minutes with the rod for the journal's scraps.
const SCRAP_MINUTES: i64 = 240;
/// Where the journal's tenth scrap has an ostrich egg buried (IslandNorth).
const EGG_AT: (i64, i64) = (27, 28);
/// And with the pan (the water glints once or twice in two hours).
const PAN_MINUTES: i64 = 240;
/// Item id of a cinder shard.
const SHARD: &str = "848";
/// Item id of a dragon's tooth.
const TOOTH: &str = "852";
/// Item id of a magma cap.
const CAP: &str = "851";
/// Item id of a mussel.
const MUSSEL: &str = "719";

/// What is wanted of the resort's bar: Gus's recipe for the island's curry, and a pale ale for the shipping
/// collection (the valley's own comes of hops and a keg).
fn bar(w: &World, progress: &Progress) -> Option<Stall> {
    let recipe = !progress.known_cooking.iter().any(|r| r == "Tropical Curry");
    let ale = progress.shipped.is_missing("303");
    let built = progress.island.perches.iter().any(|p| p.name == "Resort" && !p.idle);
    (built && (recipe || ale) && w.player.money >= 5000)
        .then(|| Stall::new("shop at the resort's bar", "IslandSouth", At::Spot("bar"), if ale { vec![("(O)303".to_string(), 1)] } else { Vec::new() }, recipe))
}

/// What is wanted of the island's trader, with what is taken along to pay for it: taro tubers (two bone
/// fragments each), pineapple seeds (a magma cap each) and a banana sapling (five dragon's teeth) for crops the
/// shipping collection lacks, and his two recipes (thirty bone fragments, fifty cinder shards).
fn trader(all: &World, progress: &Progress, mem: &crate::tasks::Memory) -> Option<(Stall, Vec<(String, i64)>)> {
    if !progress.island.perches.iter().any(|p| p.name == "Trader" && !p.idle) {
        return None;
    }
    let (bones, shards, teeth, caps) = (all.count(BONE), all.count(SHARD), all.count(TOOTH), all.count(CAP));
    let knows = |r: &str| progress.known_cooking.iter().chain(progress.known_crafting.iter()).any(|k| k == r);
    let mut wants: Vec<(String, i64)> = Vec::new();
    let mut pay: Vec<(String, i64)> = Vec::new();
    let pudding = !knows("Banana Pudding") && bones >= 30;
    let soil = !knows("Deluxe Retaining Soil") && shards >= 50;
    if pudding {
        pay.push((BONE.to_string(), 30));
    }
    if soil {
        pay.push((SHARD.to_string(), 50));
    }
    // (the recipe first: what bone is left over goes on tubers)
    // (two tubers for the shipping collection out of the first bone there is, the recipe's thirty or no)
    let spare = bones - if pudding { 30 } else { 0 };
    if progress.shipped.is_missing("830") && all.count("831") == 0 && all.count("830") == 0 && spare >= 4 {
        wants.push(("(O)831".to_string(), 2));
        pay.push((BONE.to_string(), 4 + if pudding { 30 } else { 0 }));
    } else if progress.cooking.missing.iter().any(|d| d == "Poi")
        && all.count("830") < 4
        && all.count("831") == 0
        && spare >= 8
        && matches!(all.clock.season, crate::world::Season::Spring | crate::world::Season::Summer)
        && all.clock.day <= 14
    {
        // (four tubers for the poi, a dish known and never cooked: its four taro roots are a summer's crop on the farm)
        wants.push(("(O)831".to_string(), 4));
        pay.push((BONE.to_string(), 8 + if pudding { 30 } else { 0 }));
    }
    if progress.shipped.is_missing("832") && all.count("833") == 0 && all.count("832") == 0 && caps >= 2 {
        // (one cap is the shipping collection's own)
        wants.push(("(O)833".to_string(), (caps - 1).min(6)));
        pay.push((CAP.to_string(), (caps - 1).min(6)));
    }
    // (not once a banana tree stands under the glass: it takes a month to bear, and a second sapling was bought for
    // five more of the obelisk's teeth while the first grew)
    if progress.shipped.is_missing("91") && all.count("69") == 0 && all.count("91") == 0 && teeth >= 5 && mem.recall("glass_69").is_null() {
        wants.push(("(O)69".to_string(), 1));
        pay.push((TOOTH.to_string(), 5));
    }
    // (and a mango sapling for seventy-five mussels: the mango is the bin's, and the sticky rice's)
    if progress.shipped.is_missing("834") && all.count("835") == 0 && all.count("834") == 0 && all.count(MUSSEL) >= 75 && mem.recall("glass_835").is_null() {
        wants.push(("(O)835".to_string(), 1));
        pay.push((MUSSEL.to_string(), 75));
    }
    // (taro tubers for the greenhouse's bed, two bone fragments each, with fifty fragments kept back for the
    // ostrich incubator)
    let tubers = crate::plan::goals::panel::tubers_short(all, progress).min((bones - 60).max(0) / 2);
    if tubers > 0 {
        wants.push(("(O)831".to_string(), tubers));
        pay.push((BONE.to_string(), tubers * 2));
    }
    // (and pineapple seeds for the island's field, a magma cap each)
    let pines = crate::plan::goals::panel::pines_short(all, progress).min(caps);
    if pines > 0 {
        wants.push(("(O)833".to_string(), pines));
        pay.push((CAP.to_string(), pines));
    }
    // (golden coconuts, ten plain ones each, for the fossilized skull that lies in one of them now and then)
    // (and for the pineapple seeds that lie in one of seven, five at a time: the magma caps buy a seed or two a
    // visit, and the island's field wants four dozen)
    let skull = progress.has("islandNorthCaveOpened") && progress.has("fossilWanted820") && progress.crafting.is_missing("Ostrich Incubator") && all.count("820") == 0;
    // (as many as the coconuts at hand buy, up to four: waiting for fifty, the skull's coconuts were never bought)
    let golden = (all.count("88") / 10).min(4 - all.count("791"));
    if (skull || pines > 0 || crate::plan::goals::panel::pines_short(all, progress) > 5) && golden > 0 {
        wants.push(("(O)791".to_string(), golden));
        pay.push(("88".to_string(), golden * 10));
    }
    if wants.is_empty() && !pudding && !soil {
        return None;
    }
    // (one entry a kind, the most asked of it)
    let mut carry: Vec<(String, i64)> = Vec::new();
    for (id, n) in pay {
        match carry.iter_mut().find(|(c, _)| *c == id) {
            Some((_, have)) => *have = (*have).max(n),
            None => carry.push((id, n)),
        }
    }
    Some((Stall::new("barter with the island's trader", "IslandNorth", At::Spot("trader"), wants, pudding || soil), carry))
}

/// Is the volcano still wanted: its sprites on the Guild's list, its dragon's teeth for the island's obelisk?
pub fn volcano_wanted(all: &World, progress: &Progress) -> bool {
    let sprites = progress.monsters.iter().any(|m| m.key == SPRITES && m.left() > 0);
    let obelisk = !progress.built.iter().any(|b| b == "Island Obelisk") && all.count("852") < 10;
    // (and the mummified bat that lies under one of the volcano's stones)
    // (and its magma caps, which buy the pineapple seeds of the island's field)
    let caps = crate::plan::goals::panel::pines_short(all, progress) > all.count(CAP);
    let bat = caps || progress.has("islandNorthCaveOpened") && progress.has("fossilWanted827") && progress.crafting.is_missing("Ostrich Incubator") && all.count("827") == 0;
    // (and the dwarf's book on the fifth floor, once its ten diamonds are together: with the sprites, the obelisk and
    // the bat all done, the volcano was never climbed again, and "Well-read" waited on it with the diamonds in a chest)
    let book = !progress.has("read:Book_Diamonds") && all.count(crate::tasks::isle::volcano::DIAMOND) >= crate::tasks::isle::volcano::BOOK_DIAMONDS && all.count("Book_Diamonds") == 0;
    progress.has("willyBoatFixed") && all.weapon().is_some() && (sprites || obelisk || bat || book)
}

/// What a day on the island would be for: (walnuts to gather, parrots that can be paid).
pub fn wanted(w: &World, progress: &Progress) -> (bool, bool) {
    let isle = &progress.island;
    let purse = w.player.purse.max(w.player.money);
    let missing = WALNUTS - isle.found;
    // (while the golden parrot is unpaid every walnut found is ten thousand gold saved, and the first one opens the hut)
    let gather = !isle.golden_parrot && missing > 0;
    let golden = !isle.golden_parrot && missing > 0 && purse >= missing * PARROT_GOLD + PARROT_SPARE;
    let pay = isle.perches.iter().any(|p| p.name != GOLDEN && p.idle && p.available && isle.walnuts >= p.nuts);
    (gather, golden || pay)
}

/// The day's trip to the island, if the boat sails and there is something to do there. `all`: with what the chests
/// hold (a gift for Leo is fetched before the boat).
pub fn trip(w: &World, all: &World, data: &GameData, progress: &Progress, keep: &crate::plan::keep::Keep, mem: &crate::tasks::Memory) -> Option<Box<dyn Task>> {
    let clock = &w.clock;
    if !progress.has("willyBoatFixed")
        || clock.time >= PLAN_BY
        || w.player.money < FARE * 2
        || crate::data::calendar::festival_at(clock, "Beach")
        || crate::data::calendar::big_festival(clock).is_some()
    {
        return None;
    }
    // (with gold alone left to play for: the island's field of ancient fruit, once a week, and nothing else)
    if crate::plan::money::on(progress) {
        return money_trip(w, all, progress, keep, mem);
    }
    // (not on a day the Legend bites: a wet day of spring is the mountain lake's)
    if crate::plan::goals::legend_day(w, progress) {
        return None;
    }
    let (gather, pay) = wanted(w, progress);
    let isle = &progress.island;
    // (a day's gathering after which no walnut was found: what lies about is out of reach, behind lava or atop the
    // volcano, and the gathering alone takes the boat only a week later. Twenty-three days running the boat was taken
    // at seven for it, home at eight with no walnut more, the farm's seeds never bought and its chores "too late")
    let dry = mem.recall_as::<Gathered>(GATHERED).is_some_and(|last| last.day > 0 && last.day < clock.days_played && isle.found <= last.found && clock.days_played - last.day < DRY_WAIT);
    let gather = gather && !dry;
    let built = |name: &str| isle.perches.iter().any(|p| p.name == name && !p.idle);
    // the island's fish never caught, and Leo short of his ten hearts: every other day
    let rod = w.tool(crate::world::Tool::FishingRod).is_some();
    // (the pirates' cove only once the resort is mended: before, the walk to it jammed a step short, fifty-five days)
    let fish: Vec<(&str, &str)> = FISH
        .iter()
        .copied()
        .filter(|(id, place)| rod && progress.fish.is_missing(id) && (*place != "IslandNorth" || built("Hut")) && (!crate::tasks::isle::SOUTH_EAST.contains(place) || built("Resort")))
        .collect();
    // (once he has moved to the valley he is one of the villagers' round there: sent for on the island, the visit
    // walked off it by the dock to wherever he was, and the day's other jobs had "no route" back)
    let leo = progress.friend(LEO).filter(|f| !f.maxed() && built("Hut") && !progress.has("leoMoved"));
    // (with food that heals at hand, once the farm buys it: up with goat milk and pineapples, the farmer fell on the
    // top floor)
    let fed = w.player.money < crate::world::RICH_MEALS || all.count(crate::plan::keep::RICH_DISH) >= CLIMB_DISHES;
    let climb = built("Hut") && volcano_wanted(all, progress) && fed;
    let bar = bar(w, progress);
    let trader = trader(all, progress, mem);
    // (ginger is left in the ground until Caroline's order asks for a hundred of it: only what is dug after the
    // order is taken counts, so it is let grow thick, and then dug every day of the order's month)
    let ginger_order = crate::plan::goals::panel::wanted(progress) && crate::plan::goals::panel::asked(progress, crate::tasks::forage::GINGER);
    // (and a handful while what is made of it is still to be made once: left in the ground for the order alone, the
    // dwarf's ginger ale and the island's warp totem waited two years for four roots)
    let ginger = (ginger_order || all.count(crate::tasks::forage::GINGER) < ginger_wanted(progress)) && built("Turtle");
    // (Mr. Qi's room is reason enough: an order of his to take, or gems for a recipe)
    let qi_order = !progress.quests.orders.iter().any(|o| o.key.starts_with("QiChallenge")) && QI_ORDERS.iter().any(|k| progress.quests.available_orders.iter().any(|a| a == k));
    let qi_recipe = QI_RECIPES.iter().any(|r| !progress.known_crafting.iter().any(|k| k == r) && progress.qi_gems >= qi_recipe_gems(r));
    let qi = isle.found >= 100 && (qi_order || qi_recipe || town_key_wanted(progress) || souls_to_buy(all, progress).is_some());
    // (the dig site's bone nodes while bone is still asked for: Gunther's hundred for the bone mill's recipe, the
    // mill's own ten, the ostrich incubator's fifty)
    let bones = built("Bridge")
        && w.tool(crate::world::Tool::Pickaxe).is_some()
        && (all.count(BONE) < BONES_WANTED || ["823", "824"].iter().any(|id| progress.has(&format!("fossilWanted{id}")) && all.count(id) < 2))
        && ["Bone Mill", "Ostrich Incubator"].iter().any(|r| progress.crafting.is_missing(r));
    // (and the west shore's mussel stones until the trader's mango sapling is paid for)
    let mussels = built("Turtle")
        && w.tool(crate::world::Tool::Pickaxe).is_some()
        && (progress.shipped.is_missing("834") && all.count("835") == 0 && all.count("834") == 0 && all.count(MUSSEL) < 75 && mem.recall("glass_835").is_null()
            || progress.has("islandNorthCaveOpened") && progress.has("fossilWanted826") && progress.crafting.is_missing("Ostrich Incubator") && all.count("826") < 2);
    let cave =
        built("Bridge") && !progress.has("islandNorthCaveOpened") && progress.crafting.is_missing("Ostrich Incubator") && crate::tasks::isle::digsite::CAVE_BOMBS.iter().any(|id| all.count(id) > 0);
    let opened = progress.has("islandNorthCaveOpened") && progress.crafting.is_missing("Ostrich Incubator") && built("Bridge");
    let wanted = |id: &str| progress.has(&format!("fossilWanted{id}"));
    let office: Vec<&str> = crate::plan::keep::FOSSILS.iter().copied().filter(|id| opened && wanted(id) && all.count(id) > 0).collect();
    let hunting = opened && crate::plan::keep::FOSSILS.iter().any(|id| wanted(id));
    let survey = opened && !(progress.has("surveyFlowers") && progress.has("surveyStarfish"));
    // (one long hunt an island day, in turn: the pan for the tail, the scythe for the frog, the pickaxe up the
    // volcano for the bat. All three planned for one day, the pan took the morning and the other two ran out of time)
    let hunts: Vec<&str> = ["822", "828", "827"].into_iter().filter(|id| opened && wanted(id) && all.count(id) == 0).collect();
    let turn = hunts.get((clock.day.max(0) as usize / 3) % hunts.len().max(1)).copied().unwrap_or("");
    let egg = progress.has("journalScrap10") && !progress.has("Island_N_BuriedTreasure") && progress.shipped.is_missing("289");
    let (pine_fetch, pine_jobs, pine_reap) = crate::plan::goals::panel::island(all, progress);
    let pines = !pine_fetch.is_empty() || !pine_jobs.is_empty() || crate::plan::goals::panel::pines_short(all, progress) > 0 && all.count(CAP) > 0;
    let scraps = !progress.has("journalScrap10") && !progress.has("Island_N_BuriedTreasure") && progress.shipped.is_missing("289");
    let birdie = built("Turtle") && !progress.has("birdieQuestFinished") && (all.count(LOCKET) > 0 || !progress.has("birdieQuestBegun"));
    // (the Junimo huts' starfruit, sown and picked on the island's field while the huts still want them)
    let star = built("Turtle")
        && w.tool(crate::world::Tool::Hoe).is_some()
        && crate::plan::life::junimo::starfruit_short(all, progress) > 0
        && (all.count(STAR_SEEDS) > 0 || mem.recall(STAR_SOWN).as_i64().is_some_and(|d| clock.days_played - d < STAR_DAYS));
    // the fruit salad's melons and blueberries, while a dish still to cook wants them: their seeds sown, the fruit picked
    let salad: Vec<&crate::tasks::town::glass::Bed> = crate::tasks::town::glass::SALAD_BEDS
        .iter()
        .filter(|b| crate::plan::goals::kitchen::unmade_takes(data, progress, b.crop) && all.count(b.crop) == 0)
        .filter(|b| all.count(b.seed) > 0 || mem.recall(salad_sown(b.crop)).as_i64().is_some_and(|d| clock.days_played - d < STAR_DAYS))
        .collect();
    let star = star || !salad.is_empty();
    // the island's field of ancient fruit, for money once the farm is rich (see `isle_field`)
    let field = isle_field(all, w, mem);
    // (every day while the pineapples are being picked for the order: they bear again each week of its four)
    let regular = (clock.day % EVERY == 1 || pine_reap || ginger_order)
        && (mussels
            || birdie
            || cave
            || hunting
            || survey
            || egg
            || scraps
            || pines
            || star
            || field.is_some()
            || !fish.is_empty()
            || leo.is_some()
            || climb
            || bar.is_some()
            || trader.is_some()
            || ginger
            || qi
            || bones);
    if !gather && !pay && !regular {
        return None;
    }
    if clock.time <= 700 {
        crate::log_info!(
            LOG,
            "a day on the island: {} walnuts found, {} in hand, the golden parrot {}; parrots idle: {}; fish to catch {:?}; Leo {:?}",
            isle.found,
            isle.walnuts,
            if isle.golden_parrot { "paid" } else { "unpaid" },
            isle.perches.iter().filter(|p| p.idle).map(|p| format!("{} {}{}", p.name, p.nuts, if p.available { "" } else { " (waits)" })).collect::<Vec<_>>().join(", "),
            fish,
            leo.map(|f| (f.points, f.met))
        );
    }
    let mut before: Vec<Box<dyn Task>> = vec![Box::new(Tidy::with_room(keep.clone(), ROOM))];
    let mut jobs: Vec<(Box<dyn Task>, i64)> = Vec::new();
    if gather {
        jobs.push((Box::new(Gather::new(GATHER_UNTIL)), GATHER_UNTIL));
    }
    // (the parrots after the gathering whatever the morning's count said: a walnut shaken out of a bush today pays
    // the hut's parrot today)
    if gather || pay {
        jobs.push((Box::new(Perches::new(LEAVE_BY, PARROT_SPARE)), LEAVE_BY));
    }
    if let Some(f) = leo {
        if !f.met {
            // (he shows himself to whoever walks into his hut)
            jobs.push((Box::new(crate::tasks::upkeep::Visit::new("call at the hut in the island's jungle", crate::tasks::GoTo::location(HUT))), LEO_UNTIL));
        }
        // a gift he loves or likes, out of the pack or the chests (never what something else waits for)
        let gift = Some(f)
            .filter(|f| f.giftable(false))
            .and_then(|_| {
                best_gift(all, data, LEO, &|i| {
                    keep.keeps(i) && !keep.stock.iter().any(|s| s == i.bare_id()) && data.social.taste(LEO, &i.id, &data.objects) != Taste::Love
                        || progress.museum.is_missing(&i.id)
                        || keep.for_quest(i)
                        || keep.raccoons_want(i)
                        || crate::plan::goals::kitchen::unmade_takes(data, progress, i.bare_id())
                })
            })
            .map(|(i, _)| i.bare_id().to_string());
        if let Some(g) = &gift {
            before.push(Box::new(Fetch::optional(vec![(g.clone(), 1)])));
        }
        jobs.push((Box::new(Social::new(vec![Visit::new(LEO, gift)], LEO_UNTIL)), LEO_UNTIL));
    }
    // the cave north of the dig site, blown open with a bomb: the professor comes out to his field office, and only
    // then does the island give up its fossils (the ostrich incubator's recipe is the office's last reward)
    if cave {
        if let Some(bomb) = crate::tasks::isle::digsite::CAVE_BOMBS.iter().find(|id| all.count(id) > 0) {
            before.push(Box::new(Fetch::optional(vec![(bomb.to_string(), 1)])));
            jobs.push((Box::new(crate::tasks::isle::digsite::OpenCave::new()), LEAVE_BY));
        }
    }
    // the office's two surveys, answered once (with them and every fossil the professor's last gift comes)
    if survey {
        jobs.push((Box::new(crate::tasks::isle::digsite::Survey::new()), LEAVE_BY));
    }
    // the fossils at hand that the office's case still has a place for: carried there
    if !office.is_empty() {
        before.push(Box::new(Fetch::optional(office.iter().map(|id| (id.to_string(), 2)).collect())));
        jobs.push((Box::new(crate::tasks::isle::digsite::Office::new()), LEAVE_BY));
    }
    // (and the rod where a fossil is fished up, one in ten: the spine in the north's river, the snake's skull off
    // the west shore)
    for (id, place) in [("821", "IslandNorth"), ("825", "IslandWest")] {
        if opened && wanted(id) && all.count(id) == 0 && w.tool(crate::world::Tool::FishingRod).is_some() {
            jobs.push((Box::new(crate::tasks::fish::Fishing::new(place, LEAVE_BY).wanting(vec![id.to_string()]).lasting(FOSSIL_MINUTES)), LEAVE_BY));
        }
    }
    // the ostrich egg the journal's tenth scrap tells of, buried north of the dig site: dug up once the scrap is read
    if progress.has("journalScrap10") && !progress.has("Island_N_BuriedTreasure") && progress.shipped.is_missing("289") && w.tool(crate::world::Tool::Hoe).is_some() {
        jobs.push((Box::new(crate::tasks::town::HoeAt::new("dig up the journal's buried egg", "IslandNorth", EGG_AT)), LEAVE_BY));
    }
    // the island's field of pineapples, for Caroline's order when it asks for those (see `panel`)
    let (pine_fetch, pine_jobs, _) = crate::plan::goals::panel::island(all, progress);
    if !pine_fetch.is_empty() {
        // (a second sprinkler made for it when only one is spare: a bar of gold, one of iridium and a battery)
        let lack = crate::tasks::town::glass::PINE_SPRINKLERS.len() as i64 - crate::plan::goals::panel::count(progress, "pineSprinklers") - all.count(crate::tasks::town::glass::SPRINKLER);
        if let Some(r) = data
            .recipes
            .get("Iridium Sprinkler", false)
            .filter(|r| lack > 0 && progress.known_crafting.iter().any(|k| k == "Iridium Sprinkler") && r.ingredients.iter().all(|(id, n)| all.count(id) >= n * lack))
        {
            before.push(crate::plan::milestones::fetching(
                r.ingredients.iter().map(|(id, n)| (id.clone(), n * lack)).collect(),
                Box::new(crate::tasks::craft::Craft::new("Iridium Sprinkler", false, lack)),
            ));
        }
        before.push(Box::new(Fetch::optional(pine_fetch)));
    }
    for job in pine_jobs {
        jobs.push((job, LEAVE_BY));
    }
    // the huts' starfruit: what is ripe picked, and the seeds carried sown in what room the pineapples leave
    if star {
        jobs.push((Box::new(crate::tasks::town::glass::Glass::reap(crate::tasks::town::glass::STAR_BED)), LEAVE_BY));
        let seeds = all.count(STAR_SEEDS);
        if seeds > 0 {
            before.push(Box::new(Fetch::optional(vec![(STAR_SEEDS.to_string(), seeds)])));
            jobs.push((Box::new(crate::tasks::town::glass::Glass::sow(crate::tasks::town::glass::STAR_BED).noting(STAR_SOWN)), LEAVE_BY));
        }
    }
    if let Some((seeds, sprinklers, craft)) = field {
        use crate::tasks::town::glass::{Glass, ISLE_ANCIENT, SPRINKLER};
        if craft > 0 {
            let r = [("336", craft), ("337", craft), ("787", craft)].iter().map(|(id, n)| (id.to_string(), *n)).collect();
            before.push(crate::plan::milestones::fetching(r, Box::new(crate::tasks::craft::Craft::new("Iridium Sprinkler", false, craft))));
        }
        let mut take = vec![(crate::world::item::bare(ISLE_ANCIENT.seed).to_string(), seeds)];
        if sprinklers > 0 {
            take.push((crate::world::item::bare(SPRINKLER).to_string(), sprinklers));
        }
        before.push(Box::new(Fetch::optional(take)));
        jobs.push((Box::new(Glass::tend(ISLE_ANCIENT).noting(ISLE_FIELD_PLANTS).noting_sprinklers(ISLE_FIELD_SPRINKLERS)), LEAVE_BY));
    }
    for bed in salad {
        jobs.push((Box::new(crate::tasks::town::glass::Glass::reap(*bed)), LEAVE_BY));
        let seeds = all.count(bed.seed);
        if seeds > 0 {
            before.push(Box::new(Fetch::optional(vec![(crate::world::item::bare(bed.seed).to_string(), seeds)])));
            jobs.push((Box::new(crate::tasks::town::glass::Glass::sow(*bed).noting(salad_sown(bed.crop))), LEAVE_BY));
        }
    }
    // (and until that scrap is read, the rod off the island's shore: one bite in a dozen there is a scrap of the
    // journal, the surest way to them)
    if scraps && w.tool(crate::world::Tool::FishingRod).is_some() {
        jobs.push((Box::new(crate::tasks::fish::Fishing::new("IslandSouth", LEAVE_BY).lasting(SCRAP_MINUTES)), LEAVE_BY));
    }
    // (and the pan in the north's river, for the tail)
    if turn == "822" && all.items().any(|i| i.id == crate::tasks::isle::digsite::PAN) {
        before.push(Box::new(Fetch::optional(vec![(crate::tasks::isle::digsite::PAN.to_string(), 1)])));
        jobs.push((Box::new(crate::tasks::isle::digsite::Panning::new(PAN_MINUTES)), LEAVE_BY));
    }
    // Birdie's keepsake (the fairy dust's recipe is its reward): a first call on her begins it, and the locket
    // that comes back at the end of the chain of villagers is held up to her
    if !progress.has("birdieQuestFinished") && built("Turtle") {
        if all.count(LOCKET) > 0 {
            before.push(Box::new(Fetch::optional(vec![(LOCKET.to_string(), 1)])));
            jobs.push((Box::new(crate::tasks::isle::digsite::Call::new("bring Birdie the locket", "IslandWest", BIRDIE, Some(LOCKET))), LEAVE_BY));
        } else if !progress.has("birdieQuestBegun") {
            jobs.push((Box::new(crate::tasks::isle::digsite::Call::new("call on Birdie", "IslandWest", BIRDIE, None)), LEAVE_BY));
        }
    }
    // (the jungle's weeds, for the fiber the statue of blessings asks a thousand of, and for the mummified frog
    // that lies under one in so many)
    if all.count("771") < FIBER_KEPT && progress.crafting.is_missing("Statue Of Blessings") || turn == "828" {
        // (the west's six hundred first: the frog lies under one of the island's weeds in a hundred, wherever
        // they grow, and the jungle's own are nearly all cut)
        // (only the jungle's own weeds hold the frog: the one case of the game's weed kinds that drops it. The
        // west and the north are cut for fiber alone)
        let fiber = all.count("771") < FIBER_KEPT && progress.crafting.is_missing("Statue Of Blessings");
        // (the west after all: its six hundred weeds are of the island's own kind too, and stood uncut but for
        // those by the way in, the look round being some twenty tiles)
        let _ = fiber;
        // (only where the parrots have opened the way: the west's weeds were walked for behind the unpaid turtle, and
        // the farmer jammed against it sixty times over two days)
        for place in ["IslandWest", "IslandEast", "IslandNorth"].into_iter().filter(|p| crate::tasks::isle::open_by(built, p)) {
            jobs.push((Box::new(crate::tasks::forage::Lumber::weeds(place, WEEDS_UNTIL, 0.3)), WEEDS_UNTIL));
        }
    }
    if mussels {
        jobs.push((Box::new(crate::tasks::isle::digsite::Digsite::mussels(LEAVE_BY)), LEAVE_BY));
    }
    if bones {
        jobs.push((Box::new(crate::tasks::isle::digsite::Digsite::new(LEAVE_BY)), LEAVE_BY));
    }
    for (id, place) in fish {
        let fishing = crate::tasks::fish::Fishing::new(place, LEAVE_BY).wanting(vec![id.to_string()]).lasting(FISH_MINUTES);
        jobs.push((Box::new(fishing), LEAVE_BY));
    }
    // Mr. Qi's Walnut Room (a hundred walnuts open its door): an order off his board that can be done, when none is
    // under way, and his gems spent on the recipes still unknown (six of the crafting collection's are sold nowhere else)
    if isle.found >= 100 {
        let under_way = progress.quests.orders.iter().any(|o| o.key.starts_with("QiChallenge"));
        if let Some(key) = QI_ORDERS.iter().find(|k| !under_way && progress.quests.available_orders.iter().any(|a| a == *k)) {
            jobs.push((Box::new(crate::tasks::quest::AcceptOrder::at(key, QI_ROOM, QI_BOARD)), SHOP_UNTIL));
        }
        let knows = |r: &str| progress.known_crafting.iter().any(|k| k == r);
        if let Some(price) = QI_RECIPES.iter().find(|r| !knows(r) && progress.qi_gems >= qi_recipe_gems(r)).map(|r| qi_recipe_gems(r)) {
            crate::log_info!(LOG, "Mr. Qi's shop: {} gems in hand, a recipe at {price}", progress.qi_gems);
            jobs.push((Box::new(Stall::new("spend Mr. Qi's gems on a recipe", QI_ROOM, At::Action("QiGemShop"), Vec::new(), true)), SHOP_UNTIL));
        } else if town_key_wanted(progress) {
            // the key to the town (a power of the collection's): twenty gems
            crate::log_info!(LOG, "Mr. Qi's shop: {} gems in hand, the key to the town", progress.qi_gems);
            jobs.push((Box::new(Stall::new("buy the key to the town of Mr. Qi", QI_ROOM, At::Action("QiGemShop"), vec![(TOWN_KEY.to_string(), 1)], false)), SHOP_UNTIL));
        } else if let Some(n) = souls_to_buy(all, progress) {
            // his recipes all known: three galaxy souls, forty gems each, make the galaxy sword the infinity blade
            crate::log_info!(LOG, "Mr. Qi's shop: {} gems in hand, {n} galaxy souls to buy", progress.qi_gems);
            jobs.push((Box::new(Stall::new("buy galaxy souls of Mr. Qi", QI_ROOM, At::Action("QiGemShop"), vec![(format!("(O){SOUL}"), n)], false)), SHOP_UNTIL));
        }
    }
    if let Some(bar) = bar {
        jobs.push((Box::new(bar), SHOP_UNTIL));
    }
    if let Some((trader, carry)) = trader {
        before.push(Box::new(Fetch::optional(carry)));
        jobs.push((Box::new(trader), SHOP_UNTIL));
    }
    // (the climb before the ginger: it is what the day is for, the sprites of the Guild's last list and the dragon's
    // teeth, and begun at two after a morning's foraging it turned back at four on its first or second floor)
    if climb {
        // (with the can full: lava is crossed a splash a tile)
        before.push(Box::new(Fill::new()));
        // (and food that heals, from the chests: see `TRIP_DISHES`)
        let (dish, carried) = (crate::plan::keep::RICH_DISH, w.count(crate::plan::keep::RICH_DISH));
        if carried < crate::plan::keep::TRIP_DISHES && all.count(dish) > carried {
            before.push(Box::new(Fetch::optional(vec![(dish.to_string(), crate::plan::keep::TRIP_DISHES)])));
        }
        // (and the ten diamonds the dwarf on the fifth floor takes for his book, once they are together)
        let diamonds = crate::tasks::isle::volcano::BOOK_DIAMONDS;
        if !progress.has("read:Book_Diamonds") && all.count(crate::tasks::isle::volcano::DIAMOND) >= diamonds && all.count("Book_Diamonds") == 0 {
            before.push(Box::new(Fetch::optional(vec![(crate::tasks::isle::volcano::DIAMOND.to_string(), diamonds)])));
        }
        jobs.push((Box::new(Volcano::new(CLIMB_UNTIL).stones(turn == "827")), CLIMB_CUT));
    }
    // the island's ginger (for the shipping collection, the dwarf's ginger ale and the island's totem), while fewer
    // than a handful are by: a round of the west and the north, where it grows wild
    if ginger && w.tool(crate::world::Tool::Hoe).is_some() {
        jobs.push((
            Box::new(crate::tasks::forage::Forage::new(["IslandWest", "IslandNorth"].into_iter().filter(|p| crate::tasks::isle::open_by(built, p)).map(String::from).collect(), GINGER_UNTIL)),
            GINGER_UNTIL,
        ));
    }
    // (the counters before the long jobs: with the office, the pan, the weeds, the stones and the dig site ahead of
    // him the trader's hour was up before he was called on)
    // (and the climb next while its magma caps are what the pineapple seeds wait for: begun at four, after the
    // rod's four hours, it turned back at five from the second floor)
    let climb_first = crate::plan::goals::panel::pines_short(all, progress) > all.count(CAP);
    // (and the weeds before the climb: the frog under one of them is the field office's last piece, and behind
    // the climb their hours ran out three visits running)
    // (and the walnuts' gathering before the climb too: it is a day a week now, and begun at half past one after the
    // climb, its walk to the west's buried walnut ended at four, out of time, with four walnuts in reach undug)
    jobs.sort_by_key(|(t, _)| {
        if t.name().starts_with("barter") || t.name().starts_with("bring the fossils") || t.name().starts_with("answer the field") {
            0
        } else if t.name().starts_with("clear the Island") || t.name().starts_with("gather the island") {
            1
        } else if climb_first && t.name().starts_with("climb") {
            2
        } else {
            3
        }
    });
    // a farm totem or two for the way home, when the honey for them is by
    let totems = all.count(FARM_TOTEM);
    let makings = [("709", 1), ("340", 1), ("771", 20)];
    // (not out of the last fiber: the deluxe scarecrow asks forty and the statue of blessings a thousand, and a totem
    // home from the island took twenty of a stock of two hundred every third day until there were two)
    let fiber_spare = (all.count("771") - FIBER_KEPT).max(0) / 20;
    let can_make = makings.iter().map(|(id, n)| all.count(id) / n).min().unwrap_or(0).min(TOTEMS - totems).min(fiber_spare);
    if totems < TOTEMS && can_make > 0 && progress.known_crafting.iter().any(|r| r == "Warp Totem: Farm") {
        let needs = makings.iter().map(|(id, n)| (id.to_string(), n * can_make)).collect();
        before.push(crate::plan::milestones::fetching(needs, Box::new(crate::tasks::craft::Craft::new("Warp Totem: Farm", false, can_make))));
    } else if totems > 0 && w.count(FARM_TOTEM) == 0 {
        before.push(Box::new(Fetch::optional(vec![(FARM_TOTEM.to_string(), 1)])));
    }
    // (Willy opens at eight once his letter has said so, else at nine)
    let opens = if progress.has("willyHours") || w.player.flags.iter().any(|f| f == "willyHours") { 800 } else { 900 };
    Some(Box::new(Trip::new(before, jobs).opening(opens)))
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn names(t: Option<Box<dyn Task>>) -> Option<String> {
        t.map(|t| t.name())
    }

    #[test]
    fn the_island_waits_for_the_boat_and_for_something_to_do() {
        let keep = crate::plan::keep::Keep::default();
        let data = GameData::default();
        let w = World::parse(
            &json!({"time": {"time": 610, "day": 5, "season": "summer"}, "player": {"money": 2_000_000}, "inventory": [{"slot": 0, "id": "(T)FishingRod", "type": "tool", "tool": "FishingRod"}]}),
        );
        let none = Progress::parse(&json!({"flags": [], "island": {"found": 0}}));
        assert!(trip(&w, &w, &data, &none, &keep, &crate::tasks::Memory::default()).is_none(), "no boat yet");
        let first = Progress::parse(
            &json!({"flags": ["willyBoatFixed"], "island": {"found": 0, "walnuts": 0, "perches": [{"name": "GoldenParrot", "place": "IslandNorth", "x": 14, "y": 14, "nuts": -1, "state": "Idle", "available": true}]}}),
        );
        assert_eq!(wanted(&w, &first), (true, true));
        assert_eq!(names(trip(&w, &w, &data, &first, &keep, &crate::tasks::Memory::default())).as_deref(), Some("a day on the island"));
        // every walnut found and every parrot paid, on a day that is not the island's: nothing to go for
        let done = json!({"flags": ["willyBoatFixed"], "fish": {"missing": ["837"]}, "island": {"found": 130, "walnuts": 3, "golden_parrot": true, "perches": [{"name": "Hut", "nuts": 1, "state": "Complete", "available": true}]}});
        assert!(trip(&w, &w, &data, &Progress::parse(&done), &keep, &crate::tasks::Memory::default()).is_none());
        // ... and on one that is, for the fish still to catch
        let odd = World::parse(
            &json!({"time": {"time": 610, "day": 7, "season": "summer"}, "player": {"money": 2_000_000}, "inventory": [{"slot": 0, "id": "(T)FishingRod", "type": "tool", "tool": "FishingRod"}]}),
        );
        assert_eq!(names(trip(&odd, &odd, &data, &Progress::parse(&done), &keep, &crate::tasks::Memory::default())).as_deref(), Some("a day on the island"));
        // walnuts in hand and a parrot waiting for them: any day
        let pay = Progress::parse(
            &json!({"flags": ["willyBoatFixed"], "island": {"found": 130, "walnuts": 30, "golden_parrot": true, "perches": [{"name": "House", "nuts": 20, "state": "Idle", "available": true}]}}),
        );
        assert_eq!(wanted(&w, &pay), (false, true));
    }

    #[test]
    fn a_days_gathering_that_found_nothing_keeps_the_boat_home_for_a_week() {
        let keep = crate::plan::keep::Keep::default();
        let data = GameData::default();
        // (day 5: not the island's own day in three, so the gathering is the trip's only reason)
        let w = World::parse(&json!({"time": {"time": 610, "day": 5, "season": "summer", "days_played": 500}, "player": {"money": 100_000}}));
        let p = Progress::parse(
            &json!({"flags": ["willyBoatFixed"], "island": {"found": 45, "walnuts": 4, "perches": [{"name": "GoldenParrot", "place": "IslandNorth", "x": 14, "y": 14, "nuts": -1, "state": "Idle", "available": true}]}}),
        );
        let mut mem = crate::tasks::Memory::default();
        assert_eq!(names(trip(&w, &w, &data, &p, &keep, &mem)).as_deref(), Some("a day on the island"), "nothing remembered");
        mem.note_as(GATHERED, &Gathered { day: 498, found: 45 });
        assert!(trip(&w, &w, &data, &p, &keep, &mem).is_none(), "two days ago, and no walnut found since");
        mem.note_as(GATHERED, &Gathered { day: 498, found: 40 });
        assert!(trip(&w, &w, &data, &p, &keep, &mem).is_some(), "five found since");
        mem.note_as(GATHERED, &Gathered { day: 493, found: 45 });
        assert!(trip(&w, &w, &data, &p, &keep, &mem).is_some(), "a week on, tried again");
    }
}
