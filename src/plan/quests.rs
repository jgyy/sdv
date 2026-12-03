//! The journal first: every open quest the farm can answer today becomes one of the morning's errands, ahead of the
//! rest. Deliveries (and lost items found and carried back) go in one round of visits; a lost item still lying where
//! it was lost is picked up; a crafting quest is crafted; the story's event quests are walked into at their hour; and
//! the rewards of finished quests are claimed from the journal.

use crate::data::perfection::Progress;
use crate::data::quests::{Ask, CARRY_IN, POKE};
use crate::data::GameData;
use crate::plan::activities::{Activity, Kind};
use crate::plan::keep::Keep;
use crate::plan::milestones::{fetching, from_chest};
use crate::tasks::craft::Craft;
use crate::tasks::quest::{CarryIn, ClaimRewards, PickUp};
use crate::tasks::social::{Social, Visit};
use crate::tasks::upkeep::{Fetch, Tidy};
use crate::tasks::{Sequence, Task};
use crate::world::{Storage, World};

/// The day's rounds of deliveries: (from, until).
/// (the evening's are short and many: who keeps to a room all day comes out for an hour or two, at an hour of their own)
pub const DELIVERY_ROUNDS: [(i64, i64); 6] = [(900, 1300), (1300, 1600), (1600, 1800), (1800, 1900), (1900, 2000), (2000, 2200)];
/// Lost items lying in a shop are picked up while it is open.
const SHOPS: [(&str, i64, i64); 1] = [("AnimalShop", 900, 1600)];

/// Gold at most for what a delivery asks, when a shop sells it; and the gold kept beside.
const QUEST_BUY: i64 = 400;
/// Gold kept in hand after buying what a delivery asks.
const QUEST_BUY_SPARE: i64 = 150;
/// The shops walked to for it: the town's own.
const QUEST_SHOPS: [&str; 7] = ["Saloon", "SeedShop", "FishShop", "Blacksmith", "Carpenter", "AnimalShop", "Joja"];
/// The day's call on a room's owner ends by this (hhmm): shops shut and people go home.
const CALL_UNTIL: i64 = 1600;
/// Lost things that lie in a villager's bedroom: (quest, whose, their house, when its door opens). The Mayor's
/// shorts, in Marnie's.
const BEHIND_DOORS: [(&str, &str, &str, i64); 1] = [("102", "Marnie", "AnimalShop", 900)];

/// "How To Win Friends": done by the first gift given.
const FIRST_GIFT: &str = "25";

/// When the places a quest sends the farmer to are open.
const PLACE_HOURS: [(&str, i64, i64); 2] = [("ArchaeologyHouse", 800, 1800), ("AdventureGuild", 1400, 2200)];

