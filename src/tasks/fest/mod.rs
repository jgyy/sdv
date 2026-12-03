//! Festivals the farm's progress needs something from. The Stardew Valley Fair (fall 16) is the first: a stardrop
//! is on its prize counter for two thousand star tokens, and a scarecrow of the set the Deluxe Scarecrow's recipe
//! asks for. The tokens come from the grange display (what the farm has to show, judged by Lewis) and are grown at
//! the wheel, which lands on green three times in four.
//!
//! A festival is an event of the game: while it runs the bot's looks all come to [`Task::on_menu`], which is where
//! this task does its walking and clicking.

pub mod booth;
pub mod luau;

use serde_json::json;

use crate::nav::Avoid;
use crate::tasks::{Ctx, GoTo, Step, Task};
use crate::world::map::distance;
use crate::world::{Fest, Item, ItemKind, Pos, World};

/// What the errand is called.
pub const FAIR: &str = "a day at the Fair";
/// The stardrop and the scarecrow on the Fair's prize counter: (item, star tokens).
const PRIZES: [(&str, i64); 2] = [("(O)434", 2000), ("(BC)110", 800)];
/// Spins of the wheel at most (a third of the tokens on green each time: from the fifty tokens of a last place
/// forty or so reach both prizes).
const SPINS: i64 = 80;
/// The festival is left when nothing has come of this many looks in a row.
const PATIENCE: i64 = 400;
/// Game categories the grange's judges count as kinds of produce.
pub const KINDS: [i64; 12] = [-75, -79, -81, -80, -4, -26, -27, -7, -5, -6, -18, -12];

/// What a thing is worth in the grange display, as Lewis counts it: its quality, and its price by steps.
pub fn grange_points(item: &Item) -> i64 {
    let price = item.price;
    let steps = [20, 90, 200].iter().filter(|s| price >= **s).count() as i64;
    item.quality + 1 + steps + i64::from(price >= 300 && item.quality < 2) + i64::from(price >= 400 && item.quality < 1)
}

/// The nine things to show: the best of each kind of produce first (each kind shown is worth five points, six kinds
/// at most), then the best of what is left, one of a kind.
pub fn grange_picks<'a>(items: impl Iterator<Item = &'a Item>, spoken: &dyn Fn(&Item) -> bool) -> Vec<&'a Item> {
    let mut all: Vec<&Item> = items.filter(|i| i.kind == ItemKind::Object && i.tool.is_none() && i.price > 0 && !spoken(i)).collect();
    all.sort_by_key(|i| (-grange_points(i), -i.price, i.id.clone()));
    let mut picks: Vec<&Item> = Vec::new();
    for kind in KINDS {
        if let Some(best) = all.iter().find(|i| i.category == kind && !picks.iter().any(|p| p.id == i.id)) {
            picks.push(best);
        }
    }
    picks.sort_by_key(|i| -grange_points(i));
    picks.truncate(9);
    for i in &all {
        if picks.len() >= 9 {
            break;
        }
        if !picks.iter().any(|p| p.id == i.id) {
            picks.push(i);
        }
    }
    picks
}

/// What the last click at the Fair was for, so that the question which follows is answered right.
#[derive(Clone, Copy, Debug, PartialEq)]
enum Asked {
    /// Nothing in particular.
    Nothing,
    /// Lewis, to judge the grange display.
    Judging,
    /// Lewis, asked again for the result and the tokens.
    Result,
    /// The wheel.
    Wheel,
    /// The prize counter.
    Prizes,
}

