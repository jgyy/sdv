//! The Calico Desert: Sandy's Oasis, the casino behind it, the Desert Trader and the Skull Cavern.

use super::When::{Even, Odd, Weekday};
use super::{Dish, Fact, Find, Foe, Offer, Page, Price, Seller};
use crate::world::Season;

/// Gold one Qi coin costs at the casino's machine (a thousand gold a hundred coins; coins are never changed back).
pub const COIN_GOLD: i64 = 10;

/// What the desert's forage is: a coconut or a cactus fruit, half and half, the year round.
const FORAGE: [Find; 2] = [Find::new("Coconut", "(O)88", 1, 0.5), Find::new("Cactus Fruit", "(O)90", 1, 0.5)];

/// What the desert's artifact spots give.
const SPOTS: [Find; 7] = [
    Find::some("Clay", "(O)330", 1, 3, 0.48),
    Find::new("Lost Book (Mixed Seeds once every book is found)", "(O)102", 1, 0.20),
    Find::some("Stone", "(O)390", 1, 3, 0.16),
    Find::new("Palm Fossil", "(O)588", 1, 0.07),
    Find::new("Golden Relic", "(O)125", 1, 0.06),
    Find::new("Secret Note (unseen, with the Magnifying Glass; at most)", "", 1, 0.04),
    Find::new("Golden Mask", "(O)124", 1, 0.03),
];

/// What bites in the desert: the pond in the northwest, and the pool on the southern edge.
const WATERS: [Find; 4] = [
    Find::new("Sandfish (the pond, 6:00 to 20:00)", "(O)164", 1, 1.0),
    Find::new("Scorpion Carp (the pond, 6:00 to 20:00)", "(O)165", 1, 1.0),
    Find::new("Green Algae (the pond)", "(O)153", 1, 1.0),
    Find::new("Pyramid Decal (the southern pool)", "", 1, 0.10),
];

/// The desert's rules.
const DESERT_FACTS: [Fact; 9] = [
    ("the way there", "The bus runs once the Vault's bundles are done (or Joja's bus repair is bought for 40,000g)."),
    ("warping", "A desert totem and the Desert Obelisk both set the farmer down at the warp statue south of the Desert Trader, about four hours before Pam drives; the bus stands in the desert for the way home whenever the farmer has warped in."),
    ("weather", "It is always sunny and the seasons are all the same."),
    ("festival", "The Desert Festival is held from spring 15 to 17; the sand dragon is not to be had then."),
    ("forage", "Two things a night on average, on 923 of the map's 3,000 tiles."),
    ("artifact spots", "One a night on average (1.4 in winter), on 1,229 of the map's tiles; snow yams, winter roots and rice shoots are never dug up here."),
    ("trees", "The palms cannot be tapped and drop no seed; maple, oak, pine and mahogany can be planted all over the desert, and grow there in winter too without tree fertilizer."),
    ("fishing", "The pond in the northwest holds the sandfish and the scorpion carp; the pool on the southern edge counts as land, so what is caught there is of the least quality."),
    ("the casino", "Behind the Oasis, past the bouncer once \"The Mysterious Qi\" is done: slot machines, CalicoJack at stakes of 100 and of 1,000 coins, a terminal of the farmer's statistics, and a man who sells Statues Of Endless Fortune."),
];

/// Sandy's Oasis.
pub const OASIS: Seller = Seller {
    name: "Oasis",
    location: "SandyHouse",
    open: 900,
    close: 2350,
    shut: &[(Season::Spring, 15, 17)],
    note: "Sandy's shop; open on festival days but the Desert Festival's; shut from 13:00 on fall 15, her birthday; the Key To The Town does not open it",
    offers: &[
        Offer::gold("Cactus Seeds", "(O)802", 150),
        Offer::gold("Rhubarb Seeds", "(O)478", 100),
        Offer::gold("Starfruit Seeds", "(O)486", 400),
        Offer::gold("Beet Seeds", "(O)494", 20),
        Offer::gold("Seasonal Plant", "", 100),
        Offer::gold("Random shirt", "", 1_000),
        Offer::gold("Mannequin (M)", "", 12_000),
        Offer::gold("Mannequin (F)", "", 12_000),
        Offer::gold("Coat Stand", "", 2_000),
        Offer::gold("Clothesline", "", 5_000),
        Offer::gold("Wall Cactus", "", 700),
        Offer::gold("Farmer Pants", "", 1_000),
        Offer::gold("Shorts", "", 1_000),
        Offer::gold("Long Dress", "", 1_000),
        Offer::gold("Skirt", "", 1_000),
        Offer::gold("Pleated Skirt", "", 1_000),
        Offer::gold("Coconut", "(O)88", 200).on(Weekday(1)).limited(10),
        Offer::gold("Large Cottage Rug", "", 2_000).on(Weekday(1)),
        Offer::gold("Cactus Fruit", "(O)90", 150).on(Weekday(2)),
        Offer::gold("Wall Sconce", "", 500).on(Weekday(2)).noted("some Tuesdays"),
        Offer::gold("Omni Geode", "(O)749", 500).on(Weekday(3)).limited(3),
        Offer::gold("'Jade Hills Extended'", "", 5_000).on(Weekday(3)),
        Offer::gold("Deluxe Speed-Gro", "(O)466", 80).on(Weekday(4)),
        Offer::gold("Old World Rug", "", 2_500).on(Weekday(4)),
        Offer::gold("Honey", "(O)340", 200).on(Weekday(5)),
        Offer::gold("Large Green Rug", "", 2_500).on(Weekday(5)),
        Offer::gold("Quality Retaining Soil", "(O)371", 200).on(Weekday(6)),
        Offer::gold("Wall Sconce", "", 500).on(Weekday(6)),
        Offer::gold("Ice Cream", "(O)233", 240).on(Weekday(7)),
        Offer::gold("Large Brown Couch", "", 3_000).on(Weekday(7)),
    ],
};