/// The day's quest errands, in the order they should go first.
pub fn errands(world: &World, data: &GameData, progress: &Progress, storage: Option<&Storage>) -> Vec<Box<dyn Task>> {
    let log = &progress.quests;
    let all = world.with_stored(storage);
    let keep = || Keep::build(world, data, progress, storage.is_some());
    let mut out: Vec<Box<dyn Task>> = Vec::new();
    if log.unclaimed() > 0 {
        out.push(Box::new(ClaimRewards::default()));
    }
    // the Help Wanted board's "!": its notice is taken every day, whatever it asks (what it asks is then the journal's)
    if log.daily.is_some() && !crate::data::calendar::festival_at(&world.clock, "Town") {
        out.push(Box::new(crate::tasks::quest::AcceptDaily::default()));
    }
    let mut visits: Vec<Visit> = Vec::new();
    let mut needs: Vec<(String, i64)> = Vec::new();
    let unreachable = |npc: &str| progress.unreachable.iter().any(|u| u == npc);
    for q in log.open() {
        // counted full (the fish caught, the monsters slain): a talk with who asked ends it
        if q.ready() {
            if !q.target.is_empty() && !unreachable(&q.target) {
                visits.push(Visit::quest(&q.target, None, &q.id));
            }
            continue;
        }
        // "Introductions": a word with everyone not met yet
        if q.ask == Ask::Greet {
            visits.extend(q.targets.iter().filter(|n| !unreachable(n)).map(|n| Visit::new(n, None)));
            continue;
        }
        if let Some((item, n)) = q.wants() {
            // (the board's daily notice is not given what the raccoons' requests wait for: two of the cave carrots
            // put by for their five went to Shane and Sebastian in one afternoon)
            // (nor what a dish or a craft known and never made still waits for: Emily's notice took the fruit salad's
            // melon)
            let unmade = i64::from(crate::plan::goals::kitchen::unmade_takes(data, progress, item));
            let racc = if q.daily { crate::tasks::home::raccoon::reserved(&progress.extra, item, 2) + unmade } else { 0 };
            // two quests for one villager (Robin's axe and her hardwood): one visit each, in turn
            if all.count(item) - racc >= n && !q.target.is_empty() && !unreachable(&q.target) {
                visits.push(Visit::quest(&q.target, Some(item.to_string()), &q.id));
                needs.push((item.to_string(), n));
            } else if q.ask == Ask::Deliver && !q.target.is_empty() {
                // not at hand, but on a shelf in town (Evelyn's Joja Cola is the Saloon's for 75g): bought, and the
                // journal's next look plans the delivery
                let short = n - (all.count(item) - racc);
                let open =
                    |shop: &str| QUEST_SHOPS.contains(&shop) && crate::data::calendar::shop(shop).is_some_and(|s| !s.closed.contains(&world.clock.weekday()) && world.clock.time < s.close - 100);
                let sold = data.objects.get(item).and_then(|o| o.shops.iter().filter(|(shop, price)| **price > 0 && open(shop)).min_by_key(|(shop, price)| (**price, (*shop).clone())));
                if let Some((shop, price)) = sold.filter(|(_, price)| short > 0 && **price * short <= QUEST_BUY && world.player.money >= **price * short + QUEST_BUY_SPARE) {
                    out.extend(crate::tasks::shop::Shopping::new(shop, vec![crate::tasks::shop::Want::id(&format!("(O){item}"), short, price * short)]).map(|s| Box::new(s) as Box<dyn Task>));
                }
            }
            continue;
        }
        match q.ask {
            Ask::Lost if !q.found && !q.location.is_empty() => {
                let Some(item) = q.item.as_deref() else { continue };
                // behind a bedroom door that opens only to a friend of two hearts: until then its owner is seen every
                // day, with a gift when one that is liked is at hand and due (not a daily walk to a door that stays shut)
                let behind = BEHIND_DOORS.iter().find(|(id, ..)| *id == q.id);
                let owner = behind.and_then(|(_, owner, ..)| progress.friend(owner)).filter(|f| f.points < crate::tasks::ROOM_FRIENDS);
                if let (Some(f), Some((_, _, house, open))) = (owner, behind) {
                    let racc = crate::tasks::home::raccoon::wants(&progress.extra);
                    let spoken = |i: &crate::world::Item| {
                        log.kept().iter().any(|(k, _)| k == i.bare_id())
                            || progress.museum.is_missing(&i.id)
                            || racc.iter().any(|(w, _)| i.matches_want(w))
                            || crate::plan::goals::kitchen::unmade_takes(data, progress, i.bare_id())
                    };
                    let gift = f.giftable(false).then(|| crate::tasks::social::best_gift(&all, data, &f.name, &spoken)).flatten().map(|(i, _)| i.bare_id().to_string());
                    // (one call a day, while it still gains something: as one of the day's six rounds of deliveries
                    // it walked home for the gift six times, though the first round had given it)
                    if !unreachable(&f.name) && (!f.talked_today || gift.is_some()) && world.clock.time < CALL_UNTIL {
                        let fetch = Box::new(Fetch::optional(gift.iter().map(|g| (g.clone(), 1)).collect()));
                        let call = Box::new(Social::new(vec![Visit::new(&f.name, gift)], CALL_UNTIL));
                        let task = Box::new(Sequence { label: format!("call on {} (quest {})", f.name, q.id), tasks: vec![fetch, call] });
                        // (walked to before the house opens, and waited for at its door)
                        let task = Box::new(crate::tasks::quest::Behind { open: *open, door: house.to_string(), task, goto: None });
                        out.push(Box::new(crate::tasks::quest::Between { from: *open, to: CALL_UNTIL, task }));
                    }
                    continue;
                }
                let pick = PickUp::new(&q.id, item, &q.location, q.at);
                match SHOPS.iter().find(|(l, ..)| *l == q.location) {
                    Some((_, from, to)) if world.clock.time < *to => out.push(Box::new(crate::tasks::quest::Between { from: *from, to: *to, task: Box::new(pick) })),
                    Some(_) => {}
                    None => out.push(Box::new(pick)),
                }
            }
            // "go there": walked into, in the hours its door is open
            Ask::Go if !q.location.is_empty() && !(q.location == "WizardHouse" || q.location == "Mine" && !crate::plan::activities::mines_open(world, progress)) => {
                let (from, to) = PLACE_HOURS.iter().find(|(l, ..)| *l == q.location).map_or((600, 2200), |(_, f, t)| (*f, *t));
                if world.clock.time < to {
                    let visit = crate::tasks::upkeep::Visit::new(&format!("go to {} (quest {})", q.location, q.id), crate::tasks::GoTo::location(&q.location));
                    out.push(Box::new(crate::tasks::quest::Between { from, to, task: Box::new(visit) }));
                }
            }
            Ask::Craft => {
                let Some(item) = q.item.as_deref() else { continue };
                let Some(r) = data.recipes.making(item).filter(|r| !r.cooking && progress.known_crafting.contains(&r.name)) else { continue };
                if from_chest(world, storage, &r.ingredients).is_some() {
                    let tidy = Box::new(Tidy::new(keep(), false));
                    out.push(Box::new(Sequence { label: format!("craft a {} (quest {})", r.name, q.id), tasks: vec![tidy, fetching(r.ingredients.clone(), Box::new(Craft::new(&r.name, false, 1)))] }));
                }
            }
            // "How To Win Friends": any gift to anyone
            Ask::Basic if q.id == FIRST_GIFT => {
                let objects = all.items().filter(|i| i.kind == crate::world::ItemKind::Object && i.tool.is_none() && !log.kept().iter().any(|(k, _)| k == i.bare_id()));
                let pairs = objects.flat_map(|i| {
                    progress
                        .friends
                        .iter()
                        .filter(|f| f.met && f.name != "Dwarf" && !unreachable(&f.name))
                        .map(move |f| (data.social.taste(&f.name, &i.id, &data.objects), -i.price, f.name.clone(), i.bare_id().to_string()))
                });
                if let Some((_, _, npc, item)) = pairs.filter(|(t, ..)| *t >= crate::data::social::Taste::Neutral).max() {
                    visits.push(Visit::quest(&npc, Some(item.clone()), &q.id));
                    needs.push((item, 1));
                }
            }
            Ask::Basic => {
                if let Some((_, place, at)) = POKE.iter().find(|(id, ..)| *id == q.id).filter(|(_, place, _)| !crate::data::calendar::festival_at(&world.clock, place)) {
                    out.push(Box::new(crate::tasks::quest::Poke::new(&q.id, &q.title, place, *at)));
                }
                if let Some((_, item, place, from, to, outside)) = CARRY_IN.iter().find(|(id, ..)| *id == q.id) {
                    if all.count(item) >= 1 && world.clock.time < *to {
                        // (the item fetched as the errand begins, one errand with the walk: planned as two, the walk
                        // to Marnie's was made without the carrot it was for)
                        // (fetched whether or not it is carried as the day is planned: carried in the morning, the cave
                        // carrot was put away by the day's tidying and the walk to Marnie's found none)
                        let carry = Box::new(CarryIn::new(&q.id, item, place, *from, *to, outside));
                        out.push(Box::new(Sequence { label: carry.name(), tasks: vec![Box::new(Fetch::optional(vec![(item.to_string(), 1)])), carry] }));
                    }
                }
            }
            _ => {}
        }
    }
    // special orders: each delivery an active one still wants, and an order from the board whose deliveries are all at hand
    let mut take_order: Option<String> = None;
    for o in &log.orders {
        for (n, ob) in o.objectives.iter().enumerate().filter(|(_, ob)| ob.kind == "DeliverObjective" && !ob.complete && !ob.target.is_empty()) {
            let left = (ob.count - ob.done).max(1);
            if let Some(id) = ob.tags.iter().filter_map(|t| tag_item(data, t)).find(|id| all.count(id) >= left) {
                visits.push(Visit::quest(&ob.target, Some(id.clone()), &crate::data::quests::order_visit_id(&o.key, n)));
                needs.push((id, left));
            }
        }
    }
    // (the town's board takes orders from the 58th day only, the second of the first fall: before it the game lists
    // orders all the same, and the walk to the board was made for nothing)
    let board_open = world.clock.day_number() >= BOARD_OPENS;
    if log.orders.is_empty() && board_open {
        for (key, target, items) in DELIVER_ORDERS {
            if log.available_orders.iter().any(|k| k == key) && items.iter().all(|id| all.count(id) >= 1) {
                crate::log_info!(crate::logging::Logger::new("sdvbot.quests"), "the board's {key} order can be done with what is at hand: taken");
                for (n, id) in items.iter().enumerate() {
                    visits.push(Visit::quest(target, Some(id.to_string()), &crate::data::quests::order_visit_id(key, n)));
                    needs.push((id.to_string(), 1));
                }
                take_order = Some(key.to_string());
                break;
            }
        }
    }
    // an order's drop box, once all it still asks for is at hand (or what there is of it, on the order's last day)
    for o in &log.orders {
        // (not while the order still counts what is gathered: a box filled out of the chests completes nothing, and
        // what went into it is gone when the week is up)
        let gathering = o.objectives.iter().any(|ob| ob.kind == "CollectObjective" && !ob.complete);
        for ob in o.objectives.iter().filter(|ob| !ob.complete && !gathering) {
            let Some((place, at)) = &ob.drop_box else { continue };
            let left = (ob.count - ob.done).max(1);
            let held: Vec<(String, i64)> = ob.accepts.iter().map(|id| (id.clone(), all.count(id))).filter(|(_, n)| *n > 0).collect();
            let have: i64 = held.iter().map(|(_, n)| n).sum();
            if have >= left || (have > 0 && o.days_left <= 1) {
                crate::log_info!(crate::logging::Logger::new("sdvbot.quests"), "{}'s order: {have} of the {left} its box still takes are at hand", o.key);
                let drop = Box::new(crate::tasks::quest::DropOff::new(&o.key, place, *at));
                out.push(Box::new(Sequence { label: drop.name(), tasks: vec![Box::new(Fetch::optional(held)), drop] }));
            }
        }
    }
    // an order from the board whenever none is under way: several of them pay in recipes the crafting collection
    // asks for (the geode crusher, the mini-obelisk, the farm computer, the stone chest ...), and one taken and not
    // finished costs nothing. (Two were on offer for a week and went unread: only Emily's was ever looked for.)
    if log.orders.is_empty() && take_order.is_none() && board_open && !crate::data::calendar::festival_at(&world.clock, "Town") {
        // (those that pay in a recipe not yet earned before any other: the board offers two a week, and "Wizard",
        // first on the list, was taken again and again while Willy's bobber and Gunther's bone mill waited)
        // (Caroline's, for the solar panel, once the greenhouse stands full of ripe taro: before any other)
        // (and only when it asks for the crop that stands ripe: the board says which of the three it would be.
        // Taken unseen it asked for pineapples three times and ginger once, a month gone each time)
        let caroline =
            crate::plan::goals::panel::wanted(progress) && log.available_orders.iter().any(|a| a == "Caroline") && crate::plan::goals::panel::can_fill(progress, &log.available_asks, world.clock.day);
        let unpaid = RECIPE_ORDERS.iter().filter(|k| !log.completed_orders.iter().any(|c| c == *k));
        // (the other orders that pay in a recipe are taken meanwhile: held back for hers, which asks for the ripe taro
        // one week in a dozen, the bobber, the bone mill, the crusher, the mini-obelisk and the farm computer all
        // waited on it for years. Hers comes first whenever it is up and can be filled)
        // (and while any of them is still to be paid, no other: one board slot, and Pam's potato juice held it for
        // two weeks of Mondays while Caroline's and the others came and went)
        let recipes_left = unpaid.clone().next().is_some() || crate::plan::goals::panel::wanted(progress);
        let others = ORDER_CHOICE.iter().filter(|_| !recipes_left);
        if caroline {
            out.push(Box::new(crate::tasks::quest::AcceptOrder::new("Caroline")));
        } else if let Some(key) = unpaid
            .chain(others)
            .filter(|k| **k != "Caroline")
            // (nor one done already: the board shows Gunther's until Monday after it is filled, and would not give it
            // again, three walks to it in two days)
            .filter(|k| !log.completed_orders.iter().any(|c| c == *k))
            // (a week's order is due the next Monday whenever it is taken: Gunther's, taken on a Sunday, had one day for
            // its hundred bone fragments and lapsed. Taken by Wednesday, or when it is a delivery of things at hand)
            .filter(|k| world.clock.weekday() <= ORDER_TAKEN_BY || DELIVER_ORDERS.iter().any(|(d, _, _)| d == *k))
            .find(|k| log.available_orders.iter().any(|a| a == *k))
        {
            out.push(Box::new(crate::tasks::quest::AcceptOrder::new(key)));
        }
    }
    courting(world, data, progress, &all, &mut out, &mut visits, &mut needs);
    out.extend(community_center(world, data, progress, storage));
    // dishes a quest asks for (Pierre's sashimi), cooked from what is at hand
    for (id, n) in log.kept() {
        if all.count(&id) < n {
            out.extend(cook(world, data, progress, storage, &id));
        }
    }
    if !visits.is_empty() {
        let names: Vec<&str> = visits.iter().map(|v| v.npc.as_str()).collect();
        crate::log_info!(crate::logging::Logger::new("sdvbot.quests"), "deliveries today: {}", names.join(", "));
        // two rounds: who cannot be got to in the morning (the Saloon opens at noon, a house stays locked) is tried
        // again in the afternoon; a visit whose quest the first round finished is passed over at once
        for (from, to) in DELIVERY_ROUNDS {
            if world.clock.time >= to {
                continue;
            }
            // (what a delivery needs out of the chest is taken from home: the morning's packing has it for the day's
            // first round, and a later round begun in town goes with what is carried)
            let mut tasks: Vec<Box<dyn Task>> = vec![Box::new(Tidy::new(keep(), false)), Box::new(Fetch::at_home(needs.clone()))];
            if let Some(key) = take_order.take() {
                tasks.push(Box::new(crate::tasks::quest::AcceptOrder::new(&key)));
            }
            tasks.push(Box::new(Social::new(visits.clone(), to)));
            let round = Box::new(Sequence { label: "deliver the quest items".to_string(), tasks });
            out.push(Box::new(crate::tasks::quest::Between { from, to, task: round }));
        }
    }
    out.into_iter().map(|t| Box::new(crate::tasks::quest::QuestErrand(t)) as Box<dyn Task>).collect()
}

