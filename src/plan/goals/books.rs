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
    "Book_PriceCatalogue",
    "Book_Speed",
    "Book_Horse",
    "Book_Grass",
    "Book_Speed2",
    "Book_Trash",
    "Book_Crabbing",
    "Book_Bombs",
    "Book_Roe",
    "Book_WildSeeds",
    "Book_Woodcutting",
    "Book_Defense",
    "Book_Friendship",
    "Book_Void",
    "Book_Marlon",
    "Book_Artifact",
];
/// What the bookseller asks for his standing titles (the others, one of eleven a visit from the third year, twenty
/// thousand), and the gold kept back beside a book's price. (A purse of three hundred thousand was once waited for:
/// "Way of the Wind", the farmer's own speed, came in the ninth year.)
const PRICES: [(&str, i64); 5] = [("Book_Speed", 15_000), ("Book_PriceCatalogue", 3_000), ("Book_Horse", 25_000), ("Book_Grass", 25_000), ("Book_Speed2", 35_000)];
/// Gold the bookseller asks for a title outside his standing ones.
const RANDOM_PRICE: i64 = 20_000;
/// The errand at the bookseller's (named so the day's trips can give way to it).
pub const BUY: &str = "buy the bookseller's books";
/// Noted once the Adventurer's Guild's gift box (Marlon's book) is opened or found gone; and the monsters slain (the
/// Guild's own lists, a lower bound of the game's count) from which its back room's door opens.
const GUILD_BOX: &str = "guild_gift_box";
/// Monsters slain from which the Adventurer's Guild's back room opens.
const GUILD_ROOM_KILLS: i64 = 1_000;
/// (Five thousand: with twenty kept back, his eight days a year went by while the purse was a little short.)
const SPARE: i64 = 5_000;
/// Days before the bookseller's visit from which the gold for his books is put by.
const FUND_DAYS: i64 = 7;

/// The gold put by for the bookseller's books in the week before he comes: his standing titles still unread, and his
/// random one from the third year while any of the eleven he brings is unread. (The purse stood at twenty to sixty
/// thousand and bought one book a visit, or none: eighty-five thousand of standing titles waited for years.)
pub fn fund(progress: &Progress) -> i64 {
    let soon = (0..=FUND_DAYS).any(|d| progress.has(&format!("booksellerIn{d}")));
    if !soon {
        return 0;
    }
    let unread = |book: &str| !progress.has(&format!("read:{book}"));
    let standing: i64 = PRICES.iter().filter(|(b, _)| unread(b) && (*b != "Book_Speed2" || !unread("Book_Speed"))).map(|(_, p)| *p).sum();
    let random = if progress.has("yearThree") && SELLER[5..].iter().any(|b| unread(b)) { RANDOM_PRICE } else { 0 };
    standing + random + if standing + random > 0 { SPARE } else { 0 }
}

