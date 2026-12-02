//! The journal, as the bridge reports it (`/quests`, also part of `/progress`): each open quest with what it asks for,
//! the board's quest of the day, and the special orders.

use serde_json::Value;

use crate::base::JsonExt;
use crate::world::item::bare;

/// What a quest asks for, by the game's quest class.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Ask {
    /// bring `count` of `item` to `target`
    Deliver,
    /// find `item` at `location` (x, y), then talk to `target` carrying it
    Lost,
    /// craft one `item`
    Craft,
    /// catch `count` of `item`, then bring them to `target`
    Fish,
    /// kill `count` of `monster`, then talk to `target`
    Slay,
    /// gather `count` of `item`, then bring them to `target`
    Gather,
    /// talk to every one of `targets`
    Greet,
    /// go to `location`
    Go,
    /// anything else: the story's own quests, finished by an event or a place (see [`Quest::id`])
    Basic,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Quest {
    pub id: String,
    pub ask: Ask,
    pub title: String,
    pub objective: String,
    pub completed: bool,
    pub daily: bool,
    /// 0: no time limit
    pub days_left: i64,
    pub reward: i64,
    /// bare id
    pub item: Option<String>,
    pub count: i64,
    pub done: i64,
    pub target: String,
    pub targets: Vec<String>,
    pub monster: String,
    pub location: String,
    pub at: (i64, i64),
    /// a lost item already picked up
    pub found: bool,
}

impl Quest {
    pub fn parse(v: &Value) -> Quest {
        let ask = match v["type"].s() {
            "ItemDeliveryQuest" => Ask::Deliver,
            "LostItemQuest" => Ask::Lost,
            "CraftingQuest" => Ask::Craft,
            "FishingQuest" => Ask::Fish,
            "SlayMonsterQuest" => Ask::Slay,
            "ResourceCollectionQuest" => Ask::Gather,
            "SocializeQuest" => Ask::Greet,
            "GoSomewhereQuest" => Ask::Go,
            _ => Ask::Basic,
        };
        // (bare, but for a crafting quest: a furnace is a big craftable, not object 13)
        let item = v["item"].as_str().filter(|s| !s.is_empty()).map(|s| if ask == Ask::Craft { s.to_string() } else { bare(s).to_string() });
        Quest {
            id: v["id"].text(),
            ask,
            title: v["title"].text(),
            objective: v["objective"].text(),
            completed: v["completed"].flag(),
            daily: v["daily"].flag(),
            days_left: v["days_left"].int(),
            reward: v["reward"].int(),
            item,
            count: v["count"].int_or(1).max(1),
            done: v["done"].int(),
            target: v["target"].text(),
            targets: v["targets"].strings(),
            monster: v["monster"].text(),
            location: v["location"].text(),
            at: (v["x"].int(), v["y"].int()),
            found: v["found"].flag(),
        }
    }

    /// Its counting done (the fish caught, the monsters slain, the wood gathered): only the talk with its target is left.
    pub fn ready(&self) -> bool {
        !self.completed && matches!(self.ask, Ask::Fish | Ask::Slay | Ask::Gather) && self.done >= self.count
    }

    /// The item and how many of it the quest still wants carried to its target (none once it is done).
    pub fn wants(&self) -> Option<(&str, i64)> {
        if self.completed {
            return None;
        }
        match self.ask {
            Ask::Deliver => self.item.as_deref().map(|i| (i, self.count)),
            // (a lost item: only once found; until then it lies where it was lost)
            Ask::Lost if self.found => self.item.as_deref().map(|i| (i, 1)),
            _ => None,
        }
    }
}

/// The story's quests that an event or a place finishes, by quest id: (the item carried, where to walk in, from, to).
/// Marnie's cave carrot (event 92: the shop, 9:00-17:00 with a cave carrot) and Jodi's fish casserole (events 94/95:
/// her house, 18:00-19:50 with a largemouth bass).
/// (The events start on walking in: before the hour the farmer waits outside, in the location given last.)
/// Story quests ended by the action button on one tile: (quest id, location, tile). "A Winter Mystery": the bush
/// by the playground the shadowy figure hides in.
pub const POKE: [(&str, &str, (i64, i64)); 1] = [("31", "Town", (28, 14))];

/// (And the "Strange Note": maple syrup carried into the Secret Woods between six in the morning and seven in the
/// evening, for the bear.)
pub const CARRY_IN: [(&str, &str, &str, i64, i64, &str); 3] = [("21", "78", "AnimalShop", 900, 1650, "Forest"), ("22", "136", "SamHouse", 1800, 1940, "Town"), ("29", "724", "Woods", 600, 1850, "Forest")];

/// The Skull Key's quest: done by walking into the Skull Cavern.
pub const SKULL_KEY: &str = "19";
/// Qi's: the Skull Cavern's 25th floor.
pub const QI_CHALLENGE: &str = "20";
/// "Cryptic Note": the Skull Cavern's hundredth floor (secret note 10 brings it).
pub const CRYPTIC_NOTE: &str = "30";
/// Clint's: done by smelting copper ore in a furnace.
pub const SMELTING: &str = "12";
/// Gunther's: done by the next donation to the museum.
pub const ARCHAEOLOGY: &str = "24";

/// One objective of a special order.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Objective {
    /// DeliverObjective, CollectObjective, DonateObjective, ShipObjective, FishObjective, SlayObjective ...
    pub kind: String,
    pub text: String,
    pub done: i64,
    pub count: i64,
    pub complete: bool,
    /// a delivery's villager, and the context tags an item must carry (any one set)
    pub target: String,
    pub tags: Vec<String>,
    /// a drop box: where it stands (location, the tile that opens it) and the objects it takes (bare ids)
    pub drop_box: Option<(String, crate::world::Pos)>,
    pub accepts: Vec<String>,
}

