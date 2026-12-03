//! The villagers as `/npcs` reports them, wherever they are: where each stands, the day's schedule, and how the farmer
//! stands with them today.

use serde::{Deserialize, Deserializer, Serialize};
use serde_json::Value;

use super::Pos;
use crate::base::{lenient, JsonExt};

/// Every villager's whereabouts.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Npcs {
    /// the villagers
    #[serde(deserialize_with = "lenient::list")]
    pub npcs: Vec<Npc>,
}

impl Npcs {
    /// `/npcs` as the bridge sends it.
    pub fn parse(v: &Value) -> Npcs {
        lenient::model(v)
    }

    /// A villager by name.
    pub fn get(&self, name: &str) -> Option<&Npc> {
        self.npcs.iter().find(|n| n.name == name)
    }
}

/// A villager, wherever they are.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Npc {
    /// their name
    #[serde(deserialize_with = "lenient::text")]
    pub name: String,
    /// the location they are in
    #[serde(deserialize_with = "lenient::text")]
    pub location: String,
    /// their tile's column
    #[serde(deserialize_with = "lenient::int")]
    pub x: i64,
    /// their tile's row
    #[serde(deserialize_with = "lenient::int")]
    pub y: i64,
    /// today's stops by their schedule, in order: (time in hhmm, location, tile)
    #[serde(deserialize_with = "schedule")]
    pub schedule: Vec<(i64, String, Pos)>,
    /// talked to today
    #[serde(deserialize_with = "lenient::flag")]
    pub talked_today: bool,
    /// given a gift today
    #[serde(deserialize_with = "lenient::flag")]
    pub gifted_today: bool,
    /// gifts given this week
    #[serde(deserialize_with = "lenient::int")]
    pub gifts_week: i64,
    /// today is their birthday
    #[serde(deserialize_with = "lenient::flag")]
    pub birthday: bool,
}

/// A schedule sent as `[[time, location, x, y], ...]`.
fn schedule<'de, D: Deserializer<'de>>(d: D) -> Result<Vec<(i64, String, Pos)>, D::Error> {
    Ok(Value::deserialize(d)?.list().iter().map(|e| (e[0].int(), e[1].text(), (e[2].int(), e[3].int()))).collect())
}
