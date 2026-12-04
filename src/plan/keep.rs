//! What to keep, ship, store or throw away. Kept: tools, seeds and fishing tackle, crafting materials, what an
//! incomplete bundle or the museum still wants, ingredients of recipes not yet cooked or crafted, loved gifts for
//! villagers not yet at their maximum, and a little food for the Mines. Everything else that sells goes in the shipping
//! bin, which is also how the shipping collection fills up. Junk (fences, paths, signs and torches made once for the
//! crafting collection, the trash that comes up on a fishing line) is thrown away, and when the backpack is crowded the
//! things needed least soon go to the storage chest.

use std::collections::HashMap;

use crate::data::bundles::{self, BundleState};
use crate::data::perfection::Progress;
use crate::data::social::Taste;
use crate::data::GameData;
use crate::world::item::{bare, category};
use crate::world::{Item, ItemKind, Pos, Season, Storage, Tool, World};

/// Categories never sold: they build, craft, fish or grow something. (Fertilizers and tackle are not among them: the
/// bot puts neither to use, and each crowds a slot.)
pub const KEEP_CATEGORIES: [i64; 7] = [category::SEEDS, category::BAIT, category::METAL, category::BUILDING, category::CRAFTING, category::MONSTER_LOOT, category::EQUIPMENT];

/// Materials kept whatever their category: wood, stone, hardwood, fiber, coal, clay, sap, ores, bars, refined quartz,
/// battery packs, quartz, earth crystal, frozen tear, fire quartz, coral, clam, cactus fruit, coconut, banana and
/// dragon tooth (obelisks), sweet gem berry and rare seed (a stardrop), and crab pots waiting to be set (they have no
/// category of their own, and one went out with the shipping the day it was bought).
/// And Pierre's pantry goods, bought for dishes still to be cooked: two dishes may want one each.
pub const KEEP_IDS: [&str; 44] = [
    "178",
    "245",
    "246",
    "247",
    "419",
    "423",
    "388",
    "390",
    "709",
    "771",
    "382",
    "330",
    "92",
    "378",
    "380",
    "384",
    "386",
    "334",
    "335",
    "336",
    "337",
    "338",
    "787",
    "80",
    "86",
    "84",
    "82",
    "393",
    "372",
    "90",
    "88",
    "417",
    "347",
    "710",
    // (mussels, seventy-five of them the island trader's price for a mango sapling; dragon's teeth and magma caps)
    "719",
    "852",
    "851",
    // (bananas: ten for the island's obelisk)
    "91",
    // (prize tickets, for the mayor's prize machine: worth a gold piece each, every one went into the bin)
    "PrizeTicket",
    // (ancient seeds: sold as "out of season" in winter, they are the greenhouse's and next spring's best crop)
    "499",
    // (galaxy souls, bought of Mr. Qi for the forge)
    "896",
    // (the tappers' oak resin, maple syrup and pine tar: a keg takes the resin, a bee house the syrup. Every resin
    // went to Maru as a liked gift long after her hearts were full, and the second keg, which every keg after it
    // waits on, was never made: one keg beside thirty jars for years)
    "725",
    "724",
    "726",
];

/// Made once for the crafting collection and good for nothing after: fences, gates, floors, paths, torches, signs,
/// music blocks, the campfire.
/// (Not the torch: the jack-o-lantern is made of one and a pumpkin, and thrown away the moment it was made the
/// lantern never was.)
pub const JUNK_IDS: [&str; 23] = [
    "(O)322", "(O)323", "(O)324", "(O)298", "(O)325", "(O)328", "(O)401", "(O)329", "(O)331", "(O)333", "(O)293", "(O)840", "(O)841", "(O)405", "(O)407", "(O)409", "(O)411", "(O)415", "(O)463",
    "(O)464", "(BC)146", "(BC)37", "(BC)38",
];

/// Never used by the bot though not big craftables: cherry bombs.
const UNUSED_IDS: [&str; 1] = ["(O)286"];
/// The big craftables the bot places: chest, furnace, scarecrow, preserves jar, keg, bee house, cheese press,
/// mayonnaise machine, tapper. Any other (braziers, lamp posts, the charcoal kiln ...) is made once for the crafting
/// collection and then thrown out of a crowded chest.
const PLACED_IDS: [&str; 12] = ["(BC)130", "(BC)13", "(BC)8", "(BC)15", "(BC)12", "(BC)10", "(BC)16", "(BC)24", "(BC)105", "(BC)17", "(BC)19", crate::tasks::mine::STAIRCASE];
/// The sword Marlon gives away.
const STARTER_SWORD: &str = "(W)0";
/// Fishing rods, worst first.
const ROD_IDS: [&str; 5] = ["(T)TrainingRod", "(T)BambooPole", "(T)FiberglassRod", "(T)IridiumRod", "(T)AdvancedIridiumRod"];
/// What a chest holds, and how full it may get before it is cleared out.
pub const CHEST_SLOTS: usize = 36;
/// Slots of a chest taken before it is crowded and must be cleared out.
pub const CHEST_CROWDED: usize = CHEST_SLOTS - 4;

/// Pierre's pantry goods, bought on purpose for a dish: they stay in the pack until it is cooked.
const PANTRY_IDS: [&str; 5] = ["245", "246", "247", "419", "423"];

/// Sweet gem berry and rare seed: not even a first one is shipped.
const STARDROP_IDS: [&str; 2] = ["417", "347"];

/// The island's fossils: skull, spine, tail, leg, ribs, snake skull, snake vertebrae, mummified bat and frog.
pub const FOSSILS: [&str; 9] = ["820", "821", "822", "823", "824", "825", "826", "827", "828"];
/// Seeds that grow trees: acorn, maple seed, pine cone, mahogany seed and mossy seed.
pub const TREE_SEEDS: [&str; 5] = ["309", "310", "311", "292", "MossySeed"];

/// Food kept for the Mines (a day down there with the first sword costs a hundred health and more; ten spring onions
/// gave back fifty, and the trip ended at two in the afternoon).
pub const FOOD: i64 = 30;
/// Points in the Fair's grange display from which a thing is worth putting one by for it.
const FAIR_POINTS: i64 = 4;
/// Gold a point of edibility may cost in what is kept as food (a point is two and a half of energy; the Saloon's salad
/// sells energy at two gold a point of it).
const FOOD_WORTH: i64 = 5;
/// Loved gifts kept of each kind.
pub const GIFTS: i64 = 3;
/// Cheap items many villagers like, kept by to give (so many in all, and of one kind), if worth no more than this.
const STOCK: i64 = 60;
/// Cheap items kept by to give, in all.
const STOCK_KIND: i64 = 15;
/// Gold the most a cheap item kept by to give may be worth.
const STOCK_PRICE: i64 = 250;
/// Villagers that must like an item before it is kept by to give.
const STOCK_LIKERS: usize = 6;
/// Backpack slots a day of gathering wants free (the morning's harvest alone takes four or five).
pub const ROOM: i64 = 6;
/// Below this priority an item is shipped rather than carried when there is no chest to put it in.
const SPARE: i64 = 40;

