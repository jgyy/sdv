//! What the farmer wears beyond boots (`bot::meals::wear` puts boots on): the two best rings had, a hat, and a
//! trinket once combat mastery gives its slot. Rings, hats and trinkets lie in the chests (they are neither shipped
//! nor thrown away); the better ones are fetched in the morning and put on as soon as they are carried.

use crate::world::{Item, ItemKind, World};

/// Rings, best first, for a farmer who mines, fights and forages: the iridium band (light, reach and a tenth more
/// strength), then what keeps him alive and quick.
pub const RINGS: [&str; 30] = [
    "(O)527", "(O)888", "(O)811", "(O)522", "(O)859", "(O)863", "(O)524", "(O)810", "(O)887", "(O)862", "(O)861", "(O)839", "(O)860", "(O)526", "(O)534", "(O)533", "(O)532", "(O)531", "(O)530", "(O)529", "(O)523",
    "(O)521", "(O)519", "(O)517", "(O)525", "(O)520", "(O)518", "(O)516", "(O)528", "(O)880",
];

/// Where a ring stands in [`RINGS`] (lower is better; unknown rings last).
pub fn rank(id: &str) -> usize {
    RINGS.iter().position(|r| *r == id).unwrap_or(RINGS.len())
}

/// Is this a trinket (combat mastery's slot)?
pub fn trinket(item: &Item) -> bool {
    item.id.starts_with("(TR)")
}

/// The hand to put a carried ring on, if it is better than what that hand wears: an empty hand first, else the hand
/// with the worse ring. ("left" / "right")
pub fn ring_hand(world: &World, ring: &Item) -> Option<&'static str> {
    let worn = &world.player.rings;
    let left = worn.first().map(String::as_str).unwrap_or("");
    let right = worn.get(1).map(String::as_str).unwrap_or("");
    // (never a second of a ring already worn: two of a kind do not add up for most)
    if left == ring.id || right == ring.id {
        return None;
    }
    if left.is_empty() {
        return Some("left");
    }
    if right.is_empty() {
        return Some("right");
    }
    let r = rank(&ring.id);
    let (worse, hand) = if rank(left) >= rank(right) { (rank(left), "left") } else { (rank(right), "right") };
    (r < worse).then_some(hand)
}

/// What to fetch from the chests to wear: the best rings better than those worn (two at most), a hat when none is
/// worn, a trinket when one can be and none is. (Bare ids for `Fetch`.)
pub fn to_fetch(world: &World, stored: &[Item]) -> Vec<(String, i64)> {
    let mut out: Vec<(String, i64)> = Vec::new();
    let carried = |id: &str| world.items().any(|i| i.id == id);
    let mut rings: Vec<&Item> = stored.iter().filter(|i| i.kind == ItemKind::Ring && !carried(&i.id)).collect();
    rings.sort_by_key(|i| rank(&i.id));
    rings.dedup_by(|a, b| a.id == b.id);
    let mut worn: Vec<usize> = world.player.rings.iter().map(|r| if r.is_empty() { usize::MAX } else { rank(r) }).collect();
    while worn.len() < 2 {
        worn.push(usize::MAX);
    }
    worn.sort();
    for ring in rings.iter().take(2) {
        // (better than the worse of the two worn)
        let worse = *worn.last().unwrap_or(&usize::MAX);
        if rank(&ring.id) < worse && !world.player.rings.contains(&ring.id) {
            out.push((crate::world::item::bare(&ring.id).to_string(), 1));
            worn.pop();
            worn.insert(0, rank(&ring.id));
        }
    }
    if world.player.hat.is_empty() && !world.items().any(|i| i.kind == ItemKind::Hat) {
        if let Some(hat) = stored.iter().find(|i| i.kind == ItemKind::Hat) {
            out.push((crate::world::item::bare(&hat.id).to_string(), 1));
        }
    }
    if world.player.trinket_slot && world.player.trinket.is_empty() && !world.items().any(trinket) {
        if let Some(t) = stored.iter().find(|i| trinket(i)) {
            out.push((crate::world::item::bare(&t.id).to_string(), 1));
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rings_rank_the_iridium_band_first_and_fill_empty_hands() {
        assert!(rank("(O)527") < rank("(O)517"));
        let mut world = World::default();
        world.player.rings = vec!["(O)517".to_string(), String::new()];
        let ring = |id: &str| Item::parse(&serde_json::json!({"slot": 3, "id": id, "name": "a ring", "type": "ring"})).unwrap();
        let ruby = ring("(O)534");
        assert_eq!(ring_hand(&world, &ruby), Some("right"), "an empty hand first");
        world.player.rings = vec!["(O)517".to_string(), "(O)529".to_string()];
        assert_eq!(ring_hand(&world, &ruby), Some("left"), "then over the worse ring (glow ring ranks below amethyst)");
        let small = ring("(O)516");
        assert_eq!(ring_hand(&world, &small), None, "not over better rings");
    }
}
