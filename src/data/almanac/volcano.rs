//! The Volcano Dungeon at the north end of Ginger Island: ten floors up to the forge, the dwarf's shop on the fifth.

use super::{Fact, Find, Foe, Offer, Page, Seller};

/// The volcano's rules.
const FACTS: [Fact; 14] = [
    ("the way in", "A cave on the volcano's south side, at the north end of the island; a river of lava lies before the dungeon, crossed on tiles cooled with the watering can (a steel can's five in a row do it in one go)."),
    ("the cooled way", "It lasts the day and is gone by morning, until the forge has once been reached: then a parrot builds a bridge for good for 5 walnuts."),
    ("floors", "Ten, each left by its doorway to the next; there are no ladders out, so the way back is the way come, a warp totem or the Return Scepter."),
    ("once a day", "A floor's monsters, stones and chests are set out once a day: leaving and coming back the same day brings nothing new."),
    ("the fifth floor", "The dwarf's shop (the Dwarvish Translation Guide is needed to trade), a pool to fill the can at, three crates and no monsters but a crate's sentry; a parrot there opens a way out to the Parrot Express for 5 walnuts."),
    ("the ninth floor", "It always holds a chest, far more often a rare one than the floors below (luck helps)."),
    ("the tenth floor", "The forge, where cinder shards put gems' powers into tools and weapons; a prismatic shard lies in a chest on the first visit; its southwest door leads back to the cave's gate, which stands open on every day after."),
    ("gates", "A doorway may be shut behind a gate with one to three dots: each turns green while its pressure pad, somewhere on the floor, is stood on."),
    ("mushroom floors", "Magma caps and false ones that wake when come near, and husks cut like grass: one in two hundred gives an ancient seed."),
    ("islands", "Pads, chests and stones may lie on islands in the lava, reached on tiles cooled with the can; nothing can be fished inside the dungeon."),
    ("walnuts", "Seventeen in all: five from rocks, five from monsters, five from crates (8% a crate until they are found), and one each from the first common and the first rare chest."),
    ("passing out", "At two in the morning the farmer wakes in the island's farmhouse (the farm's, while that one is unbuilt), 2,500g poorer."),
    ("a crate's seed", "The seed in two crates of a hundred goes by the date: carrot from winter 21 to spring 23, summer squash to summer 20, broccoli to fall 20, powdermelon to winter 20."),
    ("after Perfection", "A red monkey on the tenth floor gives a hat, and an ancient doll thrown into its lava a secret thing."),
];

/// The volcano's monsters.
const FOES: [Foe; 8] = [
    Foe::new("Dwarvish Sentry", 300, 18, "may come out of a broken crate; may drop gems"),
    Foe::new("False Magma Cap", 290, 15, "lies still like a rock crab; nearly always drops a magma cap, sometimes cinder shards"),
    Foe::new("Hot Head", 215, 18, "low on health or dead it is a bomb that soon bursts; may drop solar essence"),
    Foe::new("Lava Lurk", 220, 15, "four fireballs that pass through walls; hit only within two tiles of its pool's edge; may drop bone fragments or a dragon tooth"),
    Foe::new("Magma Sprite", 220, 15, "may drop a cinder shard"),
    Foe::new("Magma Sparker", 310, 15, "burns the farmer; may drop a cinder shard"),
    Foe::new("Magma Duggy", 380, 16, "may drop taro tubers, cinder shards or a mega bomb"),
    Foe::new("Tiger Slime", 415, 23, "may drop a tiger hat, ginger, taro tubers, pineapple seeds, a mango sapling or (with a slime hutch) its egg"),
];

/// What a common chest holds. (No golden coconut before one has been cracked: the rest are then one in six, the
/// weapons one in eighteen.)
const COMMON_CHEST: [Find; 9] = [
    Find::new("Cinder Shard", "(O)848", 3, 1.0 / 7.0),
    Find::new("Golden Coconut", "(O)791", 1, 1.0 / 7.0),
    Find::new("Taro Tuber", "(O)831", 8, 1.0 / 7.0),
    Find::new("Pineapple Seeds", "(O)833", 5, 1.0 / 7.0),
    Find::new("Protection Ring", "", 1, 1.0 / 7.0),
    Find::new("Soul Sapper Ring", "", 1, 1.0 / 7.0),
    Find::new("Dwarf Sword", "", 1, 1.0 / 21.0),
    Find::new("Dwarf Hammer", "", 1, 1.0 / 21.0),
    Find::new("Dwarf Dagger", "", 1, 1.0 / 21.0),
];

/// What a rare chest holds. (Before a golden coconut has been cracked the rest are one in eight, the weapons one in
/// twenty-four.)
const RARE_CHEST: [Find; 11] = [
    Find::new("Cinder Shard", "(O)848", 10, 1.0 / 9.0),
    Find::new("Mermaid Boots", "", 1, 1.0 / 9.0),
    Find::new("Dragonscale Boots", "", 1, 1.0 / 9.0),
    Find::new("Golden Coconut", "(O)791", 3, 1.0 / 9.0),
    Find::new("Phoenix Ring", "", 1, 1.0 / 9.0),
    Find::new("Hot Java Ring", "", 1, 1.0 / 9.0),
    Find::new("Deluxe Pirate Hat", "", 1, 1.0 / 9.0),
    Find::new("Ostrich Egg", "(O)289", 1, 1.0 / 9.0),
    Find::new("Dragontooth Cutlass", "", 1, 1.0 / 27.0),
    Find::new("Dragontooth Club", "", 1, 1.0 / 27.0),
    Find::new("Dragontooth Shiv", "", 1, 1.0 / 27.0),
];