/// Who can be courted, the first preferred when hearts are level (the first two love the gems the Mines give).
const SWEETHEARTS: [&str; 12] = ["Emily", "Abigail", "Leah", "Penny", "Maru", "Haley", "Sam", "Sebastian", "Harvey", "Alex", "Elliott", "Shane"];
/// Pierre's bouquet (sold once someone has eight hearts) and the Old Mariner's pendant.
const BOUQUET: &str = "458";
/// Gold Pierre asks for a bouquet.
const BOUQUET_PRICE: i64 = 200;
/// Item id of the Old Mariner's pendant.
const PENDANT: &str = "460";

/// Courting every bachelor and bachelorette: a bouquet for each as they reach eight hearts (one a day: each is then
/// dated, and their hearts go on to ten), and the pendant, once all twelve are dated and it is carried, for the one
/// to marry at ten hearts. (After the wedding a bouquet goes nowhere: everyone is dated first.)
fn courting(world: &World, data: &GameData, progress: &Progress, all: &World, out: &mut Vec<Box<dyn Task>>, visits: &mut Vec<Visit>, needs: &mut Vec<(String, i64)>) {
    let log = crate::logging::Logger::new("sdvbot.quests");
    if progress.friends.iter().any(|f| matches!(f.status.as_str(), "engaged" | "married")) {
        return;
    }
    let reachable = |f: &&crate::data::perfection::Friend| f.met && !progress.unreachable.contains(&f.name);
    // a bouquet for the next one at eight hearts not yet dated
    if let Some(f) = SWEETHEARTS.iter().filter_map(|n| progress.friend(n)).filter(|f| f.points >= 2000 && f.status != "dating").filter(reachable).max_by_key(|f| f.points) {
        if all.count(BOUQUET) > 0 {
            crate::log_info!(log, "courting: a bouquet for {} ({} hearts)", f.name, f.hearts());
            visits.push(Visit::new(&f.name, Some(BOUQUET.to_string())));
            needs.push((BOUQUET.to_string(), 1));
        } else if world.player.money >= BOUQUET_PRICE * 3 {
            out.extend(crate::tasks::shop::Shopping::new("SeedShop", vec![crate::tasks::shop::Want::id(&format!("(O){BOUQUET}"), 1, BOUQUET_PRICE)]).map(|s| Box::new(s) as Box<dyn Task>));
        }
    }
    let dear = crate::plan::goals::sweetheart(progress);
    match progress.friends.iter().find(|f| f.status == "dating" && dear.as_deref() == Some(f.name.as_str())) {
        None => {}
        Some(f) if f.points >= 2500 && world.player.house >= 1 && crate::plan::goals::all_dated(progress) => {
            if all.count(PENDANT) > 0 {
                crate::log_info!(log, "courting: the pendant for {}", f.name);
                visits.push(Visit::new(&f.name, Some(PENDANT.to_string())));
                needs.push((PENDANT.to_string(), 1));
            }
        }
        // dating, short of ten hearts: a word every day, and the week's two gifts, with the journal's own rounds (six
        // a day, into the evening): left to the round of visits, a week went by without one reaching her (a day in
        // the desert, a festival, a round out of time, a word on the way lost in a crowd), and her hearts fell by ten
        // points a day
        Some(f) if f.points < 2500 && (!f.talked_today || f.giftable(false)) => {
            let keep = crate::plan::keep::Keep::build(all, data, progress, true);
            let gift = crate::plan::activities::plan_visits(all, data, progress, &keep, 40).into_iter().find(|(v, _)| v.npc == f.name).and_then(|(v, _)| v.gift);
            if world.clock.time <= 700 {
                crate::log_info!(log, "courting: a word with {} today ({} points), with {:?}", f.name, f.points, gift);
            }
            if let Some(gift) = &gift {
                needs.push((gift.clone(), 1));
            }
            visits.push(Visit::new(&f.name, gift));
        }
        _ => {}
    }
}

