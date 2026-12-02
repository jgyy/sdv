//! The nineteen books of "Well-read": each bought where it is sold and read as soon as it is carried (the bot reads
//! any book in its pack). The bookseller sets up north of the town's square on two days of each season: five of the
//! books are always on his shelf (the second "Way of the Wind" once the first is read) and one of eleven others,
//! a different one each visit. The Dwarf sells the safety manual and Marnie the animal catalogue.

use crate::data::perfection::Progress;
use crate::plan::keep::Keep;
use crate::tasks::isle::stall::{At, Stall};
use crate::tasks::quest::Between;
use crate::tasks::shop::{Shopping, Want};
use crate::tasks::upkeep::Tidy;
use crate::tasks::{Sequence, Task};
use crate::world::World;

/// What the bookseller may have: his five standing titles, then the eleven he brings one of.
/// (Cheapest first: the purse buys as many as it can of a visit, and he comes eight days a year.)
const SELLER: [&str; 16] = [
    "Book_PriceCatalogue", "Book_Speed", "Book_Horse", "Book_Grass", "Book_Speed2", "Book_Trash", "Book_Crabbing", "Book_Bombs", "Book_Roe", "Book_WildSeeds", "Book_Woodcutting", "Book_Defense", "Book_Friendship",
    "Book_Void", "Book_Marlon", "Book_Artifact",
];
/// What the bookseller asks for his standing titles (the others, one of eleven a visit from the third year, twenty
/// thousand), and the gold kept back beside a book's price. (A purse of three hundred thousand was once waited for:
/// "Way of the Wind", the farmer's own speed, came in the ninth year.)
const PRICES: [(&str, i64); 5] = [("Book_Speed", 15_000), ("Book_PriceCatalogue", 3_000), ("Book_Horse", 25_000), ("Book_Grass", 25_000), ("Book_Speed2", 35_000)];
const RANDOM_PRICE: i64 = 20_000;
/// (Five thousand: with twenty kept back, his eight days a year went by while the purse was a little short.)
const SPARE: i64 = 5_000;

pub fn errands(w: &World, all: &World, progress: &Progress, keep: &Keep, mem: &crate::tasks::Memory) -> Vec<Box<dyn Task>> {
    let mut out: Vec<Box<dyn Task>> = Vec::new();
    let unread = |book: &str| !progress.has(&format!("read:{book}")) && all.count(book) == 0;
    if w.clock.time >= 1600 {
        return out;
    }
    // "The Alleyway Buffet" in the gift box of the town's east pocket, once the steel axe and pickaxe open the way
    use crate::tasks::town::gifts;
    if unread("Book_Trash") && mem.recall(gifts::OPENED).is_null() && gifts::tools_ready(w) && w.player.energy() > 0.4 && !crate::data::calendar::festival_at(&w.clock, gifts::PLACE) {
        out.push(Box::new(Sequence { label: "open the gift box in the town's east pocket".to_string(), tasks: vec![Box::new(Tidy::with_room(keep.clone(), 2)), Box::new(gifts::PocketGift::new())] }));
    }
    if progress.has("booksellerToday") {
        // (what the purse runs to, in the list's order: the farmer's speed first)
        let mut purse = w.player.money - SPARE;
        let mut wants: Vec<(String, i64)> = Vec::new();
        for book in SELLER.iter().filter(|b| unread(b)) {
            let price = PRICES.iter().find(|(b, _)| b == book).map_or(RANDOM_PRICE, |(_, p)| *p);
            if price <= purse {
                purse -= price;
                wants.push((format!("(O){book}"), 1));
            }
        }
        if !wants.is_empty() {
            let stall = Stall::new("buy the bookseller's books", "Town", At::Action("Bookseller"), wants, false);
            out.push(Box::new(Between { from: 900, to: 1800, task: Box::new(Sequence { label: "buy the bookseller's books".to_string(), tasks: vec![Box::new(Tidy::with_room(keep.clone(), 8)), Box::new(stall)] }) }));
        }
    }
    if unread("Book_Bombs") && w.player.has("dwarvish") && w.player.money >= 4_000 + SPARE {
        out.extend(Shopping::new("Dwarf", vec![Want::id("(O)Book_Bombs", 1, 6_000)]).map(|s| Box::new(s) as Box<dyn Task>));
    }
    if unread("Book_AnimalCatalogue") && w.player.money >= 5_000 + SPARE {
        out.extend(Shopping::new("AnimalShop", vec![Want::id("(O)Book_AnimalCatalogue", 1, 8_000)]).map(|s| Box::new(s) as Box<dyn Task>));
    }
    out.extend(squid_fest(w, unread("Book_Crabbing"), keep));
    out
}

/// The SquidFest's squid a day's top prize asks for (the booth's tiers: 1, 3, 5, 8 on the twelfth of winter; 2, 5, 7,
/// 10 on the thirteenth), and the hour the rod is put up for the booth.
const SQUID: &str = "151";
const SQUID_TOP: [(i64, i64); 2] = [(12, 8), (13, 10)];
/// (until late: squid also bite on their own from six in the evening, beside the festival's share; fished to seven
/// on the twelfth of the first winter the top tier was not reached)
const SQUID_UNTIL: i64 = 2350;
/// Slots made free before the day at the beach: the booth's prizes come in a menu of four or five things.
const SQUID_ROOM: i64 = 8;

/// "The Art O' Crabbing" is the SquidFest's top prize, given once (winter 12 and 13): squid bite at the beach all day
/// then (a third to a half of the bites), and the booth by the water pays out every tier the day's squid reached. The
/// rod is out at the beach until the top tier's count is caught, then the booth is asked for its rewards.
fn squid_fest(w: &World, unread: bool, keep: &Keep) -> Vec<Box<dyn Task>> {
    let clock = &w.clock;
    let Some((_, quota)) = SQUID_TOP.iter().find(|(day, _)| clock.season == crate::world::Season::Winter && *day == clock.day) else { return Vec::new() };
    if !unread || w.tool(crate::world::Tool::FishingRod).is_none() || clock.time >= SQUID_UNTIL - 300 {
        return Vec::new();
    }
    let fish = crate::tasks::fish::Fishing::new("Beach", SQUID_UNTIL).counting(SQUID, *quota);
    let claim = crate::tasks::town::Press::new("claim the SquidFest's prizes", "Beach", (0, 0), "Rewards").at_action("SquidFestBooth");
    let day = Sequence { label: "fish the SquidFest for its book".to_string(), tasks: vec![Box::new(Tidy::with_room(keep.clone(), SQUID_ROOM)), Box::new(fish), Box::new(claim)] };
    vec![crate::tasks::town::Pressing::new(Box::new(day), 800)]
}
