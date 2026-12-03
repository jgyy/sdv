//! The season's agenda: what can only be done before the season turns. Every part of Perfection has things tied to
//! a season (a fish that bites in summer only, a crop of the fall, a festival's stall, a legend in its one stretch of
//! water), and a season missed is a year lost: 112 days of play. Each morning the agenda is worked out afresh from
//! what is still open, said in the log in one line, and what the rod, the hoe and the purse can do about it today
//! goes into the day's errands.

use crate::data::bundles;
use crate::data::perfection::Progress;
use crate::data::GameData;
use crate::plan::activities::FISHING_PLACES;
use crate::plan::goals::{honours, CART_MOST, COFFEE, COFFEE_PRICE, FISH_UNTIL, MEETS_A_DAY, NIGHT_FISH_UNTIL, RARE_SEED, RARE_SEED_PRICE, SWEET_GEM_BERRY};
use crate::tasks::shop::Want;
use crate::world::{Clock, Season, World};

/// One thing of the season still open.
#[derive(Clone, Debug, PartialEq)]
pub struct Due {
    /// "fish", "crop", "forage", "festival", "dig" ...
    pub kind: &'static str,
    /// what is wanted, by name
    pub what: String,
    /// where and when, for the log
    pub how: String,
    /// it cannot be had next season either way round: this season or a year's wait
    pub last_chance: bool,
}

/// What the festivals' stalls sell that the collections want: (festival, the day of its season, what for).
const STALLS: [(&str, Season, i64, &str); 4] = [
    ("Egg Festival", Season::Spring, 13, "strawberry seeds"),
    ("Flower Dance", Season::Spring, 24, "a rarecrow and the tub o' flowers recipe"),
    ("Spirit's Eve", Season::Fall, 27, "a rarecrow and the jack-o-lantern recipe"),
    ("Festival of Ice", Season::Winter, 8, "a rarecrow"),
];

/// Strawberry seeds (the Egg Festival's stall is the only one that sells them) and the fruit; how many are bought.
pub const STRAWBERRY_SEEDS: &str = "(O)745";
/// Item id of a strawberry.
const STRAWBERRY: &str = "400";
/// Strawberry plants bought seeds for at the Egg Festival.
pub const STRAWBERRY_PLANTS: i64 = 40;

/// The wild things of each season (a bundle, the shipping collection or a packet of wild seeds may wait for one).
const WILD: [(Season, &[&str]); 4] =
    [(Season::Spring, &["16", "18", "20", "22"]), (Season::Summer, &["396", "398", "402"]), (Season::Fall, &["404", "406", "408", "410"]), (Season::Winter, &["412", "414", "416", "418"])];

/// Is this fish out of reach of the rod everywhere the bot fishes, or one for its own errand (a legend)?
fn fishable(f: &crate::data::fish::FishInfo, season: Season) -> bool {
    !f.trap && !f.legendary && f.places(season).iter().any(|p| FISHING_PLACES.contains(p))
}

/// The fish of the collection not yet caught that bite this season, where the bot fishes: (id, bites next season too).
pub fn fish_in_season(data: &GameData, progress: &Progress, season: Season) -> Vec<(String, bool)> {
    let mut out: Vec<(String, bool)> = progress.fish.missing.iter().filter_map(|id| data.fish.get(id)).filter(|f| fishable(f, season)).map(|f| (f.id.clone(), fishable(f, season.next()))).collect();
    out.sort();
    out
}