/// What an hour is worth of the activity an open quest waits on: ahead of everything else.
pub const QUEST_VALUE: f64 = 4.0;

/// Mines floors where a quest's monsters keep, by a part of their name (the more particular names first).
const LAIRS: [(&str, i64, i64); 18] = [
    ("Squid", 81, 119),
    ("Frost Bat", 41, 79),
    ("Lava Bat", 81, 119),
    ("Lava Crab", 81, 119),
    ("Frost Jelly", 41, 79),
    ("Sludge", 81, 119),
    ("Slime", 1, 29),
    ("Crab", 1, 29),
    ("Duggy", 6, 29),
    ("Grub", 11, 29),
    ("Fly", 11, 29),
    ("Bug", 11, 29),
    ("Bat", 31, 39),
    ("Golem", 31, 39),
    ("Dust", 41, 79),
    ("Ghost", 51, 79),
    ("Skeleton", 71, 79),
    ("Shadow", 81, 119),
];
/// How long a trip down the Mines for one of their quests lasts.
const DEPTH_HOURS: f64 = 8.0;
/// Quests done by going down the Mines: Explore The Mine, Deeper In The Mine, To The Bottom?, Forging Ahead.
const DEPTHS: [&str; 4] = ["14", "17", "18", "11"];
/// Where the Mines' ores lie: (ore, the elevator's stop to begin at, the floor the trip ends on).
const ORE_FLOORS: [(&str, i64, i64); 5] = [("378", 20, 40), ("380", 40, 80), ("382", 40, 80), ("384", 80, 120), ("390", 5, 40)];
/// What the board asks to be gathered that lies in the Mines (ores and coal); wood and stone come off the farm.
/// (And stone itself: a block among the Forest's trees "for wood and stone" brought one stone of the twenty-five
/// Robin asked for; the Mines' upper floors give that many in half an hour.)
pub const MINED: [&str; 6] = ["378", "380", "384", "386", "382", "390"];

/// Is a quest open that is done by going down the Mines?
pub fn digging(progress: &Progress) -> bool {
    DEPTHS.iter().any(|id| progress.quests.has(id))
}