/// A day at the Fair.
pub struct Fair {
    /// the walk into town
    goto: Option<GoTo>,
    /// what the last click on a booth or on Lewis was for (the answer to the question that follows)
    asked: Asked,
    /// whether the grange display has been set up
    shown: bool,
    /// whether Lewis has been asked to judge
    judging: bool,
    /// whether the tokens for the display have been collected
    paid: bool,
    /// spins of the wheel so far
    spins: i64,
    /// prizes bought
    bought: Vec<String>,
    /// prizes the counter would not sell
    refused: Vec<String>,
    /// looks at the festival since something last changed
    looks: i64,
    /// whether the festival has been left
    left: bool,
    /// star tokens held at the last look
    tokens: i64,
    /// when the wheel was last clicked
    clicked: f64,
    /// the prize being paid for, and the tokens held before
    paying: Option<(&'static str, i64)>,
    /// star tokens held before the prize being paid for
    before: i64,
}

impl Default for Fair {
    fn default() -> Fair {
        Fair {
            goto: None,
            asked: Asked::Nothing,
            shown: false,
            judging: false,
            paid: false,
            spins: 0,
            bought: Vec::new(),
            refused: Vec::new(),
            looks: 0,
            left: false,
            tokens: 0,
            clicked: 0.0,
            paying: None,
            before: 0,
        }
    }
}

impl Fair {
    /// A walk to beside `target` on the festival's ground, or the click on it once there.
    fn at(&mut self, ctx: &mut Ctx, fest: &Fest, target: Pos, asked: Asked) -> Step {
        let w = ctx.world;
        let me = w.player.pos();
        if (me.0 - target.0).abs() <= 1 && (me.1 - target.1).abs() <= 1 && !w.player.walking {
            self.asked = asked;
            return Step::act("festival_use", json!({"x": target.0, "y": target.1}));
        }
        if w.player.walking {
            return Step::Wait(0.2);
        }
        let grid = match ctx.here() {
            Ok(g) => g,
            Err(e) => return Step::Fail(e.0),
        };
        // (the people of the festival stand where they stand)
        let avoid = Avoid(fest.actors.iter().map(|(_, p)| *p).filter(|p| *p != target).collect());
        match crate::nav::path_next_to(&grid, me, target, &avoid).or_else(|| crate::nav::path_next_to(&grid, me, target, &Avoid::none())) {
            Some((path, _, _)) if !path.is_empty() => Step::act("walk", json!({"path": path.iter().map(|p| json!([p.0, p.1])).collect::<Vec<_>>()})),
            _ => {
                self.looks += 20;
                Step::Wait(0.5)
            }
        }
    }

    /// The next prize the tokens buy.
    fn prize(&self, tokens: i64) -> Option<(&'static str, i64)> {
        PRIZES.iter().copied().find(|(id, cost)| tokens >= *cost && !self.bought.iter().any(|b| b == id) && !self.refused.iter().any(|b| b == id))
    }

    /// Tokens still to win: for every prize not bought yet.
    fn short(&self, tokens: i64) -> i64 {
        PRIZES.iter().filter(|(id, _)| !self.bought.iter().any(|b| b == id) && !self.refused.iter().any(|b| b == id)).map(|(_, cost)| cost).sum::<i64>() - tokens
    }

