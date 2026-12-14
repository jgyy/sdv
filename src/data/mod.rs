//! What the bot knows about Stardew Valley. Most of it is read from the game's own data files through the bridge
//! (`GET /data?name=...`), so new and rebalanced content works without a code change; the rest (festival dates, shop
//! hours, Perfection's weights) is written down in [`calendar`] and [`perfection`], and what the wiki says of the
//! desert, Ginger Island and the volcano (their counters' stock by the day, their monsters and finds) in [`almanac`].
//!
//! | Table | From | Used for |
//! |---|---|---|
//! | [`Objects`] | `objects` (Data/Objects) | names, prices, categories, edibility |
//! | [`crops::Crops`] | `crops` (Data/Crops) | what to plant, when it is ready |
//! | [`fish::FishTable`] | `fish` (Data/Fish + Data/Locations) | where and when each fish bites |
//! | [`recipes::Recipes`] | `cooking`, `crafting` | ingredients of every recipe |
//! | [`bundles::BundleSet`] | `bundles` (the save's own bundle set) | what the Community Center still wants |
//! | [`social::Social`] | `villagers`, `tastes` (Data/Characters, Data/NPCGiftTastes) | birthdays and gifts |
//! | [`MonsterGoals`] | `monsters` (Data/MonsterSlayerQuests) | the Adventurer's Guild's eradication goals |

pub mod almanac;
pub mod bundles;
pub mod calendar;
pub mod crops;
pub mod extra;
pub mod fish;
pub mod perfection;
pub mod quests;
pub mod recipes;
pub mod social;

use std::collections::HashMap;
use std::path::Path;

use serde::{Deserialize, Serialize};
use serde_json::{Map, Value};

use crate::base::{lenient, JsonExt};
use crate::client::{Game, GameUnavailable};
use crate::logging::Logger;
use crate::world::item::bare;
use crate::{log_info, log_warning};

/// The log of the game data's loading.
static LOG: Logger = Logger::new("sdvbot.data");

/// The data sets the bot asks the bridge for.
pub const SETS: [&str; 10] = ["objects", "crops", "fish", "cooking", "crafting", "bundles", "villagers", "tastes", "monsters", "museum"];

/// One object from Data/Objects.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct ObjectInfo {
    /// its bare id (the table's key)
    #[serde(skip_deserializing)]
    pub id: String,
    /// the internal name (English)
    #[serde(deserialize_with = "lenient::text")]
    pub name: String,
    /// the game's category (negative)
    #[serde(deserialize_with = "lenient::int")]
    pub category: i64,
    /// what it sells for
    #[serde(deserialize_with = "lenient::int")]
    pub price: i64,
    /// the energy it gives when eaten (-300: inedible)
    #[serde(default = "lenient::n::<-300>", deserialize_with = "lenient::int")]
    pub edibility: i64,
    /// the object's type: Basic, Arch, Minerals, Fish, Cooking, Crafting, Seeds, Ring, asdf ...
    #[serde(rename = "type", deserialize_with = "lenient::text")]
    pub kind: String,
    /// its context tags
    #[serde(deserialize_with = "lenient::strings")]
    pub tags: Vec<String>,
    /// the shops that sell it, with their price
    #[serde(deserialize_with = "lenient::ints")]
    pub shops: HashMap<String, i64>,
}

/// Data/Objects by bare id.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(from = "lenient::Table<ObjectInfo>")]
pub struct Objects(pub HashMap<String, ObjectInfo>);

impl From<lenient::Table<ObjectInfo>> for Objects {
    fn from(table: lenient::Table<ObjectInfo>) -> Objects {
        Objects(table.0.into_iter().map(|(id, o)| (id.clone(), ObjectInfo { id, ..o })).collect())
    }
}

impl Objects {
    /// Data/Objects as the bridge sends it (an object of objects by bare id).
    pub fn parse(v: &Value) -> Objects {
        lenient::model(v)
    }

    /// An object by its id (qualified or bare).
    pub fn get(&self, id: &str) -> Option<&ObjectInfo> {
        self.0.get(bare(id))
    }

    /// An object's name (the id itself for one the table does not have).
    pub fn name(&self, id: &str) -> String {
        self.get(id).map(|o| o.name.clone()).unwrap_or_else(|| id.to_string())
    }

    /// What an object sells for (0 for one the table does not have).
    pub fn price(&self, id: &str) -> i64 {
        self.get(id).map_or(0, |o| o.price)
    }

    /// An object's category (0 for one the table does not have).
    pub fn category(&self, id: &str) -> i64 {
        self.get(id).map_or(0, |o| o.category)
    }

    /// The bare id of the object with this internal name.
    pub fn by_name(&self, name: &str) -> Option<&ObjectInfo> {
        self.0.values().find(|o| o.name == name)
    }
}

/// One of the Adventurer's Guild's eradication goals.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct MonsterGoal {
    /// the goal's key (the table's)
    #[serde(skip_deserializing)]
    pub key: String,
    /// monster names that count towards it
    #[serde(deserialize_with = "lenient::strings")]
    pub targets: Vec<String>,
    /// monsters to slay for it
    #[serde(deserialize_with = "lenient::int")]
    pub count: i64,
}

