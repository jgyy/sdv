//! The Perfection tracker: `/progress` read into types, scored by the game's own formula (`Utility.percentGameComplete`).
//!
//! | Part | Weight | Complete when |
//! |---|---|---|
//! | Produce & forage shipped | 15 | every item of the shipping collection shipped once |
//! | Obelisks on the farm | 4 | Earth, Water, Desert and Island obelisks built (1 each) |
//! | Golden Clock | 10 | built (10,000,000g) |
//! | Monster Slayer Hero | 10 | every eradication goal met |
//! | Great Friends | 11 | every villager at their maximum hearts |
//! | Farmer level | 5 | level 25 (every skill at 10) |
//! | Stardrops | 10 | all seven found |
//! | Cooking | 10 | every recipe cooked once |
//! | Crafting | 10 | every recipe crafted once |
//! | Fish | 10 | every fish caught |
//! | Golden Walnuts | 5 | all 130 found |

use std::collections::HashMap;

use serde_json::Value;

use crate::base::JsonExt;

/// The seven stardrops and the mail flag that says each was found.
pub const STARDROPS: [(&str, &str); 7] = [
    ("CF_Fair", "Stardew Valley Fair (2,000 star tokens)"),
    ("CF_Mines", "the chest on floor 100 of the Mines"),
    ("CF_Spouse", "a spouse at 12.5 hearts"),
    ("CF_Sewer", "Krobus's shop (20,000g)"),
    ("museumComplete", "the museum's reward for every donation"),
    ("CF_Fish", "Willy's letter for catching every fish"),
    ("CF_Statue", "the Old Master Cannoli (a Sweet Gem Berry)"),
];

pub const WALNUTS: i64 = 130;

/// Items done and still missing in one collection.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Collection {
    pub done: Vec<String>,
    pub missing: Vec<String>,
}

impl Collection {
    fn parse(v: &Value) -> Collection {
        Collection { done: v["done"].strings(), missing: v["missing"].strings() }
    }

    pub fn total(&self) -> i64 {
        (self.done.len() + self.missing.len()) as i64
    }

    pub fn fraction(&self) -> f64 {
        let total = self.total();
        if total == 0 {
            0.0
        } else {
            self.done.len() as f64 / total as f64
        }
    }

    /// Collections are of objects: a big craftable or a ring with the same number is another thing.
    pub fn is_missing(&self, id: &str) -> bool {
        if id.starts_with('(') && !id.starts_with("(O)") {
            return false;
        }
        let b = crate::world::item::bare(id);
        self.missing.iter().any(|m| m == id || crate::world::item::bare(m) == b)
    }
}

/// How the player stands with a villager.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Friend {
    pub name: String,
    pub points: i64,
    /// the points that count as maxed for Perfection (2000 for an undated bachelor, 2500 for most, more for a spouse)
    pub max: i64,
    pub gifts_week: i64,
    pub gifted_today: bool,
    pub talked_today: bool,
    /// friendly, dating, engaged, married
    pub status: String,
    pub perfection: bool,
    pub met: bool,
}

/// The points the one dated is courted to (ten hearts), and a spouse (thirteen).
pub const DATING_POINTS: i64 = 2500;
pub const SPOUSE_POINTS: i64 = 3500;

impl Friend {
    pub fn hearts(&self) -> i64 {
        self.points / 250
    }

    pub fn maxed(&self) -> bool {
        self.points >= self.max
    }

    /// Dated or married, and short of the hearts that stage is courted to: ten hearts when dating (every bachelor and
    /// bachelorette is dated, each to all ten), fourteen as a spouse (the stardrop at thirteen, and every heart
    /// filled). Eight hearts are all Perfection counts for a bachelor, so the one dated dropped out of every round
    /// the day the bouquet was given.
    pub fn courted(&self) -> bool {
        match self.status.as_str() {
            "dating" => self.points < DATING_POINTS,
            "married" => self.points < SPOUSE_POINTS,
            _ => false,
        }
    }