    /// One look at the Fair: answer the menu in front of the farmer, or walk to the next thing to click.
    fn festival(&mut self, ctx: &mut Ctx, fest: &Fest) -> Step {
        let w = ctx.world;
        self.looks += 1;
        // (what is had already is not bought again: the stardrop eaten years before, the rarecrow standing on the
        // farm; 3000 tokens went on the two once the ribbon brought the farmer back)
        if self.looks == 1 {
            if ctx.progress.stardrop("CF_Fair") {
                self.bought.push("(O)434".to_string());
            }
            if !ctx.mem.recall("rarecrow_110").is_null() || w.count("(BC)110") > 0 {
                self.bought.push("(BC)110".to_string());
            }
        }
        if fest.tokens != self.tokens {
            crate::log_info!(crate::logging::Logger::new("sdvbot.fair"), "star tokens: {} -> {}", self.tokens, fest.tokens);
            self.tokens = fest.tokens;
            self.looks = 0;
        }
        if let Some(menu) = &w.menu {
            let key = |wanted: &[&str]| menu.responses.iter().find(|r| wanted.iter().any(|k| r.key.eq_ignore_ascii_case(k))).map(|r| r.key.clone());
            return match menu.kind.as_str() {
                "DialogueBox" if !menu.responses.is_empty() => {
                    let wanted: &[&str] = match self.asked {
                        Asked::Judging | Asked::Prizes => &["yes"],
                        Asked::Wheel => &["Green"],
                        _ => &["no", "Leave", "I"],
                    };
                    match key(wanted).or_else(|| key(&["no", "Leave", "I"])) {
                        Some(k) => {
                            if self.asked == Asked::Judging {
                                self.judging = true;
                            }
                            Step::act("answer", json!({ "key": k }))
                        }
                        None => Step::act("menu_click", json!({})),
                    }
                }
                "DialogueBox" => {
                    if self.asked == Asked::Result {
                        self.paid = true;
                    }
                    Step::act("menu_click", json!({}))
                }
                // a third of the tokens on green (never more than is still to win): green comes up three times in
                // four, and a third at a time grows the stake fastest but for half, with far fewer bad runs
                "NumberSelectionMenu" => {
                    self.spins += 1;
                    let bet = (fest.tokens / 3).max(10).min(self.short(fest.tokens).max(1)).min(fest.tokens).max(1);
                    Step::act("number", json!({ "value": bet }))
                }
                // (the wheel takes its time; a click when it has stopped puts it away)
                "WheelSpinGame" => {
                    let now = crate::base::clock();
                    if now - self.clicked < 1.5 {
                        return Step::Wait(0.5);
                    }
                    self.clicked = now;
                    Step::act("menu_click", json!({}))
                }
                "ShopMenu" => match self.prize(fest.tokens) {
                    Some((id, _)) => {
                        // (said once: a counter that will not sell it is not asked again)
                        if self.bought.iter().chain(self.refused.iter()).any(|b| b == id) {
                            return Step::act("menu_close", json!({}));
                        }
                        self.refused.push(id.to_string());
                        self.paying = PRIZES.iter().copied().find(|(p, _)| *p == id);
                        self.before = fest.tokens;
                        crate::log_info!(crate::logging::Logger::new("sdvbot.fair"), "buying {id} with {} star tokens", fest.tokens);
                        Step::act("buy", json!({"id": id, "count": 1}))
                    }
                    None => Step::act("menu_close", json!({})),
                },
                _ => Step::act("menu_close", json!({})),
            };
        }
        if !w.player.can_move {
            // (the judging plays itself out)
            return Step::Wait(0.5);
        }
        // a prize paid for (the tokens went: a stardrop is eaten at the counter and never seen in the pack) was not
        // refused after all
        if let Some((id, cost)) = self.paying.take() {
            if self.before - fest.tokens >= cost {
                self.bought.push(id.to_string());
                self.refused.retain(|r| r != id);
                self.looks = 0;
            }
        }
        if self.looks > PATIENCE {
            crate::log_warning!(crate::logging::Logger::new("sdvbot.fair"), "nothing more comes of the Fair: leaving with {} star tokens, bought {:?}", fest.tokens, self.bought);
            self.left = true;
            return Step::act("festival_leave", json!({}));
        }
        let spot = |kind: &str| fest.spots.iter().filter(|(k, _)| k == kind).map(|(_, p)| *p).min_by_key(|p| distance(*p, w.player.pos()));
        let lewis = fest.actors.iter().find(|(n, _)| n == "Lewis").map(|(_, p)| *p);
        // the display first: nine of the best the farm has
        if !fest.judged && !self.shown {
            self.shown = true;
            let keep_out = |_: &Item| false;
            let slots: Vec<i64> = grange_picks(w.items(), &keep_out).iter().map(|i| i.slot).collect();
            crate::log_info!(
                crate::logging::Logger::new("sdvbot.fair"),
                "the grange display: {:?}",
                grange_picks(w.items(), &keep_out).iter().map(|i| format!("{} ({})", i.name, grange_points(i))).collect::<Vec<_>>()
            );
            return Step::act("festival_grange", json!({ "slots": slots }));
        }
        // Lewis judges it, and pays the tokens when asked again
        if let Some(lewis) = lewis {
            if !fest.judged && !self.judging {
                return self.at(ctx, fest, lewis, Asked::Judging);
            }
            if !fest.judged {
                return Step::Wait(0.5);
            }
            if !self.paid {
                return self.at(ctx, fest, lewis, Asked::Result);
            }
        }
        // the prizes the tokens buy; the wheel for those they do not buy yet
        if self.prize(fest.tokens).is_some() {
            if let Some(counter) = spot("prizes") {
                return self.at(ctx, fest, counter, Asked::Prizes);
            }
        }
        if self.short(fest.tokens) > 0
            && self.short(fest.tokens) < i64::MAX / 2
            && fest.tokens > 0
            && self.spins < SPINS
            && PRIZES.iter().any(|(id, _)| !self.bought.iter().chain(self.refused.iter()).any(|b| b == id))
        {
            if let Some(wheel) = spot("wheel") {
                return self.at(ctx, fest, wheel, Asked::Wheel);
            }
        }
        crate::log_info!(crate::logging::Logger::new("sdvbot.fair"), "leaving the Fair with {} star tokens after {} spins: bought {:?}", fest.tokens, self.spins, self.bought);
        self.left = true;
        Step::act("festival_leave", json!({}))
    }
}

impl Task for Fair {
    fn stands_by(&self) -> bool {
        true
    }

