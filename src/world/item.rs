//! Items in the inventory, chests and shops. The game names an item by a qualified id: `(O)24` is the Parsnip object,
//! `(BC)12` the Keg, `(T)Hoe` the Hoe, `(W)47` the Scythe. The bridge sends qualified ids; data tables often use bare
//! ones (`24`), so comparisons go through [`bare`].

use serde::{Deserialize, Deserializer, Serialize};
use serde_json::Value;

use crate::base::lenient;

/// What sort of thing an item is, by the game's item types.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum ItemKind {
    /// An object (`(O)`): crops, forage, fish, minerals, artisan goods, food ...
    Object,
    /// A big craftable (`(BC)`): machines, chests, scarecrows.
    BigCraftable,
    /// A tool or a weapon (`(T)`, `(W)`).
    Tool,
    /// A ring.
    Ring,
    /// Boots.
    Boots,
    /// A hat.
    Hat,
    /// Furniture.
    Furniture,
    /// Anything else (clothing, wallpaper, a trinket ...).
    Other,
}

/// The tools the bot uses, by the game's class name.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum Tool {
    /// The hoe: tills soil and digs up artifact spots.
    Hoe,
    /// The watering can.
    WateringCan,
    /// The pickaxe: breaks stones.
    Pickaxe,
    /// The axe: chops trees, twigs and stumps.
    Axe,
    /// A fishing rod.
    FishingRod,
    /// swords, daggers, clubs (and the Scythe, which the game counts as a weapon)
    Weapon,
    /// The copper pan: pans ore out of glinting water.
    Pan,
    /// The shears: shear sheep, goats and rabbits.
    Shears,
    /// The milk pail.
    MilkPail,
    /// Any other tool.
    Other,
}

impl Tool {
    /// The tool a class name stands for (`None` for "", no tool).
    pub fn parse(s: &str) -> Option<Tool> {
        Some(match s {
            "Hoe" => Tool::Hoe,
            "WateringCan" | "Watering Can" => Tool::WateringCan,
            "Pickaxe" => Tool::Pickaxe,
            "Axe" => Tool::Axe,
            "FishingRod" | "Fishing Rod" => Tool::FishingRod,
            "MeleeWeapon" | "Weapon" | "Slingshot" => Tool::Weapon,
            "Pan" => Tool::Pan,
            "Shears" => Tool::Shears,
            "MilkPail" | "Milk Pail" => Tool::MilkPail,
            "" => return None,
            _ => Tool::Other,
        })
    }

    /// The name Clint's upgrade shop uses.
    pub fn name(self) -> &'static str {
        match self {
            Tool::Hoe => "Hoe",
            Tool::WateringCan => "Watering Can",
            Tool::Pickaxe => "Pickaxe",
            Tool::Axe => "Axe",
            Tool::FishingRod => "Fishing Rod",
            Tool::Weapon => "Weapon",
            Tool::Pan => "Pan",
            Tool::Shears => "Shears",
            Tool::MilkPail => "Milk Pail",
            Tool::Other => "Tool",
        }
    }
}

/// An id without its type prefix: `(O)24` -> `24`.
pub fn bare(id: &str) -> &str {
    match id.strip_prefix('(') {
        Some(rest) => rest.split_once(')').map(|(_, b)| b).unwrap_or(id),
        None => id,
    }
}

/// An object's qualified id: `24` -> `(O)24` (a qualified id stays as it is).
#[cfg(test)]
pub fn qualified(id: &str) -> String {
    if id.starts_with('(') {
        id.to_string()
    } else {
        format!("(O){id}")
    }
}

/// The item a flavoured good of this kind is: the game names the kinds of its preserves ("Jelly", "Pickle"...), and
/// only the newest of them are items of that name. (A raccoons' "Jelly:406" was matched against an item "Jelly",
/// never found: the wild plum jelly, item 344, was shipped, and the plums went into jars again and again.)
pub fn preserve_item(kind: &str) -> &str {
    match kind {
        "Jelly" => "344",
        "Pickle" => "342",
        "Juice" => "350",
        "Wine" => "348",
        "Honey" => "340",
        "Roe" => "812",
        "AgedRoe" => "447",
        "DriedMushroom" => "DriedMushrooms",
        other => other,
    }
}

