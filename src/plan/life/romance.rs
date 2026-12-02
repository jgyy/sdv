//! Courting: every bachelor and bachelorette is dated (a bouquet at eight hearts, then on to ten), and only then is
//! the pendant given to the one to marry. A spouse is courted on to fourteen hearts (`SPOUSE_POINTS`).

use crate::data::perfection::Progress;

/// Who can be courted, the first preferred when hearts are level (the first two love the gems the Mines give).
pub const SWEETHEARTS: [&str; 12] = ["Emily", "Abigail", "Leah", "Penny", "Maru", "Haley", "Sam", "Sebastian", "Harvey", "Alex", "Elliott", "Shane"];

/// The one courted: whoever is engaged or married, else of those dated the one with most hearts, else the bachelor
/// or bachelorette nearest their eight hearts. Their visit and their gift come first every day: the wedding, the
/// stardrop a spouse gives and a year of the calendar hang on one villager's hearts.
pub fn sweetheart(progress: &Progress) -> Option<String> {
    if let Some(f) = progress.friends.iter().find(|f| matches!(f.status.as_str(), "engaged" | "married")) {
        return Some(f.name.clone());
    }
    // (max_by_key keeps the last of equals: the list is walked backwards so that the first named wins a tie)
    if let Some(f) = SWEETHEARTS.iter().rev().filter_map(|n| progress.friend(n)).filter(|f| f.status == "dating").max_by_key(|f| f.points) {
        return Some(f.name.clone());
    }
    let known = |n: &str| progress.friend(n).filter(|f| f.met && !progress.unreachable.contains(&f.name));
    SWEETHEARTS.iter().rev().filter_map(|n| known(n)).max_by_key(|f| f.points).map(|f| f.name.clone())
}

/// Is every bachelor and bachelorette dated? (Each is given a bouquet at eight hearts, and only then is the pendant
/// given: a married farmer's bouquet goes nowhere, and every one of them has ten hearts to fill.)
pub fn all_dated(progress: &Progress) -> bool {
    SWEETHEARTS.iter().all(|n| progress.friend(n).is_some_and(|f| matches!(f.status.as_str(), "dating" | "engaged" | "married")))
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn progress(friends: serde_json::Value) -> Progress {
        Progress::parse(&json!({ "friends": friends }))
    }

    #[test]
    fn the_one_nearest_eight_hearts_is_courted() {
        let p = progress(json!([{"name": "Emily", "points": 1387, "max": 2000, "met": true, "perfection": true, "status": "friendly"}, {"name": "Leah", "points": 868, "max": 2000, "met": true, "perfection": true, "status": "friendly"},
            {"name": "Clint", "points": 2500, "max": 2500, "met": true, "perfection": true, "status": "friendly"}]));
        assert_eq!(sweetheart(&p).as_deref(), Some("Emily"));
        let dating = progress(json!([{"name": "Emily", "points": 1387, "max": 2000, "met": true, "status": "friendly"}, {"name": "Leah", "points": 868, "max": 2500, "met": true, "status": "dating"}]));
        assert_eq!(sweetheart(&dating).as_deref(), Some("Leah"));
        // of several dated, the one with most hearts is the one to marry
        let several = progress(json!([{"name": "Emily", "points": 2300, "met": true, "status": "dating"}, {"name": "Sam", "points": 2450, "met": true, "status": "dating"}]));
        assert_eq!(sweetheart(&several).as_deref(), Some("Sam"));
        assert!(!all_dated(&several));
    }
}