/// The activities an open quest waits on are worth [`QUEST_VALUE`]: fishing where its fish bites, the Mines' floors
/// where its monsters keep or its ore lies, the trees for its wood.
pub fn boost(out: &mut Vec<Activity>, world: &World, data: &GameData, progress: &Progress) {
    let level = world.player.skills.fishing;
    let lift = |out: &mut Vec<Activity>, pick: &dyn Fn(&Kind) -> bool| out.iter_mut().filter(|a| pick(&a.kind)).for_each(|a| a.value = a.value.max(QUEST_VALUE));
    // the Mines' own quests (floor 5, floor 40, the bottom), and the furnace's (its copper ore lies there)
    // (saving for the pickaxe those floors call for, the way down is by the gold for it: the water that pays best.
    // Two trips a day with the first pickaxe went from the elevator's floor 75 to 78 and back, three days running)
    let saving = crate::plan::milestones::pickaxe_short(world).is_some();
    if saving && DEPTHS.iter().any(|id| progress.quests.has(id)) {
        // (just under a quest's own worth: an ore the board asks for today is still gone down for first)
        out.iter_mut().filter(|a| matches!(a.kind, Kind::Fish(_))).for_each(|a| a.value = QUEST_VALUE - 0.5 + a.value.min(QUEST_VALUE) * 0.1);
    } else if DEPTHS.iter().any(|id| progress.quests.has(id)) {
        lift(out, &|k| matches!(k, Kind::Mine { .. }));
        // (and a long trip: the elevator remembers only every fifth floor, and four hours seldom reach the next)
        out.iter_mut().filter(|a| matches!(a.kind, Kind::Mine { .. })).for_each(|a| a.hours = a.hours.max(DEPTH_HOURS));
        // (and all the way to the floor the quest names: a trip that reached the next fifth floor at five in the
        // afternoon with strength and staircases left walked home; what is spent or late further down still ends on a
        // floor the elevator knows, by the staircases carried, or costs nothing but the hours)
        let depth = [("14", 5), ("17", 40), ("18", 120)].iter().filter(|(id, _)| progress.quests.has(id)).map(|(_, d)| *d).max();
        for a in out.iter_mut() {
            if let (Kind::Mine { target, lift: None, .. }, Some(depth)) = (&mut a.kind, depth) {
                *target = (*target).max(depth);
            }
        }
    }
    for q in progress.quests.open().filter(|q| !q.ready()) {
        let Some(item) = q.item.clone().filter(|_| q.ask != Ask::Slay) else {
            // monsters: the floors they keep on, by the elevator when it goes there
            if q.ask == Ask::Slay {
                hunt(out, world, &q.monster);
            }
            continue;
        };
        match q.ask {
            Ask::Fish | Ask::Deliver if data.fish.get(&item).is_some() => {
                if q.ask == Ask::Deliver && world.count(&item) >= q.count {
                    continue;
                }
                let until = crate::world::time_of((crate::world::minutes_of(world.clock.time) + crate::plan::activities::FISHING_MINUTES).min(crate::world::minutes_of(2600)));
                let places = data.fish.today_by_location(std::slice::from_ref(&item), &world.clock, level, until);
                lift(out, &|k| matches!(k, Kind::Fish(place) if places.get(place.as_str()).is_some_and(|f| !f.is_empty())));
            }
            Ask::Gather if MINED.contains(&item.as_str()) => {
                lift(out, &|k| matches!(k, Kind::Mine { .. }));
                // (by the elevator to the floors that ore lies on: copper is not found on the frost floors the
                // elevator's last stop opens on)
                let floors = ORE_FLOORS.iter().find(|(ore, ..)| *ore == item).map(|(_, first, last)| (*first, *last));
                for a in out.iter_mut() {
                    if let (Kind::Mine { target, want_ore, lift: lift @ None }, Some((first, last))) = (&mut a.kind, floors) {
                        if world.player.deepest_mine >= first {
                            (*lift, *target, *want_ore) = (Some(first), last, true);
                        }
                    }
                }
            }
            Ask::Gather => lift(out, &|k| *k == Kind::Lumber),
            _ => {}
        }
    }
    // the board's order under way: its monsters' floors, its fish's water
    for ob in progress.quests.orders.iter().flat_map(|o| o.objectives.iter()).filter(|ob| !ob.complete) {
        let tagged = |tag: &str| ob.tags.iter().any(|set| set.split(',').any(|t| t.trim() == tag));
        match ob.kind.as_str() {
            "SlayObjective" => {
                for name in ob.target.split(',') {
                    hunt(out, world, name.trim());
                }
                // (its last days: a long trip, like the Mines' own quests. Twenty-two dust spirits were still to
                // slay with two days left, at six or eight a four-hour trip)
                // (and ahead of the board's own quest of the day: that one's fishing took the morning's block, and
                // the hunt began at twenty to five)
                if rushed(progress) {
                    out.iter_mut().filter(|a| matches!(a.kind, Kind::Mine { .. })).for_each(|a| (a.hours, a.value) = (a.hours.max(DEPTH_HOURS), a.value + 1.0));
                }
            }
            // (a hundred of what a monster leaves: a long hunt on its floors every day of the order)
            "CollectObjective" => {
                let named: Vec<String> = ob.tags.iter().flat_map(|set| set.split(',')).filter_map(|t| tag_item(data, t)).collect();
                // (Gunther's order names no thing, only a kind, "bone_item": read as the skeletons' fragments. Unread,
                // two of his weeks went by without one hunt, and a hundred fragments out of the chests went into
                // his box for nothing: only what is gathered after the order is taken counts)
                let bones = ob.tags.iter().any(|t| t.contains("bone_item"));
                if let Some((_, monster)) = ORDER_DROPS.iter().find(|(id, _)| named.iter().any(|n| n == id) || bones && *id == "881") {
                    hunt(out, world, monster);
                    out.iter_mut().filter(|a| matches!(a.kind, Kind::Mine { .. })).for_each(|a| (a.hours, a.value) = (a.hours.max(DEPTH_HOURS), a.value + 1.0));
                } else if named.iter().any(|n| n == "390") {
                    // (Robin's thousand stones in a week, for the stone chest's recipe: every stone broken counts,
                    // and a long day in the Mines breaks a couple of hundred)
                    lift(out, &|k| matches!(k, Kind::Mine { .. }));
                    out.iter_mut().filter(|a| matches!(a.kind, Kind::Mine { .. })).for_each(|a| (a.hours, a.value) = (a.hours.max(DEPTH_HOURS), a.value + 2.0));
                }
            }
            // (the Wizard's ectoplasm: a ghost leaves it, one time in ten, while his order is open)
            "DeliverObjective" if tagged("item_ectoplasm") && world.count(ECTOPLASM) == 0 => hunt(out, world, "Ghost"),
            "FishObjective" => {
                let until = crate::world::time_of((crate::world::minutes_of(world.clock.time) + crate::plan::activities::FISHING_MINUTES).min(crate::world::minutes_of(2600)));
                let named: Vec<String> = ob.tags.iter().flat_map(|set| set.split(',')).filter_map(|t| tag_item(data, t)).collect();
                let places = data.fish.today_by_location(&named, &world.clock, level, until);
                let waters: Vec<&str> = WATERS.iter().filter(|(tag, _)| tagged(tag)).flat_map(|(_, places)| places.iter().copied()).collect();
                let there = |k: &Kind| matches!(k, Kind::Fish(place) if waters.contains(&place.as_str()) || places.get(place.as_str()).is_some_and(|f| !f.is_empty()));
                lift(out, &there);
                if rush_kinds(progress).contains(&"fish") {
                    out.iter_mut().filter(|a| there(&a.kind)).for_each(|a| a.value += 1.0);
                }
            }
            _ => {}
        }
    }
    // Mr. Qi's "Danger in the Deep": the bottom of the Mines in their dangerous week, by the elevator's last stop and
    // five floors on foot (the trip ends the moment the hundred-and-twentieth is stood on)
    if progress.quests.orders.iter().any(|o| o.key == "QiChallenge9" && o.objectives.iter().any(|ob| !ob.complete)) && world.player.deepest_mine >= 120 {
        out.retain(|a| !matches!(a.kind, Kind::Mine { .. }));
        out.push(Activity { kind: Kind::Mine { target: 120, want_ore: true, lift: Some(115) }, value: QUEST_VALUE + 2.0, hours: 6.0, from: 600, to: 2000 });
        return;
    }
    slayer(out, world, progress);
    drops(out, world, data, progress);
}