/// Do two ids name the same item? (A bare id is an object's: `24` matches `(O)24` but not `(BC)24`.)
pub fn same(a: &str, b: &str) -> bool {
    if a.starts_with('(') && b.starts_with('(') {
        a == b
    } else {
        bare(a) == bare(b) && !(a.starts_with("(") && !a.starts_with("(O)")) && !(b.starts_with("(") && !b.starts_with("(O)"))
    }
}

/// The game's item categories (negative numbers in its data): its whole table, as `Object.Category` has them, kept
/// entire though the bot asks after only some, so a new rule finds its number here.
#[allow(dead_code)]
pub mod category {
    /// Gems.
    pub const GEM: i64 = -2;
    /// Fish.
    pub const FISH: i64 = -4;
    /// Eggs.
    pub const EGG: i64 = -5;
    /// Milk.
    pub const MILK: i64 = -6;
    /// Cooked dishes.
    pub const COOKING: i64 = -7;
    /// Crafted things (bombs, fences, sprinklers ...).
    pub const CRAFTING: i64 = -8;
    /// Minerals.
    pub const MINERAL: i64 = -12;
    /// Meat (unused by the game itself).
    pub const MEAT: i64 = -14;
    /// Ores and bars.
    pub const METAL: i64 = -15;
    /// Building resources (wood, stone, hardwood ...).
    pub const BUILDING: i64 = -16;
    /// Goods Pierre buys.
    pub const SELL_AT_PIERRES: i64 = -17;
    /// Animal products Pierre and Marnie buy.
    pub const SELL_AT_PIERRES_AND_MARNIES: i64 = -18;
    /// Fertilizers.
    pub const FERTILIZER: i64 = -19;
    /// Trash.
    pub const JUNK: i64 = -20;
    /// Bait.
    pub const BAIT: i64 = -21;
    /// Fishing tackle.
    pub const TACKLE: i64 = -22;
    /// Goods Willy buys.
    pub const SELL_AT_FISH_SHOP: i64 = -23;
    /// Furniture.
    pub const FURNITURE: i64 = -24;
    /// Cooking ingredients (flour, sugar, oil ...).
    pub const INGREDIENTS: i64 = -25;
    /// Artisan goods (wine, cheese, jelly ...).
    pub const ARTISAN: i64 = -26;
    /// Tree syrups (maple syrup, oak resin, pine tar).
    pub const SYRUP: i64 = -27;
    /// Monster loot.
    pub const MONSTER_LOOT: i64 = -28;
    /// Equipment (boots, rings worn).
    pub const EQUIPMENT: i64 = -29;
    /// Seeds and saplings.
    pub const SEEDS: i64 = -74;
    /// Vegetables.
    pub const VEGETABLE: i64 = -75;
    /// Fruit.
    pub const FRUIT: i64 = -79;
    /// Flowers.
    pub const FLOWER: i64 = -80;
    /// Forage.
    pub const FORAGE: i64 = -81;
    /// Hats.
    pub const HAT: i64 = -95;
    /// Rings.
    pub const RING: i64 = -96;
    /// Weapons.
    pub const WEAPON: i64 = -98;
    /// Tools.
    pub const TOOL: i64 = -99;
}