    /// Can still be given a gift this week (two a week, one a day; a birthday gift is always welcome).
    pub fn giftable(&self, birthday: bool) -> bool {
        !self.gifted_today && (self.gifts_week < 2 || birthday)
    }
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct MonsterProgress {
    pub key: String,
    pub killed: i64,
    pub count: i64,
}

impl MonsterProgress {
    pub fn left(&self) -> i64 {
        (self.count - self.killed).max(0)
    }
}

/// The Community Center (or Joja's) progress.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Center {
    /// bundle index -> filled slots
    pub bundles: HashMap<i64, Vec<bool>>,
    pub areas: Vec<bool>,
    /// which areas show a note now (empty when the bridge does not say)
    pub notes: Vec<bool>,
    /// the door is open (after the first visit's cutscene)
    pub unlocked: bool,
    /// the Wizard has taught the player to read the Junimos' notes
    pub can_read: bool,
    pub joja: bool,
    pub complete: bool,
}

/// What `/progress` reports.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Progress {
    /// the game's own Perfection number, 0..1
    pub game_percent: f64,
    pub shipped: Collection,
    pub fish: Collection,
    pub cooking: Collection,
    pub crafting: Collection,
    pub known_cooking: Vec<String>,
    pub known_crafting: Vec<String>,
    pub friends: Vec<Friend>,
    pub farmer_level: i64,
    pub stardrops: HashMap<String, bool>,
    pub walnuts: i64,
    pub obelisks: i64,
    pub gold_clock: bool,
    /// every building standing on the farm, by its type
    pub built: Vec<String>,
    /// Ginger Island: its walnuts and its parrots
    pub island: Island,
    /// the masteries: (levels earned, levels spent at the cave's pedestals), and which skills have theirs (farming,
    /// fishing, foraging, mining, combat)
    pub mastery: (i64, i64),
    pub mastered: Vec<bool>,
    /// the candles lit at grandpa's shrine (0: not judged yet), and whether his statue exists anywhere
    pub grandpa: i64,
    pub statue: bool,
    /// the points grandpa would count today (his candles: 4 from 12 points, 3 from 8, 2 from 4)
    pub grandpa_points: i64,
    pub monsters: Vec<MonsterProgress>,
    pub monsters_done: bool,
    pub center: Center,
    pub museum: Collection,
    pub money: i64,
    pub earned: i64,
    pub flags: Vec<String>,
    /// the farm's animal buildings
    pub housing: Vec<Housing>,
    /// the kind of every animal on the farm
    pub animals: Vec<String>,
    /// villagers the farmer could not get to lately (shut in a room): not visited for a few days
    pub unreachable: Vec<String>,
    /// the journal
    pub quests: crate::data::quests::QuestLog,
    /// the stable: days of building left (0: standing), if there is one
    pub stable: Option<i64>,
    /// hay in the farm's silos, and how much they hold
    pub silo_hay: i64,
    /// the Junimo huts: (x, y of the top-left tile, things in the hut)
    pub junimo_huts: Vec<(i64, i64, i64)>,
    pub hay_room: i64,
    /// every achievement, earned or not (the game's own, and the ones only the platform shows)
    pub achievements: Vec<Achievement>,
    /// Mr. Qi's gems in hand
    pub qi_gems: i64,
    /// the farmhouse's size (0 as built, 1 with a kitchen, 2 with a nursery, 3 with a cellar), and the children in it
    pub house: i64,
    pub children: i64,
    /// the farmer is a man (None: the bridge did not say), which decides who may be married
    pub male: Option<bool>,
    /// how many of each crop "Polyculture" counts have been shipped (fifteen of each earns it)
    pub crops_shipped: HashMap<String, i64>,
    /// beyond Perfection, as the bridge reports it (pets, children, spouse, raccoons, Joja, powers, secret notes, what
    /// is worn): read by `plan::life`
    pub extra: Value,
}

/// Ginger Island as a day's planning sees it.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Island {
    /// golden walnuts found in all (of 130), and those in hand to pay the parrots with
    pub found: i64,
    pub walnuts: i64,
    /// the golden parrot is paid: every walnut still missing comes in overnight
    pub golden_parrot: bool,
    pub visited: bool,
    pub perches: Vec<Perch>,
}

/// A parrot's perch: what it builds, where, for how many walnuts, and how it stands.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Perch {
    pub name: String,
    pub place: String,
    pub at: (i64, i64),
    pub nuts: i64,
    /// not built and not being built
    pub idle: bool,
    /// what it waits on is done
    pub available: bool,
}