/// The season's agenda as it stands this morning.
pub fn agenda(w: &World, all: &World, data: &GameData, progress: &Progress) -> Vec<Due> {
    let clock = &w.clock;
    let season = clock.season;
    let mut out: Vec<Due> = Vec::new();
    let center = &progress.center;
    let open = center.unlocked && center.can_read && !center.joja && !center.complete;
    let wanted = if open { bundles::wanted_items(&bundles::states(&data.bundles, &center.bundles)) } else { Default::default() };
    // fish: the collection's and the bundles', by rod, in this season's waters
    let mut fish: Vec<String> = fish_in_season(data, progress, season).into_iter().map(|(id, _)| id).collect();
    fish.extend(wanted.keys().filter(|id| all.count(id) == 0 && data.fish.get(id).is_some_and(|f| fishable(f, season))).cloned());
    fish.sort();
    fish.dedup();
    for id in fish {
        let Some(f) = data.fish.get(&id) else { continue };
        let hours = f.times.iter().map(|(a, b)| format!("{a}-{b}")).collect::<Vec<_>>().join(",");
        let weather = match f.weather {
            crate::data::fish::FishWeather::Sunny => " in dry weather",
            crate::data::fish::FishWeather::Rainy => " in the rain",
            crate::data::fish::FishWeather::Both => "",
        };
        out.push(Due { kind: "fish", what: f.name.clone(), how: format!("{} {}{}", f.places(season).join("/"), hours, weather), last_chance: !fishable(f, season.next()) });
    }
    // the legends, each in its season
    for (id, place, legend_season, _, level, wet, _) in super::LEGENDS {
        if legend_season == season && progress.fish.is_missing(id) {
            let name = data.fish.get(id).map_or_else(|| id.to_string(), |f| f.name.clone());
            out.push(Due { kind: "legend", what: name, how: format!("{place}, fishing {level}{}", if wet { ", in the rain" } else { "" }), last_chance: true });
        }
    }
    // crops of the season something still waits for (the collection, a bundle), with the last day to sow them
    for c in data.crops.0.values().filter(|c| c.grows_in(season) && !c.seasons.is_empty()) {
        let needed = progress.shipped.is_missing(&c.harvest) || wanted.get(&c.harvest).is_some_and(|(n, quality, _)| all.count_quality(&c.harvest, *quality) < *n);
        if !needed || all.count(&c.harvest) > 0 && !wanted.contains_key(&c.harvest) {
            continue;
        }
        let left = c.days_available(season, clock.day);
        let grow = c.grow_days_with(0.0);
        let sow_by = clock.day + (left - 1 - grow);
        let seeds = c.shops.keys().cloned().collect::<Vec<_>>().join("/");
        let how = if left - 1 < grow {
            "too late to sow this year".to_string()
        } else {
            format!("sow by day {} ({} days to grow; seeds: {})", sow_by.min(28), grow, if seeds.is_empty() { "no shop" } else { &seeds })
        };
        out.push(Due { kind: "crop", what: c.harvest_name.clone(), how, last_chance: !c.grows_in(season.next()) });
    }
    // wild things of the season
    if let Some((_, ids)) = WILD.iter().find(|(s, _)| *s == season) {
        for id in ids.iter().filter(|id| all.count(id) == 0 && (progress.shipped.is_missing(id) || wanted.contains_key(**id))) {
            out.push(Due { kind: "forage", what: data.objects.name(id), how: "growing wild".to_string(), last_chance: true });
        }
    }
    // the stalls still to come
    for (name, stall_season, day, sells) in STALLS {
        if stall_season == season && clock.day <= day {
            out.push(Due { kind: "festival", what: name.to_string(), how: format!("day {day}: {sells}"), last_chance: true });
        }
    }
    if season == Season::Winter && clock.day <= 17 && super::SUBMARINE_FISH.iter().any(|id| progress.fish.is_missing(id)) {
        out.push(Due { kind: "festival", what: "Night Market".to_string(), how: "days 15-17 from 17:00: the submarine's three fish".to_string(), last_chance: true });
    }
    out
}

/// The agenda in one line of the log (said once a morning).
pub fn say(clock: &Clock, due: &[Due]) -> String {
    if due.is_empty() {
        return format!("season agenda ({:?}, {} days left): nothing of the season is open", clock.season, clock.days_left());
    }
    let mut parts: Vec<String> = Vec::new();
    for kind in ["fish", "legend", "crop", "forage", "festival"] {
        let of: Vec<String> = due.iter().filter(|d| d.kind == kind).map(|d| format!("{}{} [{}]", d.what, if d.last_chance { "!" } else { "" }, d.how)).collect();
        if !of.is_empty() {
            parts.push(format!("{kind}: {}", of.join("; ")));
        }
    }
    format!("season agenda ({:?}, {} days left; ! = this season or next year): {}", clock.season, clock.days_left(), parts.join(" | "))
}