/// An active special order.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Order {
    pub key: String,
    pub days_left: i64,
    pub objectives: Vec<Objective>,
}

/// The id a visit for a special order's objective goes by: `SO:<key>:<objective>`.
pub fn order_visit_id(key: &str, objective: usize) -> String {
    format!("SO:{key}:{objective}")
}

/// The journal, the board and the special orders.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct QuestLog {
    pub quests: Vec<Quest>,
    /// the board's quest of the day, not yet taken
    pub daily: Option<Quest>,
    pub orders: Vec<Order>,
    pub available_orders: Vec<String>,
    /// what each order on the board would ask to be gathered: "key:tag"
    pub available_asks: Vec<String>,
    pub completed_orders: Vec<String>,
}

impl QuestLog {
    pub fn parse(v: &Value) -> QuestLog {
        QuestLog {
            quests: v["quests"].list().iter().map(Quest::parse).collect(),
            daily: v["daily"].is_object().then(|| Quest::parse(&v["daily"])),
            orders: v["special_orders"]
                .list()
                .iter()
                .map(|o| Order {
                    key: o["key"].text(),
                    days_left: o["days_left"].int_or(7),
                    objectives: o["objectives"]
                        .list()
                        .iter()
                        .map(|ob| Objective {
                            kind: ob["type"].text(),
                            text: ob["text"].text(),
                            done: ob["done"].int(),
                            count: ob["count"].int(),
                            complete: ob["complete"].flag(),
                            target: ob["target"].text(),
                            tags: ob["tags"].strings(),
                            drop_box: (!ob["box"]["x"].is_null()).then(|| (ob["box"]["location"].text(), (ob["box"]["x"].int(), ob["box"]["y"].int()))),
                            accepts: ob["box"]["accepts"].strings(),
                        })
                        .collect(),
                })
                .collect(),
            available_orders: v["available_orders"].strings(),
            available_asks: v["available_asks"].strings(),
            completed_orders: v["completed_orders"].strings(),
        }
    }

    pub fn open(&self) -> impl Iterator<Item = &Quest> {
        self.quests.iter().filter(|q| !q.completed)
    }

    pub fn has(&self, id: &str) -> bool {
        // (a special order's objective: open while it is not complete)
        if let Some(rest) = id.strip_prefix("SO:") {
            let (key, n) = rest.rsplit_once(':').unwrap_or((rest, "0"));
            return self.orders.iter().any(|o| o.key == key && o.objectives.get(n.parse::<usize>().unwrap_or(0)).is_some_and(|ob| !ob.complete));
        }
        self.open().any(|q| q.id == id)
    }

    /// Finished quests whose reward waits in the journal.
    pub fn unclaimed(&self) -> usize {
        self.quests.iter().filter(|q| q.completed).count()
    }

    /// What the open quests want kept back from shipping, selling and gifts: (bare id, how many).
    pub fn kept(&self) -> Vec<(String, i64)> {
        let mut out: Vec<(String, i64)> = Vec::new();
        let mut add = |id: &str, n: i64| match out.iter_mut().find(|(o, _)| o == id) {
            Some((_, m)) => *m += n,
            None => out.push((id.to_string(), n)),
        };
        for q in self.open() {
            if let Some((id, n)) = q.wants() {
                add(id, n);
            }
            if matches!(q.ask, Ask::Fish | Ask::Gather) {
                if let Some(id) = &q.item {
                    add(id, q.count);
                }
            }
        }
        for (id, item, ..) in CARRY_IN {
            if self.has(id) {
                add(item, 1);
            }
        }
        // what an order's drop box still takes (Linus's dumpster wants twenty pieces of the trash the rod brings up,
        // which is otherwise thrown away on the spot)
        for ob in self.orders.iter().flat_map(|o| o.objectives.iter()).filter(|ob| !ob.complete && ob.drop_box.is_some()) {
            for id in &ob.accepts {
                add(id, (ob.count - ob.done).max(1));
            }
        }
        out
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn reads_the_journal() {
        let log = QuestLog::parse(&json!({"quests": [
            {"id": "101", "type": "ItemDeliveryQuest", "title": "Jodi's Request", "item": "(O)190", "count": 1, "target": "Jodi", "completed": false},
            {"id": "100", "type": "LostItemQuest", "item": "(O)788", "target": "Robin", "location": "Forest", "x": 110, "y": 81, "found": true},
            {"id": "102", "type": "LostItemQuest", "item": "(O)789", "target": "Lewis", "location": "AnimalShop", "x": 13, "y": 7, "found": false},
            {"id": "113", "type": "ItemDeliveryQuest", "item": "(O)709", "count": 10, "target": "Robin"},
            {"id": "25", "type": "Quest", "completed": true, "reward": 100},
            {"id": "21", "type": "Quest"}
        ], "daily": null}));
        assert_eq!(log.quests[0].wants(), Some(("190", 1)));
        assert_eq!(log.quests[1].wants(), Some(("788", 1)), "a found lost item is carried back");
        assert_eq!(log.quests[2].wants(), None, "not found yet");
        assert_eq!(log.unclaimed(), 1);
        assert!(log.daily.is_none());
        let kept = log.kept();
        assert!(kept.contains(&("709".to_string(), 10)));
        assert!(kept.contains(&("78".to_string(), 1)), "Marnie's cave carrot");
        assert!(!log.has("25"), "finished");
    }
}