/// What is kept, and what is carried, in the pack and the chests, as worked out from the world and the progress.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Keep {
    /// bare id -> how many to keep
    pub counts: HashMap<String, i64>,
    /// the ones carried as food for the Mines
    pub food: Vec<String>,
    /// bare ids the shipping collection still wants
    pub unshipped: Vec<String>,
    /// bare ids kept only to be given away (a visit may give them; they are not shipped)
    pub stock: Vec<String>,
    /// crops a bundle wants gold-starred: bare id -> the least quality that counts. Only stacks that good are kept
    /// for it (and only those in the chest count as already put by)
    pub starred: HashMap<String, i64>,
    /// bare ids of seeds that grow neither this season nor the next: the first to be put away or sold for room
    pub off_season: Vec<String>,
    /// bare ids a quest asks for: never a present for anyone but the quest's own villager
    pub quest: Vec<String>,
    /// the statue's stardrop is had
    pub statue: bool,
    /// the best weapon carried (its id): the only one that never leaves the pack
    pub best_weapon: Option<String>,
    /// the raccoons' flavoured wants as `"<kind>:<made of>"` (a smoked fish of a bass...): kept in the pack until given
    pub flavored: Vec<String>,
    /// of [`counts`](Self::counts), what is put by only for the jars and kegs (fruit and vegetables): kept from the bin,
    /// but the machines' own to take
    pub for_machines: HashMap<String, i64>,
    /// the fish (bare id) put by for the roe pond, while no pond keeps a fish that makes roe
    pub pond_fish: Option<String>,
}

/// Items the game will not throw away (the trash can refuses them): never junk, so they are shipped or kept.
pub const CANNOT_TRASH: [&str; 2] = ["(O)463", "(O)464"];

/// Is the item junk to be thrown away (crafted junk and the trash fished up)?
pub fn junk(item: &Item) -> bool {
    if CANNOT_TRASH.contains(&item.id.as_str()) {
        return false;
    }
    JUNK_IDS.contains(&item.id.as_str()) || (item.kind == ItemKind::Object && item.category == category::JUNK) || item.id == "(BC)TextSign" || item.name == "Text Sign" || item.name == "Wood Sign"
}

/// Rewards that are things to keep, never thrown out of a crowded chest: Solid Gold Lewis (a secret note's statue).
pub const TROPHIES: [&str; 2] = ["(BC)164", crate::plan::goals::isle::MINI_FORGE];

/// Ancient fruit and its seeds; the seeds held below which fruit goes into the seed makers, and the fruit kept for them.
pub const ANCIENT_FRUIT: &str = "454";
/// Item id of ancient seeds.
pub const ANCIENT_SEEDS: &str = "499";
/// Ancient seeds held below which ancient fruit goes into the seed makers.
pub const ANCIENT_STOCK: i64 = 30;
/// Ancient fruit kept for the seed makers.
pub const ANCIENT_KEPT: i64 = 10;

/// The seeds a tub o' flowers is made of: tulip bulb, jazz, poppy and summer spangle.
pub const TUB_SEEDS: [&str; 4] = ["427", "429", "453", "455"];

/// The dish bought to be eaten (the Saloon's pizza: a hundred and fifty points of strength and sixty-seven of health).
pub const RICH_DISH: &str = "206";

/// Of one kind of seed, at most so many are kept (more than any planting wants); the rest is sold. (The coffee bean
/// is its own seed: two thousand of them rode in the pack in four stacks, never sold, and the machines' goods fell
/// on the ground beside a full pack.)
const SEEDS_KEPT_MOST: i64 = 150;

/// Raccoon requests after the current one whose wants are put by ahead of time.
const RACCOON_AHEAD: usize = 2;

/// Fruit and vegetables put by for the jars and kegs, at most (some forty machines stand on the farm).
const MACHINE_PRODUCE: i64 = 40;

/// So many of that dish carried, and nothing else is kept as food.
const RICH_ENOUGH: i64 = 5;
/// So many of that dish taken from the chests for a fight that is the day's errand (the volcano's climb, the
/// cavern's dive). Carried only if it was in the pack, the climb went up with thirty cranberries for food.
pub const TRIP_DISHES: i64 = 15;

/// Winter's wild things kept while they go back into the ground as seed: all there are.
const PACKET_STOCK: i64 = 999;