/// An item in a slot of the backpack or a chest.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(from = "RawItem")]
pub struct Item {
    /// the slot it is in
    pub slot: i64,
    /// qualified id: `(O)24`
    pub id: String,
    /// its name
    pub name: String,
    /// what sort of thing it is
    pub kind: ItemKind,
    /// the tool it is, if it is one
    pub tool: Option<Tool>,
    /// how many are in the stack
    pub stack: i64,
    /// 0 normal, 1 silver, 2 gold, 4 iridium
    pub quality: i64,
    /// the game's category (negative; see `category`)
    pub category: i64,
    /// the price the game sells it for (before quality)
    pub price: i64,
    /// energy it gives when eaten (-300: inedible)
    pub edibility: i64,
    /// a tool's upgrade level: 0 basic, 1 copper, 2 steel, 3 gold, 4 iridium
    pub level: i64,
    /// a weapon's mean damage per blow
    pub damage: i64,
    /// boots: what wearing them is worth (defence and immunity together)
    pub wear: i64,
    /// a watering can's water
    pub water: i64,
    /// the water a watering can holds when full
    pub water_max: i64,
    /// the bait on a rod that takes it (`None` for anything else, the bamboo and training rods too)
    pub bait: Option<i64>,
    /// what a flavoured good was made of (a jelly's fruit, a smoked fish's fish): its bare id, or ""
    pub of: String,
}

/// An item as the bridge sends it: its kind named by `type` (or told by its id's prefix), its tool by class name.
#[derive(Clone, Debug, Default, Deserialize)]
#[serde(default)]
pub(crate) struct RawItem {
    /// the slot it is in
    #[serde(deserialize_with = "lenient::int")]
    slot: i64,
    /// its qualified id
    #[serde(deserialize_with = "lenient::text")]
    id: String,
    /// its name
    #[serde(deserialize_with = "lenient::text")]
    name: String,
    /// object, big, tool, weapon, ring, boots, hat, furniture ...
    #[serde(rename = "type", deserialize_with = "lenient::string")]
    kind: String,
    /// the tool's class name ("" for none)
    #[serde(deserialize_with = "lenient::string")]
    tool: String,
    /// how many are in the stack
    #[serde(default = "lenient::n::<1>", deserialize_with = "lenient::int")]
    stack: i64,
    /// its quality
    #[serde(deserialize_with = "lenient::int")]
    quality: i64,
    /// its category
    #[serde(deserialize_with = "lenient::int")]
    category: i64,
    /// its price
    #[serde(deserialize_with = "lenient::int")]
    price: i64,
    /// the energy it gives when eaten
    #[serde(default = "lenient::n::<-300>", deserialize_with = "lenient::int")]
    edibility: i64,
    /// a tool's upgrade level
    #[serde(deserialize_with = "lenient::int")]
    level: i64,
    /// a weapon's mean damage
    #[serde(deserialize_with = "lenient::int")]
    damage: i64,
    /// what boots are worth
    #[serde(deserialize_with = "lenient::int")]
    wear: i64,
    /// a watering can's water
    #[serde(deserialize_with = "lenient::int")]
    water: i64,
    /// a watering can's water when full
    #[serde(deserialize_with = "lenient::int")]
    water_max: i64,
    /// the bait on a rod (-1 or none: none on)
    #[serde(deserialize_with = "lenient::int_opt")]
    bait: Option<i64>,
    /// what a flavoured good was made of
    #[serde(deserialize_with = "lenient::text")]
    of: String,
}

impl RawItem {
    /// The item, unless it is an empty stack of objects (an empty stack is not an item, whatever slot it sits in).
    fn item(self) -> Option<Item> {
        (self.stack > 0 || self.kind != "object").then(|| self.into())
    }
}

impl From<RawItem> for Item {
    fn from(v: RawItem) -> Item {
        let id = v.id;
        let kind = match v.kind.as_str() {
            "object" => ItemKind::Object,
            "big" | "bigcraftable" => ItemKind::BigCraftable,
            "tool" | "weapon" => ItemKind::Tool,
            "ring" => ItemKind::Ring,
            "boots" => ItemKind::Boots,
            "hat" => ItemKind::Hat,
            "furniture" => ItemKind::Furniture,
            _ if id.starts_with("(O)") => ItemKind::Object,
            _ if id.starts_with("(BC)") => ItemKind::BigCraftable,
            _ if id.starts_with("(T)") || id.starts_with("(W)") => ItemKind::Tool,
            _ => ItemKind::Other,
        };
        let tool = Tool::parse(&v.tool).or(if id.starts_with("(W)") { Some(Tool::Weapon) } else { None });
        Item {
            slot: v.slot,
            id,
            name: v.name,
            kind,
            tool,
            stack: v.stack,
            quality: v.quality,
            category: v.category,
            price: v.price,
            edibility: v.edibility,
            level: v.level,
            damage: v.damage,
            wear: v.wear,
            water: v.water,
            water_max: v.water_max,
            bait: v.bait.filter(|n| *n >= 0),
            of: v.of,
        }
    }
}