/// The casino's store, and the man beside the coin machine.
pub const CASINO: Seller = Seller {
    name: "Casino",
    location: "Club",
    open: 900,
    close: 2350,
    shut: &[],
    note: "through the Oasis's back door; never shut; its store takes Qi coins, bought at the machine beside Mr. Qi at 1,000g a hundred",
    offers: &[
        Offer::new("'Primal Motion'", "", Price::Coins(5_000)),
        Offer::new("'Burnt Offering'", "", Price::Coins(4_000)),
        Offer::new("'Highway 89'", "", Price::Coins(4_000)),
        Offer::new("'Spires'", "", Price::Coins(3_000)),
        Offer::new("Top Hat", "", Price::Coins(8_000)),
        Offer::new("Rarecrow #3", "(BC)126", Price::Coins(10_000)),
        Offer::new("Hardwood Fence", "(O)298", Price::Coins(100)).limited(20),
        Offer::new("Magnet", "(O)703", Price::Coins(1_000)).limited(20),
        Offer::new("Warp Totem: Farm", "(O)688", Price::Coins(1_000)).limited(20),
        Offer::new("Modern Double Bed", "", Price::Coins(8_000)),
        Offer::new("Fireworks (Red)", "(O)893", Price::Coins(200)).limited(20),
        Offer::new("Fireworks (Purple)", "(O)894", Price::Coins(200)).limited(20),
        Offer::new("Fireworks (Green)", "(O)895", Price::Coins(200)).limited(20),
        Offer::new("Wallpaper", "", Price::Coins(10_000)),
        Offer::new("Wallpaper (the dear one)", "", Price::Coins(100_000)),
        Offer::new("Flooring", "", Price::Coins(100_000)),
        Offer::gold("Statue Of Endless Fortune", "(BC)127", 1_000_000).noted("from the man in the upper right corner, for gold"),
    ],
};

/// The Desert Trader's tent.
pub const DESERT_TRADER: Seller = Seller {
    name: "Desert Trader",
    location: "Desert",
    open: 600,
    close: 2600,
    shut: &[(Season::Winter, 15, 17)],
    note: "the tent in the east of the desert; takes no gold, only barter; away at the Night Market, where a cup of coffee a night is given for nothing",
    offers: &[
        Offer::barter("Artifact Trove", "(O)275", "Omni Geode", "(O)749", 5),
        Offer::barter("Warp Totem: Desert", "(O)261", "Omni Geode", "(O)749", 3),
        Offer::barter("Triple Shot Espresso", "(O)253", "Diamond", "(O)72", 1),
        Offer::barter("Spicy Eel", "(O)226", "Ruby", "(O)64", 1),
        Offer::barter("Mega Bomb", "(O)288", "Iridium Ore", "(O)386", 5),
        Offer::barter("Bomb", "(O)287", "Quartz", "(O)80", 5),
        Offer::barter("Warp Totem: Desert Recipe", "", "Iridium Bar", "(O)337", 10),
        Offer::barter("Butterfly Hutch", "", "Bat Wing", "(O)767", 200),
        Offer::barter("Green Turban", "", "Omni Geode", "(O)749", 50),
        Offer::barter("Birch Double Bed", "", "Pearl", "(O)797", 1),
        Offer::barter("Midnight Beach Bed", "", "Iridium Bar", "(O)337", 15),
        Offer::barter("Midnight Beach Double Bed", "", "Iridium Bar", "(O)337", 30),
        Offer::barter("Dark Piano", "", "Coal", "(O)382", 999),
        Offer::barter("Hay", "(O)178", "Omni Geode", "(O)749", 1).times(3).on(Weekday(1)),
        Offer::barter("Fiber", "(O)771", "Stone", "(O)390", 5).on(Weekday(2)),
        Offer::barter("Cloth", "(O)428", "Aquamarine", "(O)62", 3).on(Weekday(3)),
        Offer::barter("Magic Rock Candy", "(O)279", "Prismatic Shard", "(O)74", 3).on(Weekday(4)).limited(1),
        Offer::barter("Cheese", "(O)424", "Emerald", "(O)60", 1).on(Weekday(5)),
        Offer::barter("Spring Seeds", "(O)495", "Summer Seeds", "(O)496", 2).on(Weekday(6)),
        Offer::barter("Summer Seeds", "(O)496", "Fall Seeds", "(O)497", 2).on(Weekday(6)),
        Offer::barter("Fall Seeds", "(O)497", "Winter Seeds", "(O)498", 2).on(Weekday(6)),
        Offer::barter("Winter Seeds", "(O)498", "Spring Seeds", "(O)495", 2).on(Weekday(6)),
        Offer::barter("Staircase", "(BC)71", "Jade", "(O)70", 1).on(Weekday(7)),
        Offer::barter("Magic Turban", "", "Omni Geode", "(O)749", 333).on(Even),
        Offer::barter("Magic Cowboy Hat", "", "Omni Geode", "(O)749", 333).on(Odd),
        Offer::barter("Void Ghost Pendant", "", "Void Essence", "(O)769", 200).noted("with Krobus at his last heart, the farmer unmarried and the house enlarged"),
    ],
};

