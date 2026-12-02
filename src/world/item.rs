//! Items in the inventory, chests and shops. The game names an item by a qualified id: `(O)24` is the Parsnip object,
//! `(BC)12` the Keg, `(T)Hoe` the Hoe, `(W)47` the Scythe. The bridge sends qualified ids; data tables often use bare
//! ones (`24`), so comparisons go through [`bare`].

use serde_json::Value;

use crate::base::JsonExt;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum ItemKind {
    Object,
    BigCraftable,
    Tool,
    Ring,
    Boots,
    Hat,
    Furniture,
    Other,
}

/// The tools the bot uses, by the game's class name.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Tool {
    Hoe,
    WateringCan,
    Pickaxe,
    Axe,
    FishingRod,
    /// swords, daggers, clubs (and the Scythe, which the game counts as a weapon)
    Weapon,
    Pan,
    Shears,
    MilkPail,
    Other,
}

impl Tool {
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
pub fn qualified(id: &str) -> String {
    if id.starts_with('(') {
        id.to_string()
    } else {
        format!("(O){id}")
    }
}

/// Do two ids name the same item? (A bare id is an object's: `24` matches `(O)24` but not `(BC)24`.)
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

pub fn same(a: &str, b: &str) -> bool {
    if a.starts_with('(') && b.starts_with('(') {
        a == b
    } else {
        bare(a) == bare(b) && !(a.starts_with("(") && !a.starts_with("(O)")) && !(b.starts_with("(") && !b.starts_with("(O)"))
    }
}

/// The game's item categories (negative numbers in its data).
pub mod category {
    pub const GEM: i64 = -2;
    pub const FISH: i64 = -4;
    pub const EGG: i64 = -5;
    pub const MILK: i64 = -6;
    pub const COOKING: i64 = -7;
    pub const CRAFTING: i64 = -8;
    pub const MINERAL: i64 = -12;
    pub const MEAT: i64 = -14;
    pub const METAL: i64 = -15;
    pub const BUILDING: i64 = -16;
    pub const SELL_AT_PIERRES: i64 = -17;
    pub const SELL_AT_PIERRES_AND_MARNIES: i64 = -18;
    pub const FERTILIZER: i64 = -19;
    pub const JUNK: i64 = -20;
    pub const BAIT: i64 = -21;
    pub const TACKLE: i64 = -22;
    pub const SELL_AT_FISH_SHOP: i64 = -23;
    pub const FURNITURE: i64 = -24;
    pub const INGREDIENTS: i64 = -25;
    pub const ARTISAN: i64 = -26;
    pub const SYRUP: i64 = -27;
    pub const MONSTER_LOOT: i64 = -28;
    pub const EQUIPMENT: i64 = -29;
    pub const SEEDS: i64 = -74;
    pub const VEGETABLE: i64 = -75;
    pub const FRUIT: i64 = -79;
    pub const FLOWER: i64 = -80;
    pub const FORAGE: i64 = -81;
    pub const HAT: i64 = -95;
    pub const RING: i64 = -96;
    pub const WEAPON: i64 = -98;
    pub const TOOL: i64 = -99;
}

#[derive(Clone, Debug, PartialEq)]
pub struct Item {
    pub slot: i64,
    /// qualified id: `(O)24`
    pub id: String,
    pub name: String,
    pub kind: ItemKind,
    pub tool: Option<Tool>,
    pub stack: i64,
    /// 0 normal, 1 silver, 2 gold, 4 iridium
    pub quality: i64,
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
    pub water_max: i64,
    /// the bait on a rod that takes it (`None` for anything else, the bamboo and training rods too)
    pub bait: Option<i64>,
    /// what a flavoured good was made of (a jelly's fruit, a smoked fish's fish): its bare id, or ""
    pub of: String,
}

impl Item {
    pub fn parse(v: &Value) -> Option<Item> {
        // (an empty stack is not an item, whatever slot it sits in)
        if v.is_null() || v["stack"].int_or(1) <= 0 && v["type"].s() == "object" {
            return None;
        }
        let id = v["id"].text();
        let kind = match v["type"].s() {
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
        let tool = Tool::parse(v["tool"].s()).or(if id.starts_with("(W)") { Some(Tool::Weapon) } else { None });
        Some(Item {
            slot: v["slot"].int(),
            id,
            name: v["name"].text(),
            kind,
            tool,
            stack: v["stack"].int_or(1),
            quality: v["quality"].int(),
            category: v["category"].int(),
            price: v["price"].int(),
            edibility: v["edibility"].int_or(-300),
            level: v["level"].int(),
            damage: v["damage"].int(),
            wear: v["wear"].int(),
            water: v["water"].int(),
            water_max: v["water_max"].int(),
            bait: v["bait"].as_i64().filter(|n| *n >= 0),
            of: v["of"].text(),
        })
    }

    /// Is this the flavoured good a want names as "<kind>:<flavour id>" (`SmokedFish:136`), or the plain thing a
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

    pub fn bare_id(&self) -> &str {
        bare(&self.id)
    }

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
