//! The journal's own errands: claiming the rewards of finished quests, picking up a lost item where it lies, and
//! walking into a place with an item at the hour an event waits for (Marnie's cave carrot, Jodi's casserole).

use serde_json::json;

use crate::data::quests::QuestLog;
use crate::logging::Logger;
use crate::tasks::{busy, interact, Ctx, GoTo, Step, Task};
use crate::world::map::distance;
use crate::world::Pos;

static LOG: Logger = Logger::new("sdvbot.quests");

fn journal(ctx: &mut Ctx) -> Option<QuestLog> {
    ctx.game.get("/quests").ok().map(|v| QuestLog::parse(&v))
}

/// The journal's reward button for every finished quest.
#[derive(Default)]
pub struct ClaimRewards {
    sent: bool,
}

impl Task for ClaimRewards {
    fn name(&self) -> String {
        "claim the quest rewards".to_string()
    }

    fn step(&mut self, _ctx: &mut Ctx) -> Step {
        if self.sent {
            return Step::Done;
        }
        self.sent = true;
        Step::act("quest_rewards", json!({}))
    }
}

/// Pick up a quest's lost item where it lies (it appears once the farmer is in that location).
pub struct PickUp {
    pub quest: String,
    pub item: String,
    pub location: String,
    pub at: Pos,
    goto: Option<GoTo>,
    tries: i64,
}

impl PickUp {
    pub fn new(quest: &str, item: &str, location: &str, at: Pos) -> PickUp {
        PickUp { quest: quest.to_string(), item: item.to_string(), location: location.to_string(), at, goto: None, tries: 0 }
    }
}

impl Task for PickUp {
    fn place(&self) -> Option<String> {
        Some(self.location.clone())
    }

    fn name(&self) -> String {
        format!("find the lost {} in {}", self.item, self.location)
    }

    fn deadline(&self) -> Option<i64> {
        Some(2200)
    }

    fn step(&mut self, ctx: &mut Ctx) -> Step {
        if let Some(wait) = busy(ctx.world) {
            return wait;
        }
        if ctx.world.count(&self.item) > 0 {
            crate::log_info!(LOG, "found the lost {} for quest {}", self.item, self.quest);
            return Step::Done;
        }
        if self.tries >= 3 {
            // (the journal may say it was found and handed in already)
            let found = journal(ctx).is_none_or(|j| !j.has(&self.quest) || j.quests.iter().any(|q| q.id == self.quest && q.found));
            return if found { Step::Done } else { Step::Fail(format!("the lost {} is not at {:?}", self.item, self.at)) };
        }
        let w = ctx.world;
        if w.player.location == self.location && distance(w.player.pos(), self.at) <= 1 {
            self.tries += 1;
            ctx.maps.touch(&self.location);
            return interact(self.at, None);
        }
        let goto = self.goto.get_or_insert_with(|| GoTo::next_to(&self.location, self.at));
        match goto.step(ctx) {
            Step::Done => {
                self.goto = None;
                Step::Wait(0.0)
            }
            other => other,
        }
    }
}

/// A story quest that ends with the action button on one tile (the bush the shadowy figure hides in): the walk next
/// to it and the press, until the quest has left the journal.
pub struct Poke {
    quest: String,
    title: String,
    location: String,
    at: Pos,
    goto: Option<GoTo>,
    tries: i64,
}

impl Poke {
    pub fn new(quest: &str, title: &str, location: &str, at: Pos) -> Poke {
        Poke { quest: quest.to_string(), title: title.to_string(), location: location.to_string(), at, goto: None, tries: 0 }
    }
}

impl Task for Poke {
    fn place(&self) -> Option<String> {
        Some(self.location.clone())
    }

    fn spot(&self) -> Option<Pos> {
        Some(self.at)
    }

    fn name(&self) -> String {
        format!("look into \"{}\" at {} {:?}", self.title, self.location, self.at)
    }

    fn step(&mut self, ctx: &mut Ctx) -> Step {
        if let Some(wait) = busy(ctx.world) {
            return wait;
        }
        if self.tries >= 3 {
            let over = journal(ctx).is_none_or(|j| !j.has(&self.quest));
            if over {
                crate::log_info!(LOG, "the journal's \"{}\" is done", self.title);
            }
            return if over { Step::Done } else { Step::Fail(format!("nothing came of the tile at {:?}", self.at)) };
        }
        let w = ctx.world;
        if w.player.location == self.location && distance(w.player.pos(), self.at) <= 1 {
            self.tries += 1;
            return interact(self.at, None);
        }
        let goto = self.goto.get_or_insert_with(|| GoTo::next_to(&self.location, self.at));
        match goto.step(ctx) {
            Step::Done => {
                self.goto = None;
                Step::Wait(0.0)
            }
            other => other,
        }
    }
}

