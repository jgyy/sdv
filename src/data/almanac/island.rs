//! Ginger Island: its four sides, the resort's bar, the Island Trader, Professor Snail's field office and Mr. Qi's
//! Walnut Room.

use super::When::{Even, SeasonEnd, Weekday};
use super::{Fact, Find, Offer, Order, Page, Price, Seller};

/// What Willy's boat costs, there and back (the way back alone is free).
pub const BOAT_FARE: i64 = 1_000;

/// The tiles of Island West that take a crop and can be walked to, by where they lie: 879 in all. (Thirty-three more
/// lie above Mr. Qi's room, out of reach.) Any crop grows there in any season, and no crow comes.
pub const WEST_TILES: [(&str, i64); 7] = [
    ("the main farmland", 777),
    ("the land west of the river", 51),
    ("the patches round the pond", 42),
    ("the patch by the Parrot Express, north of the farm", 5),
    ("the two ends of the suspension bridge", 2),
    ("the tile hidden in the Tiger Slime Grove", 1),
    ("the tile hidden near the Parrot Express", 1),
];

/// The tiles of Island West that take a crop, all told.
pub fn west_tiles() -> i64 {
    WEST_TILES.iter().map(|(_, n)| n).sum()
}

/// The island's rules.
const ISLAND_FACTS: [Fact; 19] = [
    ("the way there", "Willy's boat, once mended in his back room: 1,000g a ticket with the way back, which is free at any hour from the dock on the southern beach."),
    ("warping", "An island totem and the Island Obelisk set the farmer down on Island South; it is the only way there while Willy's shop is shut."),
    ("coming home", "The boat lands in Willy's shop; on a festival day at the bus stop, or on the bridge to the beach when the festival is held there."),
    ("seasons", "As under the greenhouse's glass, any crop grows on the island in any season, and its fish do not go by the season; the island's weather is its own, and the television tells it."),
    ("the parrots", "The golden walnuts open the island: the turtle before Island West 10, the farmhouse 20, its mailbox 5, the farm obelisk 20, the beach resort 20, the Island Trader 10, the dig site's bridge 10, the Parrot Express 10, the volcano's bridge 5 and the exit from its fifth floor 5."),
    ("Island South", "The dock, the resort's ruins and three ways on: east at once, north once Leo's parrot has had its walnut, west for 10 walnuts."),
    ("the resort", "Built for 20 walnuts once the farmhouse stands: villagers come from 11:00 to 18:00 on dry days that are no festival, and Gus keeps a bar on the days he comes; the lever between the changing rooms shuts it."),
    ("the pirates", "They are in the cove on the island's southeast after 20:00 on dry, even days: darts for walnuts (three wins), and a mead a day for a farmer in a pirate's hat or eye patch."),
    ("the mermaid", "On rainy days she sits on the rock off the southeast shore; flute blocks tuned to the stones on the beach (a large stone five, a small one one) and played from left to right bring 5 walnuts."),
    ("the gem birds", "On rainy days one sits in one of the island's four sides and leaves its gem; the four gems set on the shrine's pedestals east of the jungle bring 5 walnuts. A rain totem used on the island brings the next day's bird."),
    ("Island East", "The jungle, where fiddlehead ferns grow, Leo's hut, the banana shrine and a parcel of three tent kits."),
    ("Island North", "The Island Trader, the field office, the dig site across its bridge (stones, bone and clay nodes, mahogany seeds every day), the mushroom cave above it and the volcano at the far end."),
    ("the island farm", "Sprinklers stand and fruit trees grow there; its house has a kitchen, a bed and a shipping bin, and the farm obelisk beside it warps home."),
    ("the Gourmand Frog", "In the cave at the farm's northeast corner he asks for three crops grown on the island's farm, one after another, and gives walnuts for each."),
    ("Island West", "A river cuts it from north to south under three plank bridges: the farm, the frog, the Parrot Express and the shipwreck to its east; the pond, Birdie's hut, the whack-a-mole, Qi's room, the Tiger Slime Grove and the crystals' cave to its west."),
    ("the tide pools", "Sea urchins and coral lie in the pools of the southwestern beach; the mussel stones of the southeast are mined for mussels."),
    ("the Parrot Express", "For 10 walnuts paid at its stop north of the farm it carries the farmer between the volcano, the farm, the dig site (once its bridge is mended), the jungle and the docks."),
    ("fresh and salt water", "On Island West the southernmost plank bridge divides them: the sea to the south and west, fresh water in the pond and the river north of that bridge."),
    ("the forge's lava", "Lava eels (and trash, and one painting) are caught on the volcano's tenth floor at any hour."),
];