/// Every eradication goal, in the game's order.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(from = "lenient::Table<MonsterGoal>")]
pub struct MonsterGoals(pub Vec<MonsterGoal>);

impl From<lenient::Table<MonsterGoal>> for MonsterGoals {
    fn from(table: lenient::Table<MonsterGoal>) -> MonsterGoals {
        MonsterGoals(table.0.into_iter().map(|(key, g)| MonsterGoal { key, ..g }).collect())
    }
}

impl MonsterGoals {
    /// The goals as the bridge sends them (an object of goals by key).
    pub fn parse(v: &Value) -> MonsterGoals {
        lenient::model(v)
    }

    /// The goal a monster counts towards.
    pub fn for_monster(&self, name: &str) -> Option<&MonsterGoal> {
        self.0.iter().find(|g| g.targets.iter().any(|t| t == name))
    }
}

/// Everything the bot knows about the game's content.
#[derive(Clone, Debug, Default, Serialize, Deserialize)]
pub struct GameData {
    /// Data/Objects
    pub objects: Objects,
    /// the crops, by seed
    pub crops: crops::Crops,
    /// the fish, by id
    pub fish: fish::FishTable,
    /// every recipe
    pub recipes: recipes::Recipes,
    /// the save's bundles
    pub bundles: bundles::BundleSet,
    /// the villagers and their tastes
    pub social: social::Social,
    /// the eradication goals
    pub monsters: MonsterGoals,
    /// bare ids the museum takes (artifacts and minerals)
    pub museum: Vec<String>,
}

impl GameData {
    /// Build the tables from the data sets (`SETS`, by name).
    pub fn from_sets(sets: &Map<String, Value>) -> GameData {
        let get = |name: &str| sets.get(name).cloned().unwrap_or(Value::Null);
        let objects = Objects::parse(&get("objects"));
        GameData {
            crops: crops::Crops::parse(&get("crops"), &objects),
            fish: fish::FishTable::parse(&get("fish")),
            recipes: recipes::Recipes::parse(&get("cooking"), &get("crafting")),
            bundles: bundles::BundleSet::parse(&get("bundles")),
            social: social::Social::parse(&get("villagers"), &get("tastes")),
            monsters: MonsterGoals::parse(&get("monsters")),
            museum: get("museum").strings(),
            objects,
        }
    }

    /// Ask the bridge for every data set, keeping a copy in `cache_dir` (the last copy is used when the bridge cannot
    /// give one).
    pub fn load(game: &mut dyn Game, cache_dir: Option<&Path>) -> Result<GameData, GameUnavailable> {
        let mut sets = Map::new();
        for name in SETS {
            let got = game.data(name)?;
            let value = if crate::client::failed(&got) {
                log_warning!(LOG, "the bridge has no data set {name}: {}", crate::client::refusal(&got));
                cache_dir.and_then(|d| std::fs::read_to_string(d.join(format!("{name}.json"))).ok()).and_then(|t| serde_json::from_str(&t).ok()).unwrap_or(Value::Null)
            } else {
                // (the set itself: an answer may carry the bridge's own fields beside it. With the game's clock added
                // to every answer, each set was read as two entries, "value" and the clock, and the bot played half a
                // season knowing no recipe, no bundle and no crop)
                let value = if got.has("value") && got.dict().is_some_and(|m| m.keys().all(|k| k == "value" || k == "pulse")) { got["value"].clone() } else { got };
                if let Some(dir) = cache_dir {
                    let _ = std::fs::create_dir_all(dir);
                    let _ = std::fs::write(dir.join(format!("{name}.json")), value.to_string());
                }
                value
            };
            sets.insert(name.to_string(), value);
        }
        let data = GameData::from_sets(&sets);
        log_info!(
            LOG,
            "game data: {} objects, {} crops, {} fish, {} cooking and {} crafting recipes, {} bundles, {} villagers",
            data.objects.0.len(),
            data.crops.0.len(),
            data.fish.0.len(),
            data.recipes.cooking.len(),
            data.recipes.crafting.len(),
            data.bundles.0.len(),
            data.social.villagers.len()
        );
        Ok(data)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn objects_by_id_and_name() {
        let o = Objects::parse(&json!({"24": {"name": "Parsnip", "category": -75, "price": 35, "edibility": 10, "type": "Basic"}}));
        assert_eq!(o.name("(O)24"), "Parsnip");
        assert_eq!(o.price("24"), 35);
        assert_eq!(o.by_name("Parsnip").unwrap().id, "24");
        assert_eq!(o.name("999"), "999");
    }

    #[test]
    fn monster_goals() {
        let m = MonsterGoals::parse(&json!({"Slimes": {"targets": ["Green Slime", "Frost Jelly"], "count": 1000}}));
        assert_eq!(m.for_monster("Frost Jelly").unwrap().count, 1000);
        assert!(m.for_monster("Bat").is_none());
    }
}
