//! Fish (Data/Fish with where each bites from Data/Locations): when, where and in what weather a fish can be caught.

use std::collections::HashMap;

use serde::{Deserialize, Deserializer, Serialize};
use serde_json::Value;

use crate::base::{lenient, JsonExt};
use crate::world::item::bare;
use crate::world::{Clock, Season, Weather};

/// The weather a fish bites in.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum FishWeather {
    /// Only when it is dry.
    Sunny,
    /// Only in rain (or snow).
    Rainy,
    /// Any weather.
    #[default]
    Both,
}

/// The weather a fish bites in, as the game's data names it (`sunny`, `rainy`, anything else: both).
fn fish_weather<'de, D: Deserializer<'de>>(d: D) -> Result<FishWeather, D::Error> {
    Ok(match Value::deserialize(d)?.s() {
        "sunny" => FishWeather::Sunny,
        "rainy" => FishWeather::Rainy,
        _ => FishWeather::Both,
    })
}

/// A place a fish bites, with the seasons it bites there (none: the fish's own seasons).
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Haunt {
    /// the location
    #[serde(rename = "name", deserialize_with = "lenient::text")]
    pub location: String,
    /// the seasons it bites there (none: the fish's own)
    #[serde(deserialize_with = "crate::world::seasons")]
    pub seasons: Vec<Season>,
    /// where the bobber must come down for it to bite at all (a goby: only at the foot of the forest's river)
    #[serde(deserialize_with = "stretch_opt")]
    pub bobber: Option<Stretch>,
    /// where the farmer must stand (a legend: on its own bank)
    #[serde(deserialize_with = "stretch_opt")]
    pub player: Option<Stretch>,
    /// the part of the place's water its kind keeps to (a river's fish: not the lake)
    #[serde(deserialize_with = "stretch_opt")]
    pub within: Option<Stretch>,
    /// the parts of the place's water it keeps out of
    #[serde(deserialize_with = "stretches")]
    pub outside: Vec<Stretch>,
}

/// A stretch of a place in tiles, as the game's data gives it: (x, y, width, height).
pub type Stretch = (i64, i64, i64, i64);

/// Is this tile on the stretch?
pub fn on(s: &Stretch, p: crate::world::Pos) -> bool {
    p.0 >= s.0 && p.0 < s.0 + s.2 && p.1 >= s.1 && p.1 < s.1 + s.3
}

/// A stretch sent as `[x, y, w, h]`; `None` for anything else.
fn stretch(v: &Value) -> Option<Stretch> {
    match v.list() {
        [x, y, w, h, ..] => Some((x.int(), y.int(), w.int(), h.int())),
        _ => None,
    }
}

/// A stretch that may not be there, as [`stretch`] reads one.
fn stretch_opt<'de, D: Deserializer<'de>>(d: D) -> Result<Option<Stretch>, D::Error> {
    Ok(stretch(&Value::deserialize(d)?))
}

/// A list of stretches, as [`stretch`] reads each (the rest skipped).
fn stretches<'de, D: Deserializer<'de>>(d: D) -> Result<Vec<Stretch>, D::Error> {
    Ok(Value::deserialize(d)?.list().iter().filter_map(stretch).collect())
}

impl Haunt {
    /// Does it bite with the bobber down on this tile?
    pub fn lands(&self, p: crate::world::Pos) -> bool {
        self.bobber.is_none_or(|s| on(&s, p)) && self.within.is_none_or(|s| on(&s, p)) && !self.outside.iter().any(|s| on(s, p))
    }

    /// The same water, fished the same way? (Fish that share it are met in one sitting.)
    pub fn same_water(&self, other: &Haunt) -> bool {
        (&self.location, self.bobber, self.player, self.within, &self.outside) == (&other.location, other.bobber, other.player, other.within, &other.outside)
    }
}

