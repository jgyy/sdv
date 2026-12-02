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
const SELLER: [&str; 16] = [
    "Book_Speed", "Book_Speed2", "Book_Horse", "Book_Grass", "Book_PriceCatalogue", "Book_Trash", "Book_Crabbing", "Book_Bombs", "Book_Roe", "Book_WildSeeds", "Book_Woodcutting", "Book_Defense", "Book_Friendship",
    "Book_Void", "Book_Marlon", "Book_Artifact",
];
/// What the bookseller asks for his standing titles (the others, one of eleven a visit from the third year, twenty
/// thousand), and the gold kept back beside a book's price. (A purse of three hundred thousand was once waited for:
/// "Way of the Wind", the farmer's own speed, came in the ninth year.)
const PRICES: [(&str, i64); 5] = [("Book_Speed", 15_000), ("Book_PriceCatalogue", 3_000), ("Book_Horse", 25_000), ("Book_Grass", 25_000), ("Book_Speed2", 35_000)];
const RANDOM_PRICE: i64 = 20_000;
const SPARE: i64 = 20_000;

pub fn errands(w: &World, all: &World, progress: &Progress, keep: &Keep) -> Vec<Box<dyn Task>> {
    let mut out: Vec<Box<dyn Task>> = Vec::new();
    let unread = |book: &str| !progress.has(&format!("read:{book}")) && all.count(book) == 0;
    if w.clock.time >= 1600 {
        return out;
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
    out
}
