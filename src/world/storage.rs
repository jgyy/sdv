//! The farm's chests, taken together: what they hold and where each thing is, for fetching and putting away.

use serde::{Deserialize, Serialize};
use serde_json::Value;

use super::{Item, Pos, World};
use crate::base::lenient;

/// The farm's storage: every chest standing there, their contents taken together.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Storage {
    /// the first chest
    pub at: Pos,
    /// everything in the chests
    pub items: Vec<Item>,
    /// the chest each of `items` is in
    pub homes: Vec<Pos>,
    /// every chest
    pub chests: Vec<Pos>,
}

/// Every chest, as `/chests` sends them.
#[derive(Default, Deserialize)]
#[serde(default)]
struct Chests {
    /// the chests, wherever they stand
    #[serde(deserialize_with = "lenient::list")]
    chests: Vec<Chest>,
}

/// One chest, as `/chests` sends it.
#[derive(Default, Deserialize)]
#[serde(default)]
struct Chest {
    /// the location it stands in
    #[serde(deserialize_with = "lenient::string")]
    location: String,
    /// its tile's column
    #[serde(deserialize_with = "lenient::int")]
    x: i64,
    /// its tile's row
    #[serde(deserialize_with = "lenient::int")]
    y: i64,
    /// what is in it
    #[serde(deserialize_with = "super::item::items")]
    items: Vec<Item>,
}

impl Storage {
    /// The chests standing on the farm, as `/chests` sends them (`None`: there is none).
    pub fn parse(v: &Value) -> Option<Storage> {
        let mut out = Storage::default();
        for chest in lenient::model::<Chests>(v).chests.into_iter().filter(|c| c.location == "Farm") {
            let at = (chest.x, chest.y);
            for item in chest.items {
                out.items.push(item);
                out.homes.push(at);
            }
            out.chests.push(at);
        }
        out.at = *out.chests.first()?;
        Some(out)
    }

    /// Slots taken in the chest at `at`.
    pub fn used(&self, at: Pos) -> usize {
        self.homes.iter().filter(|h| **h == at).count()
    }

    /// The chest with the most room.
    pub fn roomiest(&self) -> Pos {
        self.chests.iter().copied().min_by_key(|c| self.used(*c)).unwrap_or(self.at)
    }

    /// Where each of these backpack slots is best put away: with its own kind (so they stack), else in the chest with
    /// the most room. One entry a chest: (chest, slots).
    pub fn put_away(&self, world: &World, slots: &[i64]) -> Vec<(Pos, Vec<i64>)> {
        let mut out: Vec<(Pos, Vec<i64>)> = Vec::new();
        for &slot in slots {
            let Some(item) = world.items().find(|i| i.slot == slot) else { continue };
            let stacks = self.items.iter().zip(&self.homes).find(|(i, _)| i.id == item.id && i.quality == item.quality).map(|(_, h)| *h);
            let at = stacks.unwrap_or_else(|| self.roomiest());
            match out.iter_mut().find(|(c, _)| *c == at) {
                Some((_, v)) => v.push(slot),
                None => out.push((at, vec![slot])),
            }
        }
        out
    }

    /// The chest holding an item.
    pub fn home_of(&self, id: &str) -> Pos {
        self.items.iter().position(|i| i.id == id).and_then(|i| self.homes.get(i).copied()).unwrap_or(self.at)
    }
}