/// What is carried for an order's drop box (a dumpster, a barrel, a fridge) put into it: the walk to the box, and
/// the game's own putting-in of everything carried that the order takes.
pub struct DropOff {
    order: String,
    location: String,
    at: Pos,
    goto: Option<GoTo>,
    tries: i64,
}

impl DropOff {
    pub fn new(order: &str, location: &str, at: Pos) -> DropOff {
        DropOff { order: order.to_string(), location: location.to_string(), at, goto: None, tries: 0 }
    }
}

impl Task for DropOff {
    fn place(&self) -> Option<String> {
        Some(self.location.clone())
    }

    fn spot(&self) -> Option<Pos> {
        Some(self.at)
    }

    fn name(&self) -> String {
        format!("fill the drop box of {}'s order", self.order)
    }

    fn step(&mut self, ctx: &mut Ctx) -> Step {
        if let Some(wait) = busy(ctx.world) {
            return wait;
        }
        let w = ctx.world;
        if w.player.location == self.location && distance(w.player.pos(), self.at) <= 2 {
            self.tries += 1;
            // (once is all: what the box took is gone from the pack, and a second asking finds nothing to give)
            return if self.tries > 1 { Step::Done } else { Step::act("order_donate", json!({})) };
        }
        let goto = self.goto.get_or_insert_with(|| GoTo::next_to(&self.location, self.at));
        match goto.step(ctx) {
            Step::Done => {
                self.goto = None;
                Step::Wait(0.0)
            }
            other => other,
        }
    }
}

/// The gift box a farmhouse comes with (fifteen parsnip seeds; it stood unopened for two seasons): opened by a click,
/// like any chest. What it holds is handed to the farmer, and the box goes.
pub struct OpenGift {
    at: Pos,
    goto: Option<GoTo>,
    tries: i64,
}

/// What the gift box is to the game: a chest (of no item id: "(O)-1").
pub const GIFT_BOX: &str = "chest";
/// Where the bot remembers the box's tile while it stands unopened.
pub const GIFT_KEY: &str = "gift_box";

impl OpenGift {
    pub fn new(at: Pos) -> OpenGift {
        OpenGift { at, goto: None, tries: 0 }
    }
}

impl Task for OpenGift {
    fn place(&self) -> Option<String> {
        Some("FarmHouse".to_string())
    }

    fn name(&self) -> String {
        "open the gift box in the farmhouse".to_string()
    }

    fn step(&mut self, ctx: &mut Ctx) -> Step {
        if let Some(wait) = busy(ctx.world) {
            return wait;
        }
        let w = ctx.world;
        let here = w.player.location == "FarmHouse";
        if here && w.here.object_at(self.at.0, self.at.1).is_none() {
            crate::log_info!(LOG, "the gift box is opened");
            ctx.mem.forget(GIFT_KEY);
            ctx.mem.save();
            return Step::Done;
        }
        if self.tries >= 4 {
            return Step::Fail(format!("the gift box at {:?} would not open", self.at));
        }
        if here && distance(w.player.pos(), self.at) <= 1 {
            self.tries += 1;
            ctx.maps.touch("FarmHouse");
            return interact(self.at, None);
        }
        let goto = self.goto.get_or_insert_with(|| GoTo::next_to("FarmHouse", self.at));
        match goto.step(ctx) {
            Step::Done => {
                self.goto = None;
                Step::Wait(0.0)
            }
            other => other,
        }
    }
}

/// Walk into `location` carrying `item` between `from` and `to` (hhmm), for the event that finishes quest `quest`,
/// and wait out the event.
pub struct CarryIn {
    pub quest: String,
    pub item: String,
    pub location: String,
    pub from: i64,
    pub to: i64,
    /// where to wait before the hour (the event starts on walking in, not on being inside)
    pub outside: String,
    goto: Option<GoTo>,
    arrived: bool,
    waited: i64,
}