/// A fish: when, where and in what weather it bites.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct FishInfo {
    /// its bare id (the table's key)
    #[serde(skip_deserializing)]
    pub id: String,
    /// its name
    #[serde(deserialize_with = "lenient::text")]
    pub name: String,
    /// 0..110: how hard the minigame is
    #[serde(deserialize_with = "lenient::int")]
    pub difficulty: i64,
    /// mixed, dart, smooth, sinker, floater
    #[serde(deserialize_with = "lenient::text")]
    pub behavior: String,
    /// (from, to) in hhmm
    #[serde(deserialize_with = "lenient::tiles")]
    pub times: Vec<(i64, i64)>,
    /// the seasons it bites in (none: all)
    #[serde(deserialize_with = "crate::world::seasons")]
    pub seasons: Vec<Season>,
    /// the weather it bites in
    #[serde(deserialize_with = "fish_weather")]
    pub weather: FishWeather,
    /// the fishing level it takes
    #[serde(deserialize_with = "lenient::int")]
    pub min_level: i64,
    /// caught in crab pots, not with a rod
    #[serde(deserialize_with = "lenient::flag")]
    pub trap: bool,
    /// where it bites
    #[serde(rename = "locations", deserialize_with = "lenient::list")]
    pub haunts: Vec<Haunt>,
    /// a legendary (one per save, a special spot)
    #[serde(deserialize_with = "lenient::flag")]
    pub legendary: bool,
}

impl FishInfo {
    /// Does it bite at this time (hhmm)?
    fn bites_at(&self, time: i64) -> bool {
        self.times.is_empty() || self.times.iter().any(|(a, b)| time >= *a && time < *b)
    }

    /// Does it bite in this weather?
    fn bites_in(&self, weather: Weather) -> bool {
        match self.weather {
            FishWeather::Both => true,
            FishWeather::Rainy => weather.wet() || weather == Weather::Snow,
            FishWeather::Sunny => !weather.wet(),
        }
    }

    /// Does it bite at this haunt in this season (the haunt's seasons, else the fish's own)?
    pub fn haunt_season(&self, haunt: &Haunt, season: Season) -> bool {
        if haunt.seasons.is_empty() {
            self.seasons.is_empty() || self.seasons.contains(&season)
        } else {
            haunt.seasons.contains(&season)
        }
    }

    /// Can it bite in `location` now (rod fishing)?
    pub fn bites(&self, location: &str, clock: &Clock, fishing_level: i64) -> bool {
        !self.trap
            && fishing_level >= self.min_level
            && self.bites_at(clock.time)
            && self.bites_in(clock.weather)
            && self.haunts.iter().any(|h| h.location == location && self.haunt_season(h, clock.season))
    }

    /// Can it bite somewhere today at some hour (ignoring the time of day)?
    pub fn bites_today(&self, clock: &Clock, fishing_level: i64) -> bool {
        !self.trap && fishing_level >= self.min_level && self.bites_in(clock.weather) && self.haunts.iter().any(|h| self.haunt_season(h, clock.season))
    }

    /// A catch with a narrow chance: only some hours or weather, and in one season.
    pub fn fleeting(&self) -> bool {
        let hours: i64 = self.times.iter().map(|(a, b)| b - a).sum();
        self.seasons.len() == 1 && (self.weather != FishWeather::Both || !self.times.is_empty() && hours < 1200)
    }

    /// Locations it bites in this season.
    pub fn places(&self, season: Season) -> Vec<&str> {
        self.haunts.iter().filter(|h| self.haunt_season(h, season)).map(|h| h.location.as_str()).collect()
    }

    /// When today it starts and stops biting (the earliest window that has not passed).
    pub fn next_window(&self, time: i64) -> Option<(i64, i64)> {
        if self.times.is_empty() {
            return Some((600, 2600));
        }
        self.times.iter().copied().filter(|(_, b)| *b > time).min_by_key(|(a, _)| *a)
    }
}

/// Every fish, by bare id.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(from = "lenient::Table<FishInfo>")]
pub struct FishTable(pub HashMap<String, FishInfo>);