/// What a metal crate holds (18% of them nothing; the crate nearest the dwarf holds a gold-starred magma cap four
/// times in five instead).
const CRATE: [Find; 20] = [
    Find::new("a Dwarvish Sentry, come to life", "", 1, 0.1886),
    Find::new("Amethyst", "(O)66", 1, 0.0686),
    Find::some("Coal", "(O)382", 1, 2, 0.0686),
    Find::some("Copper Ore", "(O)378", 2, 5, 0.0686),
    Find::some("Gold Ore", "(O)384", 1, 3, 0.0686),
    Find::some("Hardwood", "(O)709", 2, 5, 0.0686),
    Find::some("Iron Ore", "(O)380", 2, 5, 0.0686),
    Find::some("Omni Geode", "(O)749", 1, 2, 0.0329),
    Find::some("Cave Carrot", "(O)78", 1, 2, 0.024),
    Find::new("Emerald", "(O)60", 1, 0.024),
    Find::new("Ruby", "(O)64", 1, 0.024),
    Find::new("Topaz", "(O)68", 1, 0.024),
    Find::some("the season's seed (carrot, summer squash, broccoli or powdermelon)", "", 2, 3, 0.02),
    Find::new("Cinder Shard", "(O)848", 1, 0.0089),
    Find::new("Curiosity Lure", "(O)856", 1, 0.0089),
    Find::new("Diamond", "(O)72", 1, 0.0089),
    Find::new("Iridium Ore", "(O)386", 1, 0.0089),
    Find::some("Pineapple Seeds", "(O)833", 1, 2, 0.0089),
    Find::some("Taro Tuber", "(O)831", 1, 3, 0.0089),
    Find::new("Warp Totem: Farm or Warp Totem: Island (each)", "", 1, 0.0089),
];

/// What a crate that held something may hold besides.
const CRATE_EXTRA: [Find; 5] = [
    Find::new("Golden Walnut (five in all)", "(O)73", 1, 0.10),
    Find::some("Qi Bean (while Qi's Crop runs)", "(O)890", 1, 2, 0.05),
    Find::new("a cosmetic thing", "", 1, 0.003),
    Find::new("Golden Animal Cracker (with the Farming mastery; more on a lucky day)", "(O)GoldenAnimalCracker", 1, 0.0015),
    Find::new("a skill book", "", 1, 0.0009),
];

/// The dwarf's shop on the fifth floor.
pub const DWARF: Seller = Seller {
    name: "Volcano Dwarf",
    location: "VolcanoDungeon5",
    open: 600,
    close: 2600,
    shut: &[],
    note: "trades only with a farmer who has the Dwarvish Translation Guide; one of the two dishes a day",
    offers: &[
        Offer::barter("Cinderclown Shoes", "", "Cinder Shard", "(O)848", 100),
        Offer::barter("The Diamond Hunter", "", "Diamond", "(O)72", 10),
        Offer::gold("Cherry Bomb", "(O)286", 450),
        Offer::gold("Bomb", "(O)287", 1_000),
        Offer::gold("Mega Bomb", "(O)288", 1_600),
        Offer::gold("Roots Platter", "(O)244", 1_200).noted("one day in two"),
        Offer::gold("Super Meal", "(O)237", 1_200).noted("one day in two"),
        Offer::gold("Pink Bow", "", 10_000),
        Offer::gold("Warp Totem: Island Recipe", "", 10_000).limited(1),
        Offer::gold("Ginger Ale Recipe", "", 1_000).limited(1),
    ],
};

/// The Volcano Dungeon.
pub const VOLCANO: Page = Page {
    name: "Volcano Dungeon",
    facts: &FACTS,
    sellers: &[&DWARF],
    foes: &FOES,
    finds: &[("a common chest", &COMMON_CHEST), ("a rare chest", &RARE_CHEST), ("a metal crate", &CRATE), ("a crate, besides", &CRATE_EXTRA)],
    dishes: &[],
    orders: &[],
};

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn chests_and_crates_add_up() {
        let total = |finds: &[Find]| finds.iter().map(|f| f.chance).sum::<f64>();
        assert!((total(&COMMON_CHEST) - 1.0).abs() < 1e-9, "{}", total(&COMMON_CHEST));
        assert!((total(&RARE_CHEST) - 1.0).abs() < 1e-9, "{}", total(&RARE_CHEST));
        // (a crate: eighteen in a hundred hold nothing, and the two totems share a line)
        assert!((total(&CRATE) + 0.0089 + 0.18 - 1.0).abs() < 0.005, "{}", total(&CRATE));
        assert_eq!(VOLCANO.foes.len(), 8);
    }

    #[test]
    fn the_dwarfs_bombs_cost_what_the_cavern_page_says() {
        let cavern = super::super::desert::SKULL_CAVERN.facts.iter().find(|(heading, _)| *heading == "explosives").map(|(_, fact)| *fact).unwrap_or("");
        for (id, gold) in [("(O)286", "450g"), ("(O)287", "1,000g"), ("(O)288", "1,600g")] {
            assert!(DWARF.offer(id).is_some() && cavern.contains(gold), "{id} at {gold}");
        }
    }
}