impl Island {
    pub fn parse(v: &Value) -> Island {
        Island {
            found: v["found"].int(),
            walnuts: v["walnuts"].int(),
            golden_parrot: v["golden_parrot"].flag(),
            visited: v["visited"].flag(),
            perches: v["perches"].list().iter().map(|p| Perch { name: p["name"].text(), place: p["place"].text(), at: (p["x"].int(), p["y"].int()), nuts: p["nuts"].int(), idle: p["state"].s() == "Idle", available: p["available"].flag() }).collect(),
        }
    }
}

/// One achievement as the game states it.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Achievement {
    /// the game's number for it (-1: one only the platform shows)
    pub id: i64,
    pub name: String,
    pub what: String,
    pub earned: bool,
}

/// A coop or barn on the farm.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Housing {
    pub kind: String,
    /// the name of its inside
    pub location: String,
    /// days of building still to go
    pub days_left: i64,
    pub animals: i64,
    /// how many animals it takes
    pub capacity: i64,
    /// another building stands on its doorstep
    pub blocked: bool,
}

impl Progress {
    pub fn parse(v: &Value) -> Progress {
        let cc = &v["cc"];
        Progress {
            game_percent: v["percent"].float(),
            shipped: Collection::parse(&v["shipped"]),
            fish: Collection::parse(&v["fish"]),
            cooking: Collection::parse(&v["cooking"]),
            crafting: Collection::parse(&v["crafting"]),
            known_cooking: v["cooking"]["known"].strings(),
            known_crafting: v["crafting"]["known"].strings(),
            friends: v["friends"]
                .list()
                .iter()
                .map(|f| Friend {
                    name: f["name"].text(),
                    points: f["points"].int(),
                    max: f["max"].int_or(2500),
                    gifts_week: f["gifts_week"].int(),
                    gifted_today: f["gifted_today"].flag(),
                    talked_today: f["talked_today"].flag(),
                    status: f["status"].text(),
                    perfection: f["perfection"].flag(),
                    met: f["met"].flag(),
                })
                .collect(),
            farmer_level: v["farmer_level"].int(),
            stardrops: v["stardrops"].entries().map(|(k, b)| (k.clone(), b.flag())).collect(),
            walnuts: v["walnuts"].int(),
            obelisks: v["obelisks"].int(),
            gold_clock: v["gold_clock"].flag(),
            // (the greenhouse stands on every farm from the first day, a ruin until the Pantry is done or Joja mends
            // it: counted as built only then. Before, the strawberry bed was walked to daily: "no route to Greenhouse")
            built: {
                let mut b = v["built"].strings();
                if !v["flags"].strings().iter().any(|f| f == "ccPantry") {
                    b.retain(|x| x != "Greenhouse");
                }
                b
            },
            island: Island::parse(&v["island"]),
            mastery: (v["mastery"]["level"].int(), v["mastery"]["spent"].int()),
            mastered: v["mastery"]["claimed"].list().iter().map(|b| b.flag()).collect(),
            grandpa: v["grandpa"]["score"].int(),
            statue: v["grandpa"]["statue"].flag(),
            grandpa_points: v["grandpa"]["points"].int(),
            monsters: v["monsters"].list().iter().map(|m| MonsterProgress { key: m["key"].text(), killed: m["killed"].int(), count: m["count"].int() }).collect(),
            monsters_done: v["monsters_done"].flag(),
            center: Center {
                bundles: cc["bundles"].entries().filter_map(|(k, slots)| Some((k.parse().ok()?, slots.list().iter().map(|b| b.flag()).collect()))).collect(),
                areas: cc["areas"].list().iter().map(|b| b.flag()).collect(),
                notes: cc["notes"].list().iter().map(|b| b.flag()).collect(),
                unlocked: cc["unlocked"].flag(),
                can_read: cc["can_read"].flag(),
                joja: cc["joja"].flag(),
                complete: cc["complete"].flag(),
            },
            museum: Collection::parse(&v["museum"]),
            money: v["money"].int(),
            earned: v["earned"].int(),
            flags: v["flags"].strings(),
            housing: v["livestock"]["buildings"]
                .list()
                .iter()
                .map(|b| Housing { kind: b["type"].text(), location: b["location"].text(), days_left: b["days_left"].int(), animals: b["animals"].int(), capacity: b["capacity"].int(), blocked: b["blocked"].flag() })
                .collect(),
            animals: v["livestock"]["animals"].list().iter().map(|a| a["type"].text()).collect(),
            unreachable: Vec::new(),
            quests: crate::data::quests::QuestLog::parse(&v["quests"]),
            stable: v["livestock"]["stable"].as_i64(),
            silo_hay: v["livestock"]["hay"].int(),
            junimo_huts: v["livestock"]["huts"].list().iter().map(|h| (h["x"].int(), h["y"].int(), h["items"].int())).collect(),
            hay_room: v["livestock"]["hay_room"].int(),
            qi_gems: v["qi_gems"].int(),
            // (what the Steam account already has counts as earned: a new farm does not chase it again)
            achievements: {
                let account = crate::host::achievements::unlocked();
                v["achievements"]
                    .list()
                    .iter()
                    .map(|a| {
                        let name = a["name"].text();
                        let earned = a["earned"].flag() || account.contains(&crate::host::achievements::key(&name));
                        Achievement { id: a["id"].int_or(-1), name, what: a["what"].text(), earned }
                    })
                    .collect()
            },
            house: v["house"].int(),
            children: v["children"].int(),
            male: v["male"].as_bool(),
            crops_shipped: v["crops_shipped"].entries().map(|(k, n)| (k.clone(), n.int())).collect(),
            extra: v["extra"].clone(),
        }
    }

