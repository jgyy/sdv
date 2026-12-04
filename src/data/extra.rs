//! What `/progress` reports beyond Perfection (its `extra`): Joja's route, the raccoons' requests, the secret notes,
//! the Lost and Found, the special powers, and the family (pets and children).

use serde::{Deserialize, Deserializer, Serialize};
use serde_json::Value;

use crate::base::{lenient, JsonExt};

/// Beyond Perfection, as the bridge reports it.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Extra {
    /// Joja's membership, projects and theater
    #[serde(deserialize_with = "lenient::nested")]
    pub joja: Joja,
    /// the raccoons' requests
    #[serde(deserialize_with = "lenient::nested")]
    pub raccoons: Raccoons,
    /// the secret notes read and their rewards had
    #[serde(deserialize_with = "lenient::nested")]
    pub notes: Notes,
    /// what lies in the Lost and Found box
    #[serde(deserialize_with = "lenient::list")]
    pub lost_found: Vec<LostThing>,
    /// the special powers (wallet items)
    #[serde(deserialize_with = "lenient::list")]
    pub powers: Vec<Power>,
    /// the farm's pets
    #[serde(deserialize_with = "lenient::list")]
    pub pets: Vec<Pet>,
    /// the farmer's children
    #[serde(deserialize_with = "lenient::list")]
    pub children: Vec<Child>,
    /// where the farm's machines stand, and how many are ready
    #[serde(deserialize_with = "lenient::nested")]
    pub works: Works,
}

/// The farm's places for machines, as the bridge counts them.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Works {
    /// the farm itself, Robin's sheds, the cellar and the greenhouse
    #[serde(deserialize_with = "lenient::list")]
    pub halls: Vec<Hall>,
    /// Robin is building or enlarging something
    #[serde(deserialize_with = "lenient::flag")]
    pub robin_busy: bool,
    /// crops standing, by location (the farm, the greenhouse, the island's farm)
    #[serde(deserialize_with = "lenient::ints")]
    pub crops: std::collections::HashMap<String, i64>,
    /// ... and those of them ripe
    #[serde(deserialize_with = "lenient::ints")]
    pub ripe: std::collections::HashMap<String, i64>,
    /// things lying on the farm to be picked up (the pigs' truffles)
    #[serde(deserialize_with = "lenient::int")]
    pub forage: i64,
}

/// One place with machines, or room for them.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Hall {
    /// the location's name
    #[serde(deserialize_with = "lenient::text")]
    pub location: String,
    /// the kind of building it is the inside of ("Shed", "Big Shed"; empty for the farm, the cellar, the greenhouse)
    #[serde(deserialize_with = "lenient::text")]
    pub building: String,
    /// that building's corner on the farm
    #[serde(deserialize_with = "lenient::int")]
    pub x: i64,
    /// that building's corner on the farm
    #[serde(deserialize_with = "lenient::int")]
    pub y: i64,
    /// days until Robin is done with it
    #[serde(deserialize_with = "lenient::int")]
    pub days: i64,
    /// its machines, by kind
    #[serde(deserialize_with = "lenient::entries")]
    pub machines: Vec<(String, Machines)>,
}

/// The machines of one kind in a place.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Machines {
    /// how many stand there
    #[serde(deserialize_with = "lenient::int")]
    pub n: i64,
    /// with something ready to take
    #[serde(deserialize_with = "lenient::int")]
    pub ready: i64,
    /// standing empty
    #[serde(deserialize_with = "lenient::int")]
    pub empty: i64,
    /// game minutes until the next one is ready (-1: none is working)
    #[serde(deserialize_with = "lenient::int")]
    pub soonest: i64,
}

impl Works {
    /// The hall at a location, if the bridge reported it.
    pub fn hall(&self, location: &str) -> Option<&Hall> {
        self.halls.iter().find(|h| h.location == location)
    }

    /// (standing, ready, empty) machines of a kind, everywhere.
    pub fn count(&self, kind: &str) -> (i64, i64, i64) {
        self.halls.iter().flat_map(|h| h.machines.iter()).filter(|(name, _)| name == kind).fold((0, 0, 0), |a, (_, m)| (a.0 + m.n, a.1 + m.ready, a.2 + m.empty))
    }
}