impl CarryIn {
    pub fn new(quest: &str, item: &str, location: &str, from: i64, to: i64, outside: &str) -> CarryIn {
        CarryIn { quest: quest.to_string(), item: item.to_string(), location: location.to_string(), from, to, outside: outside.to_string(), goto: None, arrived: false, waited: 0 }
    }
}

impl Task for CarryIn {
    fn place(&self) -> Option<String> {
        Some(self.location.clone())
    }

    fn name(&self) -> String {
        format!("bring the {} into {} (quest {})", self.item, self.location, self.quest)
    }

    fn not_before(&self) -> Option<i64> {
        Some(self.from)
    }

    fn deadline(&self) -> Option<i64> {
        Some(self.to)
    }

    /// (first once the hour comes: the walk there may be long)
    fn start_by(&self) -> Option<i64> {
        Some(self.from)
    }

    fn step(&mut self, ctx: &mut Ctx) -> Step {
        // (an event on screen: wait it out, the usual handling skips or clicks through it)
        if ctx.world.event.is_some() {
            return Step::Wait(0.5);
        }
        if let Some(wait) = busy(ctx.world) {
            return wait;
        }
        if ctx.world.count(&self.item) == 0 {
            // (inside, and the thing gone: the event took it, which is the errand done. It was logged as given up.)
            if ctx.world.player.location == self.location {
                crate::log_info!(LOG, "the {} was handed over in {} (quest {})", self.item, self.location, self.quest);
                return Step::Done;
            }
            return Step::Fail(format!("no {} carried", self.item));
        }
        // before the hour: outside, waiting (in there already, out again: only walking in starts the event)
        if ctx.world.clock.time < self.from {
            if ctx.world.player.location != self.outside {
                let goto = self.goto.get_or_insert_with(|| GoTo::location(&self.outside));
                return match goto.step(ctx) {
                    Step::Done => {
                        self.goto = None;
                        Step::Wait(0.0)
                    }
                    other => other,
                };
            }
            self.goto = None;
            return Step::Wait(1.0);
        }
        if ctx.world.player.location == self.location {
            if !self.arrived {
                self.arrived = true;
                return Step::Wait(1.0);
            }
            self.waited += 1;
            let open = journal(ctx).is_none_or(|j| j.has(&self.quest));
            if !open {
                crate::log_info!(LOG, "quest {} done in {}", self.quest, self.location);
                return Step::Done;
            }
            if self.waited > 3 {
                return Step::Fail(format!("no event in {} for quest {}", self.location, self.quest));
            }
            return Step::Wait(1.0);
        }
        let goto = self.goto.get_or_insert_with(|| GoTo::location(&self.location));
        match goto.step(ctx) {
            Step::Done => {
                self.goto = None;
                Step::Wait(0.0)
            }
            other => other,
        }
    }
}

/// A task held to the hours a place is open: not started before `from`, given up at `to`.
pub struct Between {
    pub from: i64,
    pub to: i64,
    pub task: Box<dyn Task>,
}

impl Task for Between {
    fn skip_one(&mut self) -> bool {
        self.task.skip_one()
    }

    fn place(&self) -> Option<String> {
        self.task.place()
    }

    fn spot(&self) -> Option<Pos> {
        self.task.spot()
    }

    fn name(&self) -> String {
        self.task.name()
    }

    fn fishes(&self) -> bool {
        self.task.fishes()
    }

    fn stands_by(&self) -> bool {
        self.task.stands_by()
    }

    fn not_before(&self) -> Option<i64> {
        Some(self.from)
    }

    fn deadline(&self) -> Option<i64> {
        Some(self.task.deadline().map_or(self.to, |d| d.min(self.to)))
    }

    /// (soon after it opens: an hour later the errand counts as due)
    fn start_by(&self) -> Option<i64> {
        Some(crate::world::time_of(crate::world::minutes_of(self.from) + 60).min(self.to))
    }

    fn step(&mut self, ctx: &mut Ctx) -> Step {
        self.task.step(ctx)
    }

    fn on_menu(&mut self, ctx: &mut Ctx) -> Option<Step> {
        self.task.on_menu(ctx)
    }

    fn wants(&self) -> Vec<(String, i64)> {
        self.task.wants()
    }
}

/// A task behind a house door shut until `open`: the wait is spent walking up to that door (begun at eight, a call
/// on Marnie found "no way" to her and was dropped for the day).
pub struct Behind {
    pub open: i64,
    pub door: String,
    pub task: Box<dyn Task>,
    pub goto: Option<GoTo>,
}