impl Keep {
    /// `chest`: there is somewhere to put things by, so even a small backpack's owner hoards for later.
    pub fn build(world: &World, data: &GameData, progress: &Progress, chest: bool) -> Keep {
        let mut counts: HashMap<String, i64> = HashMap::new();
        let mut starred: HashMap<String, i64> = HashMap::new();
        fn want(counts: &mut HashMap<String, i64>, id: &str, n: i64) {
            let e = counts.entry(bare(id).to_string()).or_insert(0);
            *e = (*e).max(n);
        }
        // the first backpack's twelve slots are mostly tools: nothing is hoarded for later until it is bigger
        let tight = !chest && world.player.backpack > 0 && world.player.backpack <= 12;
        // bundles
        let states: Vec<BundleState> = bundles::states(&data.bundles, &progress.center.bundles);
        // (until the Wizard has taught the Junimos' writing nothing can go into a bundle)
        if !progress.center.joja && !progress.center.complete && (!tight || progress.center.can_read) {
            for (id, (n, quality, _)) in bundles::wanted_items(&states) {
                want(&mut counts, &id, n);
                if quality > 0 {
                    starred.insert(id, quality);
                }
            }
        }
        // the island's fossils, for its field office (eleven of them restore its skeletons, and the ostrich
        // incubator's recipe is the reward): never sold while that recipe is unknown
        if progress.crafting.is_missing("Ostrich Incubator") && !progress.known_crafting.iter().any(|r| r == "Ostrich Incubator") {
            for id in FOSSILS {
                want(&mut counts, id, 3);
            }
            // (and coconuts while the fossilized skull is wanted: it lies in a golden one now and then, which the
            // island's trader sells for ten of them. One was thrown away in the cavern to make room)
            if progress.has("fossilWanted820") {
                want(&mut counts, "88", 40);
            }
        }
        // what the raccoons' request asks for (their plain things: catches, slime, geodes...)
        // (a want of any thing of a category is kept as the thing of it most is had of)
        let racc: Vec<(String, i64)> = crate::tasks::home::raccoon::wants(&progress.extra).into_iter().map(|(id, n)| (crate::tasks::home::raccoon::resolve(&id, world), n)).collect();
        for (id, n) in racc.iter().filter(|(id, _)| !id.contains(':')).cloned() {
            want(&mut counts, &id, n);
        }
        // and their flavoured ones: the good itself (never leaves the pack: see `priority`), and what it is made of
        // (a dehydrator takes five of it)
        let mut flavored: Vec<String> = Vec::new();
        for (good, n) in racc.into_iter().filter(|(id, _)| id.contains(':') && !id.starts_with(crate::tasks::home::raccoon::CATEGORY)) {
            if let Some((kind, of)) = good.split_once(':') {
                want(&mut counts, of, n * crate::tasks::home::raccoon::inputs_per(kind));
            }
            flavored.push(good);
        }
        // and what the next two requests will ask for, put by as it comes in (their plain things, and what their
        // flavoured goods are made of): a request found nothing at hand, and waited a year for a strawberry
        for (id, n) in crate::tasks::home::raccoon::upcoming(&progress.extra, RACCOON_AHEAD) {
            if id.starts_with(crate::tasks::home::raccoon::CATEGORY) {
                continue;
            }
            match id.split_once(':') {
                Some((kind, of)) => want(&mut counts, of, n * crate::tasks::home::raccoon::inputs_per(kind)),
                None => want(&mut counts, &id, n),
            }
        }
        // a rabbit's foot for the special charm, once the secret note that tells of it is read
        if crate::plan::life::notes::foot_wanted(&progress.extra) {
            want(&mut counts, crate::plan::life::notes::RABBITS_FOOT, 1);
        }
        // ancient fruit for the seed makers, while few ancient seeds are by: each makes one to three, and the crop
        // (550 gold a week a plant, planted once) is sold nowhere
        if progress.known_crafting.iter().any(|r| r == "Seed Maker") && world.count(ANCIENT_SEEDS) < ANCIENT_STOCK {
            want(&mut counts, ANCIENT_FRUIT, ANCIENT_KEPT);
        }
        // one of each jelly for the fish smoker, while none was ever made or the raccoons ask for smoked fish (river
        // jellies were caught and eaten as snacks while the raccoons' first request waited on a smoked chub)
        if progress.crafting.is_missing("Fish Smoker") || crate::tasks::home::raccoon::wants(&progress.extra).iter().any(|(id, _)| id.starts_with("SmokedFish")) {
            for jelly in ["SeaJelly", "RiverJelly", "CaveJelly"] {
                want(&mut counts, jelly, 1);
            }
        }
        // a dinosaur egg for the mayonnaise machine, while no dinosaur mayonnaise was ever shipped (one sold at 350
        // is the bin's last thing out of reach for a year)
        if progress.shipped.is_missing(crate::tasks::mine::DINO_MAYO) {
            want(&mut counts, crate::tasks::mine::DINO_EGG, 1);
        }
        // a roe for a preserves jar, while no aged roe was ever shipped (the pond's roe came out after the morning's
        // round of the machines, and the evening's shipping sold it)
        if progress.shipped.is_missing("447") {
            want(&mut counts, "812", 2);
        }
        // and the fish for the pond that makes it, while none does: the cheapest carried that makes roe (every fish
        // caught was sold the same evening, and the pond's only candidates were mussels and clams)
        let pond_fish = (progress.shipped.is_missing("447") && !crate::plan::herd::roe_pond(progress))
            .then(|| world.items().filter(|i| crate::plan::herd::makes_roe(i)).min_by_key(|i| i.price).map(|i| i.bare_id().to_string()))
            .flatten();
        if let Some(id) = &pond_fish {
            want(&mut counts, id, 1);
        }
        // five grapes for the dehydrator, while no raisins were ever shipped
        if progress.shipped.is_missing("Raisins") {
            // (a dozen: a stack of five must be of one quality, and the kegs took every grape beyond five)
            want(&mut counts, "398", 12);
        }
        // the starfruit the Junimo huts still to be raised take, nine each
        if progress.has("hasPickedUpMagicInk") {
            want(&mut counts, crate::plan::life::junimo::STARFRUIT, crate::plan::life::junimo::huts_left(progress, None) * crate::plan::life::junimo::STARFRUIT_A_HUT);
        }
        // the fish ponds' seaweed and green algae while one is still to be built (both were eaten as snacks), and a
        // squid for the squid pond while none keeps one
        let (ink, roe) = crate::plan::herd::ponds_wanted(progress);
        if (usize::from(ink) + usize::from(roe)).min(2) > progress.fish_ponds.len() {
            want(&mut counts, "152", 10);
            want(&mut counts, "153", 10);
        }
        if ink && !progress.fish_ponds.iter().any(|p| p.fish == "(O)151") {
            want(&mut counts, "151", 1);
        }
        // ten diamonds for the volcano dwarf's book (the last of "Well-read" sold for something other than gold)
        if !progress.has("read:Book_Diamonds") {
            want(&mut counts, crate::tasks::isle::volcano::DIAMOND, crate::tasks::isle::volcano::BOOK_DIAMONDS);
        }
        // the museum
        for id in &progress.museum.missing {
            want(&mut counts, id, 1);
        }
        // one gold-starred thing to eat for the Luau's soup, put by from mid-spring until the day (summer 11), while
        // the governor's best word is still to be had
        let soup_due = !progress.achievements.iter().any(|a| a.name == "An Unforgettable Soup" && a.earned)
            && (world.clock.season == Season::Spring && world.clock.day >= 15 || world.clock.season == Season::Summer && world.clock.day <= 11);
        if let Some(best) = world.items().filter(|i| soup_due && crate::tasks::fest::luau::fit(i)).max_by_key(|i| i.price) {
            want(&mut counts, best.bare_id(), 1);
            starred.entry(best.bare_id().to_string()).or_insert(2);
        }
        // what Mr. Qi's treasure hunt still takes (a rainbow shell, ten beets, a solar essence ...)
        for (id, n) in crate::plan::goals::story::kept(progress) {
            want(&mut counts, id, n);
        }
        // winter's wild things: all of them while packets of their seed are still sown (see `goals::seasons`), and a
        // few sets the year round, for the first morning of the next winter
        let packets = crate::plan::goals::seasons::packets_sown(&world.clock);
        for id in crate::plan::goals::seasons::packet_makings(data) {
            want(&mut counts, &id, if packets { PACKET_STOCK } else { crate::plan::goals::seasons::WILD_SETS_KEPT });
        }
        // honey for the farm totems that bring the farmer home from the island
        if progress.has("willyBoatFixed") {
            want(&mut counts, "340", crate::plan::goals::isle::TOTEM_HONEY);
        }
        // drinks and dishes that make the farmer faster
        for id in crate::plan::speed::DRINKS {
            want(&mut counts, id, crate::plan::speed::COFFEE_STOCK);
        }
        for id in crate::plan::speed::FOODS {
            want(&mut counts, id, 5);
        }
        // what the journal's quests ask for
        for (id, n) in progress.quests.kept() {
            want(&mut counts, &id, n);
        }
        // (and the summer field's starfruit seeds, bought by the thousand: not sold as more than a few of a kind)
        want(&mut counts, "486", crate::plan::farming::starfruit_kept(world));
        // recipes known but not yet made
        for name in progress.cooking.missing.iter().filter(|n| !tight && progress.known_cooking.contains(n)) {
            if let Some(r) = data.recipes.get(name, true) {
                for (id, n) in &r.ingredients {
                    if !id.starts_with('-') && !id.starts_with("(BC)") {
                        want(&mut counts, id, *n);
                    }
                }
            }
        }
        for name in progress.crafting.missing.iter().filter(|n| !tight && progress.known_crafting.contains(n)) {
            if let Some(r) = data.recipes.get(name, false) {
                for (id, n) in &r.ingredients {
                    if !id.starts_with('-') && !id.starts_with("(BC)") {
                        want(&mut counts, id, *n);
                    }
                }
            }
        }
        // (and, tight or not, the void mayonnaise of the strange bun and the egg it is made of: five thousand gold at
        // Krobus's, and shipped at 275 whenever the pack was tight, forty-one eggs were bought in a season)
        if progress.cooking.missing.iter().any(|d| d == "Strange Bun") && progress.known_cooking.iter().any(|d| d == "Strange Bun") {
            want(&mut counts, "308", 1);
            if world.count("308") == 0 {
                want(&mut counts, "305", 1);
            }
        }
        // "any egg", "any milk" ...: a few of whatever is carried of that sort, for the dishes still to cook
        let mut sorts: HashMap<i64, i64> = HashMap::new();
        for name in progress.cooking.missing.iter().filter(|n| !tight && progress.known_cooking.contains(n)) {
            for (id, n) in data.recipes.get(name, true).iter().flat_map(|r| &r.ingredients) {
                if let Ok(sort @ (category::EGG | category::MILK)) = id.parse::<i64>() {
                    let e = sorts.entry(sort).or_insert(0);
                    *e = (*e).max(*n);
                }
            }
        }
        for item in world.items() {
            if let Some(n) = sorts.get(&item.category) {
                want(&mut counts, &item.id, *n + 1);
            }
        }
        // (and of the plain kinds whether carried or not: the rule is drawn up at dawn, before the cows are milked,
        // so no milk was ever carried when it was asked, all of it went into the cheese presses, and the banana
        // pudding waited four hundred days for "any milk" on a farm with four cows)
        for (sort, ids) in [(category::MILK, ["184", "186"]), (category::EGG, ["176", "180"])] {
            if let Some(n) = sorts.get(&sort) {
                for id in ids {
                    want(&mut counts, id, *n + 1);
                }
            }
        }
        let unmaxed: Vec<&str> = progress.friends_to_max().map(|f| f.name.as_str()).collect();
        // (the stock of gifts is put by before the loved gifts and the Mines' food are counted: twelve salads bought at
        // the Saloon every morning to be given away were three "loved gifts" for Leah and nine helpings of food, which
        // a gift may not be taken from, and a round of sixteen visits went out with two gifts)
        let unshipped: Vec<String> = progress.shipped.missing.iter().map(|id| bare(id).to_string()).collect();
        // a stock of everyday gifts (only with a chest to hold them)
        let mut stock = Vec::new();
        if chest && !unmaxed.is_empty() {
            let likers = |i: &Item| unmaxed.iter().filter(|npc| data.social.taste(npc, &i.id, &data.objects) >= Taste::Like).count();
            let mut liked: Vec<(usize, &Item)> = world
                .items()
                .filter(|i| i.sellable() && i.price <= STOCK_PRICE && !Keep::always(i) && !junk(i) && !counts.contains_key(i.bare_id()))
                .map(|i| (likers(i), i))
                .filter(|(n, _)| *n >= STOCK_LIKERS.min(unmaxed.len()))
                .collect();
            liked.sort_by_key(|(n, i)| (std::cmp::Reverse(*n), i.price, i.slot));
            // (short of gold, a third of the stock: what is gathered sells for the seeds, and gifts have years)
            let mut room = if crate::plan::activities::poor(world) { STOCK / 3 } else { STOCK };
            for (_, i) in liked {
                let id = i.bare_id().to_string();
                // the first of its kind is still shipped
                let spare = i.stack - i64::from(unshipped.contains(&id));
                let n = spare.min(STOCK_KIND).min(room);
                if n <= 0 || stock.contains(&id) {
                    continue;
                }
                room -= n;
                counts.insert(id.clone(), n);
                stock.push(id);
            }
        }
        // loved gifts for those not yet at their maximum
        for item in world.items().filter(|_| !tight) {
            if item.kind == ItemKind::Object && unmaxed.iter().any(|npc| data.social.taste(npc, &item.id, &data.objects) == Taste::Love) {
                want(&mut counts, &item.id, GIFTS);
            }
        }
        // one of each thing worth showing in the Fair's grange display (fall 16) is put by from the summer on: the
        // judges count kinds of produce and what each is worth, and a farm that ships everything shows coal and bait
        let fair = matches!(world.clock.season, crate::world::Season::Summer) || (world.clock.season == crate::world::Season::Fall && world.clock.day <= 16);
        for item in world.items().filter(|_| fair && chest) {
            if item.kind == ItemKind::Object && crate::tasks::fest::KINDS.contains(&item.category) && crate::tasks::fest::grange_points(item) >= FAIR_POINTS {
                want(&mut counts, &item.id, 1);
            }
        }
        // food for the Mines (once they are open): the most energy per gold
        let mines_open = progress.has("landslideDone") || world.clock.days_played >= 5;
        // (never what a recipe or bundle waits for: a meal would eat the loaf a dish needs)
        // (what of a stack is beyond the count spoken for is food all the same: a hundred blueberries were shipped to
        // the last berry because a bundle wants one, and the farmer went down to floor 87 with a single one to eat)
        let spoken: HashMap<String, i64> = counts.clone();
        let beyond = |i: &Item| i.stack - spoken.get(i.bare_id()).copied().unwrap_or(0);
        // (and only what is cheap for the strength it gives: the Saloon's salad gives 113 for 220 gold, and a bass that
        // sells for a hundred gives 37. Thirty fish were held back from the bin as "food" in a week spent fishing for
        // the price of a pickaxe)
        let mut edible: Vec<&Item> =
            world.items().filter(|i| i.edibility > 0 && i.kind == ItemKind::Object && i.category != category::SEEDS && beyond(i) > 0).filter(|i| i.price <= i.edibility * FOOD_WORTH).collect();
        edible.sort_by_key(|i| -(i.edibility * 100 / i.price.max(1)));
        // (with the Saloon's dish by the dozen in the pack nothing else is carried to eat: cranberries, algae,
        // blackberries and a miner's treat each held a slot of a pack that was full all day)
        let mut left = if !mines_open || world.count(RICH_DISH) >= RICH_ENOUGH { 0 } else { FOOD };
        let mut food = Vec::new();
        for i in edible {
            if left <= 0 {
                break;
            }
            let n = beyond(i).min(left);
            *counts.entry(i.bare_id().to_string()).or_insert(0) += n;
            food.push(i.bare_id().to_string());
            left -= n;
            if tight {
                break;
            }
        }
        // (and the dish a farm with gold buys to eat below ground: all of it is food, none of it for sale)
        if world.count(RICH_DISH) > 0 {
            want(&mut counts, RICH_DISH, 999);
            food.push(RICH_DISH.to_string());
        }
        let season = world.clock.season;
        // (a seed too late to ripen this season and of no use the next is as good as out of season: three kinds of
        // them rode in the pack through the last week of a spring)
        let too_late = |c: &crate::data::crops::CropInfo| !c.grows_in(season) || c.harvests(c.days_available(season, world.clock.day), 0.0) == 0;
        let off_season: Vec<String> = world
            .items()
            // (not the four flower seeds the tub o' flowers is made of: two are spring's and two summer's, and they
            // wait in a chest for each other)
            // (nor the taro tubers bought for the greenhouse's bed: ninety-two of them, bought in winter for the solar
            // panel's order, went into the bin the same evening as seed out of season)
            .filter(|i| {
                i.is_seed()
                    && !TUB_SEEDS.contains(&i.bare_id()) && i.bare_id() != ANCIENT_SEEDS
                    && !(matches!(i.bare_id(), "831" | "833") && crate::plan::goals::panel::wanted(progress))
                    // (nor a dish's seeds for the island, any season's: the boat's melon seeds went to the bin in winter)
                    && !crate::tasks::town::glass::SALAD_BEDS.iter().any(|b| bare(b.seed) == i.bare_id() && crate::plan::goals::kitchen::unmade_takes(data, progress, b.crop))
                    && data.crops.by_seed(i.bare_id()).is_some_and(|c| too_late(c) && !c.grows_in(season.next()))
            })
            .map(|i| i.bare_id().to_string())
            .collect();
        let mut quest: Vec<String> = progress.quests.kept().into_iter().map(|(id, _)| id).collect();
        // (and the volcano dwarf's ten diamonds, never given away while his book is unread: a diamond is loved, and
        // what is loved went as a gift however much of it was kept)
        if !progress.has("read:Book_Diamonds") {
            quest.push(bare(crate::tasks::isle::volcano::DIAMOND).to_string());
        }
        // produce for the jars and kegs, the dearest first, so many in all: put by in the chests rather than shipped from
        // the pack (the machines' round fetches it from there: with every harvest shipped as it came in, twenty-seven of
        // thirty jars and all seven kegs stood empty)
        let mut for_machines: HashMap<String, i64> = HashMap::new();
        if chest {
            let mut produce: Vec<&Item> = world.items().filter(|i| i.kind == ItemKind::Object && matches!(i.category, category::FRUIT | category::VEGETABLE)).collect();
            produce.sort_by_key(|i| -i.price);
            let mut left = MACHINE_PRODUCE;
            for i in produce {
                if left <= 0 {
                    break;
                }
                let id = i.bare_id().to_string();
                let had = counts.get(&id).copied().unwrap_or(0);
                let n = i.stack.min(left);
                left -= n;
                *for_machines.entry(id.clone()).or_insert(0) += n;
                counts.insert(id, had + n);
            }
        }
        crate::plan::money::keep(&mut counts, &mut for_machines, progress);
        Keep {
            counts,
            food,
            unshipped,
            stock,
            starred,
            off_season,
            quest,
            statue: progress.stardrop("CF_Statue"),
            best_weapon: world.weapon().map(|w| w.id.clone()),
            flavored,
            for_machines,
            pond_fish,
        }
    }

