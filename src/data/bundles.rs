//! The Community Center's bundles, as this save rolled them (remixed bundles differ from save to save), and what each
//! still needs given which slots are filled.
//!
//! The game's format: `"Pantry/0": "Spring Crops/O 465 20/24 1 0 188 1 0 190 1 0 192 1 0/0//Spring Crops"`, that is
//! name / reward / (id count quality)* / colour / slots required (blank: all) / display name. An id of -1 is gold.

use std::collections::HashMap;

use serde::{Deserialize, Serialize};
use serde_json::Value;

use crate::base::lenient;
use crate::world::item::bare;

/// One slot of a bundle: the item it takes, how many and of what quality.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct BundleItem {
    /// bare id; "-1" for gold
    pub id: String,
    /// how many (the gold, for a gold slot)
    pub count: i64,
    /// minimum quality: 0 normal, 1 silver, 2 gold, 4 iridium
    pub quality: i64,
}

impl BundleItem {
    /// Is it a slot of gold (the Vault's)?
    pub fn is_gold(&self) -> bool {
        self.id == "-1"
    }
}

/// A bundle of the Community Center.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Bundle {
    /// the game's number for it
    pub index: i64,
    /// Pantry, Crafts Room, Fish Tank, Boiler Room, Bulletin Board, Vault, Abandoned Joja Mart
    pub area: String,
    /// its name
    pub name: String,
    /// its slots
    pub items: Vec<BundleItem>,
    /// slots that must be filled to complete it
    pub required: i64,
}

/// The save's bundles, by index.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct BundleSet(pub Vec<Bundle>);

impl BundleSet {
    /// The bundles as the bridge sends them: the game's own text for each, by `area/index`.
    pub fn parse(v: &Value) -> BundleSet {
        let mut out: Vec<Bundle> = lenient::string_entries(v)
            .unwrap_or_default()
            .into_iter()
            .filter_map(|(key, text)| {
                let (area, index) = key.split_once('/')?;
                let fields: Vec<&str> = text.split('/').collect();
                let words: Vec<&str> = fields.get(2).unwrap_or(&"").split_whitespace().collect();
                let items: Vec<BundleItem> =
                    words.chunks(3).filter(|c| c.len() == 3).map(|c| BundleItem { id: bare(c[0]).to_string(), count: c[1].parse().unwrap_or(1), quality: c[2].parse().unwrap_or(0) }).collect();
                let required = fields.get(4).and_then(|r| r.trim().parse::<i64>().ok()).filter(|r| *r > 0).unwrap_or(items.len() as i64);
                Some(Bundle { index: index.parse().ok()?, area: area.to_string(), name: fields.first().unwrap_or(&"").to_string(), items, required })
            })
            .collect();
        out.sort_by_key(|b| b.index);
        BundleSet(out)
    }

    /// A bundle by its index.
    pub fn get(&self, index: i64) -> Option<&Bundle> {
        self.0.iter().find(|b| b.index == index)
    }
}

/// A bundle with which of its slots are filled.
#[derive(Clone, Debug, PartialEq)]
pub struct BundleState<'a> {
    /// the bundle
    pub bundle: &'a Bundle,
    /// which of its slots are filled
    pub done: Vec<bool>,
}

impl BundleState<'_> {
    /// How many of its slots are filled.
    pub fn filled(&self) -> i64 {
        self.done.iter().filter(|d| **d).count() as i64
    }

    /// Are enough of its slots filled to complete it?
    pub fn complete(&self) -> bool {
        self.filled() >= self.bundle.required
    }

    /// Items that would still count towards it (any of them, until `required` are in).
    pub fn wanted(&self) -> Vec<&BundleItem> {
        if self.complete() {
            return Vec::new();
        }
        self.bundle.items.iter().enumerate().filter(|(i, _)| !self.done.get(*i).copied().unwrap_or(false)).map(|(_, it)| it).collect()
    }
}