    fn name(&self) -> String {
        FAIR.to_string()
    }

    fn place(&self) -> Option<String> {
        Some("Town".to_string())
    }

    fn step(&mut self, ctx: &mut Ctx) -> Step {
        if self.left {
            ctx.maps.to_festival = false;
            return Step::Done;
        }
        // into town, festival or no: walking onto its ground is what begins it
        ctx.maps.to_festival = true;
        let step = self.goto.get_or_insert_with(|| GoTo::location("Town")).step(ctx);
        match step {
            Step::Done => {
                self.goto = None;
                // (in town with no festival about: it is over, or it never was)
                self.looks += 1;
                if self.looks > 20 {
                    ctx.maps.to_festival = false;
                    return Step::Fail("no festival in town".to_string());
                }
                Step::Wait(0.5)
            }
            Step::Fail(why) => {
                ctx.maps.to_festival = false;
                Step::Fail(why)
            }
            other => other,
        }
    }

    fn on_menu(&mut self, ctx: &mut Ctx) -> Option<Step> {
        let fest = ctx.world.festival.clone()?;
        if self.left {
            return Some(Step::Wait(0.5));
        }
        Some(self.festival(ctx, &fest))
    }
}

/// The errand of the festival the farmer stands in, when the bot knows what to do there and the errand in hand
/// (`current`, by its name) is not that already: the Fair's day, or a booth's shopping.
pub fn errand(world: &World, current: Option<String>) -> Option<Box<dyn Task>> {
    let id = world.festival.as_ref()?.id.as_str();
    let task: Box<dyn Task> = if id == "festival_fall16" {
        Box::new(Fair::default())
    } else if id == luau::ID {
        Box::new(luau::Luau::new(crate::data::calendar::festival_named("Luau")?))
    } else {
        let (name, _) = booth::BOOTHS.iter().find(|(_, fest)| *fest == id)?;
        let wants = crate::plan::economy::RARECROWS.iter().filter(|r| world.count(r) == 0).map(|r| r.to_string()).collect();
        Box::new(booth::Booth::new(crate::data::calendar::festival_named(name)?, wants))
    };
    (current != Some(task.name())).then_some(task)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn item(id: &str, category: i64, price: i64, quality: i64) -> Item {
        let v = json!({"slot": 0, "id": id, "name": id, "type": "object", "stack": 3, "category": category, "price": price, "quality": quality});
        Item::parse(&v).unwrap()
    }

    #[test]
    fn the_grange_counts_quality_and_price() {
        assert_eq!(grange_points(&item("(O)24", -75, 35, 0)), 2, "a parsnip: one for itself, one for twenty gold");
        assert_eq!(grange_points(&item("(O)276", -75, 320, 0)), 5, "a pumpkin");
        assert_eq!(grange_points(&item("(O)72", -12, 750, 0)), 6, "a diamond");
        assert_eq!(grange_points(&item("(O)254", -79, 375, 2)), 6, "a gold melon: its star counts, its price steps stop at 200");
    }

    #[test]
    fn a_kind_of_each_before_two_of_one() {
        let items = [item("(O)72", -12, 750, 0), item("(O)64", -12, 250, 0), item("(O)276", -75, 320, 0), item("(O)254", -79, 250, 0), item("(O)128", -4, 200, 0), item("(O)196", -7, 110, 0)];
        let picks = grange_picks(items.iter(), &|_| false);
        assert_eq!(picks.len(), 6);
        let kinds: std::collections::HashSet<i64> = picks.iter().map(|i| i.category).collect();
        assert_eq!(kinds.len(), 5, "minerals, vegetables, fruit, fish, cooking");
    }
}