/// What bites in the island's waters, each with the hours it does.
const WATERS: [Find; 14] = [
    Find::new("Blue Discus (the north's river, Island West's fresh water; all day)", "(O)838", 1, 1.0),
    Find::new("Midnight Carp (the same waters)", "(O)269", 1, 1.0),
    Find::new("Tilapia (the same waters)", "(O)701", 1, 1.0),
    Find::new("Flounder (the sea: south, southeast, west and the cove)", "(O)267", 1, 1.0),
    Find::new("Lionfish (the sea of the south, southeast and west; all day)", "(O)837", 1, 1.0),
    Find::new("Pufferfish (the sea, sunny days only)", "(O)128", 1, 1.0),
    Find::new("Super Cucumber (the sea)", "(O)155", 1, 1.0),
    Find::new("Tuna (the sea)", "(O)130", 1, 1.0),
    Find::new("Octopus (the sea of Island West)", "(O)149", 1, 1.0),
    Find::new("Stingray (the pirates' cove alone; all day)", "(O)836", 1, 1.0),
    Find::new("Gourmand Statue (the pirates' cove, once)", "", 1, 1.0),
    Find::new("Lava Eel (the forge)", "(O)162", 1, 1.0),
    Find::new("Fossilized Spine (the dig site's river)", "(O)821", 1, 0.10),
    Find::new("Snake Skull (the waters of Island West)", "(O)825", 1, 0.10),
];

/// Gus's bar at the beach resort.
pub const RESORT_BAR: Seller = Seller {
    name: "Beach Resort Bar",
    location: "IslandSouth",
    open: 1100,
    close: 1800,
    shut: &[],
    note: "on the days Gus visits the resort (dry days that are no festival)",
    offers: &[
        Offer::gold("Piña Colada", "(O)873", 600),
        Offer::gold("Beer", "(O)346", 500),
        Offer::gold("Pale Ale", "(O)303", 1_000),
        Offer::gold("Mead", "(O)459", 800),
        Offer::gold("Cranberry Candy", "(O)612", 400),
        Offer::gold("Mango Wine", "(O)348", 5_000),
        Offer::gold("Tropical Curry Recipe", "", 2_000),
    ],
};