/// The areas whose bundles are never filled. The Bulletin Board has no Joja project, so with it left undone the
/// Community Center is never "complete", Morris goes on offering membership, and the other five areas (each done by
/// its bundles or bought on Joja's form) plus the membership earn the platform's "Joja Co. Member Of The Year"
/// (event 502261). Restored in full, the Center shuts JojaMart and that achievement out of the save for good
/// ("Local Legend", the other one, was already earned on this account).
pub const HELD_AREAS: [&str; 1] = ["Bulletin Board"];

/// Joja's route alone: when the account already has both routes' achievements ("Local Legend" and "Joja Co. Member
/// Of The Year"), nothing is gained by bundles, and gold buys every unlock sooner. Joja's greenhouse (35,000) also
/// marks the Pantry done ("ccPantry"), after which the raccoons' tree may fall any night (10%): "Good Neighbors" can
/// then begin in the first year instead of after the Pantry's animal and artisan bundles. Every area is held.
pub fn joja_route() -> bool {
    static ROUTE: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
    *ROUTE.get_or_init(|| {
        use crate::host::achievements::on_account;
        on_account("Local Legend") && on_account("Joja Co. Member Of The Year")
    })
}

/// Is the area's bundles left unfilled (nothing gathered or kept for them)?
pub fn held(area: &str) -> bool {
    joja_route() || HELD_AREAS.contains(&area)
}

/// Every incomplete bundle and what it still wants, from the filled slots `/progress` reports (bundle index -> slots).
/// (Bundles of held areas ([`held`]) are left out: nothing is gathered or kept for them.)
pub fn states<'a>(set: &'a BundleSet, filled: &HashMap<i64, Vec<bool>>) -> Vec<BundleState<'a>> {
    set.0.iter().filter(|b| !held(&b.area)).map(|b| BundleState { bundle: b, done: filled.get(&b.index).cloned().unwrap_or_else(|| vec![false; b.items.len()]) }).collect()
}

/// Every item some incomplete bundle wants: bare id -> (count, minimum quality, bundle index), the largest need first.
pub fn wanted_items(states: &[BundleState]) -> HashMap<String, (i64, i64, i64)> {
    let mut out: HashMap<String, (i64, i64, i64)> = HashMap::new();
    for s in states {
        for it in s.wanted() {
            if it.is_gold() {
                continue;
            }
            let e = out.entry(it.id.clone()).or_insert((0, it.quality, s.bundle.index));
            e.0 += it.count;
            e.1 = e.1.max(it.quality);
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn set() -> BundleSet {
        BundleSet::parse(&json!({
            "Pantry/0": "Spring Crops/O 465 20/24 1 0 188 1 0 190 1 0 192 1 0/0//Spring Crops",
            "Crafts Room/13": "Spring Foraging/O 495 30/16 1 0 18 1 0 20 1 0 22 1 0/0/3/Spring Foraging",
            "Vault/23": "2,500g/O 220 3/-1 2500 2500/4/1"
        }))
    }

    #[test]
    fn reads_bundles() {
        let s = set();
        assert_eq!(s.0.len(), 3);
        let spring = s.get(0).unwrap();
        assert_eq!(spring.area, "Pantry");
        assert_eq!(spring.items.len(), 4);
        assert_eq!(spring.required, 4);
        assert_eq!(s.get(13).unwrap().required, 3);
        assert!(s.get(23).unwrap().items[0].is_gold());
    }

    #[test]
    fn what_is_still_wanted() {
        let s = set();
        let filled = HashMap::from([(13, vec![true, true, false, false]), (0, vec![true; 4])]);
        let st = states(&s, &filled);
        assert!(st.iter().find(|b| b.bundle.index == 0).unwrap().complete());
        let forage = st.iter().find(|b| b.bundle.index == 13).unwrap();
        assert_eq!(forage.wanted().iter().map(|i| i.id.as_str()).collect::<Vec<_>>(), vec!["20", "22"]);
        let want = wanted_items(&st);
        assert_eq!(want.get("20"), Some(&(1, 0, 13)));
        assert!(!want.contains_key("24"), "a complete bundle wants nothing");
        assert!(!want.contains_key("-1"), "gold is not an item");
    }
}