impl Hall {
    /// (standing, ready, empty) machines of a kind here.
    pub fn count(&self, kind: &str) -> (i64, i64, i64) {
        self.machines.iter().filter(|(name, _)| name == kind).fold((0, 0, 0), |a, (_, m)| (a.0 + m.n, a.1 + m.ready, a.2 + m.empty))
    }

    /// Every machine standing here.
    pub fn standing(&self) -> i64 {
        self.machines.iter().map(|(_, m)| m.n).sum()
    }
}

/// Joja's membership, its projects in the old Community Center's place, and the movie theater.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Joja {
    /// the membership can be bought (the Community Center has been seen)
    #[serde(deserialize_with = "lenient::flag")]
    pub can_join: bool,
    /// a member of Joja
    #[serde(deserialize_with = "lenient::flag")]
    pub member: bool,
    /// every area done, by the Center's bundles or Joja's projects
    #[serde(deserialize_with = "lenient::flag")]
    pub route_done: bool,
    /// the abandoned warehouse's event has been seen (the theater can be bought)
    #[serde(deserialize_with = "lenient::flag")]
    pub warehouse_event: bool,
    /// the movie theater has been bought
    #[serde(deserialize_with = "lenient::flag")]
    pub theater_bought: bool,
    /// a film has been seen at the theater
    #[serde(deserialize_with = "lenient::flag")]
    pub theater_seen: bool,
    /// the five areas Joja's projects can do
    #[serde(deserialize_with = "lenient::list")]
    pub areas: Vec<JojaArea>,
}

/// One area of the old Community Center, as Joja's form offers it.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct JojaArea {
    /// done by the Center's bundles
    #[serde(deserialize_with = "lenient::flag")]
    pub cc: bool,
    /// done by Joja's project
    #[serde(deserialize_with = "lenient::flag")]
    pub joja: bool,
    /// the project's button on Joja's form
    #[serde(deserialize_with = "lenient::int")]
    pub button: i64,
    /// the project's price in gold
    #[serde(deserialize_with = "lenient::int")]
    pub price: i64,
}

/// The raccoons' requests at their stump.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Raccoons {
    /// requests filled so far
    #[serde(deserialize_with = "lenient::int")]
    pub fed: i64,
    /// days since the last was filled
    #[serde(deserialize_with = "lenient::int")]
    pub days_since_fed: i64,
    /// what the current request asks for
    #[serde(deserialize_with = "lenient::list")]
    pub wants: Vec<RaccoonWant>,
    /// the requests still to come, in order (as reckoned in this season)
    #[serde(deserialize_with = "lenient::list")]
    pub upcoming: Vec<RaccoonRequest>,
}

/// A raccoons' request still to come.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct RaccoonRequest {
    /// what it will ask for
    #[serde(deserialize_with = "lenient::list")]
    pub wants: Vec<RaccoonWant>,
}

/// One thing a raccoons' request asks for.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct RaccoonWant {
    /// the thing's id, or a flavoured good's kind (`SmokedFish`, `Jelly` ...); "" for any thing of `category`
    #[serde(deserialize_with = "lenient::text")]
    pub id: String,
    /// what a flavoured good is to be made of (a bare id; "" for a plain thing)
    #[serde(deserialize_with = "lenient::text")]
    pub of: String,
    /// how many it asks for
    #[serde(deserialize_with = "lenient::int")]
    pub stack: i64,
    /// the category asked for when no thing is named (any egg: -5)
    #[serde(deserialize_with = "lenient::int")]
    pub category: i64,
    /// given already
    #[serde(deserialize_with = "lenient::flag")]
    pub done: bool,
}

impl Default for RaccoonWant {
    fn default() -> Self {
        RaccoonWant { id: String::new(), of: String::new(), stack: 1, category: 0, done: false }
    }
}

/// The secret notes: those read, those whose reward was had (the game's `SecretNote<n>_done` mail), and the island's
/// buried treasures dug up (by their mail).
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Notes {
    /// the notes read, by number (journal scraps from 1000)
    #[serde(deserialize_with = "numbers")]
    pub seen: Vec<i64>,
    /// the notes whose reward was had
    #[serde(deserialize_with = "numbers")]
    pub done: Vec<i64>,
    /// the island's treasures dug up, by their mail flag
    #[serde(deserialize_with = "lenient::strings")]
    pub dug: Vec<String>,
}