/// The Island Trader's stand.
pub const ISLAND_TRADER: Seller = Seller {
    name: "Island Trader",
    location: "IslandNorth",
    open: 600,
    close: 2600,
    shut: &[],
    note: "the bluebird's stand, for 10 walnuts once the island's farmhouse stands; takes no gold, only barter",
    offers: &[
        Offer::barter("Warp Totem: Farm", "(O)688", "Taro Root", "(O)830", 5),
        Offer::barter("Taro Tuber", "(O)831", "Bone Fragment", "(O)881", 2),
        Offer::barter("Pineapple Seeds", "(O)833", "Magma Cap", "(O)851", 1),
        Offer::barter("Golden Coconut", "(O)791", "Coconut", "(O)88", 10).noted("once a golden coconut has been cracked"),
        Offer::barter("Tropical TV", "", "Taro Root", "(O)830", 30),
        Offer::barter("Jungle Torch", "", "Cinder Shard", "(O)848", 5),
        Offer::barter("Banana Sapling", "(O)69", "Dragon Tooth", "(O)852", 5),
        Offer::barter("Mango Sapling", "(O)835", "Mussel", "(O)719", 75),
        Offer::barter("Wild Double Bed", "", "Cinder Shard", "(O)848", 100),
        Offer::barter("Tropical Bed", "", "Ginger", "(O)829", 20),
        Offer::barter("Mahogany Seed", "(O)292", "Stingray", "(O)836", 1),
        Offer::barter("Luau Skirt", "", "Taro Root", "(O)830", 50),
        Offer::barter("Banana Pudding Recipe", "", "Bone Fragment", "(O)881", 30),
        Offer::barter("Deluxe Retaining Soil Recipe", "", "Cinder Shard", "(O)848", 50),
        Offer::barter("Tropical Chair", "", "Lionfish", "(O)837", 1).on(Even),
        Offer::barter("Small Cap", "", "Taro Root", "(O)830", 30).on(Weekday(1)),
        Offer::barter("Palm Wall Ornament", "", "Pineapple", "(O)832", 1).on(Weekday(2)),
        Offer::barter("Bluebird Mask", "", "Taro Root", "(O)830", 30).on(Weekday(3)),
        Offer::barter("'Volcano' Photo", "", "Mango", "(O)834", 5).on(Weekday(4)),
        Offer::barter("Deluxe Cowboy Hat", "", "Taro Root", "(O)830", 30).on(Weekday(5)),
        Offer::barter("Oceanic Rug", "", "Blue Discus", "(O)838", 3).on(Weekday(6)),
        Offer::barter("Tropical Double Bed", "", "Banana", "(O)91", 5).on(Weekday(7)),
        Offer::barter("Galaxy Soul", "(O)896", "Radioactive Bar", "(O)910", 10).on(SeasonEnd).noted("once fifty dangerous monsters are slain"),
    ],
};

/// Ginger Island.
pub const GINGER_ISLAND: Page =
    Page { name: "Ginger Island", facts: &ISLAND_FACTS, sellers: &[&RESORT_BAR, &ISLAND_TRADER], foes: &[], finds: &[("fishing", &WATERS)], dishes: &[], orders: &[] };

/// The field office's rules.
const OFFICE_FACTS: [Fact; 4] = [
    ("where", "The tent in the north of the island, south of the volcano and east of the dig site; always open, and empty until Professor Snail is let out of the cave north of the dig site with a bomb."),
    ("donations", "Two mummies (a frog, a bat) and two skeletons: the large animal's skull, spine, ribs, tail and two legs, and the snake's skull and two vertebrae; each brings walnuts, and the desk's \"Hint\" says where a piece is found."),
    ("the survey", "Two questions on the back wall, the island's purple flowers and its purple starfish: one answer to each a day, a wrong one asked again tomorrow."),
    ("after the golden parrot", "A farmer who bought the walnuts of the golden Joja parrot is given other things for the finished collections."),
];

/// The fossils the office asks for, by where each is found and how often there.
const FOSSILS: [Find; 14] = [
    Find::new("Fossilized Leg, two wanted (the dig site's bone nodes)", "(O)823", 1, 0.10),
    Find::new("Fossilized Ribs (artifact spots of Island South)", "(O)824", 1, 0.25),
    Find::new("Fossilized Ribs (the dig site's bone nodes)", "(O)824", 1, 0.0135),
    Find::new("Fossilized Skull (a golden coconut cracked, after the first)", "(O)820", 1, 0.14),
    Find::new("Fossilized Spine (fishing in the dig site's river)", "(O)821", 1, 0.10),
    Find::new("Fossilized Tail (panning in the dig site's river)", "(O)822", 1, 0.20),
    Find::new("Mummified Frog (weeds cut in the island's jungle)", "(O)828", 1, 1.0),
    Find::new("Mummified Bat (rocks broken in the volcano)", "(O)827", 1, 0.005),
    Find::new("Snake Skull (artifact spots of Island West)", "(O)825", 1, 0.10),
    Find::new("Snake Skull (artifact spots of the dig site)", "(O)825", 1, 0.10),
    Find::new("Snake Skull (fishing on Island West)", "(O)825", 1, 0.10),
    Find::new("Snake Vertebrae, two wanted (artifact spots of Island West)", "(O)826", 1, 0.225),
    Find::new("Snake Vertebrae (mussel stones of Island West)", "(O)826", 1, 0.025),
    Find::new("Snake Vertebrae (other rocks of Island West)", "(O)826", 1, 0.01),
];

