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
/// Gold the purse holds before books are bought (his dearest is thirty-five thousand).
const PURSE: i64 = 300_000;

pub fn errands(w: &World, all: &World, progress: &Progress, keep: &Keep) -> Vec<Box<dyn Task>> {
    let mut out: Vec<Box<dyn Task>> = Vec::new();
    let unread = |book: &str| !progress.has(&format!("read:{book}")) && all.count(book) == 0;
    if w.player.money < PURSE || w.clock.time >= 1600 {
        return out;
    }
    if progress.has("booksellerToday") {
        let wants: Vec<(String, i64)> = SELLER.iter().filter(|b| unread(b)).map(|b| (format!("(O){b}"), 1)).collect();
        if !wants.is_empty() {
            let stall = Stall::new("buy the bookseller's books", "Town", At::Action("Bookseller"), wants, false);
            out.push(Box::new(Between { from: 900, to: 1800, task: Box::new(Sequence { label: "buy the bookseller's books".to_string(), tasks: vec![Box::new(Tidy::with_room(keep.clone(), 8)), Box::new(stall)] }) }));
        }
    }
    if unread("Book_Bombs") && w.player.has("dwarvish") {
        out.extend(Shopping::new("Dwarf", vec![Want::id("(O)Book_Bombs", 1, 6_000)]).map(|s| Box::new(s) as Box<dyn Task>));
    }
    if unread("Book_AnimalCatalogue") {
        out.extend(Shopping::new("AnimalShop", vec![Want::id("(O)Book_AnimalCatalogue", 1, 8_000)]).map(|s| Box::new(s) as Box<dyn Task>));
    }
    out
}