/// The Calico Desert.
pub const DESERT: Page = Page {
    name: "Calico Desert",
    facts: &DESERT_FACTS,
    sellers: &[&OASIS, &CASINO, &DESERT_TRADER],
    foes: &[],
    finds: &[("forage", &FORAGE), ("artifact spots", &SPOTS), ("fishing", &WATERS)],
    dishes: &[],
    orders: &[],
};

/// The cavern's rules.
const CAVERN_FACTS: [Fact; 12] = [
    ("the way in", "In the northwest of the desert, behind a door the Skull Key opens."),
    ("floors", "There is no last floor and no elevator: every visit starts at the first floor, and every floor has a ladder out at its start."),
    ("shafts", "A fifth of the ladders that breaking rocks turns up are shafts, which drop 3 to 8 floors (one time in ten 5 to 15) for three health a floor; luck brings more ladders and shafts, not longer drops."),
    ("time", "An hour of the game lasts 54 seconds here against 43 elsewhere, so a day goes a quarter further (and a buff a fifth less far by the clock); the prehistoric floors keep the usual time."),
    ("iridium", "Iridium ore grows commoner with every floor, fast from floor 10 to floor 100; going down quickly pays better than clearing floors."),
    ("passing out", "Out of health, the farmer wakes at Harvey's that day, 1,000g and several things poorer; at two in the morning it costs 1,000g or a tenth of the purse, whichever is less."),
    ("Qi's Challenge", "Reaching floor 25 brings 10,000g by the next day's mail."),
    ("treasure rooms", "From floor 10 on a floor is a treasure room with a chance of 1% plus a tenth of the day's luck plus 1% for every point of luck buff; floor 100 always has a chest, floor 200 two, floor 300 three."),
    ("prehistoric floors", "About 2.2% of the floors from the seventh down: Pepper Rexes, dinosaur eggs and fiddlehead ferns, an ancient seed now and then from the foliage; every monster must die before the ladder shows."),
    ("explosives", "The Dwarf sells cherry bombs at 450g, bombs at 1,000g and mega bombs at 1,600g; the Adventurer's Guild explosive ammo at 300g; a mummy knocked down stays down only for a bomb (or a Crusader's blade)."),
    ("staircases", "A staircase skips a floor and 999 of them fit a slot: the Desert Trader gives one for a jade on Sundays, and crystalariums grow jade."),
    ("hard mode", "The statue at the entrance (after \"Skull Cavern Invasion\" is once done) and that order itself each add a level of difficulty: stronger monsters, 2% more of them, 0.1% more radioactive ore and more diamonds and prismatic shards from the fallen."),
];

