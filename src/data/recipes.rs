//! Cooking and crafting recipes: ingredients (an item id, or a category such as `-5` any egg), what they make, and
//! whether what the player carries is enough.

use std::collections::HashMap;

use serde_json::Value;

use crate::base::JsonExt;
use crate::world::item::bare;
use crate::world::World;

#[derive(Clone, Debug, PartialEq)]
pub struct Recipe {
    pub name: String,
    pub cooking: bool,
    /// (bare id or negative category, count)
    pub ingredients: Vec<(String, i64)>,
    /// the bare id it makes (`(BC)` items are flagged by `big`)
    pub yields: String,
    pub count: i64,
    pub big: bool,
    /// how it is learned: "default", "Farming 3", "f Robin 3" (friendship), "s" (bought) ...
    pub unlock: String,
}

impl Recipe {
    /// Is a category ingredient (negative id) met by an item of that category?
    pub fn matches(ingredient: &str, item_id: &str, category: i64) -> bool {
        if ingredient.starts_with('(') && !ingredient.starts_with("(O)") {
            return item_id == ingredient;
        }
        match ingredient.parse::<i64>() {
            Ok(n) if n < 0 => category == n || (n == -777 && item_id_is_wild_seed(item_id)),
            // (an ingredient is an object: the Recycling Machine `(BC)20` is no Leek `20`)
            _ => bare(item_id) == ingredient && (item_id.starts_with("(O)") || !item_id.starts_with('(')),
        }
    }

    /// How many of an ingredient the player carries.
    pub fn have(world: &World, ingredient: &str) -> i64 {
        world.items().filter(|i| Recipe::matches(ingredient, &i.id, i.category)).map(|i| i.stack).sum()
    }

    /// Ingredients still short: (ingredient, how many more).
    pub fn missing(&self, world: &World) -> Vec<(String, i64)> {
        self.ingredients.iter().filter_map(|(id, n)| {
            let short = n - Recipe::have(world, id);
            (short > 0).then(|| (id.clone(), short))
        }).collect()
    }

    /// Can it be made from what the player carries?
    pub fn makeable(&self, world: &World) -> bool {
        self.missing(world).is_empty()
    }

    /// The qualified id of what it makes.
    pub fn product(&self) -> String {
        if self.big {
            format!("(BC){}", self.yields)
        } else {
            format!("(O){}", self.yields)
        }
    }
}

/// Spring/summer/fall/winter wild seeds count as "any wild seed" (-777) in a few recipes.
fn item_id_is_wild_seed(id: &str) -> bool {
    matches!(bare(id), "495" | "496" | "497" | "498")
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Recipes {
    pub cooking: HashMap<String, Recipe>,
    pub crafting: HashMap<String, Recipe>,
}

fn parse_set(v: &Value, cooking: bool) -> HashMap<String, Recipe> {
    v.entries()
        .map(|(name, r)| {
            let recipe = Recipe {
                name: name.clone(),
                cooking,
                ingredients: r["ingredients"].list().iter().filter_map(|i| match i.list() {
                    [id, n, ..] => {
                        // (a machine as an ingredient keeps its prefix: `(BC)154` the Worm Bin is no `154` Sea Cucumber)
                        let text = id.text();
                        let id = if text.starts_with("(BC)") { text } else { bare(&text).to_string() };
                        Some((id, n.int_or(1)))
                    }
                    _ => None,
                }).collect(),
                yields: bare(&r["yields"].text()).to_string(),
                count: r["count"].int_or(1),
                big: r["big"].flag(),
                unlock: r["unlock"].text(),
            };
            (name.clone(), recipe)
        })
        .collect()
}

impl Recipes {
    pub fn parse(cooking: &Value, crafting: &Value) -> Recipes {
        Recipes { cooking: parse_set(cooking, true), crafting: parse_set(crafting, false) }
    }

    pub fn get(&self, name: &str, cooking: bool) -> Option<&Recipe> {
        if cooking {
            self.cooking.get(name)
        } else {
            self.crafting.get(name)
        }
    }

    /// The recipe that makes an item (crafting first).
    pub fn making(&self, id: &str) -> Option<&Recipe> {
        let b = bare(id);
        self.crafting.values().chain(self.cooking.values()).find(|r| r.yields == b && (r.big == id.starts_with("(BC)") || !id.starts_with('(')))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn ingredients_by_id_and_category() {
        let r = Recipes::parse(
            &json!({"Fried Egg": {"ingredients": [["-5", 1]], "yields": "194"}, "Salad": {"ingredients": [["20", 1], ["22", 1], ["419", 1]], "yields": "196"}}),
            &json!({"Chest": {"ingredients": [["388", 50]], "yields": "130", "big": true, "unlock": "default"}}),
        );
        let world = World::parse(&json!({"inventory": [
            {"slot": 0, "id": "(O)176", "name": "Egg", "type": "object", "stack": 2, "category": -5},
            {"slot": 1, "id": "(O)388", "name": "Wood", "type": "object", "stack": 30, "category": -16},
            {"slot": 2, "id": "(O)20", "name": "Leek", "type": "object", "stack": 1}
        ]}));
        assert!(r.get("Fried Egg", true).unwrap().makeable(&world));
        assert!(!Recipe::matches("20", "(BC)20", -9), "a machine is not an object of the same number");
        assert!(Recipe::matches("(BC)154", "(BC)154", -9) && !Recipe::matches("(BC)154", "(O)154", -4), "nor the other way about");
        let chest = r.get("Chest", false).unwrap();
        assert_eq!(chest.missing(&world), vec![("388".to_string(), 20)]);
        assert_eq!(chest.product(), "(BC)130");
        assert_eq!(r.get("Salad", true).unwrap().missing(&world).len(), 2);
        assert_eq!(r.making("(BC)130").unwrap().name, "Chest");
        assert_eq!(r.making("194").unwrap().name, "Fried Egg");
    }
}
