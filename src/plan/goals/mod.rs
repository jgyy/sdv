//! What the farm is steered by once it feeds itself: the Community Center's bundles and what each restores (the
//! Vault's bus first), the bridge on the beach, a marriage. Each as the errands it wants today.

pub mod books;
pub mod fiber;
pub mod honours;
pub mod isle;
pub mod kitchen;
pub mod orchard;
pub mod panel;
pub mod seasons;
pub mod story;

use serde_json::json;

use crate::base::JsonExt;
use crate::data::bundles;
use crate::data::perfection::Progress;
use crate::data::GameData;
use crate::plan::milestones::fetching;
use crate::plan::Inputs;
use crate::tasks::donate::{area_number, Bundles};
use crate::tasks::shop::Want;
use crate::tasks::town::{Cart, Press, Pressing, CART_DAYS, CART_SHUTS};
use crate::tasks::upkeep::Tidy;
use crate::tasks::{Memory, Sequence, Task};
use crate::world::{Season, Storage, World};

const LOG: crate::logging::Logger = crate::logging::Logger::new("sdvbot.goals");

/// Where the gold held back today is noted: {"day": the day, "gold": how much, "begun": the errand has been set out on}.
pub const GOLD_HELD: &str = "gold_held";
/// The errand the gold is held for.
pub const VAULT_ERRAND: &str = "pay the Vault's bundle";
/// The Vault's errand is to be begun by this (hhmm: once the farm's round is done, before anything else), and the
/// others of this file by that.
const VAULT_BY: i64 = 700;
const ERRANDS_BY: i64 = 1100;
/// Gold left in the purse beside the Vault's price.
const VAULT_SPARE: i64 = 300;
/// ... and on a season's first two days, when the purse goes into the ground and comes back threefold.
const SOWING_PURSE: i64 = 12_000;

/// The Vault's next bundle, when the purse can pay it today: its price. The bus, the desert and the Skull Cavern wait
/// on the four of them, and nothing else the same gold buys is worth as much. (Planned among the day's other
/// purchases it came last, thrice, with the gold gone on ore and a tool by the time the Community Center was reached.)
pub fn vault_due(w: &World, data: &GameData, progress: &Progress) -> Option<i64> {
    let c = &progress.center;
    if !c.unlocked || !c.can_read || c.joja || c.complete || crate::data::calendar::big_festival(&w.clock).is_some() {
        return None;
    }
    let area = area_number("Vault")?;
    if !c.notes.get(area).copied().unwrap_or(true) {
        return None;
    }
    let price = bundles::states(&data.bundles, &c.bundles).iter().filter(|s| !s.complete() && s.bundle.area == "Vault").flat_map(|s| s.wanted()).filter(|it| it.is_gold()).map(|it| it.count).min()?;
    let sowing = w.clock.season != Season::Winter && w.clock.day <= 2;
    (w.player.purse >= price + VAULT_SPARE + if sowing { SOWING_PURSE } else { 0 }).then_some(price)
}

/// Mornings running the gold may be held without the bundle getting paid before the hold is given up for a day.
const HELD_IN_VAIN: i64 = 3;

/// The Vault's bundle paid today: the gold for it is held back from everything else (noted for the day, and taken
/// off the purse the rest of the plan sees), and the errand goes with the journal's, ahead of the shops.
pub fn pay_vault(i: &Inputs, mem: &mut Memory) -> Option<(World, Box<dyn Task>)> {
    let gold = vault_due(i.world, i.data, i.progress)?;
    let area = area_number("Vault")?;
    // (held yesterday too, and still unpaid: something keeps the errand from its board. Not for ever)
    let old = mem.recall(GOLD_HELD).clone();
    let streak = if old["day"].as_i64() == Some(mem.day - 1) { old["streak"].int() + 1 } else if old["day"].as_i64() == Some(mem.day) { old["streak"].int() } else { 0 };
    if streak >= HELD_IN_VAIN {
        crate::log_warning!(LOG, "the Vault's bundle went unpaid {streak} mornings running with its gold held back: not held today");
        mem.forget(GOLD_HELD);
        return None;
    }
    mem.note(GOLD_HELD, json!({"day": mem.day, "gold": gold, "streak": streak}));
    crate::log_info!(LOG, "the Vault's bundle of {gold} gold can be paid ({} in the purse): held back for it, paid first", i.world.player.purse);
    let mut held = i.world.clone();
    held.player.money = (held.player.purse - gold).max(0);
    let errand = Sequence { label: VAULT_ERRAND.to_string(), tasks: vec![Box::new(Bundles::new(vec![area]))] };
    Some((held, Pressing::new(Box::new(errand), VAULT_BY)))
}

/// The gold held back today comes off what the farmer may spend (`money`; `purse` stays all of it, and the errand
/// it is held for pays out of that), until it is paid.
pub fn hold(world: &mut World, mem: &mut Memory) {
    story::note_ink(world, mem);
    let note = mem.recall(GOLD_HELD);
    if note["day"].as_i64() != Some(mem.day) {
        return;
    }
    let gold = note["gold"].int();
    if world.player.purse < gold {
        // (paid)
        mem.forget(GOLD_HELD);
        return;
    }
    world.player.money = world.player.purse - gold;
}

/// Where the mended bridge on the beach is noted (the day it was found whole).
pub const BRIDGE: &str = "beach_bridge";
/// The broken bridge's tile, its map action, and the wood it takes.
const BRIDGE_TILE: (i64, i64) = (58, 13);
const BRIDGE_ACTION: &str = "BrokenBeachBridge";
const BRIDGE_WOOD: i64 = 300;
/// Wood left by after the bridge (a chest, a keg, a coop's repairs).
const WOOD_KEPT: i64 = 60;

/// The Old Mariner stands on the beach's far side on a day of rain, until seven: his pendant and its price.
const MARINER_TILE: (i64, i64) = (80, 5);
const MARINER_UNTIL: i64 = 1830;
const PENDANT: &str = "460";
const RAIN_TOTEM: &str = "681";
const PENDANT_PRICE: i64 = 5000;

/// The cart's rare seed (a sweet gem berry grows of it in fall, and the statue in the Secret Woods gives a stardrop
/// for one), what it costs there, and the most paid on the cart for a thing a bundle waits for.
pub const RARE_SEED: &str = "347";
const RARE_SEED_PRICE: i64 = 1000;
const SWEET_GEM_BERRY: &str = "417";
const CART_MOST: i64 = 6000;
/// Gold left in the purse by a morning's look at the cart.
const CART_SPARE: i64 = 500;

/// The legendary fish the bot goes out for: (id, place, season, the corners of the bank it must be fished from,
/// the fishing level it asks, only in the rain). From the game's own table of where fish bite: the Angler for a
/// farmer standing north of the bridge by JojaMart (row 14 and above), the Glacierfish from the south tip of the
/// forest river's island, the Crimsonfish from the beach's east pier, the Legend in the mountain lake in the rain.
/// (... and how far from any shore its bobber must come down: the game's own figures.)
const LEGENDS: [(&str, &str, Season, ((i64, i64), (i64, i64)), i64, bool, i64); 4] = [
    ("160", "Town", Season::Fall, ((0, 0), (255, 14)), 3, false, 0),
    ("775", "Forest", Season::Winter, ((58, 87), (58, 87)), 6, false, 3),
    ("159", "Beach", Season::Summer, ((82, 0), (182, 100)), 5, false, 3),
    ("163", "Mountain", Season::Spring, ((0, 0), (255, 255)), 10, true, 4),
];
/// Fish that keep to one out-of-the-way water each and bite there the year round: (fish, place, what opens the way:
/// a letter filed or a thing carried). The void salmon of the witch's swamp, the slimejack of the bug lair, the
/// mutant carp of the sewer (one cast in ten).
/// Where the mystic tree was set, that it was fed, and what it is fed with.
const MYSTIC_AT: &str = "mystic_at";
const MYSTIC_FED: &str = "mystic_fed";
const TREE_FERTILIZER: &str = "(O)805";
const HIDDEN_WATERS: [(&str, &str, &str); 3] = [("795", "WitchSwamp", "witchStatueGone"), ("796", "BugLand", "krobusUnseal"), ("682", "Sewer", "rusty_key")];
/// The rod is out at one of them until this hour, for so many minutes from the first cast.
const HIDDEN_UNTIL: i64 = 1900;
const HIDDEN_MINUTES: i64 = 180;
/// Days a water found to have no cast for its fish is left alone.
const NO_WATER_DAYS: i64 = 3;
/// The rod is out for one until this hour (hhmm) at the latest, for so many minutes.
const LEGEND_UNTIL: i64 = 2130;
const LEGEND_MINUTES: i64 = 240;
/// The legend that bites only in the rain is fished for from this hour on a wet day.
const RAINY_FROM: i64 = 830;
/// What a rain totem is made of (a piece of hardwood, a bottle of truffle oil, five of pine tar).
const TOTEM_MAKINGS: [(&str, i64); 3] = [("709", 1), ("432", 1), ("726", 5)];

/// Is today the day of a legend that bites only in the rain (the Legend of the mountain lake, a wet day of spring,
/// never caught)? The island and the desert wait for another day then.
pub fn legend_day(w: &World, progress: &Progress) -> bool {
    LEGENDS.iter().any(|(id, _, season, _, level, wet, _)| *wet && w.clock.season == *season && w.clock.weather.wet() && w.player.skills.fishing >= *level && progress.fish.is_missing(id) && w.tool(crate::world::Tool::FishingRod).is_some())
}