    /// What the chest holds need not be carried as well.
    pub fn discount(&mut self, storage: Option<&Storage>) {
        for item in storage.iter().flat_map(|s| &s.items).filter(|i| i.kind == ItemKind::Object) {
            // (a plain melon in the chest is not one of the five starred ones a bundle waits for)
            if self.starred.get(item.bare_id()).is_some_and(|quality| item.quality < *quality) {
                continue;
            }
            if let Some(n) = self.counts.get_mut(item.bare_id()) {
                *n = (*n - item.stack).max(0);
            }
        }
    }

    /// Is this item kept whatever (tools, materials, seeds)?
    pub fn always(item: &Item) -> bool {
        item.kind != ItemKind::Object || item.tool.is_some() || KEEP_CATEGORIES.contains(&item.category) || KEEP_IDS.contains(&item.bare_id()) || item.price <= 0
            // geodes are broken at Clint's, not sold
            || crate::tasks::donate::GEODES.contains(&item.bare_id())
    }

    /// Is this an object the shipping collection still wants?
    /// The sweet gem berry and its seed, kept back for the old master's statue until its stardrop is had. (After
    /// that the first berry goes into the bin like the first of anything: one lay in a chest for a year.)
    fn for_the_statue(&self, id: &str) -> bool {
        STARDROP_IDS.contains(&id) && !self.statue
    }