/// The slots of a backpack as the bridge sends them, in order: an item, or `None` for an empty slot (null, an empty
/// stack, or anything that is not an item).
pub(crate) fn slots<'de, D: Deserializer<'de>>(d: D) -> Result<Vec<Option<Item>>, D::Error> {
    Ok(lenient::slots::<D, RawItem>(d)?.into_iter().map(|s| s.and_then(RawItem::item)).collect())
}

/// The items of a list (a chest's), empty stacks and what is not an item left out.
pub(crate) fn items<'de, D: Deserializer<'de>>(d: D) -> Result<Vec<Item>, D::Error> {
    Ok(lenient::list::<D, RawItem>(d)?.into_iter().filter_map(RawItem::item).collect())
}

impl Item {
    /// An item as the bridge sends it (`None` for null, an empty stack, or anything that is not an item).
    pub fn parse(v: &Value) -> Option<Item> {
        lenient::Obj::<RawItem>::deserialize(v).ok()?.0?.item()
    }

    /// Is this the flavoured good a want names as `"<kind>:<flavour id>"` (`SmokedFish:136`), or the plain thing a
    /// want without a colon names?
    pub fn matches_want(&self, want: &str) -> bool {
        match want.split_once(':') {
            Some((kind, of)) => same(&self.id, preserve_item(kind)) && bare(&self.of) == bare(of),
            None => same(&self.id, want),
        }
    }

    /// Is this the item `id` names (qualified or bare)?
    pub fn is(&self, id: &str) -> bool {
        same(&self.id, id)
    }

    /// Its id without the type prefix.
    pub fn bare_id(&self) -> &str {
        bare(&self.id)
    }

    /// Is it seeds (or a sapling)?
    pub fn is_seed(&self) -> bool {
        self.category == category::SEEDS
    }

    /// Something the shipping bin takes.
    pub fn sellable(&self) -> bool {
        self.kind == ItemKind::Object && self.price > 0 && self.tool.is_none()
    }

    /// The price with its quality: silver x1.25, gold x1.5, iridium x2.
    pub fn value(&self) -> i64 {
        let mult = match self.quality {
            1 => 1.25,
            2 => 1.5,
            4 => 2.0,
            _ => 1.0,
        };
        (self.price as f64 * mult) as i64
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn ids() {
        assert_eq!(bare("(O)24"), "24");
        assert_eq!(bare("24"), "24");
        assert_eq!(bare("(BC)12"), "12");
        assert_eq!(qualified("24"), "(O)24");
        assert!(same("(O)24", "24"));
        assert!(!same("(BC)24", "24"));
        assert!(!same("(O)24", "(BC)24"));
    }

    #[test]
    fn reads_an_item() {
        let can = Item::parse(&json!({"slot": 1, "id": "(T)WateringCan", "name": "Watering Can", "type": "tool", "tool": "WateringCan", "water": 30, "water_max": 40})).unwrap();
        assert_eq!(can.tool, Some(Tool::WateringCan));
        assert_eq!(can.water_max, 40);
        let scythe = Item::parse(&json!({"id": "(W)47", "name": "Scythe"})).unwrap();
        assert_eq!(scythe.tool, Some(Tool::Weapon));
        let parsnip = Item::parse(&json!({"id": "(O)24", "name": "Parsnip", "type": "object", "price": 35, "quality": 2, "stack": 3})).unwrap();
        assert!(parsnip.sellable());
        assert_eq!(parsnip.value(), 52);
        assert!(Item::parse(&Value::Null).is_none());
    }
}