/// Days after a planting of the tappers' grove before what is still missing there is planted again.
const GROVE_REPLANT: i64 = 10;
/// The Saloon's pizzas: bought up to so many when fewer than so many are left, and what one costs.
const DISHES: i64 = 30;
const DISHES_LOW: i64 = 10;
const DISH_PRICE: i64 = 600;
/// What Krobus asks for an iridium sprinkler.
const SPRINKLER_PRICE: i64 = 10_000;
/// The coffee bean (seed and crop in one), and the most the cart is paid for one.
const COFFEE: &str = "433";
const COFFEE_PRICE: i64 = 3000;
/// The stone a rich farm buys at Robin's for a dive's staircases (ninety-nine each), when less than so much is by.
const DIVE_STONE: i64 = 1500;
const DIVE_STONE_LOW: i64 = 3000;
const STONE_PRICE: i64 = 100;

/// Willy's boat, in the back room of his shop once he has written (the Community Center restored): its hull takes
/// two hundred hardwood, its anchor five iridium bars, its ticket machine five battery packs, each given at its own
/// tile with the things carried. The hull is reached across the water from the dock's end, two tiles below it.
pub const BOAT_HARDWOOD: i64 = 200;
const BOAT_ROOM: &str = "BoatTunnel";
const WILLY_OPENS: i64 = 900;
const WILLY_SHUTS: i64 = 1630;
const BOAT_PARTS: [(&str, &str, crate::world::Pos, Option<crate::world::Pos>, &str, i64); 3] = [
    ("willyBoatHull", "mend the hull of Willy's boat", (6, 8), Some((6, 10)), "709", BOAT_HARDWOOD),
    ("willyBoatAnchor", "mend the anchor of Willy's boat", (8, 10), None, "337", 5),
    ("willyBoatTicketMachine", "mend the ticket machine of Willy's boat", (4, 9), None, "787", 5),
];
/// The raccoon's stump in the forest, once the great tree has come down in a storm: a hundred hardwood mends it.
const STUMP_ACTION: &str = "FixRaccoonStump";
pub const STUMP_HARDWOOD: i64 = 100;
const STUMP: &str = "raccoon_stump";

/// Cherry bombs for a dive into the Skull Cavern: a mummy struck down rises again in ten seconds unless a blast ends
/// it, and the hundred of them the Adventurer's Guild asks for count only when ended. So many are carried on a dive;
/// what each is made of (copper ore, coal), and the coal left alone for everything else.
pub const BOMBS_A_DIVE: i64 = 8;
/// ... and by a farm with gold to spare, which blasts its way down (see `Mining::blast`): bombs proper, of four iron
/// ore and a lump of coal each, the ore and coal bought at Clint's when less than a dive's worth is by.
pub const BOMBS_RICH: i64 = 40;
const BOMB_COAL_KEPT: i64 = 10;
const BLAST_ORE: i64 = 160;
const BLAST_COAL: i64 = 60;
/// Coal for the furnaces (a lump a smelt, ten furnaces twice a day): bought up to so much when less than so much is
/// left, with gold to spare. (None at all for a season: thirty-three iridium ore lay unsmelted with the anchor of
/// Willy's boat one bar short, and the scarecrows went unmade.)
const COAL_LOW: i64 = 60;
const COAL_STOCK: i64 = 300;
const COAL_PRICE: i64 = 250;
const COAL_GOLD: i64 = 200_000;

/// Bombs for a dive: (how many the chests and the pack hold already, how many more to craft first, of which recipe,
/// made of which ore).
pub fn bombs_for_dive(all: &World, progress: &Progress) -> (i64, i64, &'static str, &'static str) {
    let had: i64 = crate::tasks::mine::BOMBS.iter().map(|id| all.count(id)).sum();
    let knows = |name: &str| progress.known_crafting.iter().any(|r| r == name);
    let rich = all.player.money >= crate::plan::activities::DIVE_RICH;
    // (the bomb proper when it is known and its iron is by; else the cherry bomb, of copper)
    let (recipe, ore, most) = if rich && knows("Bomb") && all.count("380") >= 4 { ("Bomb", "380", BOMBS_RICH) } else { ("Cherry Bomb", "378", BOMBS_A_DIVE) };
    let short = (most - had).max(0);
    let craft = if knows(recipe) { short.min(all.count(ore) / 4).min((all.count("382") - BOMB_COAL_KEPT).max(0)) } else { 0 };
    (had.min(most), craft, recipe, ore)
}

/// The Night Market's submarine (see [`crate::tasks::town::submarine`]): the three fish of the deep, and when the rod
/// is put up for the way home.
const SUBMARINE_FISH: [&str; 3] = ["798", "799", "800"];
const SUBMARINE_UNTIL: i64 = 2230;

/// Wild things a bundle may wait for, the season they are found in and the places walked for them.
const WILD: [(&str, Season, &[&str]); 3] = [
    ("406", Season::Fall, &["BusStop", "Town", "Mountain", "Forest", "Backwoods"]),
    ("392", Season::Winter, &["Beach"]),
    ("414", Season::Winter, &["BusStop", "Town", "Mountain", "Forest"]),
];
/// Such a round ends by this hour (hhmm).
const FORAGE_UNTIL: i64 = 1130;
/// The town day's round of the ground for the museum, and when it ends.
const MUSEUM_ROUND: [&str; 7] = ["Farm", "BusStop", "Town", "Beach", "Forest", "Mountain", "Backwoods"];
const MUSEUM_ROUND_UNTIL: i64 = 2100;
/// The museum's last three things and the one place the ground gives each (by the game's own tables).
const LAST_THREE: [(&str, &str); 3] = [("581", "Mountain"), ("582", "Backwoods"), ("116", "Beach")];
/// Slots free when it sets out.
const MUSEUM_ROOM: i64 = 10;
/// What Robin asks for the cellar.
const CELLAR_GOLD: i64 = 100_000;
/// The hours the Mines' soil is turned over in for a strange doll.
const SOIL_FROM: i64 = 1100;
const SOIL_UNTIL: i64 = 1900;
/// The snow yam, where it is dug for (the forest south of the farm: hundreds of bare tiles), and until when.
const SNOW_YAM: &str = "416";
const DIG_PLACE: &str = "Forest";
const DIG_UNTIL: i64 = 1200;

/// The days after the berry of the first year's seed went into the statue with one press and no stardrop came of it
/// (Y2 fall 26 = day 194 played): the statue stands fed, and these days' plans make the second press without a note.
const STATUE_FED_ON: std::ops::RangeInclusive<i64> = 195..=260;

/// Who can be courted, the first preferred when hearts are level (the first two love the gems the Mines give).
pub const SWEETHEARTS: [&str; 12] = ["Emily", "Abigail", "Leah", "Penny", "Maru", "Haley", "Sam", "Sebastian", "Harvey", "Alex", "Elliott", "Shane"];

/// The one courted: whoever is being dated (or is engaged or married), else the bachelor or bachelorette nearest
/// their eight hearts. Their visit and their gift come first every day: the wedding, the stardrop a spouse gives and
/// a year of the calendar hang on one villager's hearts.
pub fn sweetheart(progress: &Progress) -> Option<String> {
    let courted = |f: &&crate::data::perfection::Friend| matches!(f.status.as_str(), "dating" | "engaged" | "married");
    if let Some(f) = progress.friends.iter().find(courted) {
        return Some(f.name.clone());
    }
    let known = |n: &&str| progress.friend(n).filter(|f| f.met && !progress.unreachable.iter().any(|u| *u == f.name));
    // (max_by_key keeps the last of equals: the list is walked backwards so that the first named wins a tie)
    SWEETHEARTS.iter().rev().filter_map(|n| known(&n)).max_by_key(|f| f.points).map(|f| f.name.clone())
}

/// The most paid on the cart for one of a thing a collection lacks.
const CART_DEAR: i64 = 30_000;