    /// Is this the first of its kind to be shipped?
    fn first_of_its_kind(&self, id: &str) -> bool {
        id.starts_with("(O)") && self.unshipped.iter().any(|u| u == bare(id))
    }

    /// One each of what waits in the chest and was never shipped: (bare id, 1). One unit is nothing to what crafting
    /// wants of a material, and waiting for a spare would wait for ever.
    pub fn samples(&self, world: &World, storage: &Storage) -> Vec<(String, i64)> {
        let mut out: Vec<(String, i64)> = Vec::new();
        for item in storage.items.iter().filter(|i| i.sellable() && !junk(i) && self.first_of_its_kind(&i.id)) {
            let id = item.bare_id();
            if world.count(&item.id) == 0 && !self.for_the_statue(id) && !out.iter().any(|(o, _)| o == id) {
                out.push((id.to_string(), 1));
            }
        }
        out
    }

    /// What the chest holds that nothing will want of it: spare produce, dishes, and seeds that grow neither this season
    /// nor the next. (bare id, how many), to be taken out and shipped. Ask before [`discount`](Self::discount).
    pub fn surplus(&self, data: &GameData, progress: &Progress, season: Season, storage: &Storage) -> Vec<(String, i64)> {
        let mut out: Vec<(String, i64)> = Vec::new();
        for item in storage.items.iter().filter(|i| i.kind == ItemKind::Object && i.sellable() && !junk(i)) {
            let id = item.bare_id();
            let stale = item.is_seed() && !TUB_SEEDS.contains(&id) && data.crops.by_seed(id).is_some_and(|c| !c.grows_in(season) && !c.grows_in(season.next()));
            // (a gift someone still to be befriended loves stays)
            let loved = || progress.friends_to_max().any(|f| data.social.taste(&f.name, &item.id, &data.objects) == Taste::Love);
            // (nor the dish bought to be eaten: put by in a chest it was "a dish nothing wants", shipped at half
            // its price, and thirty more were bought the next morning)
            let unwanted = !Keep::always(item) && !self.counts.contains_key(id) && !loved() && id != RICH_DISH;
            // what many like is kept by to give, so many of a kind
            let likers = || progress.friends_to_max().filter(|f| data.social.taste(&f.name, &item.id, &data.objects) >= Taste::Like).count();
            let held: i64 = storage.items.iter().filter(|i| i.id == item.id).map(|i| i.stack).sum();
            let giftable = unwanted && !stale && item.price <= STOCK_PRICE && likers() >= STOCK_LIKERS;
            // (one of each thing put by for the Fair's grange display stays until the fall is out)
            let shown = matches!(season, Season::Summer | Season::Fall) && crate::tasks::fest::KINDS.contains(&item.category) && crate::tasks::fest::grange_points(item) >= FAIR_POINTS;
            let hoard = crate::plan::economy::hoard_cap(item).map(|c| c.max(self.counts.get(id).copied().unwrap_or(0)));
            let take = if let Some(cap) = hoard {
                (held - cap).max(0)
            } else if giftable {
                (held - STOCK_KIND).max(0)
            } else if shown {
                held - 1
            } else {
                held
            };
            if (stale || unwanted || hoard.is_some()) && take > 0 && !out.iter().any(|(o, _)| o == id) {
                out.push((id.to_string(), take));
            }
        }
        out
    }