/// The numbers of a list, as [`JsonExt::int`] reads each.
fn numbers<'de, D: Deserializer<'de>>(d: D) -> Result<Vec<i64>, D::Error> {
    Ok(Value::deserialize(d)?.list().iter().map(JsonExt::int).collect())
}

/// A thing in the Lost and Found box.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct LostThing {
    /// its qualified id
    #[serde(deserialize_with = "lenient::text")]
    pub id: String,
    /// it is a tool
    #[serde(deserialize_with = "lenient::flag")]
    pub tool: bool,
}

/// A special power (a wallet item: the key to the town, the special charm ...).
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Power {
    /// the power's id (`KeyToTheTown` ...)
    #[serde(deserialize_with = "lenient::string")]
    pub id: String,
    /// the farmer has it
    #[serde(deserialize_with = "lenient::flag")]
    pub had: bool,
}

/// A pet.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Pet {
    /// its name
    #[serde(deserialize_with = "lenient::text")]
    pub name: String,
    /// the location it was last seen in ("" when the bridge does not say)
    #[serde(deserialize_with = "lenient::text")]
    pub location: String,
    /// petted today
    #[serde(deserialize_with = "lenient::flag")]
    pub petted: bool,
    /// its friendship points
    #[serde(deserialize_with = "lenient::int")]
    pub points: i64,
    /// the friendship points that are its fullest
    #[serde(deserialize_with = "lenient::int")]
    pub max: i64,
    /// its water bowl, if there is one
    #[serde(deserialize_with = "lenient::opt")]
    pub bowl: Option<Bowl>,
}

impl Default for Pet {
    fn default() -> Self {
        Pet { name: String::new(), location: String::new(), petted: false, points: 0, max: 1000, bowl: None }
    }
}

/// A pet's water bowl.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Bowl {
    /// its top-left tile's column
    #[serde(deserialize_with = "lenient::int")]
    pub x: i64,
    /// its top-left tile's row
    #[serde(deserialize_with = "lenient::int")]
    pub y: i64,
    /// its height in tiles
    #[serde(deserialize_with = "lenient::int")]
    pub h: i64,
    /// filled today
    #[serde(deserialize_with = "lenient::flag")]
    pub watered: bool,
}

impl Default for Bowl {
    fn default() -> Self {
        Bowl { x: 0, y: 0, h: 2, watered: false }
    }
}

/// A child.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Child {
    /// the child's name
    #[serde(deserialize_with = "lenient::text")]
    pub name: String,
    /// 0 newborn, 1 baby, 2 crawling, 3 walking
    #[serde(deserialize_with = "lenient::int")]
    pub age: i64,
    /// talked to today
    #[serde(deserialize_with = "lenient::flag")]
    pub talked_today: bool,
    /// friendship points
    #[serde(deserialize_with = "lenient::int")]
    pub points: i64,
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn reads_what_lies_beyond_perfection() {
        let e: Extra = lenient::model(&json!({
            "joja": {"member": true, "areas": [{"cc": true, "button": 1, "price": 15000}]},
            "raccoons": {"fed": 1, "wants": [{"id": "Jelly", "of": "400", "done": false}, {"category": -5, "stack": 5}]},
            "notes": {"seen": [16, "20"], "done": [16]},
            "pets": [{"name": "Rex", "bowl": {"x": 53, "y": 7}}],
            "spouse": "anything not modelled is passed over"
        }));
        assert!(e.joja.member && e.joja.areas[0].cc && e.joja.areas[0].price == 15000);
        assert_eq!((e.raccoons.wants[0].stack, e.raccoons.wants[1].category, e.raccoons.wants[1].stack), (1, -5, 5));
        assert_eq!(e.notes.seen, vec![16, 20]);
        assert_eq!((e.pets[0].max, e.pets[0].bowl.as_ref().map(|b| b.h)), (1000, Some(2)), "the defaults of what is not said");
    }
}