impl Task for Behind {
    fn place(&self) -> Option<String> {
        Some(self.door.clone())
    }

    fn name(&self) -> String {
        self.task.name()
    }

    fn fishes(&self) -> bool {
        self.task.fishes()
    }

    fn stands_by(&self) -> bool {
        true
    }

    fn deadline(&self) -> Option<i64> {
        self.task.deadline()
    }

    fn step(&mut self, ctx: &mut Ctx) -> Step {
        if ctx.world.clock.time < self.open {
            return crate::tasks::wait_at_door(ctx, &mut self.goto, &self.door);
        }
        self.goto = None;
        self.task.step(ctx)
    }

    fn on_menu(&mut self, ctx: &mut Ctx) -> Option<Step> {
        self.task.on_menu(ctx)
    }

    fn wants(&self) -> Vec<(String, i64)> {
        self.task.wants()
    }
}

/// Into the Community Center, where an area whose bundles are all done has its restoration run (it never ran when
/// two of its bundles were finished at one visit).
#[derive(Default)]
pub struct RestoreArea {
    goto: Option<GoTo>,
    sent: bool,
}

impl Task for RestoreArea {
    fn place(&self) -> Option<String> {
        Some("CommunityCenter".to_string())
    }

    fn name(&self) -> String {
        "restore a finished area of the Community Center".to_string()
    }

    fn shut_today(&self, clock: &crate::world::Clock) -> bool {
        crate::data::calendar::big_festival(clock).is_some()
    }

    fn step(&mut self, ctx: &mut Ctx) -> Step {
        if ctx.world.event.is_some() {
            return Step::Wait(0.5);
        }
        if let Some(wait) = busy(ctx.world) {
            return wait;
        }
        if self.sent {
            return Step::Done;
        }
        if ctx.world.player.location == "CommunityCenter" {
            self.sent = true;
            crate::log_info!(LOG, "restoring the finished areas of the Community Center");
            return Step::act("cc_restore", json!({}));
        }
        let goto = self.goto.get_or_insert_with(|| GoTo::location("CommunityCenter"));
        match goto.step(ctx) {
            Step::Done => {
                self.goto = None;
                Step::Wait(0.0)
            }
            other => other,
        }
    }
}

/// The Help Wanted board outside Pierre's: its notice of the day taken (the delivery that follows is a visit).
pub const BOARD: (&str, Pos) = ("Town", (42, 56));

#[derive(Default)]
pub struct AcceptDaily {
    goto: Option<GoTo>,
    tries: i64,
}

impl Task for AcceptDaily {
    fn place(&self) -> Option<String> {
        Some(BOARD.0.to_string())
    }

    fn spot(&self) -> Option<Pos> {
        Some(BOARD.1)
    }

    fn name(&self) -> String {
        "take the Help Wanted notice".to_string()
    }

    fn step(&mut self, ctx: &mut Ctx) -> Step {
        if let Some(wait) = busy(ctx.world) {
            return wait;
        }
        // taken (by this task or another): done
        if journal(ctx).is_none_or(|j| j.daily.is_none()) {
            return Step::Done;
        }
        let w = ctx.world;
        if w.player.location == BOARD.0 && distance(w.player.pos(), BOARD.1) <= 2 {
            self.tries += 1;
            if self.tries > 2 {
                return Step::Fail("the board would not give its notice".to_string());
            }
            return Step::act("accept_daily", json!({}));
        }
        let goto = self.goto.get_or_insert_with(|| GoTo::next_to(BOARD.0, BOARD.1));
        match goto.step(ctx) {
            Step::Done => {
                self.goto = None;
                Step::Wait(0.0)
            }
            other => other,
        }
    }
}

/// Use an action tile once (the Skull Cavern's door, which the Skull Key unlocks: that is what its quest asks).
pub struct Touch {
    pub label: String,
    pub location: String,
    pub at: Pos,
    goto: Option<GoTo>,
    sent: bool,
}

impl Touch {
    pub fn new(label: &str, location: &str, at: Pos) -> Touch {
        Touch { label: label.to_string(), location: location.to_string(), at, goto: None, sent: false }
    }
}

/// The Skull Cavern's door, in the cave behind the desert's skull.
pub const SKULL_DOOR: (&str, Pos) = ("SkullCave", (3, 3));

impl Task for Touch {
    fn place(&self) -> Option<String> {
        Some(self.location.clone())
    }