/// Wild seeds. Each season's packet is made of one of each of its four wild things and gives ten seeds, and each seed
/// grows in a week into one of the four again: a set of four is two and a half sets a week later. In winter nothing
/// Pierre sells will grow and the field lay bare for twenty-eight days: the winter's roots, yams, crocuses and
/// crystal fruit are kept, made into packets as often as a set is together, and sown, for as long as a seed sown
/// today still ripens. (In the other seasons the shop's crops pay better, and the field is theirs.)
pub const WILD_SEEDS: [(Season, &str); 4] = [(Season::Spring, "Wild Seeds (Sp)"), (Season::Summer, "Wild Seeds (Su)"), (Season::Fall, "Wild Seeds (Fa)"), (Season::Winter, "Wild Seeds (Wi)")];
/// The days a wild seed takes, the packets made in one morning at most, and the sets of winter's wild things kept the
/// year round for the first morning of the next winter.
const WILD_GROW_DAYS: i64 = 7;
/// Wild seed packets made in one morning, at most.
const WILD_PACKETS: i64 = 40;
/// Sets of winter's wild things kept the year round.
pub const WILD_SETS_KEPT: i64 = 8;

/// The recipe of the packet the field is sown with this season, if any: winter's, once it is known.
fn packet<'a>(clock: &Clock, data: &'a GameData, progress: &Progress) -> Option<(&'static str, &'a crate::data::recipes::Recipe)> {
    let (_, name) = WILD_SEEDS.iter().find(|(s, _)| *s == clock.season && *s == Season::Winter)?;
    if !progress.known_crafting.iter().any(|r| r == name) {
        return None;
    }
    data.recipes.get(name, false).map(|r| (*name, r))
}

/// What winter's packets are made of (bare ids), whatever the season: so many sets of them are kept all year.
pub fn packet_makings(data: &GameData) -> Vec<String> {
    data.recipes.get(WILD_SEEDS[3].1, false).map(|r| r.ingredients.iter().map(|(id, _)| crate::world::item::bare(id).to_string()).collect()).unwrap_or_default()
}

/// Are packets still sown this season (a seed sown today ripens before the season turns)? Then none of their
/// makings goes to the shipping bin.
pub fn packets_sown(clock: &Clock) -> bool {
    clock.season == Season::Winter && clock.day + WILD_GROW_DAYS <= 28
}

/// The packets to make this morning: (the recipe's name, what one takes, how many), from the sets at hand beyond
/// what a bundle still waits for.
pub fn wild_packets(clock: &Clock, all: &World, data: &GameData, progress: &Progress) -> Option<(&'static str, Vec<(String, i64)>, i64)> {
    if !packets_sown(clock) {
        return None;
    }
    let (name, recipe) = packet(clock, data, progress)?;
    let center = &progress.center;
    let wanted = if center.unlocked && !center.joja && !center.complete { bundles::wanted_items(&bundles::states(&data.bundles, &center.bundles)) } else { Default::default() };
    let sets = recipe.ingredients.iter().map(|(id, n)| (all.count(id) - wanted.get(crate::world::item::bare(id)).map_or(0, |(k, _, _)| *k)) / (*n).max(1)).min().unwrap_or(0).min(WILD_PACKETS);
    (sets > 0).then(|| (name, recipe.ingredients.clone(), sets))
}

/// What a festival's stall is asked for besides recipes and rarecrows: (qualified id, how many). The Egg Festival's
/// strawberry seeds, while no strawberry has been shipped, "Polyculture" wants more, or the raccoons ask for one (as
/// it is, or made into something), and none grows: sown that evening, they bear on the twenty-first and again four
/// days later. (Asked for only while none had been shipped, a raccoons' strawberry jelly waited a whole year: the
/// festival's stall is the only one that sells the seeds.)
pub fn stall_wants(festival: &str, all: &World, progress: &Progress, growing: &[String]) -> Vec<(String, i64)> {
    let mut out = Vec::new();
    let seeds = crate::world::item::bare(STRAWBERRY_SEEDS);
    let raccoons = crate::tasks::home::raccoon::wants(&progress.extra).iter().any(|(id, _)| id == STRAWBERRY || id.ends_with(&format!(":{STRAWBERRY}")));
    let polyculture = progress.crops_shipped.get(STRAWBERRY).copied().unwrap_or(0) < crate::plan::goals::honours::POLYCULTURE;
    let wanted = progress.shipped.is_missing(STRAWBERRY) || raccoons || polyculture;
    if festival == "Egg Festival" && wanted && !growing.iter().any(|g| g == seeds) {
        let short = STRAWBERRY_PLANTS - all.count(seeds);
        if short > 0 {
            out.push((STRAWBERRY_SEEDS.to_string(), short));
        }
    }
    out
}