/// Days left on the board's order under which its hunt is begun first thing and runs long.
pub const ORDER_RUSH: i64 = 3;

/// Is an order with monsters still to slay in its last days? (Clint's fifty dust spirits ran out at some forty: the
/// hunt had been left to whatever hours the days had over.)
pub fn rushed(progress: &Progress) -> bool {
    rush_kinds(progress).contains(&"mine")
}

/// The kinds of block (as the day's log names them) an order in its last days still wants: monsters to slay, fish to catch.
pub fn rush_kinds(progress: &Progress) -> Vec<&'static str> {
    // (in its last days, or behind the pace an afternoon's leftovers keep: fifty monsters in a week are seven a day
    // from the first day on)
    let wants = |kind: &str, pace: i64| {
        progress.quests.orders.iter().any(|o| o.objectives.iter().any(|ob| ob.kind == kind && !ob.complete && (o.days_left <= ORDER_RUSH || ob.count - ob.done > o.days_left.max(1) * pace)))
    };
    let mut kinds: Vec<&'static str> = [("SlayObjective", "mine", 5), ("FishObjective", "fish", 4)].into_iter().filter(|(kind, _, pace)| wants(kind, *pace)).map(|(_, block, _)| block).collect();
    // (Mr. Qi's floor of the Mines is every morning's first block from the day his order is taken: taken on a
    // Thursday it had one afternoon's try, to floor 117 of 120, and the three days left went on errands)
    // (and what a monster of the Mines leaves, asked for by the hundred: Willy's bug meat stood at 25 of 100 two
    // days into its week with the hunt left to whatever hours were over)
    // (and the Wizard's one prismatic slime, which shows itself on a floor in twenty: found only by walking many)
    let prismatic = |ob: &crate::data::quests::Objective| ob.kind == "SlayObjective" && ob.target.contains("Prismatic");
    let stones = |ob: &crate::data::quests::Objective| {
        prismatic(ob) || ob.kind == "CollectObjective" && (ob.count >= 500 && ob.tags.iter().any(|t| t.contains("stone")) || ob.tags.iter().any(|t| t.contains("bug_meat") || t.contains("bone")))
    };
    if progress.quests.orders.iter().any(|o| o.objectives.iter().any(|ob| (ob.kind == "ReachMineFloorObjective" || stones(ob)) && !ob.complete)) && !kinds.contains(&"mine") {
        kinds.push("mine");
    }
    kinds
}

/// A trip to the floors of the Mines a monster keeps on (by the elevator when it goes there), worth a quest's hour.
fn hunt(out: &mut Vec<Activity>, world: &World, monster: &str) {
    hunt_worth(out, world, monster, QUEST_VALUE)
}

/// The Adventurer's Guild's goals in the Mines, by the monster to hunt for each: (the goal's key, a monster of it).
/// The floors from 81 down count for four at once (sludges, shadows, lava bats and crabs) and hold the gold ore.
const SLAYER: [(&str, &str); 6] = [("Shadows", "Shadow"), ("DustSpirits", "Dust"), ("Duggy", "Duggy"), ("Crabs", "Lava Crab"), ("Bats", "Lava Bat"), ("Slimes", "Sludge")];
/// What an hour of hunting for those goals is worth: under a quest's, over a day's fishing.
const SLAYER_VALUE: f64 = 3.8;

/// With no quest's hunt today, a trip for the Guild's goals (a tenth of Perfection, all twelve or nothing): to the
/// floors of one of the three goals furthest from their counts, another each day.
fn slayer(out: &mut Vec<Activity>, world: &World, progress: &Progress) {
    if out.iter().any(|a| matches!(a.kind, Kind::Mine { lift: Some(_), .. })) {
        return;
    }
    let mut open: Vec<(i64, &str)> =
        SLAYER.iter().filter_map(|(key, name)| progress.monsters.iter().find(|m| m.key == *key && m.left() > 0).map(|m| (m.left() * 100 / m.count.max(1), *name))).collect();
    open.sort_by_key(|(share, _)| -share);
    if let Some((_, name)) = open.get(world.clock.days_played.max(0) as usize % open.len().clamp(1, 3)) {
        hunt_worth(out, world, name, SLAYER_VALUE);
    }
}

/// What a monster of the Mines leaves behind that a dish known and never cooked, or the shipping collection, still
/// waits for: (the thing, the monster). The squid kids' ink goes into two dishes and the bin.
const DROPS: [(&str, &str); 1] = [("814", "Squid")];

/// With no other hunt today, a trip for one of those things when none is at hand.
fn drops(out: &mut Vec<Activity>, world: &World, data: &GameData, progress: &Progress) {
    if out.iter().any(|a| matches!(a.kind, Kind::Mine { lift: Some(_), .. })) {
        return;
    }
    for (item, monster) in DROPS {
        let cooked = progress.cooking.missing.iter().filter(|n| progress.known_cooking.contains(n)).filter_map(|n| data.recipes.get(n, true)).any(|r| r.ingredients.iter().any(|(id, _)| id == item));
        if (cooked || progress.shipped.is_missing(item)) && world.count(item) == 0 {
            hunt_worth(out, world, monster, SLAYER_VALUE);
            return;
        }
    }
}