    fn name(&self) -> String {
        self.label.clone()
    }

    fn step(&mut self, ctx: &mut Ctx) -> Step {
        if let Some(wait) = busy(ctx.world) {
            return wait;
        }
        if self.sent {
            return Step::Done;
        }
        let w = ctx.world;
        if w.player.location == self.location && distance(w.player.pos(), self.at) <= 1 {
            self.sent = true;
            // (a tool in hand: an object held would be offered)
            let tool = w.items().find(|i| i.tool.is_some()).map(|i| i.slot);
            return interact(self.at, tool);
        }
        let goto = self.goto.get_or_insert_with(|| GoTo::next_to(&self.location, self.at));
        match goto.step(ctx) {
            Step::Done => {
                self.goto = None;
                Step::Wait(0.0)
            }
            other => other,
        }
    }
}

/// The special orders board by the mayor's: one of its orders accepted.
pub const ORDER_BOARD: (&str, Pos) = ("Town", (62, 93));

pub struct AcceptOrder {
    pub key: String,
    goto: Option<GoTo>,
    tries: i64,
    /// the board it is taken from: the town's, or the one in Mr. Qi's Walnut Room
    board: (String, Pos),
}

impl AcceptOrder {
    pub fn new(key: &str) -> AcceptOrder {
        AcceptOrder::at(key, ORDER_BOARD.0, ORDER_BOARD.1)
    }

    pub fn at(key: &str, place: &str, board: Pos) -> AcceptOrder {
        AcceptOrder { key: key.to_string(), goto: None, tries: 0, board: (place.to_string(), board) }
    }
}

impl Task for AcceptOrder {
    fn place(&self) -> Option<String> {
        Some(self.board.0.clone())
    }

    fn spot(&self) -> Option<Pos> {
        Some(self.board.1)
    }

    fn name(&self) -> String {
        format!("take {}'s special order", self.key)
    }

    fn step(&mut self, ctx: &mut Ctx) -> Step {
        if let Some(wait) = busy(ctx.world) {
            return wait;
        }
        if journal(ctx).is_some_and(|j| j.orders.iter().any(|o| o.key == self.key)) {
            crate::log_info!(LOG, "took {}'s special order", self.key);
            return Step::Done;
        }
        let w = ctx.world;
        if w.player.location == self.board.0 && distance(w.player.pos(), self.board.1) <= 2 {
            self.tries += 1;
            if self.tries > 2 {
                return Step::Fail(format!("the board would not give {}'s order", self.key));
            }
            return Step::act("accept_order", json!({ "key": self.key }));
        }
        let goto = self.goto.get_or_insert_with(|| GoTo::next_to(&self.board.0, self.board.1));
        match goto.step(ctx) {
            Step::Done => {
                self.goto = None;
                Step::Wait(0.0)
            }
            other => other,
        }
    }
}

/// One of the journal's errands, marked as such: the bot does these ahead of the day's other errands, and plans them
/// anew whenever the journal changes.
pub struct QuestErrand(pub Box<dyn Task>);

impl Task for QuestErrand {
    fn skip_one(&mut self) -> bool {
        self.0.skip_one()
    }

    fn for_quest(&self) -> bool {
        true
    }

    fn name(&self) -> String {
        self.0.name()
    }

    fn step(&mut self, ctx: &mut Ctx) -> Step {
        self.0.step(ctx)
    }

    fn deadline(&self) -> Option<i64> {
        self.0.deadline()
    }

    fn shut_today(&self, clock: &crate::world::Clock) -> bool {
        self.0.shut_today(clock)
    }

    fn not_before(&self) -> Option<i64> {
        self.0.not_before()
    }

    fn achieved(&self) -> Option<i64> {
        self.0.achieved()
    }

    fn fishes(&self) -> bool {
        self.0.fishes()
    }

    fn stands_by(&self) -> bool {
        self.0.stands_by()
    }

    fn place(&self) -> Option<String> {
        self.0.place()
    }

    fn spot(&self) -> Option<Pos> {
        self.0.spot()
    }

    fn wants(&self) -> Vec<(String, i64)> {
        self.0.wants()
    }

    fn start_by(&self) -> Option<i64> {
        self.0.start_by()
    }

    fn keeps_order(&self) -> bool {
        self.0.keeps_order()
    }

    fn on_menu(&mut self, ctx: &mut Ctx) -> Option<Step> {
        self.0.on_menu(ctx)
    }
}