/// Professor Snail's field office.
pub const FIELD_OFFICE: Page = Page { name: "Island Field Office", facts: &OFFICE_FACTS, sellers: &[], foes: &[], finds: &[("fossils", &FOSSILS)], dishes: &[], orders: &[] };

/// The Walnut Room's rules.
const ROOM_FACTS: [Fact; 4] = [
    ("the way in", "On the west side of Island West, open once a hundred golden walnuts are found beyond the first (101 in all); always open after that."),
    ("Qi gems", "They are earned in this room alone: by its board's special orders, and one walnut for two gems once the island is all built and walnuts are left over; they buy what the vending machine sells."),
    ("the board", "Two special orders to choose from, new every Monday; an order's things must be shipped through the bin, or gathered while the order runs, as it says."),
    ("the tracker", "The Perfection tracker hangs here: eleven parts, the clock, the monster goals and the stardrops all or nothing, the score rounded down."),
];

/// Mr. Qi's special orders.
const QI_ORDERS: [Order; 10] = [
    Order { name: "Qi's Crop", days: 28, gems: 100, task: "ship 500 Qi Fruit through the shipping bin, grown from the Qi Beans hidden about the world" },
    Order { name: "Let's Play A Game", days: 7, gems: 20, task: "score 50,000 points in Junimo Kart's endless mode" },
    Order { name: "Four Precious Stones", days: 28, gems: 40, task: "put 4 prismatic shards found while the order runs into his box" },
    Order { name: "Qi's Hungry Challenge", days: 7, gems: 25, task: "reach floor 100 of the Skull Cavern eating and drinking nothing there (staircases are allowed, and buffs taken before going in last)" },
    Order { name: "Qi's Cuisine", days: 14, gems: 25, task: "ship 100,000g of dishes cooked after taking the order" },
    Order { name: "Qi's Kindness", days: 7, gems: 40, task: "give 50 loved gifts in the week (two a villager a week, 34 villagers; stardrop tea does not count)" },
    Order { name: "Extended Family", days: 3, gems: 20, task: "catch Ms. Angler, Glacierfish Jr., Son of Crimsonfish, Radioactive Carp and Legend II where their elders are caught" },
    Order { name: "Danger In The Deep", days: 7, gems: 50, task: "reach the bottom of the Mines, their elevator reset and their monsters dangerous (staircases are allowed)" },
    Order { name: "Skull Cavern Invasion", days: 7, gems: 40, task: "reach floor 100 of the Skull Cavern among stronger monsters (staircases are allowed)" },
    Order { name: "Qi's Prismatic Grange", days: 14, gems: 35, task: "put 100 each of red, orange, yellow, green, blue and purple things into his box (they are not given back)" },
];