/// Passes through the lair an order's hunt makes in a day, each from its top (the time ends it sooner).
const DROPS_PASSES: usize = 3;
/// How the errand of an order's hunt for a monster's leavings is named (the monster's name follows).
pub const DROPS_HUNT: &str = "hunt the Mines for the order's";
/// The hour (hhmm) an order's hunt for a monster's leavings is planned until, and when it ends.
const DROPS_HUNT_BY: i64 = 1100;
/// See [`DROPS_HUNT_BY`].
const DROPS_HUNT_UNTIL: i64 = 1900;

/// The board's order that asks for a hundred of what a monster of the Mines leaves (Willy's bug meat, Gunther's
/// bones), as the day's errand from the morning on: left to the blocks the day's errands left over, Willy's week had
/// one afternoon of it, and the order ran out at forty of a hundred.
pub fn drops_hunt(world: &World, data: &GameData, progress: &Progress) -> Option<Box<dyn Task>> {
    if !crate::plan::activities::mines_open(world, progress) || world.clock.time >= DROPS_HUNT_BY {
        return None;
    }
    // (the Wizard's prismatic slime: any floor's green slimes, one in eighty turning while his order is open, so as
    // many floors as the day allows, down from the top)
    if progress.quests.orders.iter().flat_map(|o| o.objectives.iter()).any(|ob| ob.kind == "SlayObjective" && !ob.complete && ob.target.contains("Prismatic")) {
        let mut hunt = crate::tasks::mine::Mining::new(DROPS_HUNT_UNTIL, 120, false);
        hunt.lift_to = Some(5);
        crate::log_info!(crate::logging::Logger::new("sdvbot.quests"), "the board's order wants a prismatic slime: down the Mines from floor 5");
        let room = Box::new(Tidy::with_room(Keep::build(world, data, progress, true), 4));
        let task = Box::new(Sequence { label: format!("{DROPS_HUNT} prismatic slime"), tasks: vec![room, Box::new(hunt)] });
        return Some(Box::new(crate::tasks::town::Foremost(task)));
    }
    let ob = progress.quests.orders.iter().flat_map(|o| o.objectives.iter()).find(|ob| ob.kind == "CollectObjective" && !ob.complete)?;
    let named: Vec<String> = ob.tags.iter().flat_map(|set| set.split(',')).filter_map(|t| tag_item(data, t)).collect();
    let bones = ob.tags.iter().any(|t| t.contains("bone_item"));
    let (_, monster) = ORDER_DROPS.iter().find(|(id, _)| named.iter().any(|n| n == id) || bones && *id == "881")?;
    let (_, first, last) = LAIRS.iter().find(|(name, ..)| monster.contains(name))?;
    if world.player.deepest_mine < *first {
        return None;
    }
    crate::log_info!(crate::logging::Logger::new("sdvbot.quests"), "the board's order wants {} more of what {monster} leaves: a hunt on floors {first}-{last}", ob.count - ob.done);
    let room = Box::new(Tidy::with_room(Keep::build(world, data, progress, true), 8));
    // (round the lair again from its top, by the elevator, while the day lasts: one pass of floors 11 to 29 was over
    // at ten to five, eleven pieces of bug meat, and the rest of the day went on other things)
    let mut tasks: Vec<Box<dyn Task>> = vec![room];
    for _ in 0..DROPS_PASSES {
        let mut hunt = crate::tasks::mine::Mining::new(DROPS_HUNT_UNTIL, ((last + 5) / 5 * 5).min(120), false);
        hunt.lift_to = Some((first / 5 * 5).max(5));
        tasks.push(Box::new(hunt));
    }
    let task = Box::new(Sequence { label: format!("{DROPS_HUNT} {monster} drops"), tasks });
    // (the day's great errand after the farm's round, and its hours its own: held to its starting hour as `Early`, it
    // was cut off at eleven, an hour in, every day of Willy's second week)
    Some(Box::new(crate::tasks::town::Foremost(task)))
}

/// Offer a hunt of the lair's monster in place of the plain Mines trip, worth this much, going down from the deepest
/// stop of the elevator inside the lair.
fn hunt_worth(out: &mut Vec<Activity>, world: &World, monster: &str, value: f64) {
    let Some((_, first, last)) = LAIRS.iter().find(|(name, ..)| monster.contains(name)) else { return };
    let down = world.player.deepest_mine;
    if !out.iter().any(|a| matches!(a.kind, Kind::Mine { .. })) {
        return;
    }
    out.retain(|a| !matches!(a.kind, Kind::Mine { .. }));
    // (from the deepest stop of the elevator inside the lair: a bounty on sludges, at home from floor 81 to 119, was
    // hunted from floor 80 down with the elevator at 100, eight floors the quest at the bottom had no use for)
    // (and from a different stop of the lair each day: begun at its top every time, four hours never got past the
    // first five floors of the ghosts' thirty)
    let stops = (last / 5 - first / 5).max(0) + 1;
    let stop = if down > *last { first / 5 * 5 + 5 * (world.clock.days_played % stops) } else { (down / 5 * 5).max(first / 5 * 5) };
    // (the ore in sight on those floors comes along: the field's sprinklers and the tools' next steps wait on iron,
    // and a hunt for the Wizard's ectoplasm walks the iron floors for days)
    let kind = if down >= *first {
        Kind::Mine { target: ((last + 5) / 5 * 5).min(120), want_ore: true, lift: Some(stop) }
    } else {
        Kind::Mine { target: crate::plan::activities::mine_target(world), want_ore: false, lift: None }
    };
    out.push(Activity { kind, value, hours: 4.0, from: 600, to: 2200 });
}

