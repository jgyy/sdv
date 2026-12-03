//! The journal, as the bridge reports it (`/quests`, also part of `/progress`): each open quest with what it asks for,
//! the board's quest of the day, and the special orders.

use serde::{Deserialize, Serialize};
use serde_json::Value;

use crate::base::lenient;
use crate::world::item::bare;

/// What a quest asks for, by the game's quest class.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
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
    #[default]
    Basic,
}

/// A quest in the journal (or the board's quest of the day).
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(from = "RawQuest")]
pub struct Quest {
    /// the quest's id
    pub id: String,
    /// what it asks for
    pub ask: Ask,
    /// its title
    pub title: String,
    /// what the journal says is still to do
    pub objective: String,
    /// done (its reward may still be waiting)
    pub completed: bool,
    /// a daily quest (from the board)
    pub daily: bool,
    /// 0: no time limit
    pub days_left: i64,
    /// the gold it pays
    pub reward: i64,
    /// bare id
    pub item: Option<String>,
    /// how many of the item or the monster it wants (at least 1)
    pub count: i64,
    /// how many are done
    pub done: i64,
    /// who to bring it to or talk to
    pub target: String,
    /// everyone to talk to (a socialize quest)
    pub targets: Vec<String>,
    /// the monster to slay
    pub monster: String,
    /// the location it points to
    pub location: String,
    /// the tile it points to (a lost item's)
    pub at: (i64, i64),
    /// a lost item already picked up
    pub found: bool,
}

/// A quest as the bridge sends it.
#[derive(Default, Deserialize)]
#[serde(default)]
struct RawQuest {
    /// the quest's id
    #[serde(deserialize_with = "lenient::text")]
    id: String,
    /// the game's quest class
    #[serde(rename = "type", deserialize_with = "lenient::string")]
    kind: String,
    /// its title
    #[serde(deserialize_with = "lenient::text")]
    title: String,
    /// what is still to do
    #[serde(deserialize_with = "lenient::text")]
    objective: String,
    /// done
    #[serde(deserialize_with = "lenient::flag")]
    completed: bool,
    /// a daily quest
    #[serde(deserialize_with = "lenient::flag")]
    daily: bool,
    /// days left (0: no limit)
    #[serde(deserialize_with = "lenient::int")]
    days_left: i64,
    /// the gold it pays
    #[serde(deserialize_with = "lenient::int")]
    reward: i64,
    /// the item it wants (a qualified id; "" or none for none)
    #[serde(deserialize_with = "lenient::nonempty")]
    item: Option<String>,
    /// how many it wants
    #[serde(default = "lenient::n::<1>", deserialize_with = "lenient::int")]
    count: i64,
    /// how many are done
    #[serde(deserialize_with = "lenient::int")]
    done: i64,
    /// who to bring it to
    #[serde(deserialize_with = "lenient::text")]
    target: String,
    /// everyone to talk to
    #[serde(deserialize_with = "lenient::strings")]
    targets: Vec<String>,
    /// the monster to slay
    #[serde(deserialize_with = "lenient::text")]
    monster: String,
    /// the location it points to
    #[serde(deserialize_with = "lenient::text")]
    location: String,
    /// the tile's column
    #[serde(deserialize_with = "lenient::int")]
    x: i64,
    /// the tile's row
    #[serde(deserialize_with = "lenient::int")]
    y: i64,
    /// a lost item already picked up
    #[serde(deserialize_with = "lenient::flag")]
    found: bool,
}