    /// What to ship: (slot, how many), everything sellable beyond what is kept (a stack partly kept is split), and one
    /// of each material never shipped yet.
    pub fn sell(&self, world: &World) -> Vec<(i64, i64)> {
        let mut left = self.counts.clone();
        let mut out = Vec::new();
        let mut firsts: Vec<&str> = Vec::new();
        // (of each kind of seed, so many: the best stacks first)
        let mut seeds_left: HashMap<String, i64> = HashMap::new();
        let mut items: Vec<&Item> = world.items().collect();
        items.sort_by_key(|i| (!i.is_seed(), -i.quality));
        let seed_room: HashMap<i64, i64> = items
            .iter()
            .filter(|i| i.is_seed())
            .map(|i| {
                let allowance = seeds_left.entry(i.bare_id().to_string()).or_insert(SEEDS_KEPT_MOST.max(self.counts.get(i.bare_id()).copied().unwrap_or(0)));
                let kept = (*allowance).min(i.stack);
                *allowance -= kept;
                (i.slot, i.stack - kept)
            })
            .collect();
        for item in world.items() {
            if junk(item) || !item.sellable() {
                continue;
            }
            // (nor the flavoured good the raccoons ask for: kept by its kind and flavour, not by its id, it was in no
            // count here, and two wild plum jellies made for them went into the bin)
            if self.raccoons_want(item) {
                continue;
            }
            // (a skill book picked up is sold: nothing reads it)
            if item.bare_id().starts_with("Book") || item.bare_id().starts_with("SkillBook") || item.is_seed() && self.off_season.iter().any(|s| s == item.bare_id()) {
                out.push((item.slot, item.stack));
                continue;
            }
            // (beyond the seeds kept of a kind, the rest is sold: see `SEEDS_KEPT_MOST`)
            if let Some(over) = seed_room.get(&item.slot).copied().filter(|n| *n > 0) {
                out.push((item.slot, over));
                continue;
            }
            if Keep::always(item) {
                let id = item.bare_id();
                if let Some(cap) = crate::plan::economy::hoard_cap(item).map(|c| c.max(self.counts.get(id).copied().unwrap_or(0))) {
                    let over = (world.count(id) - cap).min(item.stack);
                    if over > 0 && !out.iter().any(|(slot, _)| world.items().any(|i| i.slot == *slot && i.bare_id() == id)) {
                        out.push((item.slot, over));
                        continue;
                    }
                }
                if self.first_of_its_kind(&item.id) && !self.for_the_statue(id) && !firsts.contains(&id) {
                    firsts.push(id);
                    out.push((item.slot, 1));
                }
                continue;
            }
            let k = left.entry(item.bare_id().to_string()).or_insert(0);
            // (of a crop a bundle wants gold-starred only the starred are kept for it: five melons were "kept", four
            // of them starred, and a dozen more starred ones went into the bin behind them)
            let plain = self.starred.get(item.bare_id()).is_some_and(|quality| item.quality < *quality);
            let mut kept = if plain { 0 } else { (*k).min(item.stack).max(0) };
            *k -= kept;
            // one of what the collection lacks goes out even when kept by, so long as one stays
            let id = item.bare_id();
            if kept == item.stack && kept >= 2 && self.first_of_its_kind(&item.id) && !firsts.contains(&id) {
                firsts.push(id);
                kept -= 1;
            }
            if item.stack > kept {
                out.push((item.slot, item.stack - kept));
            }
        }
        out
    }

    /// Slots to throw away.
    pub fn trash(&self, world: &World) -> Vec<i64> {
        world.items().filter(|i| junk(i) && !self.for_quest(i)).map(|i| i.slot).collect()
    }

    /// Is this item one to keep (as a whole stack)?
    /// Asked for by a quest (not to be given away).
    pub fn for_quest(&self, item: &Item) -> bool {
        self.quest.iter().any(|q| q == item.bare_id())
    }

    /// Is the item to be kept, rather than sold or given away?
    pub fn keeps(&self, item: &Item) -> bool {
        Keep::always(item) || self.counts.get(item.bare_id()).is_some_and(|n| *n > 0) || self.raccoons_want(item)
    }

    /// How many of this (bare id) are held back for something other than the jars and kegs.
    pub fn held_for_others(&self, id: &str) -> i64 {
        self.counts.get(id).copied().unwrap_or(0) - self.for_machines.get(id).copied().unwrap_or(0)
    }

    /// One of the raccoons' flavoured wants (the very flavour)?
    pub fn raccoons_want(&self, item: &Item) -> bool {
        !item.of.is_empty() && self.flavored.iter().any(|w| item.matches_want(w))
    }

    /// Chest slots to throw away when it is all but full: junk, things made once for the collection that the bot never
    /// uses, and rods a better one has replaced.
    pub fn chest_junk(world: &World, storage: &Storage, at: Pos) -> Vec<i64> {
        let rank = |id: &str| ROD_IDS.iter().position(|r| *r == id);
        let best = world.items().filter_map(|i| rank(&i.id)).max();
        storage
            .items
            .iter()
            .enumerate()
            .filter(|(n, _)| storage.homes.get(*n).map_or(storage.at, |h| *h) == at)
            .map(|(_, i)| i)
            .filter(|i| !TROPHIES.contains(&i.id.as_str()))
            .filter(|i| {
                junk(i)
                    || i.id == STARTER_SWORD && world.items().any(|w| w.name == "Claymore")
                    || i.kind == ItemKind::Furniture
                    || i.kind == ItemKind::BigCraftable && !PLACED_IDS.contains(&i.id.as_str()) && !crate::plan::economy::RARECROWS.contains(&i.id.as_str())
                    || UNUSED_IDS.contains(&i.id.as_str())
                    || rank(&i.id).is_some_and(|r| best.is_some_and(|b| r <= b))
            })
            .map(|i| i.slot)
            .collect()
    }

    /// How much an item is wanted in the backpack (higher stays longer); `None` never leaves it.
    pub fn priority(&self, item: &Item) -> Option<i64> {
        // (staircases are carried into the Mines: the way down when the farmer is hurt)
        // (a weapon only while it is the best one, or a scythe: five swords and a slingshot rode in a pack of thirty-six
        // for a year, with no slot left for the wood of the first chest)
        if item.id.starts_with("(W)") && !item.name.contains("Scythe") && self.best_weapon.as_deref().is_some_and(|b| b != item.id) {
            return Some(12);
        }
        // (and the raccoons' flavoured goods, carried until their request takes them: there is no fetching one of a
        // flavour from the chest)
        if item.tool.is_some() || item.id.starts_with("(T)") || item.id.starts_with("(W)") || item.id == crate::tasks::mine::STAIRCASE || self.raccoons_want(item) {
            return None;
        }
        let wanted = item.kind == ItemKind::Object && self.counts.get(item.bare_id()).is_some_and(|n| *n > 0);
        Some(match item.category {
            category::SEEDS if self.off_season.iter().any(|s| s == item.bare_id()) => 25,
            // tree seeds are only ever a crafting material
            category::SEEDS if TREE_SEEDS.contains(&item.bare_id()) => 30,
            category::SEEDS => 90,
            category::BAIT => 85,
            category::TACKLE => 75,
            _ if item.kind != ItemKind::Object => 20,
            // (and what makes the farmer faster: it is taken on the way)
            _ if self.food.iter().any(|f| f == item.bare_id())
                || PANTRY_IDS.contains(&item.bare_id())
                || crate::plan::speed::DRINKS.contains(&item.bare_id())
                || crate::plan::speed::FOODS.contains(&item.bare_id()) =>
            {
                80
            }
            category::METAL => 50,
            _ if matches!(item.bare_id(), "388" | "709" | "382") => 45,
            // stone is everywhere on the farm: the first material to go
            _ if item.bare_id() == "390" => 39,
            category::FERTILIZER => 42,
            // carried for a quest (today's deliveries fetched it): stays until it is handed over
            _ if self.quest.iter().any(|q| q == item.bare_id()) => 70,
            // geodes on their way to Clint, and what a bundle, the museum or a recipe waits for: taken along for the
            // day's errands, they stay in the pack after the raw materials (ore, coal, wood and stone are only ever
            // wanted at home) have gone to the chest
            _ if crate::tasks::donate::GEODES.contains(&item.bare_id()) => 60,
            _ if wanted => 55,
            category::CRAFTING | category::BUILDING | category::MONSTER_LOOT => 30,
            _ => 10,
        })
    }

