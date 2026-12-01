//! The season's agenda: what can only be done before the season turns. Every part of Perfection has things tied to
//! a season (a fish that bites in summer only, a crop of the fall, a festival's stall, a legend in its one stretch of
//! water), and a season missed is a year lost: 112 days of play. Each morning the agenda is worked out afresh from
//! what is still open, said in the log in one line, and what the rod, the hoe and the purse can do about it today
//! goes into the day's errands.

use crate::data::bundles;
use crate::data::perfection::Progress;
use crate::data::GameData;
use crate::plan::activities::FISHING_PLACES;
use crate::world::{Clock, Season, World};

/// One thing of the season still open.
#[derive(Clone, Debug, PartialEq)]
pub struct Due {
    /// "fish", "crop", "forage", "festival", "dig" ...
    pub kind: &'static str,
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
const STRAWBERRY: &str = "400";
pub const STRAWBERRY_PLANTS: i64 = 40;

/// The wild things of each season (a bundle, the shipping collection or a packet of wild seeds may wait for one).
const WILD: [(Season, &[&str]); 4] = [
    (Season::Spring, &["16", "18", "20", "22"]),
    (Season::Summer, &["396", "398", "402"]),
    (Season::Fall, &["404", "406", "408", "410"]),
    (Season::Winter, &["412", "414", "416", "418"]),
];

/// Is this fish out of reach of the rod everywhere the bot fishes, or one for its own errand (a legend)?
fn fishable(f: &crate::data::fish::FishInfo, season: Season) -> bool {
    !f.trap && !f.legendary && f.places(season).iter().any(|p| FISHING_PLACES.contains(p))
}

/// The fish of the collection not yet caught that bite this season, where the bot fishes: (id, bites next season too).
pub fn fish_in_season(data: &GameData, progress: &Progress, season: Season) -> Vec<(String, bool)> {
    let mut out: Vec<(String, bool)> = progress
        .fish
        .missing
        .iter()
        .filter_map(|id| data.fish.get(id))
        .filter(|f| fishable(f, season))
        .map(|f| (f.id.clone(), fishable(f, season.next())))
        .collect();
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
        let how = if left - 1 < grow { "too late to sow this year".to_string() } else { format!("sow by day {} ({} days to grow; seeds: {})", sow_by.min(28), grow, if seeds.is_empty() { "no shop" } else { &seeds }) };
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
const WILD_PACKETS: i64 = 40;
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
/// strawberry seeds, while no strawberry has been shipped and none grows: sown that evening, they bear on the
/// twenty-first and again four days later.
pub fn stall_wants(festival: &str, all: &World, progress: &Progress, growing: &[String]) -> Vec<(String, i64)> {
    let mut out = Vec::new();
    let seeds = crate::world::item::bare(STRAWBERRY_SEEDS);
    if festival == "Egg Festival" && progress.shipped.is_missing(STRAWBERRY) && !growing.iter().any(|g| g == seeds) {
        let short = STRAWBERRY_PLANTS - all.count(seeds);
        if short > 0 {
            out.push((STRAWBERRY_SEEDS.to_string(), short));
        }
    }
    out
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
        let stock = |day: i64, season: &str, n: i64| World::parse(&json!({"time": {"time": 600, "day": day, "season": season}, "inventory": [
            {"slot": 0, "id": "(O)412", "type": "object", "stack": n}, {"slot": 1, "id": "(O)414", "type": "object", "stack": n + 3},
            {"slot": 2, "id": "(O)416", "type": "object", "stack": n}, {"slot": 3, "id": "(O)418", "type": "object", "stack": n + 1}]}));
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
        let shipped = Progress::parse(&json!({"shipped": {"done": ["400"], "missing": []}}));
        assert!(stall_wants("Egg Festival", &w, &shipped, &[]).is_empty());
    }
}