impl From<RawQuest> for Quest {
    fn from(v: RawQuest) -> Quest {
        let ask = match v.kind.as_str() {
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
        let item = v.item.map(|s| if ask == Ask::Craft { s } else { bare(&s).to_string() });
        Quest {
            id: v.id,
            ask,
            title: v.title,
            objective: v.objective,
            completed: v.completed,
            daily: v.daily,
            days_left: v.days_left,
            reward: v.reward,
            item,
            count: v.count.max(1),
            done: v.done,
            target: v.target,
            targets: v.targets,
            monster: v.monster,
            location: v.location,
            at: (v.x, v.y),
            found: v.found,
        }
    }
}

impl Quest {
    /// A quest as the bridge sends it.
    pub fn parse(v: &Value) -> Quest {
        lenient::model(v)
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

/// Story quests ended by the action button on one tile: (quest id, location, tile). "A Winter Mystery": the bush
/// by the playground the shadowy figure hides in.
pub const POKE: [(&str, &str, (i64, i64)); 1] = [("31", "Town", (28, 14))];

/// The story's quests that an event or a place finishes, by quest id: (the item carried, where to walk in, from, to).
/// Marnie's cave carrot (event 92: the shop, 9:00-17:00 with a cave carrot) and Jodi's fish casserole (events 94/95:
/// her house, 18:00-19:50 with a largemouth bass).
/// (The events start on walking in: before the hour the farmer waits outside, in the location given last.)
/// (And the "Strange Note": maple syrup carried into the Secret Woods between six in the morning and seven in the
/// evening, for the bear.)
pub const CARRY_IN: [(&str, &str, &str, i64, i64, &str); 3] =
    [("21", "78", "AnimalShop", 900, 1650, "Forest"), ("22", "136", "SamHouse", 1800, 1940, "Town"), ("29", "724", "Woods", 600, 1850, "Forest")];

/// The Skull Key's quest: done by walking into the Skull Cavern.
pub const SKULL_KEY: &str = "19";
/// Qi's: the Skull Cavern's 25th floor.
pub const QI_CHALLENGE: &str = "20";
/// "Cryptic Note": the Skull Cavern's hundredth floor (secret note 10 brings it).
pub const CRYPTIC_NOTE: &str = "30";
/// Clint's: done by smelting copper ore in a furnace.
pub const SMELTING: &str = "12";

/// One objective of a special order.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(from = "RawObjective")]
pub struct Objective {
    /// DeliverObjective, CollectObjective, DonateObjective, ShipObjective, FishObjective, SlayObjective ...
    pub kind: String,
    /// what it says is to be done
    pub text: String,
    /// how much of it is done
    pub done: i64,
    /// how much it wants
    pub count: i64,
    /// it is done
    pub complete: bool,
    /// a delivery's villager
    pub target: String,
    /// the context tags an item must carry (any one set)
    pub tags: Vec<String>,
    /// a drop box: where it stands (location, the tile that opens it)
    pub drop_box: Option<(String, crate::world::Pos)>,
    /// the objects the drop box takes (bare ids)
    pub accepts: Vec<String>,
}

/// An objective as the bridge sends it.
#[derive(Default, Deserialize)]
#[serde(default)]
struct RawObjective {
    /// the objective's class
    #[serde(rename = "type", deserialize_with = "lenient::text")]
    kind: String,
    /// what it says
    #[serde(deserialize_with = "lenient::text")]
    text: String,
    /// how much is done
    #[serde(deserialize_with = "lenient::int")]
    done: i64,
    /// how much it wants
    #[serde(deserialize_with = "lenient::int")]
    count: i64,
    /// it is done
    #[serde(deserialize_with = "lenient::flag")]
    complete: bool,
    /// a delivery's villager
    #[serde(deserialize_with = "lenient::text")]
    target: String,
    /// the context tags
    #[serde(deserialize_with = "lenient::strings")]
    tags: Vec<String>,
    /// its drop box, if it has one
    #[serde(rename = "box", deserialize_with = "lenient::opt")]
    drop_box: Option<DropBox>,
}

/// A drop box as the bridge sends it.
#[derive(Default, Deserialize)]
#[serde(default)]
struct DropBox {
    /// the location it stands in
    #[serde(deserialize_with = "lenient::text")]
    location: String,
    /// the column of the tile that opens it (null: the box has no tile)
    x: Value,
    /// the row of that tile
    #[serde(deserialize_with = "lenient::int")]
    y: i64,
    /// the objects it takes
    #[serde(deserialize_with = "lenient::strings")]
    accepts: Vec<String>,
}

impl From<RawObjective> for Objective {
    fn from(v: RawObjective) -> Objective {
        let accepts = v.drop_box.as_ref().map(|b| b.accepts.clone()).unwrap_or_default();
        let drop_box = v.drop_box.filter(|b| !b.x.is_null()).map(|b| (b.location, (crate::base::JsonExt::int(&b.x), b.y)));
        Objective { kind: v.kind, text: v.text, done: v.done, count: v.count, complete: v.complete, target: v.target, tags: v.tags, drop_box, accepts }
    }
}

/// An active special order.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Order {
    /// the order's key (mostly its giver's name: `Pierre`, `Robin2`)
    #[serde(deserialize_with = "lenient::text")]
    pub key: String,
    /// days left to finish it
    #[serde(default = "lenient::n::<7>", deserialize_with = "lenient::int")]
    pub days_left: i64,
    /// its objectives
    #[serde(deserialize_with = "lenient::list")]
    pub objectives: Vec<Objective>,
}

/// The id a visit for a special order's objective goes by: `SO:<key>:<objective>`.
pub fn order_visit_id(key: &str, objective: usize) -> String {
    format!("SO:{key}:{objective}")
}

/// The journal, the board and the special orders.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct QuestLog {
    /// the quests in the journal
    #[serde(deserialize_with = "lenient::list")]
    pub quests: Vec<Quest>,
    /// the board's quest of the day, not yet taken
    #[serde(deserialize_with = "lenient::opt")]
    pub daily: Option<Quest>,
    /// the special orders under way
    #[serde(rename = "special_orders", deserialize_with = "lenient::list")]
    pub orders: Vec<Order>,
    /// the special orders on the board, by key
    #[serde(deserialize_with = "lenient::strings")]
    pub available_orders: Vec<String>,
    /// what each order on the board would ask to be gathered: "key:tag"
    #[serde(deserialize_with = "lenient::strings")]
    pub available_asks: Vec<String>,
    /// the special orders finished, by key
    #[serde(deserialize_with = "lenient::strings")]
    pub completed_orders: Vec<String>,
}

impl QuestLog {
    /// The journal as `/quests` sends it.
    pub fn parse(v: &Value) -> QuestLog {
        lenient::model(v)
    }