/// The bookseller's, Guild and SquidFest book errands the day calls for.
pub fn errands(w: &World, all: &World, progress: &Progress, keep: &Keep, mem: &crate::tasks::Memory) -> Vec<Box<dyn Task>> {
    let mut out: Vec<Box<dyn Task>> = Vec::new();
    let unread = |book: &str| !progress.has(&format!("read:{book}")) && all.count(book) == 0;
    if w.clock.time >= 2200 {
        return out;
    }
    // "The Alleyway Buffet" in the gift box of the town's east pocket, once the steel axe and pickaxe open the way
    use crate::tasks::town::gifts;
    if unread("Book_Trash") && mem.recall(gifts::OPENED).is_null() && gifts::tools_ready(w) && w.player.energy() > 0.4 && !crate::data::calendar::festival_at(&w.clock, gifts::PLACE) {
        out.push(Box::new(Sequence { label: "open the gift box in the town's east pocket".to_string(), tasks: vec![Box::new(Tidy::with_room(keep.clone(), 2)), Box::new(gifts::PocketGift::new())] }));
    }
    // "Mapping Cave Systems" in the gift box the Adventurer's Guild sets down at its first visit (Marlon's book: the
    // farmer walked past it for two years). The Guild is open from two in the afternoon
    let slain: i64 = progress.monsters.iter().map(|m| m.killed).sum();
    if unread("Book_Marlon") && mem.recall(GUILD_BOX).is_null() && progress.has("guildMember") && slain >= GUILD_ROOM_KILLS {
        // (in the Guild's back room, behind the door at (1, 9) that opens to a farmer who has slain a thousand monsters)
        let open = gifts::GiftBox::new("open the gift box in the Adventurer's Guild", "AdventureGuild", (10, 4), GUILD_BOX).behind((1, 9), (1, 10));
        // (set off from three: an errand may start an hour before its hour, and at ten to two the Guild's shut door
        // was "no route", the errand given up for the day)
        out.push(Box::new(Between {
            from: 1500,
            to: 2300,
            task: Box::new(Sequence { label: "open the gift box in the Adventurer's Guild".to_string(), tasks: vec![Box::new(Tidy::with_room(keep.clone(), 2)), Box::new(open)] }),
        }));
    }
    if progress.has("booksellerToday") {
        // (what the purse runs to, in the list's order: the farmer's speed first)
        // (the purse here is what may be spent beside the funds: the books' own fund is theirs to spend)
        let mut purse = w.player.money + fund(progress) - SPARE;
        let mut wants: Vec<(String, i64)> = Vec::new();
        for book in SELLER.iter().filter(|b| unread(b)) {
            let price = PRICES.iter().find(|(b, _)| b == book).map_or(RANDOM_PRICE, |(_, p)| *p);
            if price <= purse {
                purse -= price;
                wants.push((format!("(O){book}"), 1));
            }
        }
        if !wants.is_empty() {
            let stall = Stall::new(BUY, "Town", At::Action("Bookseller"), wants, false);
            // (begun by noon: the random book is the only one left of two of "Well-read"'s, and a visit begun at six
            // found the stall gone)
            let visit = Box::new(Between { from: 900, to: 1800, task: Box::new(Sequence { label: BUY.to_string(), tasks: vec![Box::new(Tidy::with_room(keep.clone(), 8)), Box::new(stall)] }) });
            out.push(crate::tasks::town::Pressing::boxed(visit, BOOKSELLER_BY));
        }
    }
    if unread("Book_Bombs") && w.player.has("dwarvish") && w.player.money >= 4_000 + SPARE {
        out.extend(Shopping::new("Dwarf", vec![Want::id("(O)Book_Bombs", 1, 6_000)]).map(|s| Box::new(s) as Box<dyn Task>));
    }
    if unread("Book_AnimalCatalogue") && w.player.money >= 5_000 + SPARE {
        out.extend(Shopping::new("AnimalShop", vec![Want::id("(O)Book_AnimalCatalogue", 1, 8_000)]).map(|s| Box::new(s) as Box<dyn Task>));
    }
    // (only while the festival still gives it: its top prize is the book once ("GotCrabbingBook"), and the second
    // winter's fell to the sand and was lost. Two days a winter were fished for it after that: the bookseller's random
    // book is the only way left)
    let festival_gives = !progress.has("GotCrabbingBook") && !w.player.has("GotCrabbingBook");
    out.extend(squid_fest(w, unread("Book_Crabbing") && festival_gives, keep));
    out
}

/// The SquidFest's errand (named so the day's trips give way to it).
pub const SQUID_FEST: &str = "fish the SquidFest for its book";
/// The SquidFest's squid a day's top prize asks for (the booth's tiers: 1, 3, 5, 8 on the twelfth of winter; 2, 5, 7,
/// 10 on the thirteenth), and the hour the rod is put up for the booth.
const SQUID: &str = "151";
/// The SquidFest's top prize as (day of winter, squid it asks for).
const SQUID_TOP: [(i64, i64); 2] = [(12, 8), (13, 10)];
/// (until late: squid also bite on their own from six in the evening, beside the festival's share; fished to seven
/// on the twelfth of the first winter the top tier was not reached)
const SQUID_UNTIL: i64 = 2350;
/// Slots made free after the fishing, before the booth: its prizes come in a menu of four or five things.
const SQUID_ROOM: i64 = 6;
/// Slots made free before the day at the beach, for the catch and the prizes both (so that the tidy after the fishing
/// need not walk home: on its way it was turned back by a minecart, and the prizes were never claimed).
const SQUID_ROOM_BEFORE: i64 = 16;
/// The hour (hhmm) by which a visit to the bookseller is begun.
const BOOKSELLER_BY: i64 = 1200;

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
    // (room made again before the booth is asked: the day's catch had filled the pack, and the second winter's prizes,
    // the book among them, fell to the sand at 14:10 and were left there. And what falls anyway is picked up)
    let day = Sequence {
        label: SQUID_FEST.to_string(),
        tasks: vec![
            Box::new(Tidy::with_room(keep.clone(), SQUID_ROOM_BEFORE)),
            Box::new(fish),
            Box::new(Tidy::with_room(keep.clone(), SQUID_ROOM)),
            Box::new(claim),
            Box::new(crate::tasks::town::gifts::Sweep::new(6)),
        ],
    };
    // (the day's great errand: begun at seven in the evening behind a round of town errands on the third winter's 12th,
    // and the 13th went to the island)
    vec![Box::new(crate::tasks::town::Foremost(crate::tasks::town::Pressing::boxed(Box::new(day), 800)))]
}