    /// Slots to put in the storage chest so that `room` slots are free: the least wanted first.
    pub fn store_slots(&self, world: &World, room: i64) -> Vec<i64> {
        let mut items: Vec<(i64, i64)> = world.items().filter(|i| !junk(i)).filter_map(|i| self.priority(i).filter(|p| *p < 75).map(|p| (p, i.slot))).collect();
        items.sort_unstable();
        let need = (room - world.free_slots()).max(0) as usize;
        let mut out: Vec<i64> = items.into_iter().take(need).map(|(_, s)| s).collect();
        // the first sword, once there is a better one
        if world.items().any(|w| w.name == "Claymore") {
            out.extend(world.items().filter(|i| i.id == STARTER_SWORD).map(|i| i.slot).filter(|s| !out.contains(s)).collect::<Vec<_>>());
        }
        // as does any weapon besides the best one (the Scythe is a tool of the farm)
        let blade = world.weapon().map(|w| w.slot);
        if blade.is_some() {
            out.extend(world.items().filter(|i| i.tool == Some(Tool::Weapon) && !i.name.contains("Scythe") && Some(i.slot) != blade).map(|i| i.slot).filter(|s| !out.contains(s)).collect::<Vec<_>>());
        }
        // the pan: nothing pans, and it held a slot for good
        out.extend(world.items().filter(|i| i.tool == Some(Tool::Pan)).map(|i| i.slot).filter(|s| !out.contains(s)).collect::<Vec<_>>());
        // a rod left over from before a better one was bought goes in whatever
        let best = world.tool(Tool::FishingRod).map(|r| r.slot);
        out.extend(world.items().filter(|i| i.tool == Some(Tool::FishingRod) && Some(i.slot) != best).map(|i| i.slot));
        out
    }

