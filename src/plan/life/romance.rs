//! Courting: every bachelor and bachelorette is dated (a bouquet at eight hearts, then on to ten), and only then is
//! the pendant given to the one to marry, who is always of the farmer's other sex: a bachelorette for a man, a
//! bachelor for a woman. A spouse is courted on to fourteen hearts (`SPOUSE_POINTS`).

use crate::data::perfection::Progress;

/// Who can be courted, the first preferred when hearts are level (the first two love the gems the Mines give).
pub const SWEETHEARTS: [&str; 12] = ["Emily", "Abigail", "Leah", "Penny", "Maru", "Haley", "Sam", "Sebastian", "Harvey", "Alex", "Elliott", "Shane"];
/// The men among them (the rest are women).
pub const BACHELORS: [&str; 6] = ["Sam", "Sebastian", "Harvey", "Alex", "Elliott", "Shane"];
/// The Mermaid's Pendant: handed to one dated at ten hearts, it is a proposal.
pub const PENDANT: &str = "460";

/// May the farmer marry `name`? Only a bachelor or bachelorette of the farmer's other sex, and no one while the
/// farmer's own sex is not known.
pub fn may_marry(progress: &Progress, name: &str) -> bool {
    SWEETHEARTS.contains(&name) && progress.male.is_some_and(|male| male != BACHELORS.contains(&name))
}

/// The one courted: whoever is engaged or married, else of those of the farmer's other sex dated the one with most
/// hearts, else the one of the other sex nearest their eight hearts. Their visit and their gift come first every day:
/// the wedding, the stardrop a spouse gives and a year of the calendar hang on one villager's hearts.
pub fn sweetheart(progress: &Progress) -> Option<String> {
    if let Some(f) = progress.friends.iter().find(|f| matches!(f.status.as_str(), "engaged" | "married")) {
        return Some(f.name.clone());
    }
    let suitors = || SWEETHEARTS.iter().rev().filter(|n| may_marry(progress, n)).filter_map(|n| progress.friend(n));
    // (max_by_key keeps the last of equals: the list is walked backwards so that the first named wins a tie)
    if let Some(f) = suitors().filter(|f| f.status == "dating").max_by_key(|f| f.points) {
        return Some(f.name.clone());
    }
    suitors().filter(|f| f.met && !progress.unreachable.contains(&f.name)).max_by_key(|f| f.points).map(|f| f.name.clone())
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
        Progress::parse(&json!({ "male": true, "friends": friends }))
    }

    #[test]
    fn the_one_nearest_eight_hearts_is_courted() {
        let p = progress(
            json!([{"name": "Emily", "points": 1387, "max": 2000, "met": true, "perfection": true, "status": "friendly"}, {"name": "Leah", "points": 868, "max": 2000, "met": true, "perfection": true, "status": "friendly"},
            {"name": "Clint", "points": 2500, "max": 2500, "met": true, "perfection": true, "status": "friendly"}]),
        );
        assert_eq!(sweetheart(&p).as_deref(), Some("Emily"));
        let dating =
            progress(json!([{"name": "Emily", "points": 1387, "max": 2000, "met": true, "status": "friendly"}, {"name": "Leah", "points": 868, "max": 2500, "met": true, "status": "dating"}]));
        assert_eq!(sweetheart(&dating).as_deref(), Some("Leah"));
        // of several of the other sex dated, the one with most hearts is the one to marry
        let several = progress(json!([{"name": "Emily", "points": 2300, "met": true, "status": "dating"}, {"name": "Leah", "points": 2450, "met": true, "status": "dating"}]));
        assert_eq!(sweetheart(&several).as_deref(), Some("Leah"));
        assert!(!all_dated(&several));
    }

    #[test]
    fn the_one_to_marry_is_of_the_farmers_other_sex() {
        let friends = json!([{"name": "Emily", "points": 2300, "met": true, "status": "dating"}, {"name": "Sam", "points": 2490, "met": true, "status": "dating"}, {"name": "Shane", "points": 2000, "met": true, "status": "friendly"}]);
        let man = Progress::parse(&json!({"male": true, "friends": friends}));
        let woman = Progress::parse(&json!({"male": false, "friends": friends}));
        assert_eq!(sweetheart(&man).as_deref(), Some("Emily"), "Sam has more hearts, but a man marries a woman");
        assert_eq!(sweetheart(&woman).as_deref(), Some("Sam"));
        assert!(may_marry(&man, "Emily") && !may_marry(&man, "Sam") && !may_marry(&man, "Shane"));
        assert!(!may_marry(&woman, "Emily") && may_marry(&woman, "Sam") && may_marry(&woman, "Shane"));
        assert!(!may_marry(&man, "Clint") && !may_marry(&woman, "Clint"), "only a bachelor or bachelorette");
        // only men met: a man courts no one to marry (they are still dated, by the bouquet, for their hearts)
        let only_men = progress(json!([{"name": "Sam", "points": 2490, "met": true, "status": "dating"}, {"name": "Alex", "points": 1500, "met": true, "status": "friendly"}]));
        assert_eq!(sweetheart(&only_men), None);
        // the farmer's sex not known: no one
        let unknown = Progress::parse(&json!({"friends": friends}));
        assert_eq!(sweetheart(&unknown), None);
        assert!(!may_marry(&unknown, "Emily") && !may_marry(&unknown, "Sam"));
    }
}
