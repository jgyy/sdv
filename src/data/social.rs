//! Villagers (Data/Characters) and what they think of gifts (Data/NPCGiftTastes).
//!
//! A taste entry lists item ids, categories (negative numbers) and context tags. The game's order of precedence, most
//! specific first: the villager's own taste for the item, everyone's taste for the item, the villager's own taste for
//! the item's category or tags, everyone's taste for the category or tags; neutral otherwise.

use std::collections::HashMap;

use serde_json::Value;

use crate::base::JsonExt;
use crate::data::Objects;
use crate::world::item::bare;
use crate::world::Season;

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum Taste {
    Hate,
    Dislike,
    Neutral,
    Like,
    Love,
}

impl Taste {
    /// Friendship points a gift gives (before the birthday's x8).
    pub fn points(self) -> i64 {
        match self {
            Taste::Love => 80,
            Taste::Like => 45,
            Taste::Neutral => 20,
            Taste::Dislike => -20,
            Taste::Hate => -40,
        }
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct Villager {
    pub name: String,
    pub birthday: Option<(Season, i64)>,
    /// can be dated and married
    pub romance: bool,
    /// counts towards Perfection's "Great Friends"
    pub perfection: bool,
}

/// The entries of one taste: item ids, categories and tags.
#[derive(Clone, Debug, Default, PartialEq)]
struct TasteList {
    ids: Vec<String>,
    categories: Vec<i64>,
    tags: Vec<String>,
}

impl TasteList {
    fn parse(text: &str) -> TasteList {
        let mut out = TasteList::default();
        for word in text.split_whitespace() {
            match word.parse::<i64>() {
                Ok(n) if n < 0 => out.categories.push(n),
                Ok(_) => out.ids.push(word.to_string()),
                Err(_) => {
                    if word.starts_with('(') {
                        out.ids.push(bare(word).to_string());
                    } else {
                        out.tags.push(word.to_string());
                    }
                }
            }
        }
        out
    }
}

/// One person's (or everyone's) tastes, love to hate.
#[derive(Clone, Debug, Default, PartialEq)]
struct Tastes(Vec<(Taste, TasteList)>);

impl Tastes {
    fn by_id(&self, id: &str) -> Option<Taste> {
        self.0.iter().find(|(_, l)| l.ids.iter().any(|i| i == id)).map(|(t, _)| *t)
    }

    fn by_kind(&self, category: i64, tags: &[String]) -> Option<Taste> {
        self.0
            .iter()
            .find(|(_, l)| (category != 0 && l.categories.contains(&category)) || l.tags.iter().any(|t| tags.contains(t)))
            .map(|(t, _)| *t)
    }
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Social {
    pub villagers: Vec<Villager>,
    personal: HashMap<String, Tastes>,
    universal: Tastes,
}

impl Social {
    /// `villagers`: name -> {birth_season, birth_day, romance, perfection}; `tastes`: Data/NPCGiftTastes as it is.
    pub fn parse(villagers: &Value, tastes: &Value) -> Social {
        let villagers = villagers
            .entries()
            .map(|(name, v)| Villager {
                name: name.clone(),
                birthday: Season::parse(v["birth_season"].s()).map(|s| (s, v["birth_day"].int())).filter(|(_, d)| *d > 0),
                romance: v["romance"].flag(),
                perfection: v["perfection"].flag(),
            })
            .collect();
        let mut universal = Tastes::default();
        for (key, taste) in [("Universal_Love", Taste::Love), ("Universal_Like", Taste::Like), ("Universal_Neutral", Taste::Neutral), ("Universal_Dislike", Taste::Dislike), ("Universal_Hate", Taste::Hate)] {
            universal.0.push((taste, TasteList::parse(tastes[key].s())));
        }
        let mut personal = HashMap::new();
        for (name, text) in tastes.entries() {
            if name.starts_with("Universal_") {
                continue;
            }
            // love text/love ids/like text/like ids/dislike text/dislike ids/hate text/hate ids/neutral text/neutral ids
            let f: Vec<&str> = text.s().split('/').collect();
            let field = |i: usize| TasteList::parse(f.get(i).copied().unwrap_or(""));
            personal.insert(name.clone(), Tastes(vec![(Taste::Love, field(1)), (Taste::Like, field(3)), (Taste::Neutral, field(9)), (Taste::Dislike, field(5)), (Taste::Hate, field(7))]));
        }
        Social { villagers, personal, universal }
    }

    pub fn villager(&self, name: &str) -> Option<&Villager> {
        self.villagers.iter().find(|v| v.name == name)
    }

    /// What `npc` thinks of the item.
    pub fn taste(&self, npc: &str, item_id: &str, objects: &Objects) -> Taste {
        let id = bare(item_id);
        let (category, tags) = match objects.get(id) {
            Some(o) => (o.category, o.tags.clone()),
            None => (0, Vec::new()),
        };
        let mine = self.personal.get(npc);
        mine.and_then(|t| t.by_id(id))
            .or_else(|| self.universal.by_id(id))
            .or_else(|| mine.and_then(|t| t.by_kind(category, &tags)))
            .or_else(|| self.universal.by_kind(category, &tags))
            .unwrap_or(Taste::Neutral)
    }

    /// Villagers whose birthday is today.
    pub fn birthdays(&self, season: Season, day: i64) -> Vec<&Villager> {
        self.villagers.iter().filter(|v| v.birthday == Some((season, day))).collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn social() -> Social {
        Social::parse(
            &json!({"Abigail": {"birth_season": "fall", "birth_day": 13, "romance": true, "perfection": true},
                    "Krobus": {"birth_season": "winter", "birth_day": 1, "perfection": true}}),
            &json!({
                "Universal_Love": "74 446 797 373 279 127 110",
                "Universal_Like": "-2 -7 -26 -75 -80 72 395 60 82 84 86 88 90",
                "Universal_Neutral": "194 262 -4 -12 -27",
                "Universal_Dislike": "-5 -6 -14 -15 -16 -28 330",
                "Universal_Hate": "-20 -21 -22 -23 -24 78 92 93 94 535 536 537",
                "Abigail": "Love text/66 128 220 226 276 611/Like text/-5 -75 -79 80/Dislike text/-81 20/Hate text/-4 16 330/Neutral text/"
            }),
        )
    }

    fn objects() -> Objects {
        Objects::parse(&json!({
            "66": {"name": "Amethyst", "category": -2}, "60": {"name": "Emerald", "category": -2},
            "176": {"name": "Egg", "category": -5}, "24": {"name": "Parsnip", "category": -75},
            "130": {"name": "Tuna", "category": -4}, "74": {"name": "Prismatic Shard", "category": -2},
            "330": {"name": "Clay", "category": -16}, "168": {"name": "Trash", "category": -20}
        }))
    }

    #[test]
    fn tastes_in_order_of_precedence() {
        let (s, o) = (social(), objects());
        assert_eq!(s.taste("Abigail", "(O)66", &o), Taste::Love, "her own love beats the universal like of gems");
        assert_eq!(s.taste("Abigail", "60", &o), Taste::Like, "universal like by item");
        assert_eq!(s.taste("Abigail", "74", &o), Taste::Love, "universal love");
        assert_eq!(s.taste("Abigail", "176", &o), Taste::Like, "her like of eggs beats the universal dislike");
        assert_eq!(s.taste("Abigail", "130", &o), Taste::Hate, "her hate of fish beats the universal neutral");
        assert_eq!(s.taste("Abigail", "330", &o), Taste::Hate);
        assert_eq!(s.taste("Krobus", "168", &o), Taste::Hate);
        assert_eq!(s.taste("Krobus", "24", &o), Taste::Like);
        assert_eq!(s.taste("Nobody", "999", &o), Taste::Neutral);
    }

    #[test]
    fn birthdays() {
        let s = social();
        assert_eq!(s.birthdays(Season::Fall, 13)[0].name, "Abigail");
        assert!(s.villager("Abigail").unwrap().romance);
        assert!(s.birthdays(Season::Fall, 14).is_empty());
    }
}