    /// The quests not done yet.
    pub fn open(&self) -> impl Iterator<Item = &Quest> {
        self.quests.iter().filter(|q| !q.completed)
    }

    /// Is this quest (or special order objective, `SO:key:n`) open in the journal?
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
    /// What the journal's errands ask to be kept: the things its quests want, and what those are made of.
    pub fn kept(&self) -> Vec<(String, i64)> {
        let mut out: Vec<(String, i64)> = Vec::new();
        let mut add = |id: &str, n: i64| match out.iter_mut().find(|(o, _)| o == id) {
            Some((_, m)) => *m += n,
            None => out.push((id.to_string(), n)),
        };
        for q in self.open() {
            if let Some((id, n)) = q.wants() {
                add(id, n);
                // (and what a machine makes it of: the hops of Pam's pale ale were shipped as they were picked, and
                // the pale ale never came)
                if let Some((input, k)) = MADE_OF.iter().find(|(out, ..)| *out == id).map(|(_, input, k)| (*input, *k)) {
                    add(input, k * n);
                }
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

/// Artisan goods a quest may ask for, with what a machine makes one of and how many of it: (made, of, count).
pub const MADE_OF: [(&str, &str, i64); 12] = [
    ("303", "304", 1), // pale ale <- hops (keg)
    ("346", "262", 1), // beer <- wheat (keg)
    ("459", "340", 1), // mead <- honey (keg)
    ("395", "433", 5), // coffee <- coffee beans (keg)
    ("614", "815", 1), // green tea <- tea leaves (keg)
    ("432", "430", 1), // truffle oil <- truffle (oil maker)
    ("424", "184", 1), // cheese <- milk (cheese press)
    ("426", "436", 1), // goat cheese <- goat milk (cheese press)
    ("306", "176", 1), // mayonnaise <- egg (mayonnaise machine)
    ("307", "442", 1), // duck mayonnaise <- duck egg
    ("308", "305", 1), // void mayonnaise <- void egg
    ("428", "440", 1), // cloth <- wool (loom)
];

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