    pub fn has(&self, flag: &str) -> bool {
        self.flags.iter().any(|f| f == flag)
    }

    pub fn friend(&self, name: &str) -> Option<&Friend> {
        self.friends.iter().find(|f| f.name == name)
    }

    pub fn stardrop(&self, flag: &str) -> bool {
        self.stardrops.get(flag).copied().unwrap_or(false)
    }

    pub fn stardrops_found(&self) -> i64 {
        STARDROPS.iter().filter(|(f, _)| self.stardrop(f)).count() as i64
    }

    /// Villagers that count for Perfection and are not yet at their maximum; and the one courted, whose hearts go
    /// on past what Perfection counts (ten for the pendant, then a spouse's thirteen for the stardrop).
    pub fn friends_to_max(&self) -> impl Iterator<Item = &Friend> {
        self.friends.iter().filter(|f| f.perfection && !f.maxed() || f.courted())
    }

    pub fn monsters_left(&self) -> impl Iterator<Item = &MonsterProgress> {
        self.monsters.iter().filter(|m| m.left() > 0)
    }

    /// The Perfection score, part by part.
    pub fn breakdown(&self) -> Breakdown {
        let counted: Vec<&Friend> = self.friends.iter().filter(|f| f.perfection).collect();
        let maxed = counted.iter().filter(|f| f.maxed()).count() as i64;
        let monster_goals = self.monsters.len() as i64;
        let monsters_met = self.monsters.iter().filter(|m| m.left() == 0).count() as i64;
        let parts = vec![
            Part::new("shipped", 15.0, self.shipped.done.len() as i64, self.shipped.total(), false),
            Part::new("obelisks", 4.0, self.obelisks.min(4), 4, false),
            Part::new("gold_clock", 10.0, self.gold_clock as i64, 1, true),
            Part::new("monsters", 10.0, if self.monsters_done { monster_goals.max(1) } else { monsters_met }, monster_goals.max(1), true),
            Part::new("friends", 11.0, maxed, counted.len() as i64, false),
            Part::new("farmer_level", 5.0, self.farmer_level.min(25), 25, false),
            Part::new("stardrops", 10.0, self.stardrops_found(), STARDROPS.len() as i64, true),
            Part::new("cooking", 10.0, self.cooking.done.len() as i64, self.cooking.total(), false),
            Part::new("crafting", 10.0, self.crafting.done.len() as i64, self.crafting.total(), false),
            Part::new("fish", 10.0, self.fish.done.len() as i64, self.fish.total(), false),
            Part::new("walnuts", 5.0, self.walnuts.min(WALNUTS), WALNUTS, false),
        ];
        Breakdown { parts }
    }
}

/// One part of the Perfection score.
#[derive(Clone, Debug, PartialEq)]
pub struct Part {
    pub name: &'static str,
    pub weight: f64,
    pub have: i64,
    pub total: i64,
    /// all or nothing (the clock, the monsters, the stardrops)
    pub all_or_nothing: bool,
}