/// The cavern's monsters.
const CAVERN_FOES: [Foe; 16] = [
    Foe::new("Armored Bug", 1, 8, "dies only to a blade with the Bug Killer enchantment"),
    Foe::new("Big Slime", 60, 5, "purple here; may split into small slimes"),
    Foe::new("Purple Slime", 410, 28, "can drop iridium ore and bars"),
    Foe::new("Lava Bat", 80, 15, "floors 20 and 40 only, unless those are mummy floors; flies"),
    Foe::new("Mummy", 260, 30, "mummy floors; rises again unless bombed once down; drops solar essence, sometimes cloth"),
    Foe::new("Serpent", 150, 23, "fast, flying, everywhere; drops void essence, sometimes spicy eel and bombs"),
    Foe::new("Iridium Bat", 300, 30, "from floor 51 and on prehistoric floors; drops iridium ore and solar essence"),
    Foe::new("Iridium Crab", 240, 15, "from floor 26, not on mummy floors; can drop iridium ore and crab cakes"),
    Foe::new("Carbon Ghost", 190, 25, "mummy floors; drops omni geodes, sometimes refined quartz"),
    Foe::new("Pepper Rex", 300, 15, "prehistoric floors; breathes fire; drops a dinosaur egg or a prehistoric artifact"),
    Foe::new("Mutant Fly", 66, 12, "prehistoric floors"),
    Foe { name: "Armored Bug (dangerous)", health: (250, 250), damage: (20, 27), note: "hard mode only" },
    Foe { name: "Mummy (dangerous)", health: (445, 445), damage: (38, 55), note: "hard mode only" },
    Foe { name: "Royal Serpent", health: (300, 1_050), damage: (32, 48), note: "hard mode only" },
    Foe { name: "Purple Slime (dangerous)", health: (403, 403), damage: (20, 30), note: "hard mode only" },
    Foe { name: "Squid Kid (dangerous)", health: (250, 250), damage: (22, 32), note: "hard mode only" },
];

/// The dishes and drinks with buffs for the cavern. A new dish's buffs replace the last one's; coffee, triple shot
/// espresso and ginger ale stack with a dish (not with each other).
const CAVERN_DISHES: [Dish; 19] = [
    ("Autumn's Bounty", "(O)235", "Foraging +2, Defense +2"),
    ("Coffee", "(O)395", "Speed +1"),
    ("Crab Cakes", "(O)732", "Speed +1, Defense +1"),
    ("Cranberry Sauce", "(O)238", "Mining +2"),
    ("Eggplant Parmesan", "(O)231", "Mining +1, Defense +3"),
    ("Fried Eel", "(O)225", "Luck +1"),
    ("Fried Mushroom", "(O)205", "Attack +2"),
    ("Ginger Ale", "(O)903", "Luck +1"),
    ("Lucky Lunch", "(O)204", "Luck +3"),
    ("Magic Rock Candy", "(O)279", "Mining +2, Luck +5, Speed +1, Defense +5, Attack +5"),
    ("Maple Bar", "(O)731", "Farming +1, Fishing +1, Mining +1"),
    ("Miner's Treat", "(O)243", "Mining +3, Magnetism +32"),
    ("Pepper Poppers", "(O)215", "Speed +1, Farming +2"),
    ("Pumpkin Soup", "(O)236", "Luck +2, Defense +2"),
    ("Roots Platter", "(O)244", "Attack +3"),
    ("Spicy Eel", "(O)226", "Luck +1, Speed +1"),
    ("Stuffing", "(O)239", "Defense +2"),
    ("Super Meal", "(O)237", "Speed +1, Max Energy +40"),
    ("Triple Shot Espresso", "(O)253", "Speed +1"),
];

/// The Skull Cavern.
pub const SKULL_CAVERN: Page = Page { name: "Skull Cavern", facts: &CAVERN_FACTS, sellers: &[], foes: &CAVERN_FOES, finds: &[], dishes: &CAVERN_DISHES, orders: &[] };

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_cavern_and_its_dishes() {
        assert!(CAVERN_DISHES.iter().all(|(name, id, buffs)| !name.is_empty() && id.starts_with("(O)") && buffs.contains('+')));
        // (the speed drinks the bot already takes are among them)
        for id in crate::plan::speed::DRINKS {
            assert!(CAVERN_DISHES.iter().any(|(_, dish, buffs)| dish.ends_with(id) && buffs.contains("Speed")), "{id}");
        }
        assert!(SKULL_CAVERN.foes.iter().any(|f| f.name == "Iridium Bat" && f.health == (300, 300)));
        assert!(SKULL_CAVERN.facts.iter().any(|(heading, fact)| *heading == "time" && fact.contains("54 seconds")));
    }

    #[test]
    fn a_hundred_coins_for_a_thousand_gold() {
        assert_eq!(COIN_GOLD * 100, 1_000);
        assert_eq!(CASINO.offer("(O)688").and_then(|o| o.price.gold()), Some(10_000));
        assert!(DESERT_TRADER.offers.iter().all(|o| matches!(o.price, Price::Barter(..))), "the trader takes no gold");
        assert!(OASIS.offers.iter().all(|o| matches!(o.price, Price::Gold(_))));
        assert_eq!(FORAGE.iter().map(|f| f.chance).sum::<f64>(), 1.0);
        assert!(SPOTS.iter().map(|f| f.chance).sum::<f64>() <= 1.04 + 1e-9);
        assert_eq!(DESERT.sellers.len(), 3);
        assert_eq!(WATERS.len(), 4);
    }
}
