//! The bridge's two short lists beside the state (`/state`'s `watch`), each entry numbered so that a new one is told
//! from one seen: the game's red messages, and the clock's ten-minute steps that ran slow.

use serde::{Deserialize, Deserializer, Serialize};
use serde_json::Value;

use crate::base::{lenient, JsonExt};

/// The bridge's red messages and slow steps, the latest of each.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Watch {
    /// the game's red messages ("Inventory Full" ...)
    #[serde(deserialize_with = "lenient::list")]
    pub red: Vec<RedMessage>,
    /// the clock's ten-minute steps that took more than a second of the wall's
    #[serde(deserialize_with = "lenient::list")]
    pub slow: Vec<SlowStep>,
}

/// One of the game's red messages, with where and when it came up.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct RedMessage {
    /// its number in the list
    #[serde(deserialize_with = "lenient::int")]
    pub n: i64,
    /// its words
    #[serde(deserialize_with = "lenient::text")]
    pub text: String,
    /// the location the farmer was in
    #[serde(deserialize_with = "lenient::text")]
    pub location: String,
    /// the farmer's tile's column
    #[serde(deserialize_with = "lenient::int")]
    pub x: i64,
    /// the farmer's tile's row
    #[serde(deserialize_with = "lenient::int")]
    pub y: i64,
    /// the game's time (hhmm)
    #[serde(deserialize_with = "lenient::int")]
    pub time: i64,
    /// what in the game raised it
    #[serde(deserialize_with = "lenient::text")]
    pub from: String,
    /// the backpack's free slots then
    #[serde(deserialize_with = "lenient::int")]
    pub free: i64,
    /// what the farmer held then (a qualified id)
    #[serde(deserialize_with = "lenient::string_opt")]
    pub held: Option<String>,
}

/// A ten-minute step of the clock that ran slow, with where its time went.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct SlowStep {
    /// its number in the list
    #[serde(deserialize_with = "lenient::int")]
    pub n: i64,
    /// the game time it began at (hhmm)
    #[serde(deserialize_with = "lenient::int")]
    pub from: i64,
    /// the game time it ended at (hhmm)
    #[serde(deserialize_with = "lenient::int")]
    pub to: i64,
    /// how long it took, in real milliseconds
    #[serde(deserialize_with = "lenient::int")]
    pub ms: i64,
    /// the location the farmer was in
    #[serde(deserialize_with = "lenient::text")]
    pub location: String,
    /// milliseconds spent on the game's updates
    #[serde(deserialize_with = "lenient::int")]
    pub update: i64,
    /// the extra updates run to keep the game fast
    #[serde(deserialize_with = "lenient::int")]
    pub extra: i64,
    /// milliseconds spent answering the bot
    #[serde(deserialize_with = "lenient::int")]
    pub serve: i64,
    /// the bot's requests answered
    #[serde(deserialize_with = "lenient::int")]
    pub requests: i64,
    /// the requests by kind: (endpoint, how many, milliseconds)
    #[serde(deserialize_with = "asked")]
    pub asked: Vec<(String, i64, i64)>,
    /// milliseconds spent waiting on the bot
    #[serde(deserialize_with = "lenient::int")]
    pub wait: i64,
    /// frames the clock stood still
    #[serde(deserialize_with = "lenient::int")]
    pub stopped: i64,
    /// frames drawn
    #[serde(deserialize_with = "lenient::int")]
    pub drawn: i64,
    /// what stopped the clock
    #[serde(deserialize_with = "lenient::strings")]
    pub stops: Vec<String>,
    /// the game's speed then
    #[serde(deserialize_with = "lenient::int")]
    pub speed: i64,
}

/// The requests by kind, as `[[endpoint, count, ms], ...]`.
fn asked<'de, D: Deserializer<'de>>(d: D) -> Result<Vec<(String, i64, i64)>, D::Error> {
    Ok(Value::deserialize(d)?.list().iter().map(|a| (a[0].text(), a[1].int(), a[2].int())).collect())
}