impl Part {
    fn new(name: &'static str, weight: f64, have: i64, total: i64, all_or_nothing: bool) -> Part {
        Part { name, weight, have, total, all_or_nothing }
    }

    pub fn fraction(&self) -> f64 {
        if self.total <= 0 {
            0.0
        } else {
            (self.have as f64 / self.total as f64).min(1.0)
        }
    }

    pub fn score(&self) -> f64 {
        if self.all_or_nothing {
            if self.have >= self.total && self.total > 0 {
                self.weight
            } else {
                0.0
            }
        } else {
            self.weight * self.fraction()
        }
    }

    /// Perfection points one more unit is worth (an all-or-nothing part spreads its weight over its units).
    pub fn per_unit(&self) -> f64 {
        if self.total <= 0 || self.have >= self.total {
            0.0
        } else {
            self.weight / self.total as f64
        }
    }

    pub fn left(&self) -> i64 {
        (self.total - self.have).max(0)
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct Breakdown {
    pub parts: Vec<Part>,
}

impl Breakdown {
    /// 0..100
    pub fn percent(&self) -> f64 {
        self.parts.iter().map(Part::score).sum()
    }

    pub fn part(&self, name: &str) -> Option<&Part> {
        self.parts.iter().find(|p| p.name == name)
    }

    /// One line for the log: `42.0% (shipped 80/145, fish 30/72, ...)`.
    pub fn summary(&self) -> String {
        let parts: Vec<String> = self.parts.iter().map(|p| format!("{} {}/{}", p.name, p.have, p.total)).collect();
        format!("{:.1}% ({})", self.percent(), parts.join(", "))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn scores_like_the_game() {
        let p = Progress::parse(&json!({
            "shipped": {"done": ["24", "188"], "missing": ["190", "192"]},
            "fish": {"done": [], "missing": ["128"]},
            "cooking": {"done": ["Fried Egg"], "missing": [], "known": ["Fried Egg"]},
            "crafting": {"done": [], "missing": ["Chest"]},
            "friends": [{"name": "Abigail", "points": 2000, "max": 2000, "perfection": true},
                        {"name": "Lewis", "points": 100, "max": 2500, "perfection": true},
                        {"name": "Dwarf", "points": 2500, "max": 2500, "perfection": false}],
            "farmer_level": 5,
            "stardrops": {"CF_Mines": true},
            "walnuts": 13, "obelisks": 1,
            "monsters": [{"key": "Slimes", "killed": 1000, "count": 1000}, {"key": "Bats", "killed": 3, "count": 200}],
            "cc": {"bundles": {"0": [true, false]}, "unlocked": true}
        }));
        let b = p.breakdown();
        assert_eq!(b.part("shipped").unwrap().score(), 7.5);
        assert_eq!(b.part("cooking").unwrap().score(), 10.0);
        assert_eq!(b.part("friends").unwrap().score(), 5.5);
        assert_eq!(b.part("farmer_level").unwrap().score(), 1.0);
        assert_eq!(b.part("monsters").unwrap().score(), 0.0, "all or nothing");
        assert_eq!(b.part("stardrops").unwrap().have, 1);
        assert_eq!(b.part("walnuts").unwrap().score(), 0.5);
        assert!((b.percent() - (7.5 + 1.0 + 5.5 + 1.0 + 10.0 + 0.5)).abs() < 1e-9);
        assert_eq!(p.friends_to_max().map(|f| f.name.as_str()).collect::<Vec<_>>(), vec!["Lewis"]);
        assert_eq!(p.monsters_left().count(), 1);
        assert!(p.shipped.is_missing("(O)190"));
        assert!(!p.shipped.is_missing("(BC)190"), "a big craftable of the same number");
        assert_eq!(p.center.bundles[&0], vec![true, false]);
        assert!(b.summary().starts_with("25.5% (shipped 2/4"));
    }

    #[test]
    fn gifts() {
        let f = Friend { gifts_week: 2, ..Friend::default() };
        assert!(!f.giftable(false));
        assert!(f.giftable(true));
        assert!(!Friend { gifted_today: true, ..Friend::default() }.giftable(true));
    }
}
