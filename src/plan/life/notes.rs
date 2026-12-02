//! The secret notes' rewards, once a note is read (`Progress::extra["notes"]`: `seen`, `done` = the game's
//! "SecretNote<n>_done" mail, `dug` = the island's buried treasures):
//! - 16: a treasure chest buried at the Railroad (12, 38): hoed up;
//! - 19: Solid Gold Lewis, at Town tile (57, 81) (sheet index 599): pressed;
//! - 20: the Special Charm (a power: luck), at Town tile (105, 51) (index 1935): pressed with a rabbit's foot carried,
//!   and the question answered yes (the foot is taken for it);
//! - journal scrap 1002: a treasure chest buried at IslandSecret (82, 83); 1004: one at IslandWest (18, 42).
//!
//! (17 and 18, the museum's two strange dolls, are dug by `plan::goals`; 10, Skull Cavern floor 100, is a quest.)

use crate::base::JsonExt;
use crate::tasks::town::{HoeAt, Press};
use crate::tasks::{Sequence, Task};
use crate::world::World;

/// A rabbit's foot: what the special charm is made of.
pub const RABBITS_FOOT: &str = "446";

fn seen(notes: &serde_json::Value, n: i64) -> bool {
    notes["seen"].list().iter().any(|s| s.int() == n)
}

fn done(notes: &serde_json::Value, n: i64) -> bool {
    notes["done"].list().iter().any(|s| s.int() == n)
}

/// Is a rabbit's foot to be kept for the special charm? (Note 20 read, the charm not yet had.)
pub fn foot_wanted(extra: &serde_json::Value) -> bool {
    let notes = &extra["notes"];
    seen(notes, 20) && !done(notes, 20)
}

pub fn errands(all: &World, extra: &serde_json::Value) -> Vec<Box<dyn Task>> {
    let mut out: Vec<Box<dyn Task>> = Vec::new();
    let notes = &extra["notes"];
    if notes.is_null() {
        return out;
    }
    if seen(notes, 16) && !done(notes, 16) {
        out.push(Box::new(HoeAt::new("dig up the treasure a secret note tells of", "Railroad", (12, 38))));
    }
    if seen(notes, 19) && !done(notes, 19) {
        out.push(Box::new(Press::new("find what a secret note hides in town", "Town", (57, 81), "Yes")));
    }
    if seen(notes, 20) && !done(notes, 20) && all.count(RABBITS_FOOT) > 0 {
        let press = Press::new("take a rabbit's foot to the spot of a secret note", "Town", (105, 51), "Yes");
        out.push(Box::new(Sequence {
            label: press.name(),
            tasks: vec![Box::new(crate::tasks::upkeep::Fetch::new(vec![(RABBITS_FOOT.to_string(), 1)])), Box::new(press)],
        }));
    }
    out
}

/// The island's buried treasures a journal scrap points at, for the island day's jobs: (scrap, place, tile, mail).
pub const ISLAND_TREASURE: [(i64, &str, (i64, i64), &str); 2] = [(1002, "IslandSecret", (82, 83), "Island_Secret_BuriedTreasure"), (1004, "IslandWest", (18, 42), "Island_W_BuriedTreasure")];

/// The island's treasures to dig today: (place, tile).
pub fn island_digs(extra: &serde_json::Value) -> Vec<(String, (i64, i64))> {
    let notes = &extra["notes"];
    ISLAND_TREASURE
        .iter()
        .filter(|(scrap, _, _, mail)| seen(notes, *scrap) && !notes["dug"].list().iter().any(|d| d.s() == *mail))
        .map(|(_, place, at, _)| (place.to_string(), *at))
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn a_read_note_sends_the_farmer_to_its_spot_once() {
        let extra = json!({"notes": {"seen": [16, 19, 20, 1004], "done": [19], "dug": []}});
        let world = World::default();
        let names: Vec<String> = errands(&world, &extra).iter().map(|t| t.name()).collect();
        // (16 to dig; 19 done already; 20 waits for a rabbit's foot)
        assert_eq!(names, vec!["dig up the treasure a secret note tells of"]);
        assert!(foot_wanted(&extra));
        assert_eq!(island_digs(&extra), vec![("IslandWest".to_string(), (18, 42))]);
    }
}
