//! The game's calendar and clock: seasons, weather, and the date and time of day (`/state`'s `time`).

use serde::{Deserialize, Deserializer, Serialize};
use serde_json::Value;

use crate::base::{lenient, JsonExt};

/// A season of the game's year (each is 28 days).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Season {
    /// The first season, when the year begins.
    #[default]
    Spring,
    /// The second season.
    Summer,
    /// The third season.
    #[serde(alias = "autumn")]
    Fall,
    /// The last season: nothing grows outdoors.
    Winter,
}

impl Season {
    /// The four seasons, in the year's order.
    pub const ALL: [Season; 4] = [Season::Spring, Season::Summer, Season::Fall, Season::Winter];

    /// A season by its name (any case, `autumn` too) or its number (0 to 3).
    pub fn parse(s: &str) -> Option<Season> {
        match s.trim().to_ascii_lowercase().as_str() {
            "spring" | "0" => Some(Season::Spring),
            "summer" | "1" => Some(Season::Summer),
            "fall" | "autumn" | "2" => Some(Season::Fall),
            "winter" | "3" => Some(Season::Winter),
            _ => None,
        }
    }

    /// The game's own name for it, in lower case.
    pub fn name(self) -> &'static str {
        match self {
            Season::Spring => "spring",
            Season::Summer => "summer",
            Season::Fall => "fall",
            Season::Winter => "winter",
        }
    }

    /// The season after this one (spring after winter).
    pub fn next(self) -> Season {
        Season::ALL[(self.index() + 1) % 4]
    }

    /// Its place in the year: 0 for spring to 3 for winter.
    pub fn index(self) -> usize {
        self as usize
    }
}

impl std::fmt::Display for Season {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(self.name())
    }
}

/// A season as the bridge names it (`spring`, `Fall`, `2` ...); spring for anything else.
fn season<'de, D: Deserializer<'de>>(d: D) -> Result<Season, D::Error> {
    Ok(Season::parse(Value::deserialize(d)?.s()).unwrap_or_default())
}

/// A list of seasons as the game's data names them (names it does not know are skipped).
pub fn seasons<'de, D: Deserializer<'de>>(d: D) -> Result<Vec<Season>, D::Error> {
    Ok(Value::deserialize(d)?.list().iter().filter_map(|s| Season::parse(s.s())).collect())
}

/// A day's weather.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Weather {
    /// Fair weather (the game's sun, and anything it does not name otherwise).
    #[default]
    Sun,
    /// Rain: the crops are watered.
    Rain,
    /// A thunderstorm: rain, and lightning that strikes the farm.
    Storm,
    /// Snow, in winter.
    Snow,
    /// A windy day with leaves or petals blowing (the game's "debris").
    Wind,
    /// The summer's green rain: weeds and moss everywhere.
    GreenRain,
}

impl Weather {
    /// The weather as the game names it (`rainy`, `lightning`, `debris` ...); sun for anything it does not know.
    pub fn parse(s: &str) -> Weather {
        match s.trim().to_ascii_lowercase().as_str() {
            "rain" | "rainy" => Weather::Rain,
            "storm" | "lightning" => Weather::Storm,
            "snow" => Weather::Snow,
            "wind" | "debris" => Weather::Wind,
            "greenrain" | "green_rain" => Weather::GreenRain,
            _ => Weather::Sun,
        }
    }

    /// Rain waters the crops (and brings out the rain-only fish).
    pub fn wet(self) -> bool {
        matches!(self, Weather::Rain | Weather::Storm | Weather::GreenRain)
    }
}

/// The weather as the bridge names it, read as [`Weather::parse`] reads it.
fn weather<'de, D: Deserializer<'de>>(d: D) -> Result<Weather, D::Error> {
    Ok(Weather::parse(Value::deserialize(d)?.s()))
}

/// The in-game date and time.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Clock {
    /// 600 (6:00 am) to 2600 (2:00 am the next day), in the game's hhmm form
    #[serde(deserialize_with = "lenient::int")]
    pub time: i64,
    /// 1..=28
    #[serde(deserialize_with = "lenient::int")]
    pub day: i64,
    /// the season
    #[serde(deserialize_with = "season")]
    pub season: Season,
    /// the year, from 1
    #[serde(deserialize_with = "lenient::int")]
    pub year: i64,
    /// today's weather
    #[serde(deserialize_with = "weather")]
    pub weather: Weather,
    /// tomorrow's weather, as the forecast has it
    #[serde(deserialize_with = "weather")]
    pub tomorrow: Weather,
    /// the fortune teller's luck, about -0.1..0.1
    #[serde(deserialize_with = "lenient::float")]
    pub luck: f64,
    /// today's festival, if there is one
    #[serde(deserialize_with = "lenient::nonempty")]
    pub festival: Option<String>,
    /// the days the farm has been played, today counted (1 on the first morning)
    #[serde(deserialize_with = "lenient::int")]
    pub days_played: i64,
}

impl Default for Clock {
    fn default() -> Self {
        Clock { time: 600, day: 1, season: Season::Spring, year: 1, weather: Weather::Sun, tomorrow: Weather::Sun, luck: 0.0, festival: None, days_played: 1 }
    }
}

impl Clock {
    /// Minutes since 6:00 am (the game's time is hhmm, so 1350 is 13:50).
    pub fn minutes(&self) -> i64 {
        minutes_of(self.time)
    }

    /// Minutes left before 2:00 am, when the player passes out.
    pub fn minutes_left(&self) -> i64 {
        minutes_of(2600) - self.minutes()
    }

    /// 1 = Monday .. 7 = Sunday (every season starts on a Monday).
    pub fn weekday(&self) -> i64 {
        (self.day - 1) % 7 + 1
    }

    /// Days left in this season after today.
    pub fn days_left(&self) -> i64 {
        28 - self.day
    }

    /// A number that grows by one each day: `(year, season, day)` in one.
    pub fn day_number(&self) -> i64 {
        (self.year - 1) * 112 + self.season.index() as i64 * 28 + self.day
    }
}

impl std::fmt::Display for Clock {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "Y{} {} {} {:02}:{:02}", self.year, self.season, self.day, (self.time / 100) % 24, self.time % 100)
    }
}

/// Minutes since 6:00 am of a time in the game's hhmm form.
pub fn minutes_of(time: i64) -> i64 {
    (time / 100) * 60 + time % 100 - 360
}

/// The game's hhmm form of a number of minutes since 6:00 am.
pub fn time_of(minutes: i64) -> i64 {
    let m = minutes + 360;
    (m / 60) * 100 + m % 60
}