/// A water to be fished today for a fish still wanted: the fish that share it, their hours, and where in the place
/// they bite.
#[derive(Clone, Debug, PartialEq)]
pub struct Meet {
    /// the place to fish at
    pub place: String,
    /// ids of the fish that bite there
    pub fish: Vec<String>,
    /// hhmm they begin to bite
    pub from: i64,
    /// hhmm they stop biting
    pub to: i64,
    /// where in the place they bite
    pub haunt: crate::data::fish::Haunt,
}

/// The waters to be fished today for a bundle's sake or the collection's, one entry for each stretch of water (a
/// river's fish and a lake's are two sittings). Only fish that bite today (season, weather) at a water the bot
/// fishes, none of them at hand. The hours are the fish's own: the sitting itself is shorter (`MEET_MINUTES`) and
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
    let mut seasonal = fish_in_season(data, progress, w.clock.season);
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
        let Some((from, to)) = f
            .next_window(w.clock.time)
            .map(|(a, b)| (a.max(w.clock.time), b.min(if a >= FISH_UNTIL { NIGHT_FISH_UNTIL } else { FISH_UNTIL })))
            .filter(|(a, b)| crate::world::minutes_of(*b) - crate::world::minutes_of(*a) >= 60)
        else {
            continue;
        };
        // (the Secret Woods only once their log is cut and they have been walked into: before that "no route", every
        // day of a season, for the woodskip)
        let fished = |h: &&crate::data::fish::Haunt| {
            f.haunt_season(h, w.clock.season)
                && crate::plan::activities::FISHING_PLACES.contains(&h.location.as_str())
                && !crate::data::calendar::festival_at(&w.clock, &h.location)
                && (h.location != "Woods" || progress.has("beenToWoods"))
        };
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
    // (and what a thing known and never crafted is: the life elixir's morel, which grows in the spring woods alone)
    let crafts = progress.crafting.missing.iter().filter(|n| progress.known_crafting.contains(n)).filter_map(|n| data.recipes.get(n, false));
    let dishes = progress
        .cooking
        .missing
        .iter()
        .filter(|n| progress.known_cooking.contains(n))
        .filter_map(|n| data.recipes.get(n, true))
        .chain(crafts)
        .flat_map(|r| r.ingredients.iter().map(|(id, _)| id.clone()));
    let lacking = progress.shipped.missing.iter().chain(progress.museum.missing.iter()).map(|id| crate::world::item::bare(id).to_string()).chain(dishes);
    for id in lacking.filter(|id| !id.starts_with('-') && all.count(id) == 0) {
        if !wants.iter().any(|w| w.id.as_deref() == Some(format!("(O){id}").as_str())) {
            wants.push(Want::id(&format!("(O){id}"), 1, CART_DEAR));
        }
    }
    // (and what the raccoons' request still lacks: the thing itself, or what its flavoured good is made of. Their
    // strawberry jelly's strawberry grows only of the Egg Festival's seeds, which the cart never carries; the fruit
    // itself it may)
    for (id, n) in crate::tasks::home::raccoon::wants(&progress.extra).into_iter().chain(crate::tasks::home::raccoon::upcoming(&progress.extra, 2)) {
        if id.starts_with(crate::tasks::home::raccoon::CATEGORY) {
            continue;
        }
        let (item, count) = match id.split_once(':') {
            Some((kind, of)) => (of.to_string(), n * crate::tasks::home::raccoon::inputs_per(kind)),
            None => (id.clone(), n),
        };
        let qualified = format!("(O){}", crate::world::item::bare(&item));
        if item.is_empty() || all.count(&item) >= count || wants.iter().any(|w| w.id.as_deref() == Some(qualified.as_str())) {
            continue;
        }
        wants.push(Want::id(&qualified, count - all.count(&item), CART_DEAR));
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

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn data() -> GameData {
        let mut data = GameData::default();
        data.fish = crate::data::fish::FishTable::parse(&json!({
            "128": {"name": "Pufferfish", "difficulty": 80, "behavior": "floater", "times": [[1200, 1600]], "seasons": ["summer"], "weather": "sunny", "locations": [{"name": "Beach"}]},
            "145": {"name": "Sunfish", "difficulty": 30, "behavior": "mixed", "times": [[600, 1900]], "seasons": ["spring", "summer"], "weather": "sunny", "locations": [{"name": "Town"}]},
            "715": {"name": "Lobster", "trap": true, "locations": [{"name": "Beach"}]}
        }));
        data
    }

    #[test]
    fn the_fish_of_the_season_are_on_the_agenda() {
        let data = data();
        let progress = Progress::parse(&json!({"fish": {"done": [], "missing": ["128", "145", "715"]}}));
        assert_eq!(fish_in_season(&data, &progress, Season::Summer), vec![("128".to_string(), false), ("145".to_string(), false)]);
        assert_eq!(fish_in_season(&data, &progress, Season::Spring), vec![("145".to_string(), true)]);
        assert!(fish_in_season(&data, &progress, Season::Winter).is_empty());
        let w = World::parse(&json!({"time": {"time": 600, "day": 20, "season": "summer"}}));
        let due = agenda(&w, &w, &data, &progress);
        let puffer = due.iter().find(|d| d.what == "Pufferfish").expect("on the agenda");
        assert!(puffer.last_chance && puffer.how.contains("Beach") && puffer.how.contains("1200-1600"), "{puffer:?}");
        let line = say(&w.clock, &due);
        assert!(line.contains("8 days left") && line.contains("Pufferfish!"), "{line}");
    }

    /// The winter's packet as the game's data gives it.
    fn recipes() -> crate::data::recipes::Recipes {
        crate::data::recipes::Recipes::parse(&json!({}), &json!({"Wild Seeds (Wi)": {"ingredients": [["412", 1], ["414", 1], ["416", 1], ["418", 1]], "yields": "498", "count": 10}}))
    }

    #[test]
    fn winters_wild_things_go_back_into_the_ground() {
        let mut data = data();
        data.recipes = recipes();
        let progress = Progress::parse(&json!({"crafting": {"known": ["Wild Seeds (Wi)"]}}));
        let stock = |day: i64, season: &str, n: i64| {
            World::parse(&json!({"time": {"time": 600, "day": day, "season": season}, "inventory": [
            {"slot": 0, "id": "(O)412", "type": "object", "stack": n}, {"slot": 1, "id": "(O)414", "type": "object", "stack": n + 3},
            {"slot": 2, "id": "(O)416", "type": "object", "stack": n}, {"slot": 3, "id": "(O)418", "type": "object", "stack": n + 1}]}))
        };
        let w = stock(3, "winter", 5);
        let (name, needs, sets) = wild_packets(&w.clock, &w, &data, &progress).expect("packets to make");
        assert_eq!((name, needs.len(), sets), ("Wild Seeds (Wi)", 4, 5), "as many as the scarcest of the four");
        // sown on the twenty-first they ripen on the last day; a day later they never would
        assert!(wild_packets(&stock(21, "winter", 5).clock, &w, &data, &progress).is_some());
        assert!(wild_packets(&stock(22, "winter", 5).clock, &w, &data, &progress).is_none());
        assert!(wild_packets(&stock(3, "fall", 5).clock, &w, &data, &progress).is_none(), "the fall's field is the shop's crops'");
        assert!(wild_packets(&w.clock, &stock(3, "winter", 0), &data, &progress).is_none());
        assert_eq!(packet_makings(&data), vec!["412", "414", "416", "418"]);
    }

    #[test]
    fn strawberries_are_asked_for_at_the_egg_festival() {
        let w = World::default();
        let none = Progress::parse(&json!({"shipped": {"done": [], "missing": ["400"]}}));
        assert_eq!(stall_wants("Egg Festival", &w, &none, &[]), vec![(STRAWBERRY_SEEDS.to_string(), STRAWBERRY_PLANTS)]);
        assert!(stall_wants("Flower Dance", &w, &none, &[]).is_empty());
        assert!(stall_wants("Egg Festival", &w, &none, &["745".to_string()]).is_empty(), "growing already");
        let shipped = Progress::parse(&json!({"shipped": {"done": ["400"], "missing": []}, "crops_shipped": {"400": 72}}));
        assert!(stall_wants("Egg Festival", &w, &shipped, &[]).is_empty());
        // (shipped long since, but the raccoons ask for a strawberry jelly: the festival's stall is the only seller)
        let raccoons = Progress::parse(&json!({"shipped": {"done": ["400"], "missing": []}, "crops_shipped": {"400": 72},
            "extra": {"raccoons": {"fed": 1, "wants": [{"id": "Jelly", "of": "400", "done": false}]}}}));
        assert_eq!(stall_wants("Egg Festival", &w, &raccoons, &[]), vec![(STRAWBERRY_SEEDS.to_string(), STRAWBERRY_PLANTS)]);
    }
}