/// The board's orders in the order they are taken when more than one is on offer: first those the bot can work at
/// (monsters to slay, fish to catch, wood or a crop to bring in, a thing to hand over), then those that end at a drop
/// box (not yet filled by the bot), the island's last.
/// The orders that pay in a crafting recipe, the likeliest to be finished first.
/// (Caroline's, for the solar panel, is left out: a hundred of an island crop shipped within the month, which no
/// field grows, and taken it held the one slot for four weeks at nought of a hundred, twice)
const RECIPE_ORDERS: [&str; 6] = ["Robin2", "Willy", "Gunther", "Wizard2", "Linus", "Wizard"];
/// What an order asks to be gathered that a monster of the Mines leaves behind: (the thing, the monster). Willy's
/// hundred pieces of bug meat, Gunther's hundred bone fragments.
const ORDER_DROPS: [(&str, &str); 2] = [("684", "Bug"), ("881", "Skeleton")];
/// The last weekday (Monday 1) a week's order is taken on: it is due the next Monday, five days off from a Wednesday.
const ORDER_TAKEN_BY: i64 = 3;
/// The day (counted from the first of the first spring) the town's special orders board opens
/// (`SpecialOrder.IsSpecialOrdersBoardUnlocked`: 58 days played).
const BOARD_OPENS: i64 = 58;
/// The givers of special orders in the order they are taken.
const ORDER_CHOICE: [&str; 17] =
    ["Wizard", "Clint", "Robin2", "Demetrius2", "Demetrius", "Lewis", "Emily", "Linus", "Willy", "Gunther", "Robin", "Pierre", "Gus", "Pam", "Evelyn", "Wizard2", "Willy2"];
/// What a ghost of the Mines leaves behind while the Wizard's order is open.
const ECTOPLASM: &str = "875";
/// The waters an order's kind of fish is caught in.
const WATERS: [(&str, &[&str]); 3] = [("fish_river", &["Town", "Forest"]), ("fish_ocean", &["Beach"]), ("fish_lake", &["Mountain"])];

/// The board's orders done by deliveries alone: (key, to whom, the items, one each). Emily's five gems.
const DELIVER_ORDERS: [(&str, &str, &[&str]); 1] = [("Emily", "Emily", &["64", "68", "60", "70", "66"])];

/// The object a context tag like `item_ruby` names, by its name.
fn tag_item(data: &GameData, tag: &str) -> Option<String> {
    // (or the object's id itself: `id_o_139`, the salmon Demetrius counts)
    if let Some(id) = tag.trim().strip_prefix("id_o_") {
        return Some(id.to_string());
    }
    let name = tag.trim().strip_prefix("item_")?;
    let norm = |n: &str| n.to_lowercase().replace(' ', "_").replace('\'', "");
    data.objects.0.values().find(|o| norm(&o.name) == name).map(|o| o.id.clone())
}

/// One dish that makes `item`, when its recipe is known and its ingredients are at hand (the kitchen is the house's).
fn cook(world: &World, data: &GameData, progress: &Progress, storage: Option<&Storage>, item: &str) -> Option<Box<dyn Task>> {
    if world.player.house < 1 {
        return None;
    }
    let r = data.recipes.making(item).filter(|r| r.cooking && progress.known_cooking.contains(&r.name))?;
    let label = format!("cook {} for a quest or bundle", r.name);
    let tidy = Box::new(Tidy::new(Keep::build(world, data, progress, storage.is_some()), false));
    let dish = fetching(r.ingredients.clone(), Box::new(Craft::new(&r.name, true, 1)));
    if from_chest(world, storage, &r.ingredients).is_some() {
        return Some(Box::new(Sequence { label, tasks: vec![tidy, dish] }));
    }
    // short only of what Pierre sells (rice, flour, sugar): bought first
    let (wants, cost) = crate::plan::milestones::pantry_run(world, storage, &r.ingredients)?;
    if wants.is_empty() || cost > world.player.money - crate::plan::milestones::CUSHION {
        return None;
    }
    let shop = crate::tasks::shop::Shopping::new("SeedShop", wants)?;
    Some(Box::new(Sequence { label, tasks: vec![tidy, Box::new(shop), dish] }))
}

/// Hay Marnie sells, for the fodder bundle.
const HAY: &str = "178";
/// Gold Marnie asks for one hay.
const HAY_PRICE: i64 = 50;

/// The Community Center: an area whose bundles are all done but never restored is restored; what a bundle wants that
/// a shop sells (hay) is bought, and a dish one wants (a maki roll for the chef's) is cooked.
fn community_center(world: &World, data: &GameData, progress: &Progress, storage: Option<&Storage>) -> Vec<Box<dyn Task>> {
    let mut out: Vec<Box<dyn Task>> = Vec::new();
    let c = &progress.center;
    if c.joja || c.complete || !c.can_read {
        return out;
    }
    let states = crate::data::bundles::states(&data.bundles, &c.bundles);
    // (areas 0..5 by the game's numbering; the Joja Mart's is not one of them)
    let finished = |area: usize| {
        let name = crate::tasks::donate::AREAS[area];
        let mine: Vec<_> = states.iter().filter(|s| s.bundle.area == name).collect();
        !mine.is_empty() && mine.iter().all(|s| s.complete())
    };
    if (0..6).any(|a| finished(a) && !c.areas.get(a).copied().unwrap_or(true)) {
        out.push(Box::new(crate::tasks::quest::RestoreArea::default()));
    }
    let wanted = crate::data::bundles::wanted_items(&states.into_iter().filter(|s| s.bundle.area != "Abandoned Joja Mart").collect::<Vec<_>>());
    let all = world.with_stored(storage);
    if let Some((n, _, _)) = wanted.get(HAY) {
        let short = n - all.count(HAY);
        if short > 0 && world.player.money >= short * HAY_PRICE + crate::plan::milestones::CUSHION {
            if let Some(shop) = crate::tasks::shop::Shopping::new("AnimalShop", vec![crate::tasks::shop::Want::id(&format!("(O){HAY}"), short, short * HAY_PRICE)]) {
                out.push(Box::new(shop));
            }
        }
    }
    for (id, (n, _, _)) in &wanted {
        if all.count(id) < *n && data.recipes.making(id).is_some_and(|r| r.cooking) {
            out.extend(cook(world, data, progress, storage, id));
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn what_is_at_hand_is_delivered() {
        let progress = Progress::parse(&json!({"quests": {"quests": [
            {"id": "108", "type": "ItemDeliveryQuest", "item": "(O)276", "count": 1, "target": "Caroline"},
            {"id": "101", "type": "ItemDeliveryQuest", "item": "(O)190", "count": 1, "target": "Jodi"},
            {"id": "25", "type": "Quest", "completed": true, "reward": 100}
        ]}}));
        let w = World::parse(&json!({"time": {"time": 700}, "inventory": [{"slot": 0, "id": "(O)276", "type": "object", "stack": 1}]}));
        let names: Vec<String> = errands(&w, &GameData::default(), &progress, None).iter().map(|t| t.name()).collect();
        assert_eq!(names, [&["claim the quest rewards"][..], &["deliver the quest items"; 6][..]].concat(), "a morning round, an afternoon one and the evening's");
    }
}