/// Mr. Qi's vending machine.
pub const QI_SHOP: Seller = Seller {
    name: "Qi's Walnut Room",
    location: "QiNutRoom",
    open: 600,
    close: 2600,
    shut: &[],
    note: "the vending machine: Qi gems only; the recipes, the stocklist and the key are sold once",
    offers: &[
        Offer::new("Junimo Chest", "(BC)256", Price::Gems(15)).noted("the first purchase is two for 30; every Junimo chest opens on the same hoard"),
        Offer::new("Horse Flute", "(O)911", Price::Gems(50)),
        Offer::new("Pierre's Missing Stocklist", "(O)897", Price::Gems(50)).limited(1),
        Offer::new("Hopper", "(BC)275", Price::Gems(10)).noted("loads what is put in it into the machine before it"),
        Offer::new("Enricher", "(O)913", Price::Gems(20)).times(4).noted("on a sprinkler, fertilizes what is sown near it"),
        Offer::new("Pressure Nozzle", "(O)915", Price::Gems(20)).times(4).noted("on a sprinkler, widens what it waters"),
        Offer::new("Deconstructor", "(BC)265", Price::Gems(20)),
        Offer::new("Key To The Town", "", Price::Gems(20)).limited(1),
        Offer::new("Galaxy Soul", "(O)896", Price::Gems(40)),
        Offer::new("Mushroom Tree Seed", "(O)891", Price::Gems(5)),
        Offer::new("Magic Bait", "(O)908", Price::Gems(5)).times(20),
        Offer::new("Qi Seasoning", "(O)917", Price::Gems(10)).times(10),
        Offer::new("Mr. Qi's Hat", "", Price::Gems(5)),
        Offer::new("Aquatic Sanctuary", "", Price::Gems(20)),
        Offer::new("Heavy Tapper Recipe", "", Price::Gems(20)).limited(1),
        Offer::new("Hyper Speed-Gro Recipe", "", Price::Gems(30)).limited(1),
        Offer::new("Deluxe Fertilizer Recipe", "", Price::Gems(20)).limited(1),
        Offer::new("Hopper Recipe", "", Price::Gems(50)).limited(1),
        Offer::new("Magic Bait Recipe", "", Price::Gems(20)).limited(1),
        Offer::new("Mini-Shipping Bin", "(BC)248", Price::Gems(60)).noted("what is put in it is shipped with the night's goods"),
        Offer::new("Exotic Double Bed", "", Price::Gems(50)),
        Offer::new("Blue Grass Starter Recipe", "", Price::Gems(40)).limited(1),
        Offer::new("Fireworks (Red)", "(O)893", Price::Gems(1)),
        Offer::new("Fireworks (Purple)", "(O)894", Price::Gems(1)),
        Offer::new("Fireworks (Green)", "(O)895", Price::Gems(1)),
        Offer::barter("Qi Gem", "(O)858", "Golden Walnut", "(O)73", 1).times(2).noted("once the island is all built, for walnuts left over"),
        Offer::new("Golden Egg", "(O)928", Price::Gems(100)).noted("once Perfection is reached"),
    ],
};

/// Mr. Qi's Walnut Room.
pub const WALNUT_ROOM: Page = Page { name: "Qi's Walnut Room", facts: &ROOM_FACTS, sellers: &[&QI_SHOP], foes: &[], finds: &[], dishes: &[], orders: &QI_ORDERS };

/// What a Qi recipe costs in gems at the vending machine, by the recipe's name.
pub fn recipe_gems(recipe: &str) -> Option<i64> {
    let name = format!("{recipe} Recipe");
    QI_SHOP.offers.iter().find(|o| o.name == name).and_then(|o| match o.price {
        Price::Gems(g) => Some(g),
        _ => None,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_island_by_its_numbers() {
        assert_eq!(west_tiles(), 879);
        assert_eq!(WEST_TILES[0], ("the main farmland", 777));
        assert_eq!(BOAT_FARE, 1_000);
        assert!(ISLAND_TRADER.offers.iter().all(|o| matches!(o.price, Price::Barter(..))), "the trader takes no gold");
        assert_eq!(GINGER_ISLAND.sellers.len(), 2);
        assert_eq!(FOSSILS.iter().filter(|f| f.id == "(O)825").count(), 3, "the snake's skull is found three ways");
        assert_eq!(FIELD_OFFICE.finds.len(), 1);
    }

    #[test]
    fn the_walnut_room() {
        assert_eq!(QI_ORDERS.iter().map(|o| o.gems).max(), Some(100));
        assert!(QI_ORDERS.iter().all(|o| o.days >= 3 && o.days <= 28 && !o.task.is_empty()));
        assert_eq!(recipe_gems("Heavy Tapper"), Some(20));
        assert_eq!(recipe_gems("Hyper Speed-Gro"), Some(30));
        assert_eq!(recipe_gems("Keg"), None);
        assert!(QI_SHOP.offers.iter().all(|o| matches!(o.price, Price::Gems(_)) || o.id == "(O)858"));
        assert_eq!(WALNUT_ROOM.orders.len(), 10);
    }
}