/// What the travelling cart is looked over for: one of each thing an open bundle still wants and neither pack nor
/// chest holds (the cart is where a thing out of season or out of reach can be had: a snow yam in summer, a truffle
/// before there is a pig), and the rare seed while the statue's stardrop is not found.
pub fn cart_wants(all: &World, data: &GameData, progress: &Progress, rarecrows: &[String]) -> Vec<Want> {
    let mut wants: Vec<Want> = Vec::new();
    let c = &progress.center;
    if c.unlocked && c.can_read && !c.joja && !c.complete {
        let states = bundles::states(&data.bundles, &c.bundles);
        let mut wanted: Vec<(String, i64, i64)> = bundles::wanted_items(&states).into_iter().map(|(id, (count, quality, _))| (id, count, quality)).collect();
        wanted.sort();
        for (id, count, quality) in wanted {
            // (the cart's goods are of plain quality: a bundle's gold-star crops are grown)
            if quality > 0 || all.count(&id) >= count {
                continue;
            }
            let n = count - all.count(&id);
            wants.push(Want::id(&format!("(O){id}"), n, CART_MOST * n));
        }
    }
    // (coffee beans, which no shop sells: fifteen shipped are counted by "Polyculture", and one plant bears four every
    // other day through spring and summer)
    if progress.crops_shipped.get(COFFEE).is_some_and(|n| *n < honours::POLYCULTURE) && all.count(COFFEE) == 0 && matches!(all.clock.season, Season::Spring | Season::Summer) {
        wants.push(Want::id(&format!("(O){COFFEE}"), 1, COFFEE_PRICE));
    }
    // (one for the statue's stardrop, and after it one more to ship: the collection counts the berry too)
    let berry_wanted = !progress.stardrop("CF_Statue") || progress.shipped.is_missing(SWEET_GEM_BERRY);
    if berry_wanted && all.count(RARE_SEED) == 0 && all.count(SWEET_GEM_BERRY) == 0 {
        wants.push(Want::id(&format!("(O){RARE_SEED}"), 1, RARE_SEED_PRICE));
    }
    // whatever the shipping collection or the museum still lacks, when the cart happens to carry it (green tea stood
    // on it one winter Sunday, a thing the farm was a season from making, and was passed by), and what a dish known
    // and never cooked is short of
    let dishes = progress.cooking.missing.iter().filter(|n| progress.known_cooking.contains(n)).filter_map(|n| data.recipes.get(n, true)).flat_map(|r| r.ingredients.iter().map(|(id, _)| id.clone()));
    let lacking = progress.shipped.missing.iter().chain(progress.museum.missing.iter()).map(|id| crate::world::item::bare(id).to_string()).chain(dishes);
    for id in lacking.filter(|id| !id.starts_with('-') && all.count(id) == 0) {
        if !wants.iter().any(|w| w.id.as_deref() == Some(format!("(O){id}").as_str())) {
            wants.push(Want::id(&format!("(O){id}"), 1, CART_DEAR));
        }
    }
    // (and grapes up to the dehydrator's five, while no raisins were ever shipped)
    if progress.shipped.is_missing("Raisins") && all.count("398") < 5 {
        wants.push(Want::id("(O)398", 5 - all.count("398"), CART_DEAR));
    }
    // a rarecrow not had yet (the cart brings one of the festivals' now and then: the Festival of Ice's was missed at
    // a notice on its gate, and its day comes once a year)
    for id in crate::plan::economy::RARECROWS.iter().filter(|id| !rarecrows.iter().any(|r| r == *id)) {
        wants.push(Want::id(id, 1, CART_MOST));
    }
    wants
}

/// A water to be fished today for a fish still wanted: the fish that share it, their hours, and where in the place
/// they bite.
#[derive(Clone, Debug, PartialEq)]
pub struct Meet {
    pub place: String,
    pub fish: Vec<String>,
    pub from: i64,
    pub to: i64,
    pub haunt: crate::data::fish::Haunt,
}

/// The waters to be fished today for a bundle's sake or the collection's, one entry for each stretch of water (a
/// river's fish and a lake's are two sittings). Only fish that bite today (season, weather) at a water the bot
/// fishes, none of them at hand. The hours are the fish's own: the sitting itself is shorter ([`MEET_MINUTES`]) and
/// begins when the farmer gets there.
pub fn fish_to_meet(w: &World, all: &World, data: &GameData, progress: &Progress) -> Vec<Meet> {
    let c = &progress.center;
    if w.tool(crate::world::Tool::FishingRod).is_none() {
        return Vec::new();
    }
    let bundles_open = c.unlocked && c.can_read && !c.joja && !c.complete;
    let level = w.player.skills.fishing;
    let mut out: Vec<Meet> = Vec::new();
    let mut wanted: Vec<String> = if bundles_open { bundles::wanted_items(&bundles::states(&data.bundles, &c.bundles)).into_keys().filter(|id| all.count(id) == 0).collect() } else { Vec::new() };
    wanted.sort();
    // (and the collection's own fish of the season, those that will not bite next season first: a dorado, summer's
    // only, was "a new fish somewhere" for two summers and never the reason to stand at its river)
    let mut seasonal = seasons::fish_in_season(data, progress, w.clock.season);
    seasonal.sort_by_key(|(_, later)| *later);
    wanted.extend(seasonal.into_iter().map(|(id, _)| id).filter(|id| !wanted.contains(id)).collect::<Vec<_>>());
    // (and a fish a dish known and never cooked is made of, none of it at hand: the seafoam pudding waited two years
    // for a midnight carp, a fish of fall and winter nights long since in the collection and so never sat for again)
    let dishes = progress.cooking.missing.iter().filter(|n| progress.known_cooking.contains(n)).filter_map(|n| data.recipes.get(n, true));
    let for_a_dish: Vec<String> = dishes.flat_map(|r| r.ingredients.iter().map(|(id, _)| id.clone())).filter(|id| data.fish.get(id).is_some() && all.count(id) == 0 && !wanted.contains(id)).collect();
    wanted.extend(for_a_dish);
    for id in wanted {
        let Some(f) = data.fish.get(&id).filter(|f| !f.legendary && f.bites_today(&w.clock, level)) else { continue };
        // (its hours still to come today, an hour of them at least)
        let Some((from, to)) = f.next_window(w.clock.time).map(|(a, b)| (a.max(w.clock.time), b.min(if a >= FISH_UNTIL { NIGHT_FISH_UNTIL } else { FISH_UNTIL }))).filter(|(a, b)| crate::world::minutes_of(*b) - crate::world::minutes_of(*a) >= 60) else { continue };
        let fished = |h: &&crate::data::fish::Haunt| f.haunt_season(h, w.clock.season) && crate::plan::activities::FISHING_PLACES.contains(&h.location.as_str()) && !crate::data::calendar::festival_at(&w.clock, &h.location);
        let Some(haunt) = f.haunts.iter().find(fished) else { continue };
        match out.iter_mut().find(|m| m.haunt.same_water(haunt)) {
            Some(m) => {
                m.fish.push(id);
                m.from = m.from.min(from);
                m.to = m.to.max(to);
            }
            None => out.push(Meet { place: haunt.location.clone(), fish: vec![id], from, to, haunt: haunt.clone() }),
        }
    }
    // (two waters a day at most: the day has other errands)
    out.truncate(MEETS_A_DAY);
    out
}

/// Waters fished by appointment in one day, at most.
const MEETS_A_DAY: usize = 2;

/// No rod is out for a bundle's fish after this (hhmm): the walk home and bed.
const FISH_UNTIL: i64 = 2130;
/// ... and a fish of the night alone (the midnight carp bites from ten) is sat for until then: home by two.
const NIGHT_FISH_UNTIL: i64 = 2440;
/// The longest the rod is out for one as an errand, from its first cast. (The errand's own hours are the fish's:
/// held to three and a half hours from the first of them, the forest's morning sitting was over before the farm's
/// round let the farmer leave, sixty-five mornings running.)
const MEET_MINUTES: i64 = 210;