impl From<lenient::Table<FishInfo>> for FishTable {
    fn from(table: lenient::Table<FishInfo>) -> FishTable {
        FishTable(table.0.into_iter().map(|(id, f)| (id.clone(), FishInfo { id, ..f })).collect())
    }
}

impl FishTable {
    /// The fish as the bridge sends them (an object of fish by bare id).
    pub fn parse(v: &Value) -> FishTable {
        lenient::model(v)
    }

    /// A fish by its id (qualified or bare).
    pub fn get(&self, id: &str) -> Option<&FishInfo> {
        self.0.get(bare(id))
    }

    /// Of these fish, those biting today before `until` (hhmm), grouped by location: location -> fish ids.
    pub fn today_by_location(&self, wanted: &[String], clock: &Clock, level: i64, until: i64) -> HashMap<String, Vec<String>> {
        let mut out: HashMap<String, Vec<String>> = HashMap::new();
        for id in wanted {
            let Some(f) = self.get(id) else { continue };
            if !f.bites_today(clock, level) || f.legendary || !f.next_window(clock.time).is_some_and(|(from, _)| from < until) {
                continue;
            }
            for place in f.places(clock.season) {
                out.entry(place.to_string()).or_default().push(f.id.clone());
            }
        }
        out
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn table() -> FishTable {
        FishTable::parse(&json!({
            "128": {"name": "Pufferfish", "difficulty": 80, "behavior": "floater", "times": [[1200, 1600]], "seasons": ["summer"],
                    "weather": "sunny", "locations": [{"name": "Beach"}]},
            "143": {"name": "Catfish", "difficulty": 75, "behavior": "mixed", "times": [[600, 2400]], "seasons": ["spring", "fall"],
                    "weather": "rainy", "locations": [{"name": "Town"}, {"name": "Forest"}, {"name": "Woods", "seasons": ["spring", "summer", "fall"]}]},
            "715": {"name": "Lobster", "trap": true, "locations": [{"name": "Beach"}]}
        }))
    }

    #[test]
    fn when_and_where_fish_bite() {
        let t = table();
        let summer_noon = Clock { time: 1300, season: Season::Summer, ..Clock::default() };
        assert!(t.get("128").unwrap().bites("Beach", &summer_noon, 0));
        assert!(!t.get("128").unwrap().bites("Town", &summer_noon, 0));
        let rain = Clock { time: 1000, season: Season::Summer, weather: Weather::Rain, ..Clock::default() };
        assert!(!t.get("128").unwrap().bites("Beach", &rain, 0));
        let catfish = t.get("(O)143").unwrap();
        assert!(catfish.bites("Woods", &rain, 0), "the haunt's own seasons win");
        assert!(!catfish.bites("Town", &rain, 0));
        assert!(!t.get("715").unwrap().bites("Beach", &summer_noon, 0), "crab-pot fish are not caught with a rod");
        assert_eq!(t.get("128").unwrap().next_window(1700), None);
        assert_eq!(t.get("128").unwrap().next_window(900), Some((1200, 1600)));
    }

    #[test]
    fn narrow_chances_are_fleeting() {
        let t = table();
        assert!(t.get("128").unwrap().fleeting(), "pufferfish: summer, sunny, afternoons");
        assert!(!t.get("143").unwrap().fleeting(), "catfish bites two seasons");
    }

    #[test]
    fn grouped_by_place() {
        let t = table();
        let rain = Clock { time: 1000, season: Season::Spring, weather: Weather::Rain, ..Clock::default() };
        let by = t.today_by_location(&["143".to_string(), "128".to_string()], &rain, 0, 2600);
        assert_eq!(by.get("Town"), Some(&vec!["143".to_string()]));
        // one that bites only in the afternoon does not count in the morning
        let noon = Clock { time: 800, season: Season::Summer, ..Clock::default() };
        assert!(t.today_by_location(&["128".to_string()], &noon, 0, 1100).is_empty());
        assert!(!t.today_by_location(&["128".to_string()], &noon, 0, 1300).is_empty());
        assert!(!by.contains_key("Beach"));
    }
}