    /// Without a chest: kept things needed least that could be sold instead, to leave `room` slots free.
    pub fn spare(&self, world: &World, room: i64) -> Vec<(i64, i64)> {
        // (without a chest, never the wood a chest is built from: of a stack, only what is beyond it. Sold whole, a
        // stack of 154 went to the bin, and the next of 113, and no chest was made for a year)
        let wood_kept = crate::plan::CHEST_WOOD;
        let mut items: Vec<(i64, i64, i64)> = world
            .items()
            .filter(|i| i.sellable() && !junk(i) && !(i.bare_id() == "388" && i.stack <= wood_kept))
            .filter_map(|i| self.priority(i).map(|p| (p, i.slot, if i.bare_id() == "388" { i.stack - wood_kept } else { i.stack })))
            .collect();
        items.sort_unstable();
        let need = (room - world.free_slots()).max(0) as usize;
        let mut out: Vec<(i64, i64)> = items.iter().filter(|(p, _, _)| *p < SPARE).take(need).map(|(_, s, n)| (*s, *n)).collect();
        // a pack with no room at all stops every activity: then the least wanted goes, whatever it is (seeds aside)
        if out.is_empty() && world.free_slots() == 0 {
            out.extend(items.iter().find(|(p, _, _)| *p < 90).map(|(_, s, n)| (*s, *n)));
        }
        out
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::data::bundles::BundleSet;
    use serde_json::json;

    #[test]
    fn keeps_what_is_wanted_and_ships_the_rest() {
        let data = GameData { bundles: BundleSet::parse(&json!({"Pantry/0": "Spring Crops/O 465 20/24 1 0 188 1 0/0//Spring Crops"})), ..GameData::default() };
        let progress = Progress::parse(&json!({"museum": {"missing": ["(O)96"]}, "cc": {"bundles": {"0": [false, true]}}}));
        let w = World::parse(&json!({"player": {"backpack": 24}, "inventory": [
            {"slot": 0, "id": "(T)Hoe", "type": "tool", "tool": "Hoe"},
            {"slot": 1, "id": "(O)24", "name": "Parsnip", "type": "object", "price": 35, "stack": 5, "category": -75},
            {"slot": 2, "id": "(O)188", "name": "Green Bean", "type": "object", "price": 40, "stack": 3, "category": -75},
            {"slot": 3, "id": "(O)96", "name": "Dwarf Scroll I", "type": "object", "price": 1, "category": 0},
            {"slot": 4, "id": "(O)388", "name": "Wood", "type": "object", "price": 2, "stack": 50, "category": -16},
            {"slot": 5, "id": "(O)24", "name": "Parsnip", "type": "object", "price": 35, "stack": 2, "category": -75}
        ]}));
        let keep = Keep::build(&w, &data, &progress, false);
        assert_eq!(keep.counts.get("24"), Some(&1), "the bundle wants one parsnip");
        assert!(!keep.counts.contains_key("188"), "that slot is filled");
        // one parsnip is kept for the bundle, the other six sold; the beans are sold
        assert_eq!(keep.sell(&w), vec![(1, 4), (2, 3), (5, 2)]);
        assert!(keep.keeps(w.items().find(|i| i.slot == 3).unwrap()), "the museum wants the scroll");
        assert_eq!(keep.trash(&w), Vec::<i64>::new());
        let stored = keep.store_slots(&w, 36);
        assert!(stored.contains(&4) && !stored.contains(&0), "materials go to the chest, tools never: {stored:?}");
    }

    #[test]
    fn produce_is_put_by_for_the_machines_with_a_chest() {
        let data = GameData::default();
        let progress = Progress::parse(&json!({}));
        let w = World::parse(&json!({"player": {"backpack": 24}, "inventory": [
            {"slot": 0, "id": "(O)254", "name": "Melon", "type": "object", "price": 250, "stack": 3, "category": -79},
            {"slot": 1, "id": "(O)24", "name": "Parsnip", "type": "object", "price": 35, "stack": 5, "category": -75}
        ]}));
        let keep = Keep::build(&w, &data, &progress, true);
        assert_eq!((keep.counts.get("254"), keep.for_machines.get("254")), (Some(&3), Some(&3)));
        assert_eq!(keep.held_for_others("254"), 0, "the machines may take them all");
        assert!(keep.sell(&w).is_empty(), "nothing shipped that a jar could take: {:?}", keep.sell(&w));
        // without a chest there is nowhere to put them by: shipped as before
        assert!(Keep::build(&w, &data, &progress, false).for_machines.is_empty());
    }

    #[test]
    fn a_few_liked_things_are_kept_to_give() {
        let data = GameData {
            objects: crate::data::Objects::parse(&json!({"24": {"name": "Parsnip", "category": -75, "price": 35}})),
            social: crate::data::social::Social::parse(&json!({"Abigail": {}}), &json!({"Universal_Like": "-75", "Abigail": ""})),
            ..GameData::default()
        };
        let progress = Progress::parse(&json!({"friends": [{"name": "Abigail", "perfection": true, "met": true}], "shipped": {"done": [], "missing": ["24"]}}));
        let w = World::parse(&json!({"player": {"backpack": 12}, "inventory": [{"slot": 0, "id": "(O)24", "name": "Parsnip", "type": "object", "price": 35, "stack": 9, "category": -75}]}));
        let keep = Keep::build(&w, &data, &progress, true);
        assert_eq!(keep.stock, vec!["24".to_string()]);
        assert_eq!(keep.sell(&w), vec![(0, 9 - STOCK_KIND.min(8))], "all but the first to ship are kept by");
        assert!(Keep::build(&w, &data, &progress, false).stock.is_empty(), "nowhere to put them by");
    }

    #[test]
    fn a_first_of_each_material_is_shipped() {
        let progress = Progress::parse(&json!({"shipped": {"done": [], "missing": ["388", "382"]}}));
        let w = World::parse(&json!({"player": {"backpack": 12}, "inventory": [
            {"slot": 0, "id": "(O)388", "name": "Wood", "type": "object", "price": 2, "stack": 9, "category": -16},
            {"slot": 1, "id": "(O)390", "name": "Stone", "type": "object", "price": 2, "stack": 9, "category": -16}
        ]}));
        let mut keep = Keep::build(&w, &GameData::default(), &progress, true);
        assert_eq!(keep.sell(&w), vec![(0, 1)], "one of the wood, no stone: that was shipped before");
        let coal = Item::parse(&json!({"id": "(O)382", "name": "Coal", "type": "object", "price": 15, "stack": 4, "category": -15})).unwrap();
        let chest = Storage { at: (1, 1), items: vec![coal], ..Default::default() };
        assert_eq!(keep.samples(&w, &chest), vec![("382".to_string(), 1)]);
        keep.counts.insert("382".to_string(), 4);
        assert_eq!(keep.samples(&w, &chest), vec![("382".to_string(), 1)], "wanted or not, one goes");
    }

    #[test]
    fn a_crowded_chest_gives_up_what_is_never_used() {
        let item = |id: &str, kind: &str, slot: i64| Item::parse(&json!({"id": id, "type": kind, "slot": slot, "stack": 1})).unwrap();
        let chest = Storage {
            at: (1, 1),
            items: vec![item("(BC)20", "big", 0), item("(T)BambooPole", "tool", 1), item("(O)390", "object", 2), item("(BC)130", "big", 3), item("(T)FiberglassRod", "tool", 4)],
            ..Default::default()
        };
        let w = World::parse(&json!({"inventory": [{"slot": 0, "id": "(T)IridiumRod", "type": "tool", "tool": "FishingRod"}]}));
        assert_eq!(Keep::chest_junk(&w, &chest, (1, 1)), vec![0, 1, 4]);
        assert_eq!(Keep::chest_junk(&World::default(), &chest, (1, 1)), vec![0], "no rod carried: the rods stay");
    }

    #[test]
    fn a_dish_s_last_fruit_is_held_from_the_machines() {
        let data = GameData {
            recipes: crate::data::recipes::Recipes::parse(&json!({"Fruit Salad": {"ingredients": [["258", 1], ["254", 1], ["634", 1]], "yields": "610"}}), &json!({})),
            ..GameData::default()
        };
        let progress = Progress::parse(&json!({"cooking": {"done": [], "missing": ["Fruit Salad"], "known": ["Fruit Salad"]}}));
        let w = World::parse(&json!({"player": {"backpack": 36}, "inventory": [
            {"slot": 0, "id": "(O)634", "name": "Apricot", "type": "object", "price": 50, "stack": 1, "category": -79},
            {"slot": 1, "id": "(O)254", "name": "Melon", "type": "object", "price": 250, "stack": 3, "category": -79}
        ]}));
        let keep = Keep::build(&w, &data, &progress, true);
        assert_eq!(keep.held_for_others("634"), 1, "the one apricot is the salad's: {:?} {:?}", keep.counts.get("634"), keep.for_machines.get("634"));
        assert_eq!(keep.held_for_others("254"), 1, "one melon of three is the salad's");
    }

    #[test]
    fn milk_is_kept_for_a_dish_still_to_cook() {
        let data = GameData { recipes: crate::data::recipes::Recipes::parse(&json!({"Soup": {"ingredients": [["-6", 1]], "yields": "199"}}), &json!({})), ..GameData::default() };
        let progress = Progress::parse(&json!({"cooking": {"done": [], "missing": ["Soup"], "known": ["Soup"]}}));
        let w = World::parse(&json!({"player": {"backpack": 36}, "inventory": [{"slot": 0, "id": "(O)184", "type": "object", "category": -6, "price": 125, "stack": 5}]}));
        assert_eq!(Keep::build(&w, &data, &progress, true).counts.get("184"), Some(&2));
    }

    #[test]
    fn the_chest_gives_back_its_surplus() {
        let item = |id: &str, category: i64| Item::parse(&json!({"id": id, "type": "object", "stack": 3, "price": 50, "category": category})).unwrap();
        let chest = Storage { at: (1, 1), items: vec![item("(O)228", -7), item("(O)390", -16), item("(O)262", -75)], ..Default::default() };
        let mut keep = Keep::default();
        keep.counts.insert("262".to_string(), 1);
        assert_eq!(keep.surplus(&GameData::default(), &Progress::default(), Season::Summer, &chest), vec![("228".to_string(), 3)], "stone and wanted wheat stay");
    }

    #[test]
    fn junk_is_thrown_away_and_a_crowded_pack_is_emptied() {
        let w = World::parse(&json!({"player": {"backpack": 5}, "inventory": [
            {"slot": 0, "id": "(W)47", "name": "Scythe", "type": "weapon"},
            {"slot": 1, "id": "(O)322", "name": "Wood Fence", "type": "object", "price": 1, "category": -8},
            {"slot": 2, "id": "(O)771", "name": "Fiber", "type": "object", "price": 1, "stack": 9, "category": -16},
            {"slot": 3, "id": "(O)388", "name": "Wood", "type": "object", "price": 2, "stack": 9, "category": -16},
            {"slot": 4, "id": "(O)472", "name": "Parsnip Seeds", "type": "object", "price": 10, "category": -74}
        ]}));
        let keep = Keep::default();
        assert_eq!(keep.trash(&w), vec![1]);
        assert!(keep.sell(&w).is_empty());
        assert_eq!(keep.store_slots(&w, 1), vec![2], "the least wanted first");
        assert_eq!(keep.spare(&w, 2), vec![(2, 9)], "wood is not sold off, fiber is");
    }
}