/// The day's errands for the bundles' sake and the marriage's: the bridge on the beach mended, the cart looked
/// over, the pendant bought.
pub fn errands(w: &World, data: &GameData, progress: &Progress, storage: Option<&Storage>, mem: &Memory) -> Vec<Box<dyn Task>> {
    let mut out: Vec<Box<dyn Task>> = Vec::new();
    let all = w.with_stored(storage);
    let clock = &w.clock;
    let keep = crate::plan::keep::Keep::build(w, data, progress, storage.is_some());
    // three galaxy souls bought of Mr. Qi: forged into the galaxy sword at home, with the mini-forge out of the chest
    // and twenty cinder shards a soul (the third makes it the infinity blade)
    let sword = isle::GALAXY_SWORD;
    if all.count(isle::SOUL) >= 3 && all.items().any(|i| i.id == sword) && all.count("848") >= 60 && all.items().any(|i| i.id == "(BC)MiniForge") {
        let needs = vec![("(BC)MiniForge".to_string(), 1), (isle::SOUL.to_string(), 3), ("848".to_string(), 60)];
        let forge = crate::tasks::town::ForgeSword::new(sword, isle::SOUL);
        out.push(Box::new(Sequence { label: forge.name(), tasks: vec![Box::new(Tidy::with_room(keep.clone(), 4)), Box::new(crate::tasks::upkeep::Fetch::new(needs)), Box::new(forge)] }));
    }
    // the mystic tree's seed, once made: into the ground in the tappers' grove, four tiles down from its first tree
    // (the clearing spares it as it spares the grove's own, and a tapper goes on it when it is grown)
    if all.count(crate::tasks::tapper::MYSTIC_SEED) > 0 {
        // (between two of the grove's trees that stand far enough apart: the row's own ground, walked every day.
        // Four tiles beyond its last tree was a corner nothing could stand beside)
        let mut row = crate::tasks::tapper::grove(mem);
        row.sort_by_key(|p| p.1);
        let between = row.windows(2).find(|w| w[1].1 - w[0].1 >= 6 && w[0].0 == w[1].0).map(|w| (w[0].0, (w[0].1 + w[1].1) / 2));
        if let Some(at) = between.or_else(|| row.first().map(|p| (p.0, p.1 - crate::tasks::tapper::MYSTIC_OFF))) {
            let mut plant = crate::tasks::craft::Place::new(&format!("(O){}", crate::tasks::tapper::MYSTIC_SEED), "Farm", at);
            plant.remember = Some(MYSTIC_AT.to_string());
            out.push(crate::plan::milestones::fetching(vec![(crate::tasks::tapper::MYSTIC_SEED.to_string(), 1)], Box::new(plant)));
        }
    } else if progress.shipped.is_missing("MysticSyrup") && mem.recall(MYSTIC_AT).is_null() && all.count("309") < 5 && w.tool(crate::world::Tool::Axe).is_some() && clock.time < 1500 {
        // (short of acorns for it: the forest's oaks are felled for theirs, two hours of an afternoon; shaking
        // them gave none in a whole spring)
        let fell = crate::tasks::forage::Lumber::oaks("Forest", 1700, 0.3);
        out.push(Box::new(crate::tasks::quest::Between { from: 1300, to: 1700, task: Box::new(Sequence { label: "fell the forest's oaks for their acorns".to_string(), tasks: vec![Box::new(Tidy::with_room(keep.clone(), 6)), Box::new(fell)] }) }));
    } else if progress.shipped.is_missing("MysticSyrup") && mem.recall(MYSTIC_AT).is_null() {
        // (another seed made while no mystic tree is remembered standing: the first was felled as a sapling)
        if let Some(r) = data.recipes.get("Mystic Tree Seed", false).filter(|r| r.ingredients.iter().all(|(id, n)| all.count(id) >= *n)) {
            out.push(crate::plan::milestones::fetching(r.ingredients.clone(), Box::new(crate::tasks::craft::Craft::new("Mystic Tree Seed", false, 1))));
        }
    } else if let Some(at) = crate::tasks::plot::from_json(&serde_json::json!([mem.recall(MYSTIC_AT)])).first().copied().filter(|_| mem.recall(MYSTIC_FED).is_null() && progress.shipped.is_missing("MysticSyrup")) {
        // (and a tree's fertilizer on it, once: it grows a stage every night with it, and in winter only with it)
        let mut feed = crate::tasks::craft::Place::new(TREE_FERTILIZER, "Farm", at);
        feed.remember = Some(MYSTIC_FED.to_string());
        if all.count(TREE_FERTILIZER) > 0 {
            out.push(crate::plan::milestones::fetching(vec![(TREE_FERTILIZER.to_string(), 1)], Box::new(feed)));
        } else if let Some(r) = data.recipes.get("Tree Fertilizer", false).filter(|r| progress.known_crafting.iter().any(|k| k == "Tree Fertilizer") && r.ingredients.iter().all(|(id, n)| all.count(id) >= *n)) {
            out.push(crate::plan::milestones::fetching(r.ingredients.clone(), Box::new(Sequence { label: "feed the mystic tree".to_string(), tasks: vec![Box::new(crate::tasks::craft::Craft::new("Tree Fertilizer", false, 1)), Box::new(feed)] })));
        }
    }
    // the museum's last two things, the prehistoric skull and the skeletal hand: the haunted skulls of the quarry's
    // mine drop them (the ground gives one for some twenty-five artifact spots dug in the right place, and two spots
    // a week show there), so the afternoon goes on those skulls until both are had
    let bones = ["581", "582"].iter().any(|id| progress.museum.is_missing(id) && all.count(id) == 0);
    // (pizzas for it from the Saloon, which opens at noon: the skulls cost some twenty-five of them a day, and the
    // hunt is not gone on, or is left, with fewer than three pieces of food. With none in hand the hunt waits for
    // the Saloon's door)
    let pizzas = all.count("206");
    if bones && pizzas < 30 && w.player.money >= 100_000 {
        out.extend(crate::tasks::shop::Shopping::new("Saloon", vec![Want::id("(O)206", 40 - pizzas, 30_000)]).map(|s| Box::new(s) as Box<dyn Task>));
    }
    let fed = w.count("206") >= 3;
    if bones && progress.has("ccCraftsRoom") && w.weapon().is_some() && clock.time < 1700 {
        let from = if fed { 1000 } else { 1300 };
        let hunt = Sequence { label: "hunt the quarry mine's skulls for the museum".to_string(), tasks: vec![Box::new(Tidy::with_room(keep.clone(), 10)), Box::new(crate::tasks::town::hunt::Quarry::new(1930))] };
        out.push(Box::new(crate::tasks::quest::Between { from, to: 2010, task: Box::new(hunt) }));
    }
    // an order off the board for bug meat by the hundred (Willy's, for the quality bobber's recipe): the mutant bug
    // lair under the sewers every day of it, where the bugs and grubs are thick (the Mines' floors gave thirteen
    // pieces in four days)
    let meat = progress.quests.orders.iter().any(|o| o.objectives.iter().any(|ob| ob.kind == "CollectObjective" && !ob.complete && ob.tags.iter().any(|t| t.contains("bug_meat"))));
    if meat && (progress.has("krobusUnseal") || w.player.has("krobusUnseal")) && w.weapon().is_some() && clock.time < 1700 {
        out.push(Box::new(crate::tasks::quest::Between { from: 900, to: 1900, task: Box::new(crate::tasks::town::hunt::Lair::new("BugLand", 1900)) }));
    }
    // an order off the board for things people threw away (Linus's twenty, for the fiber seeds' recipe): the rod in
    // the farm's own pond, where no fish lives and all that bites is rubbish (the town's river at the shortest cast
    // gave one piece in three afternoons), an afternoon a day while the order is open
    let trash = progress.quests.orders.iter().any(|o| o.objectives.iter().any(|ob| ob.kind == "CollectObjective" && !ob.complete && ob.tags.iter().any(|t| t.contains("trash"))));
    if trash && w.tool(crate::world::Tool::FishingRod).is_some() && clock.time < 1700 {
        let rod = crate::tasks::fish::Fishing::new("Farm", 1900);
        out.push(Box::new(crate::tasks::quest::Between { from: 1100, to: 1900, task: Box::new(Sequence { label: "fish the pond for what was thrown away".to_string(), tasks: vec![Box::new(Tidy::with_room(keep.clone(), 6)), Box::new(rod)] }) }));
    }
    // the jack-o-lantern, known since a Spirit's Eve and never made: a pumpkin and a torch, and the torch is made
    // first (a stick of wood and two of sap); the day's loop of recipes makes nothing whose makings must be made
    let lantern = progress.crafting.missing.iter().any(|r| r == "Jack-O-Lantern") && progress.known_crafting.iter().any(|r| r == "Jack-O-Lantern");
    if lantern && all.count("276") > 0 && all.count("388") > 0 && all.count("92") >= 2 {
        let torch = crate::tasks::craft::Craft::new("Torch", false, 1);
        let made = crate::tasks::craft::Craft::new("Jack-O-Lantern", false, 1);
        let needs = vec![("276".to_string(), 1), ("388".to_string(), 1), ("92".to_string(), 2)];
        out.push(Box::new(Sequence { label: "make the jack-o-lantern".to_string(), tasks: vec![Box::new(Tidy::with_room(keep.clone(), 3)), Box::new(crate::tasks::upkeep::Fetch::optional(needs)), Box::new(torch), Box::new(made)] }));
    }
    // the tub o' flowers (the Flower Dance's recipe, never made): a tulip bulb and jazz seeds bought in spring's last
    // days and poppy and spangle seeds in summer's, when it is too late for the chores to put them in the ground, and
    // kept by until all four lie together
    let tub = progress.crafting.missing.iter().any(|r| r == "Tub o' Flowers") && progress.known_crafting.iter().any(|r| r == "Tub o' Flowers");
    let pair: &[&str] = match clock.season { Season::Spring => &["427", "429"], Season::Summer => &["453", "455"], _ => &[] };
    let short: Vec<Want> = pair.iter().filter(|id| all.count(id) == 0).map(|id| Want::id(&format!("(O){id}"), 1, 400)).collect();
    if tub && clock.day >= 24 && !short.is_empty() && !crate::data::calendar::festival_at(clock, "Town") {
        out.extend(crate::tasks::shop::Shopping::new("SeedShop", short).map(|s| Box::new(s) as Box<dyn Task>));
    }
    // Caroline's sunroom, walked into on a dry day between nine and five: she shows her tea, and sends the tea
    // sapling's recipe (the leaves and the green tea are two of the shipping collection's last things). Nothing ever
    // took the farmer in there
    let tea = progress.known_crafting.iter().any(|r| r == "Tea Sapling");
    if !tea && !clock.weather.wet() && clock.time < 1500 && progress.friend("Caroline").is_some_and(|f| f.points >= 500) && !crate::data::calendar::festival_at(clock, "Town") {
        let call = crate::tasks::upkeep::Visit::new("call at Caroline's sunroom", crate::tasks::GoTo::location("Sunroom"));
        out.push(Box::new(crate::tasks::quest::Between { from: 900, to: 1650, task: Box::new(call) }));
    }
    // the tea sapling made of that recipe: set at the end of the orchard's row (its leaves come in the last week of
    // spring, summer and fall, and the chores pick them)
    if all.count("251") > 0 {
        if let Some(first) = orchard::row(mem).first() {
            let plant = crate::tasks::craft::Place::new("(O)251", "Farm", (first.0 - 3, first.1));
            out.push(crate::plan::milestones::fetching(vec![("251".to_string(), 1)], Box::new(plant)));
        }
    }
    // a banana or a mango sapling bartered for on the island: under the greenhouse's glass
    out.extend(orchard::tropical(&all, mem, progress.built.iter().any(|b| b == "Greenhouse")));
    // (and their fruit picked, two days in three: a tree holds three at the most; not on the island's day, which
    // leaves from the barn door)
    if clock.day % 3 != 1 {
        out.extend(orchard::pick_under_glass(mem));
    }
    // the orchard's row: a sapling set down anywhere else is taken up again, to be planted in the row
    for (key, at) in orchard::strays(mem) {
        out.push(Box::new(orchard::Uproot::new(&key, at)));
    }
    // the tappers' grove: the tapped trees among the crops felled once, and a seed of each kind set (and fed) in the
    // grove, again every so often until three trees stand there
    let grove = crate::tasks::tapper::grove(mem);
    if !grove.is_empty() && w.tool(crate::world::Tool::Axe).is_some() {
        use crate::tasks::tapper::{FellTapped, PlantGrove, GROVE_MOVED, GROVE_SOWN, SEEDS, TREE_FEED};
        if mem.recall(GROVE_MOVED).is_null() {
            let tidy = Box::new(Tidy::new(crate::plan::keep::Keep::build(w, data, progress, storage.is_some()), false));
            out.push(Box::new(Sequence { label: "fell the trees among the crops".to_string(), tasks: vec![tidy, Box::new(FellTapped::default())] }));
        }
        let sown = mem.recall(GROVE_SOWN).as_i64();
        let tapped = crate::tasks::tapper::tapped(mem).len();
        if sown.is_none() || (tapped < SEEDS.len() && sown.is_some_and(|d| clock.days_played - d >= GROVE_REPLANT)) {
            let mut needs: Vec<(String, i64)> = SEEDS.iter().filter(|(_, seed)| all.count(seed) > 0).map(|(_, seed)| (crate::world::item::bare(seed).to_string(), 1)).collect();
            needs.push((crate::world::item::bare(TREE_FEED).to_string(), all.count(TREE_FEED).min(SEEDS.len() as i64)));
            needs.retain(|(_, n)| *n > 0);
            let mut tasks: Vec<Box<dyn Task>> = Vec::new();
            // (tree feed made first, when none is by: five fiber and five stone each)
            if all.count(TREE_FEED) == 0 && progress.known_crafting.iter().any(|r| r == "Tree Fertilizer") && all.count("771") >= 15 && all.count("390") >= 15 {
                tasks.push(fetching(vec![("771".to_string(), 15), ("390".to_string(), 15)], Box::new(crate::tasks::craft::Craft::new("Tree Fertilizer", false, 3))));
            }
            tasks.push(Box::new(crate::tasks::upkeep::Fetch::optional(needs)));
            tasks.push(Box::new(PlantGrove::default()));
            out.push(Box::new(Sequence { label: "plant the tappers' grove".to_string(), tasks }));
        }
    }
    // Mr. Qi's treasure hunt and the witch's errand, a step at a time
    out.extend(story::errands(&all, progress));
    out.extend(story::witch(&all, progress, mem));
    out.extend(story::wizard(w, &all, progress));
    // the museum's translation guide, lying unread in a chest: read, the Dwarf can be talked to and befriended
    if all.count("326") > 0 && !w.player.has("dwarvish") {
        let read = crate::tasks::town::UseItem::new("read the Dwarvish Translation Guide", "(O)326");
        out.push(fetching(vec![("326".to_string(), 1)], Box::new(read)));
    }
    // the heavy furnace is made of two furnaces: made for it and it of them in one go (a furnace lying by is set up
    // on the farm by the next morning's plan)
    let knows = |r: &str| progress.known_crafting.iter().any(|k| k == r);
    if knows("Heavy Furnace") && progress.crafting.missing.iter().any(|r| r == "Heavy Furnace") {
        if let (Some(furnace), Some(heavy)) = (data.recipes.get("Furnace", false), data.recipes.get("Heavy Furnace", false)) {
            let mut needs: Vec<(String, i64)> = furnace.ingredients.iter().map(|(id, n)| (id.clone(), n * 2)).collect();
            for (id, n) in heavy.ingredients.iter().filter(|(id, _)| !id.starts_with("(BC)")) {
                match needs.iter_mut().find(|(have, _)| have == id) {
                    Some((_, m)) => *m += n,
                    None => needs.push((id.clone(), *n)),
                }
            }
            if needs.iter().all(|(id, n)| all.count(id) >= *n) {
                let tidy: Box<dyn Task> = Box::new(Tidy::with_room(keep.clone(), 4));
                let both: Vec<Box<dyn Task>> = vec![tidy, Box::new(crate::tasks::upkeep::Fetch::new(needs)), Box::new(crate::tasks::craft::Craft::new("Furnace", false, 2)), Box::new(crate::tasks::craft::Craft::new("Heavy Furnace", false, 1))];
                out.push(Box::new(Sequence { label: "make a heavy furnace of two furnaces".to_string(), tasks: both }));
            }
        }
    }
    // a day on the island, once the boat sails
    out.extend(isle::trip(w, &all, data, progress, &keep, mem));
    out.extend(isle::keepsake(&all, progress));
    out.extend(fiber::errands(w, &all, data, progress, &keep));
    out.extend(panel::errands(w, &all, progress, &keep));
    out.extend(panel::summit(w, progress));
    out.extend(books::errands(w, &all, progress, &keep));
    out.extend(story::shrine(w, &all, progress, mem));
    out.extend(story::mastery(progress));
    // Willy's boat: each part mended as soon as what it takes is at hand (the island beyond is a tenth of Perfection
    // and four of the achievements)
    if progress.has("willyBackRoomInvitation") && !progress.has("willyBoatFixed") {
        for (flag, label, at, stand, item, n) in BOAT_PARTS {
            if !progress.has(flag) && all.count(item) >= n {
                let press = Press::new(label, BOAT_ROOM, at, "Yes");
                let press = match stand {
                    Some(s) => press.from(s),
                    None => press,
                };
                let tidy = Box::new(Tidy::new(crate::plan::keep::Keep::build(w, data, progress, storage.is_some()), false));
                // (the day's first errand: the things fetched at home, the walk to Willy's door, the wait there
                // until it opens at nine. In its turn among the day's errands it was begun in the evening, eleven
                // days running, the shop long shut)
                let behind = crate::tasks::quest::Behind { open: WILLY_OPENS, door: "FishShop".to_string(), task: Box::new(press), goto: None };
                let errand = Sequence { label: label.to_string(), tasks: vec![tidy, Box::new(crate::tasks::upkeep::Fetch::new(vec![(item.to_string(), n)])), Box::new(behind)] };
                let timed = crate::tasks::quest::Between { from: 600, to: WILLY_SHUTS, task: Box::new(errand) };
                out.push(Box::new(crate::tasks::town::Foremost(Box::new(timed))));
                // (one part a day)
                break;
            }
        }
    }
    let boat_hull_due = progress.has("willyBackRoomInvitation") && !progress.has("willyBoatHull") && !progress.has("willyBoatFixed");
    // the house's second enlargement (a nursery: "Living Large", and the room two children need), out of hardwood
    // the boat's hull and the raccoon's stump do not still wait for
    let earlier = if boat_hull_due { BOAT_HARDWOOD } else { 0 } + if progress.has("raccoonTreeFallen") && !progress.has("raccoonMovedIn") && mem.recall(STUMP).is_null() { STUMP_HARDWOOD } else { 0 };
    if w.player.house == 1 && w.player.house_upgrade_days <= 0 && w.player.money >= honours::NURSERY_GOLD * 2 && all.count("709") >= honours::NURSERY_HARDWOOD + earlier {
        if let Some(robin) = crate::tasks::shop::Service::new("Carpenter", "have Robin enlarge the house again", &["Upgrade", "Yes"]) {
            out.push(fetching(vec![("709".to_string(), honours::NURSERY_HARDWOOD)], Box::new(robin.costing(honours::NURSERY_GOLD))));
        }
    }
    // the Dwarf's rarecrow (2,500 gold), the seventh of the eight: all eight bring the deluxe scarecrow's recipe
    if all.count("(BC)138") == 0 && mem.recall("rarecrow_138").is_null() && w.player.has("dwarvish") && w.player.money >= 20_000 && clock.day % 3 == 0 {
        out.extend(crate::tasks::shop::Shopping::new("Dwarf", vec![Want::id("(BC)138", 1, 5_000)]).map(|s| Box::new(s) as Box<dyn Task>));
    }
    // the house's third enlargement, the cellar (a hundred thousand gold, nothing else): with it comes the cask's
    // recipe, one of the crafting collection's
    if w.player.house == 2 && w.player.house_upgrade_days <= 0 && w.player.money >= CELLAR_GOLD * 3 && !progress.known_crafting.iter().any(|r| r == "Cask") {
        if let Some(robin) = crate::tasks::shop::Service::new("Carpenter", "have Robin dig the cellar", &["Upgrade", "Yes"]) {
            out.push(Box::new(robin.costing(CELLAR_GOLD)));
        }
    }
    // food for a farm with gold: the Saloon's pizza by the dozen, eaten below ground and on a long evening by the water
    let dish = crate::plan::keep::RICH_DISH;
    if w.player.money >= crate::world::RICH_MEALS && all.count(dish) < DISHES_LOW && clock.time < 2200 {
        let n = DISHES - all.count(dish);
        if let Some(shop) = crate::tasks::shop::Shopping::new("Saloon", vec![Want::id(&format!("(O){dish}"), n, n * DISH_PRICE * 2)]) {
            let tidy = Box::new(Tidy::with_room(crate::plan::keep::Keep::build(w, data, progress, storage.is_some()), 2));
            out.push(Box::new(Sequence { label: shop.name(), tasks: vec![tidy, Box::new(shop)] }));
        }
    }
    // the green doll the museum lacks: under Town (98, 5), once the secret note that says so has been read
    if progress.has("secretNote17") && !progress.has("secretNote17_done") && progress.museum.is_missing("126") && all.count("126") == 0 && clock.time < 1800 {
        out.push(Box::new(crate::tasks::town::HoeAt::new("dig up the doll a secret note tells of", "Town", (98, 5))));
    }
    // Krobus's void eggs for the mayonnaise machine: a jar for the bin and one for the strange bun (the henchman's
    // jar was the only one ever made)
    let void_wanted = i64::from(progress.shipped.is_missing("308")) + i64::from(progress.cooking.missing.iter().any(|d| d == "Strange Bun"));
    let void_short = void_wanted - all.count("305") - all.count("308");
    if void_short > 0 && w.player.has("rusty_key") && w.player.money >= 30_000 {
        if let Some(shop) = crate::tasks::shop::Shopping::new("ShadowShop", vec![Want::id("(O)305", void_short, void_short * 10_000)]) {
            out.push(Box::new(shop));
        }
    }
    // Krobus's iridium sprinkler, one every Friday: twenty-four tiles watered for ten thousand gold
    // (not while some lie by unset: eight did, and the ninth was bought)
    if clock.weekday() == 5 && w.player.has("rusty_key") && w.player.money >= SPRINKLER_PRICE * 10 && all.count("645") == 0 {
        if let Some(shop) = crate::tasks::shop::Shopping::new("ShadowShop", vec![Want::id(crate::plan::irrigation::IRIDIUM.item, 1, SPRINKLER_PRICE * 2)]) {
            out.push(Box::new(shop));
        }
    }
    // iron ore and coal for the cavern's bombs, bought likewise
    if crate::plan::activities::cavern_wanted(&all, progress) && w.player.money >= crate::plan::activities::DIVE_RICH && progress.known_crafting.iter().any(|r| r == "Bomb") {
        let had: i64 = crate::tasks::mine::BOMBS.iter().map(|id| all.count(id)).sum();
        let (ore, coal) = ((BLAST_ORE - all.count("380")).max(0), (BLAST_COAL - all.count("382")).max(0));
        if had < BOMBS_RICH / 2 && (ore > 0 || coal > 0) {
            let wants: Vec<Want> = [("(O)380", ore, 300), ("(O)382", coal, 300)].into_iter().filter(|(_, n, _)| *n > 0).map(|(id, n, price)| Want::id(id, n, n * price)).collect();
            if let Some(shop) = crate::tasks::shop::Shopping::new("Blacksmith", wants) {
                let tidy = Box::new(Tidy::with_room(crate::plan::keep::Keep::build(w, data, progress, storage.is_some()), 2));
                out.push(Box::new(Sequence { label: shop.name(), tasks: vec![tidy, Box::new(shop)] }));
            }
        }
    }
    if all.count("382") < COAL_LOW && w.player.money >= COAL_GOLD && clock.time < 1500 {
        let n = COAL_STOCK - all.count("382");
        if let Some(shop) = crate::tasks::shop::Shopping::new("Blacksmith", vec![Want::id("(O)382", n, n * COAL_PRICE * 2)]) {
            let tidy = Box::new(Tidy::with_room(crate::plan::keep::Keep::build(w, data, progress, storage.is_some()), 2));
            out.push(Box::new(Sequence { label: "buy coal for the furnaces".to_string(), tasks: vec![tidy, Box::new(shop)] }));
        }
    }
    // stone for the cavern's staircases, bought while the purse can spare it: twenty-five staircases a dive reach the
    // floors where the iridium is
    // (not while the Wizard's gold clock is unbought: a staircase is ninety-nine stone, ten thousand gold a floor,
    // and in thirty-two days a million and fifty thousand gold of stone went down the cavern while the clock, a
    // tenth of Perfection for ten million, waited on a purse that grew by seven hundred thousand)
    let clock_first = progress.has("hasPickedUpMagicInk") && !progress.gold_clock;
    if crate::plan::activities::cavern_wanted(&all, progress) && w.player.money >= crate::plan::activities::DIVE_RICH && all.count("390") < DIVE_STONE_LOW && progress.has("ccVault") && !clock_first {
        if let Some(shop) = crate::tasks::shop::Shopping::new("Carpenter", vec![Want::id("(O)390", DIVE_STONE, DIVE_STONE * STONE_PRICE * 2)]) {
            let tidy = Box::new(Tidy::with_room(crate::plan::keep::Keep::build(w, data, progress, storage.is_some()), 3));
            out.push(Box::new(Sequence { label: shop.name(), tasks: vec![tidy, Box::new(shop)] }));
        }
    }
    // the raccoon's stump (the boat's hull comes first: both are hardwood)
    if progress.has("raccoonTreeFallen") && !progress.has("raccoonMovedIn") && mem.recall(STUMP).is_null() && !boat_hull_due && all.count("709") >= STUMP_HARDWOOD {
        let press = Press::new("mend the raccoon's stump", "Forest", (0, 0), "Yes").at_action(STUMP_ACTION).gone(STUMP_ACTION, STUMP);
        out.push(fetching(vec![("709".to_string(), STUMP_HARDWOOD)], Box::new(press)));
    }
    // the season's agenda, said once a morning; and the achievements still to earn, on the first of every week
    if clock.time <= 700 {
        crate::log_info!(LOG, "{}", seasons::say(clock, &seasons::agenda(w, &all, data, progress)));
        if clock.day % 7 == 1 {
            for line in honours::report(&all, progress) {
                crate::log_info!(LOG, "{line}");
            }
        }
    }
    // winter's field: its wild things made into packets of seeds, as often as a set of the four is together (the
    // chores sow what is carried, the evening's round at the latest)
    if let Some((name, needs, sets)) = seasons::wild_packets(clock, &all, data, progress) {
        crate::log_info!(LOG, "the field in winter: {sets} packets of {name} from the wild things at hand");
        let needs: Vec<(String, i64)> = needs.into_iter().map(|(id, n)| (id, n * sets)).collect();
        let tidy = Box::new(Tidy::new(crate::plan::keep::Keep::build(w, data, progress, storage.is_some()), false));
        let craft = fetching(needs, Box::new(crate::tasks::craft::Craft::new(name, false, sets)));
        out.push(Box::new(Sequence { label: format!("craft {name} x{sets}"), tasks: vec![tidy, craft] }));
    }
    let beach_free = !crate::data::calendar::festival_at(clock, "Beach");
    // the bridge on the beach: three hundred wood, and beyond it the tide pools (the sea urchin and coral a bundle
    // and the collection want), the Old Mariner, and the pier a legend is fished from
    let mended = !mem.recall(BRIDGE).is_null();
    if !mended && all.count("388") >= BRIDGE_WOOD + WOOD_KEPT && beach_free {
        let press = Press::new("mend the bridge on the beach", "Beach", BRIDGE_TILE, "Yes").gone(BRIDGE_ACTION, BRIDGE);
        // (with a slot made for the wood: begun with a full pack, the fetch gave the errand up)
        let trip = fetching(vec![("388".to_string(), BRIDGE_WOOD)], Box::new(press));
        out.push(Box::new(Sequence { label: trip.name(), tasks: vec![Box::new(Tidy::with_room(keep.clone(), 2)), trip] }));
    }
    // the travelling cart, Fridays and Sundays
    if CART_DAYS.contains(&clock.weekday()) && clock.time < CART_SHUTS - 100 && !crate::data::calendar::festival_at(clock, "Forest") {
        let had: Vec<String> = crate::plan::economy::RARECROWS.iter().filter(|id| all.count(id) > 0 || !mem.recall(&format!("rarecrow_{}", crate::world::item::bare(id))).is_null()).map(|id| id.to_string()).collect();
        let wants: Vec<Want> = cart_wants(&all, data, progress, &had).into_iter().filter(|x| x.budget.min(RARE_SEED_PRICE) + CART_SPARE <= w.player.money).collect();
        if !wants.is_empty() {
            // (with slots for what is bought: a full pack had the cart refuse a sea urchin and the rare seed)
            let cart = Cart::new(wants);
            out.push(Box::new(Sequence { label: cart.name(), tasks: vec![Box::new(Tidy::with_room(keep.clone(), 3)), Box::new(cart)] }));
        }
    }
    // the pendant: the one dated has ten hearts, the house has its kitchen, it rains, and the bridge is mended
    let dated = progress.friends.iter().find(|f| f.status == "dating" && f.points >= 2500);
    let wed = progress.friends.iter().any(|f| matches!(f.status.as_str(), "engaged" | "married"));
    if let Some(f) = dated.filter(|_| !wed && w.player.house >= 1 && all.count(PENDANT) == 0) {
        if !clock.weather.wet() || !mended || !beach_free || clock.time >= MARINER_UNTIL - 100 {
            if clock.time <= 700 {
                crate::log_info!(LOG, "{} has ten hearts: the pendant waits for a day of rain{}", f.name, if mended { "" } else { " and the bridge on the beach" });
            }
            // a rain totem lying by calls tomorrow's rain (not in winter, when what falls is snow)
            if mended && !clock.tomorrow.wet() && clock.season != Season::Winter && all.count(RAIN_TOTEM) > 0 && w.player.money >= PENDANT_PRICE {
                let totem = crate::tasks::town::UseItem::new("call tomorrow's rain with a totem", &format!("(O){RAIN_TOTEM}"));
                out.push(fetching(vec![(RAIN_TOTEM.to_string(), 1)], Box::new(totem)));
            }
        } else if w.player.money >= PENDANT_PRICE {
            out.push(Box::new(Press::new("buy the pendant from the Old Mariner", "Beach", MARINER_TILE, "Buy").costing(PENDANT_PRICE).until(MARINER_UNTIL)));
        }
    }
    // a fish an open bundle waits for that can bite today: the rod is out at its water for its hours, as an errand
    // with a time to keep (left to the blocks of the day's spare hours, a year's last sunny summer afternoon went on
    // other errands and the pufferfish's bundle waits for the next summer)
    let dry = |place: &str, fish: &[String]| mem.recall(&crate::tasks::fish::Fishing::no_water_key(place, fish)).as_i64().is_some_and(|day| clock.days_played - day < NO_WATER_DAYS);
    for m in fish_to_meet(w, &all, data, progress).into_iter().filter(|m| !dry(&m.place, &m.fish)) {
        let names: Vec<String> = m.fish.iter().map(|id| data.objects.name(id)).collect();
        let stretch = match (m.haunt.bobber, m.haunt.within, m.haunt.outside.is_empty()) {
            (Some(b), _, _) => format!(", the bobber within {b:?}"),
            (_, Some(a), _) => format!(", in the water of {a:?}"),
            (_, _, false) => format!(", out of the water of {:?}", m.haunt.outside),
            _ => String::new(),
        };
        crate::log_info!(LOG, "the rod is out at {} between {} and {} for {}{stretch}", m.place, m.from, m.to, names.join(", "));
        let fishing = crate::tasks::fish::Fishing::new(&m.place, m.to).wanting(m.fish.clone()).haunting(m.haunt.clone()).lasting(MEET_MINUTES);
        out.push(Box::new(crate::tasks::quest::Between { from: m.from, to: m.to, task: Box::new(fishing) }));
    }
    // what grows wild this season and an open bundle waits for, none of it at hand (the fall's wild plum, the
    // winter's nautilus shell): a round of the places it is found in, every other day, in the morning
    let c = &progress.center;
    let open = c.unlocked && c.can_read && !c.joja && !c.complete;
    let wanted = if open { bundles::wanted_items(&bundles::states(&data.bundles, &c.bundles)) } else { Default::default() };
    let lacking = |id: &str| wanted.contains_key(id) && all.count(id) == 0;
    if clock.day % 2 == 0 && clock.time < FORAGE_UNTIL - 200 {
        if let Some((id, _, round)) = WILD.iter().find(|(id, season, _)| *season == clock.season && lacking(id)) {
            let round: Vec<String> = round.iter().filter(|p| !crate::data::calendar::festival_at(clock, p)).map(|p| p.to_string()).collect();
            out.push(Box::new(crate::tasks::forage::Forage::new(round, FORAGE_UNTIL).seeking(id)));
        }
    }
    // the museum's last things lie in the ground (each kind under the artifact spots of its own places: the rib in
    // town, the vertebra by the bus stop, the trilobite and the dried starfish on the beach, the egg, the cog and the
    // sword on the mountain and in the forest): on the day in three that is the town's, a round of all of them for
    // whatever the ground shows, with the hoe
    // (and on the desert's day too in winter, when the ground shows several times as many spots and the desert has
    // nothing the Guild still asks for)
    // (every day of winter once only the last three are missing: each lies in one place, and the three are an hour's walk)
    let last = progress.museum.missing.iter().all(|id| LAST_THREE.iter().any(|(m, _)| *m == crate::world::item::bare(id)));
    let round_day = clock.day % 3 == 0 || (clock.season == Season::Winter && (clock.day % 3 == 2 || last));
    if round_day && !progress.museum.missing.is_empty() && w.tool(crate::world::Tool::Hoe).is_some() && clock.time < MUSEUM_ROUND_UNTIL - 200 {
        // (only where what is still missing lies, when that is known: the rib on the mountain, the vertebra in the
        // backwoods, the dried starfish on the beach)
        let places: Vec<&str> = if last { LAST_THREE.iter().filter(|(m, _)| progress.museum.is_missing(m)).map(|(_, p)| *p).collect() } else { MUSEUM_ROUND.to_vec() };
        let round: Vec<String> = places.iter().filter(|p| !crate::data::calendar::festival_at(clock, p)).map(|p| p.to_string()).collect();
        // (from noon: an errand with no place of its own counts as "right here" and goes before every walk to town,
        // and begun at ten the round kept the call at Caroline's sunroom waiting until her door had shut)
        // (with room made first: a round ends the moment the pack is full, and begun with a morning's harvest in
        // the pack it was over at the bus stop ten minutes on, every time)
        let dig = crate::tasks::forage::Forage::new(round, MUSEUM_ROUND_UNTIL);
        let with_room = Sequence { label: "dig the ground over for the museum".to_string(), tasks: vec![Box::new(Tidy::with_room(keep.clone(), MUSEUM_ROOM)), Box::new(dig)] };
        // (from ten in winter: there is no field to see to, and a round begun at noon was "out of time" two places short)
        // (and from three the rest of the year, into the evening: with no place of its own the round goes ahead of
        // every walk to a counter, and begun at half past twelve it ended at half past five with Pierre and Robin
        // gone home and five errands dropped. The ground does not shut)
        // (and only once the museum has shut on a day there is something to hand in there: the round, "right here"
        // at three, went ahead of the walk to Gunther with a rusty cog and a golden mask, and came back at nine)
        let to_donate = progress.museum.missing.iter().any(|id| all.count(crate::world::item::bare(id)) > 0);
        let from = if to_donate { 1800 } else if clock.season == Season::Winter { 1300 } else { 1500 };
        out.push(Box::new(crate::tasks::quest::Between { from, to: MUSEUM_ROUND_UNTIL, task: Box::new(with_room) }));
    }
    // a strange doll the museum lacks and no secret note is left to lead to (the green one was dug up in town and
    // lost in the grass): the Mines' soil gives one for every few hundred tiles the hoe turns, and an afternoon turns
    // a hundred or two
    let dolls = ["126", "127"].iter().any(|id| progress.museum.is_missing(id) && all.count(id) == 0);
    let notes_spent = (!progress.museum.is_missing("126") || progress.has("secretNote17_done")) && (!progress.museum.is_missing("127") || progress.has("secretNote18_done"));
    if dolls && notes_spent && w.tool(crate::world::Tool::Hoe).is_some() && w.player.deepest_mine >= 5 && clock.time < SOIL_UNTIL - 200 {
        // (with a dozen slots free: what the soil gives filled the pack by half past three)
        let dig = Sequence { label: "turn over the Mines' soil for the museum".to_string(), tasks: vec![Box::new(Tidy::with_room(keep.clone(), 14)), Box::new(crate::tasks::town::soil::Soil::new(SOIL_UNTIL))] };
        out.push(Box::new(crate::tasks::quest::Between { from: SOIL_FROM, to: SOIL_UNTIL, task: Box::new(dig) }));
    }
    // a snow yam: under one tile in a dozen hoed anywhere off the farm, in winter (never lying about to be found)
    // (and while winter's packets of seed are sown, every morning: two of the four things a packet takes are only
    // ever dug up, and the field waits for them)
    let packets = seasons::packets_sown(clock);
    if clock.season == Season::Winter && (lacking(SNOW_YAM) || packets) && w.tool(crate::world::Tool::Hoe).is_some() && clock.time < DIG_UNTIL - 200 && !crate::data::calendar::festival_at(clock, DIG_PLACE) {
        let dig = crate::tasks::town::Dig::new(DIG_PLACE, SNOW_YAM, DIG_UNTIL);
        out.push(Box::new(if packets { dig.many() } else { dig }));
    }
    // a legendary fish in its season, never caught: an hour or three a morning at its own stretch of bank, until it is
    // (each bites one cast in five to ten there, and nowhere and never else)
    let mut legend: Option<Box<dyn Task>> = None;
    // a fish of a hidden water, never caught: one such water a day, three hours of it
    let rod = w.tool(crate::world::Tool::FishingRod).is_some();
    if let Some((id, place, _)) = HIDDEN_WATERS.iter().find(|(id, place, key)| rod && progress.fish.is_missing(id) && (progress.has(key) || w.player.has(key)) && !dry(place, &[id.to_string()])).filter(|_| clock.time < HIDDEN_UNTIL - 300) {
        let fishing = crate::tasks::fish::Fishing::new(place, HIDDEN_UNTIL).wanting(vec![id.to_string()]).lasting(HIDDEN_MINUTES);
        out.push(Box::new(crate::tasks::quest::Between { from: 600, to: HIDDEN_UNTIL, task: Box::new(fishing) }));
    }
    for (id, place, season, zone, level, wet, off) in LEGENDS {
        let bites = clock.season == season && w.player.skills.fishing >= level && (!wet || clock.weather.wet()) && progress.fish.is_missing(id) && !dry(place, &[id.to_string()]);
        // (in the last four hours it bites, by half past nine at the latest: the day's counters and villagers keep
        // office hours, a fish that bites till two in the morning does not. A morning of it, three hours and a half,
        // had Robin gone from her counter before the stone for a coop was bought)
        let until = data.fish.get(id).and_then(|f| f.next_window(600)).map_or(LEGEND_UNTIL, |(_, to)| to.min(LEGEND_UNTIL));
        // (the one that waits for rain has the whole of a wet day, from the farm's round on: a spring has two or
        // three such days, and one cast in ten brings it up. Its evening alone was five casts)
        let from = if wet { RAINY_FROM } else { crate::world::time_of(crate::world::minutes_of(until) - LEGEND_MINUTES) };
        if bites && w.tool(crate::world::Tool::FishingRod).is_some() && clock.time < until - 100 && !crate::data::calendar::festival_at(clock, place) {
            let fishing = crate::tasks::fish::Fishing::new(place, until).wanting(vec![id.to_string()]).standing(zone).off_shore(off);
            legend = Some(Box::new(crate::tasks::quest::Between { from, to: until, task: Box::new(fishing) }));
            break;
        }
    }
    // rain for it called with a totem, when tomorrow would be dry: one carried or lying by, else made of what is by
    if let Some((id, _, season, _, level, _, _)) = LEGENDS.iter().find(|l| l.5) {
        let wanted = clock.season == *season && clock.day < 28 && w.player.skills.fishing >= *level && progress.fish.is_missing(id) && rod && !clock.tomorrow.wet();
        if wanted && clock.time < 2000 {
            let totem = Box::new(crate::tasks::town::UseItem::new("call tomorrow's rain with a totem", &format!("(O){RAIN_TOTEM}")));
            if all.count(RAIN_TOTEM) > 0 {
                out.push(fetching(vec![(RAIN_TOTEM.to_string(), 1)], totem));
            } else if progress.known_crafting.iter().any(|r| r == "Rain Totem") && TOTEM_MAKINGS.iter().all(|(id, n)| all.count(id) >= *n) {
                let needs = TOTEM_MAKINGS.iter().map(|(id, n)| (id.to_string(), *n)).collect();
                let craft = fetching(needs, Box::new(crate::tasks::craft::Craft::new("Rain Totem", false, 1)));
                out.push(Box::new(Sequence { label: "call tomorrow's rain with a totem".to_string(), tasks: vec![craft, totem] }));
            }
        }
    }
    // the Night Market (winter 15 to 17, from five in the afternoon): its submarine dives to three fish found nowhere
    // else; a thousand gold a dive
    let deep: Vec<String> = SUBMARINE_FISH.iter().filter(|id| progress.fish.is_missing(id)).map(|id| id.to_string()).collect();
    let fare = crate::tasks::town::submarine::FARE;
    if clock.season == Season::Winter && (15..=17).contains(&clock.day) && !deep.is_empty() && w.player.money >= fare * 2 && w.tool(crate::world::Tool::FishingRod).is_some() {
        out.push(Box::new(crate::tasks::town::submarine::Ride::new(deep, SUBMARINE_UNTIL)));
    }
    // the statue in the Secret Woods: a sweet gem berry held up to it, and a second press for the stardrop it gives
    // (the berry gone into it already on an earlier day: the second press alone)
    let fed = !mem.recall(crate::tasks::town::STATUE_FED).is_null() || STATUE_FED_ON.contains(&clock.days_played);
    if !progress.stardrop("CF_Statue") && progress.has("beenToWoods") && (all.count(SWEET_GEM_BERRY) > 0 || fed) {
        let statue: Box<dyn Task> = Box::new(crate::tasks::town::Statue::new());
        let trip = if all.count(SWEET_GEM_BERRY) > 0 { fetching(vec![(SWEET_GEM_BERRY.to_string(), 1)], statue) } else { statue };
        out.push(Box::new(Sequence { label: trip.name(), tasks: vec![Box::new(Tidy::with_room(keep.clone(), 2)), trip] }));
    }
    // (the day's great errand keeps its own place: before everything)
    let mut out: Vec<Box<dyn Task>> = out.into_iter().map(|t| if t.foremost() { t } else { Pressing::new(t, ERRANDS_BY) }).collect();
    // (the evening's rod is no pressing errand: it keeps its own hours)
    out.extend(legend);
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn progress(friends: serde_json::Value) -> Progress {
        Progress::parse(&json!({"friends": friends, "cc": {"bundles": {"26": [false, false, false], "10": [false, false, false, true]}, "notes": [true, true, true, true, true, true], "unlocked": true, "can_read": true},
            "flags": ["ccDoorUnlock", "canReadJunimoText"]}))
    }

    fn data() -> GameData {
        let mut data = GameData::default();
        data.bundles = bundles::BundleSet::parse(&json!({"Vault/26": "25,000g/BO 21 1/-1 25000 25000/1//25,000g", "Fish Tank/10": "Specialty Fish/O 242 5/128 1 0 156 1 0 164 1 0 734 1 0/4/4//Specialty Fish"}));
        data
    }

    fn world(money: i64, day: i64) -> World {
        World::parse(&json!({"time": {"time": 600, "day": day, "season": "summer"}, "player": {"money": money, "house": 1}}))
    }

    #[test]
    fn the_vault_is_paid_the_morning_the_purse_holds_its_price() {
        let (data, progress) = (data(), progress(json!([])));
        assert_eq!(vault_due(&world(25_299, 10), &data, &progress), None);
        assert_eq!(vault_due(&world(25_300, 10), &data, &progress), Some(25_000));
        assert_eq!(vault_due(&world(30_000, 1), &data, &progress), None, "a season's first days sow first");
        assert_eq!(vault_due(&world(38_000, 1), &data, &progress), Some(25_000));
    }

    #[test]
    fn gold_held_is_not_spent() {
        let mut mem = Memory::load(None);
        mem.day = 7;
        mem.note(GOLD_HELD, json!({"day": 7, "gold": 25_000}));
        let mut w = world(26_000, 10);
        hold(&mut w, &mut mem);
        assert_eq!((w.player.money, w.player.purse), (1000, 26_000));
        // paid: the hold is over
        let mut w = world(1000, 10);
        hold(&mut w, &mut mem);
        assert_eq!(w.player.money, 1000);
        assert!(mem.recall(GOLD_HELD).is_null());
        // another day's note holds nothing
        mem.note(GOLD_HELD, json!({"day": 6, "gold": 25_000}));
        let mut w = world(26_000, 10);
        hold(&mut w, &mut mem);
        assert_eq!(w.player.money, 26_000);
    }

    #[test]
    fn a_hold_that_never_pays_is_given_up() {
        let (data, progress, knobs) = (data(), progress(json!([])), crate::learn::Knobs::default());
        let w = world(30_000, 10);
        let i = Inputs { world: &w, storage: None, data: &data, progress: &progress, knobs: &knobs };
        let mut mem = Memory::load(None);
        for day in 1..=3 {
            mem.day = day;
            let (held, errand) = pay_vault(&i, &mut mem).expect("held");
            assert_eq!((held.player.money, errand.name().as_str()), (5000, VAULT_ERRAND));
        }
        mem.day = 4;
        assert!(pay_vault(&i, &mut mem).is_none(), "three mornings in vain");
        mem.day = 5;
        assert!(pay_vault(&i, &mut mem).is_some(), "and tried again after a day");
    }

    #[test]
    fn the_one_nearest_eight_hearts_is_courted() {
        let p = progress(json!([{"name": "Emily", "points": 1387, "max": 2000, "met": true, "perfection": true, "status": "friendly"}, {"name": "Leah", "points": 868, "max": 2000, "met": true, "perfection": true, "status": "friendly"},
            {"name": "Clint", "points": 2500, "max": 2500, "met": true, "perfection": true, "status": "friendly"}]));
        assert_eq!(sweetheart(&p).as_deref(), Some("Emily"));
        let dating = progress(json!([{"name": "Emily", "points": 1387, "max": 2000, "met": true, "status": "friendly"}, {"name": "Leah", "points": 868, "max": 2500, "met": true, "status": "dating"}]));
        assert_eq!(sweetheart(&dating).as_deref(), Some("Leah"));
    }

    #[test]
    fn a_bundle_s_fish_is_met_in_its_hours() {
        let (mut data, p) = (data(), progress(json!([])));
        data.fish = crate::data::fish::FishTable::parse(&json!({
            "128": {"name": "Pufferfish", "difficulty": 80, "behavior": "floater", "times": [[1200, 1600]], "seasons": ["summer"], "weather": "sunny", "locations": [{"name": "Beach"}]},
        }));
        let with_rod = |time: i64, weather: &str| World::parse(&json!({"time": {"time": time, "day": 10, "season": "summer", "weather": weather}, "player": {"money": 9000, "skills": {"fishing": 10}},
            "inventory": [{"slot": 0, "id": "(T)FishingRod", "type": "tool", "tool": "FishingRod"}]}));
        let w = with_rod(900, "sun");
        let meet = fish_to_meet(&w, &w, &data, &p);
        assert_eq!(meet.iter().map(|m| (m.place.as_str(), m.fish.clone(), m.from, m.to)).collect::<Vec<_>>(), vec![("Beach", vec!["128".to_string()], 1200, 1600)], "its own hours: the sitting's length runs from the first cast");
        // not in the rain, nor once its hours are all but over
        let wet = with_rod(900, "rain");
        assert!(fish_to_meet(&wet, &wet, &data, &p).is_empty());
        let late = with_rod(1510, "sun");
        assert!(fish_to_meet(&late, &late, &data, &p).is_empty());
    }

    #[test]
    fn the_cart_is_asked_for_what_the_bundles_lack() {
        let (data, p) = (data(), progress(json!([])));
        let mut w = world(9000, 5);
        let all_had: Vec<String> = crate::plan::economy::RARECROWS.iter().map(|id| id.to_string()).collect();
        let wants = cart_wants(&w, &data, &p, &all_had);
        let ids: Vec<String> = wants.iter().filter_map(|x| x.id.clone()).collect();
        assert_eq!(ids, vec!["(O)128", "(O)156", "(O)164", "(O)347"]);
        assert!(cart_wants(&w, &data, &p, &all_had[1..]).iter().any(|x| x.id.as_deref() == Some("(BC)110")), "a rarecrow not had is asked for");
        // what is at hand is not asked for again
        w.inventory.push(crate::world::Item::parse(&json!({"id": "(O)128", "type": "object", "stack": 1})));
        assert!(!cart_wants(&w, &data, &p, &all_had).iter().any(|x| x.id.as_deref() == Some("(O)128")));
        // Friday: an errand; Saturday: none
        let friday = errands(&world(9000, 5), &data, &p, None, &Memory::load(None));
        assert!(friday.iter().any(|t| t.name().contains("cart")));
        assert!(errands(&world(9000, 6), &data, &p, None, &Memory::load(None)).is_empty());
    }
}
