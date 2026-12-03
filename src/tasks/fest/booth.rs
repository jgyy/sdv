//! A festival's shop. Some things are sold only at a festival's booth and the collections ask for them: the
//! Jack-O-Lantern's recipe and a scarecrow of the set on Spirit's Eve (fall 27), another of the set at the Festival of
//! Ice (winter 8), the Tub o' Flowers and a third at the Flower Dance (spring 24). The farmer walks in during its
//! hours (walking onto the ground begins the festival), opens the shop at its counter or by its keeper, buys what is
//! still missing, and leaves.

use serde_json::json;

use crate::data::calendar::Festival;
use crate::nav::Avoid;
use crate::tasks::{Ctx, GoTo, Step, Task};
use crate::world::{Fest, Pos};

/// What the errand is called (with the festival's name after).
pub const BOOTH: &str = "shop at the booth of";
/// The festivals with a booth worth the walk, by the game's name for each.
pub const BOOTHS: [(&str, &str); 4] = [("Spirit's Eve", "festival_fall27"), ("Festival of Ice", "festival_winter8"), ("Flower Dance", "festival_spring24"), ("Egg Festival", "festival_spring13")];
/// Who keeps a festival's shop.
const KEEPERS: [&str; 2] = ["Pierre", "Lewis"];
/// Looks at the festival with nothing bought before it is left.
const PATIENCE: i64 = 300;
/// The least gold worth the walk (a recipe is two thousand).
pub const PURSE: i64 = 2000;

/// A visit to a festival's shop: walk in, open the counter, buy what is wanted, leave.
pub struct Booth {
    /// the festival being shopped at
    festival: &'static Festival,
    /// things wanted besides every recipe not known: qualified ids (the scarecrows of the set not owned yet)
    wants: Vec<String>,
    /// the walk onto the festival's ground
    goto: Option<GoTo>,
    /// looks at the festival since the last purchase
    looks: i64,
    /// counters and keepers clicked already
    tried: Vec<Pos>,
    /// ids bought so far
    bought: Vec<String>,
    /// ids asked for and not yet seen bought (the counter may refuse them)
    refused: Vec<String>,
    /// whether the shop menu has been opened
    shopped: bool,
    /// whether the festival has been left
    left: bool,
    /// things bought by the dozen (the Egg Festival's strawberry seeds): (qualified id, how many)
    bulk: Vec<(String, i64)>,
}

impl Booth {
    /// A shopping visit to `festival` for the recipes not known and the `wants` ids.
    pub fn new(festival: &'static Festival, wants: Vec<String>) -> Booth {
        Booth { festival, wants, goto: None, looks: 0, tried: Vec::new(), bought: Vec::new(), refused: Vec::new(), shopped: false, left: false, bulk: Vec::new() }
    }

    /// Also these, so many of each (as far as the purse goes).
    pub fn buying(mut self, bulk: Vec<(String, i64)>) -> Booth {
        self.bulk = bulk;
        self
    }

    /// A walk to beside `target`, or the click on it once there.
    fn at(&mut self, ctx: &mut Ctx, fest: &Fest, target: Pos) -> Step {
        let w = ctx.world;
        let me = w.player.pos();
        if (me.0 - target.0).abs() <= 1 && (me.1 - target.1).abs() <= 1 && !w.player.walking {
            self.tried.push(target);
            return Step::act("festival_use", json!({"x": target.0, "y": target.1}));
        }
        if w.player.walking {
            return Step::Wait(0.2);
        }
        let grid = match ctx.here() {
            Ok(g) => g,
            Err(e) => return Step::Fail(e.0),
        };
        let avoid = Avoid(fest.actors.iter().map(|(_, p)| *p).filter(|p| *p != target).collect());
        match crate::nav::path_next_to(&grid, me, target, &avoid).or_else(|| crate::nav::path_next_to(&grid, me, target, &Avoid::none())) {
            Some((path, _, _)) if !path.is_empty() => Step::act("walk", json!({"path": path.iter().map(|p| json!([p.0, p.1])).collect::<Vec<_>>()})),
            _ => {
                // (no way to it: another is tried)
                self.tried.push(target);
                Step::Wait(0.2)
            }
        }
    }

    /// One look at the festival: answer the menu in front of the farmer, or walk to the next counter or keeper to click.
    fn festival(&mut self, ctx: &mut Ctx, fest: &Fest) -> Step {
        let w = ctx.world;
        self.looks += 1;
        let log = crate::logging::Logger::new("sdvbot.booth");
        if let Some(menu) = &w.menu {
            return match menu.kind.as_str() {
                "ShopMenu" => {
                    self.shopped = true;
                    let money = w.player.money;
                    let stock = &menu.stock;
                    // (a recipe and the thing it makes may share an id: each is asked for once, by id and kind)
                    let key = |e: &crate::world::StockEntry| format!("{}{}", e.id.as_str(), if e.recipe { " recipe" } else { "" });
                    let asked = |e: &crate::world::StockEntry| self.bought.iter().chain(self.refused.iter()).any(|b| *b == key(e));
                    // every recipe not known yet, and the things asked for (themselves, not their recipes)
                    let many = |e: &crate::world::StockEntry| self.bulk.iter().find(|(id, _)| e.id.as_str() == id).map(|(_, n)| *n);
                    let wanted = |e: &crate::world::StockEntry| if e.recipe { !e.known } else { self.wants.iter().any(|want| e.id.as_str() == want) || many(e).is_some() };
                    // the recipes first (the collections cannot do without them), then the dearest the purse still buys
                    let next = stock.iter().filter(|e| wanted(e) && !asked(e) && e.price <= money).max_by_key(|e| (e.recipe, e.price));
                    match next {
                        Some(e) => {
                            crate::log_info!(log, "buying {} ({}) for {}g at {}", e.name.as_str(), e.id.as_str(), e.price, self.festival.name);
                            // (said once: what the counter will not sell is not asked for again)
                            self.refused.push(key(e));
                            self.looks = 0;
                            let count = if e.recipe { 1 } else { many(e).map_or(1, |n| n.min(money / e.price.max(1)).max(1)) };
                            Step::act("buy", json!({"id": e.id, "count": count, "recipe": e.recipe}))
                        }
                        None => {
                            let names: Vec<String> = stock.iter().map(|e| format!("{} {}g", e.name.as_str(), e.price)).collect();
                            crate::log_info!(log, "done at the booth of {} with {money}g left; it sells: {}", self.festival.name, names.join(", "));
                            Step::act("menu_close", json!({}))
                        }
                    }
                }
                "DialogueBox" if !menu.responses.is_empty() => {
                    let key = |wanted: &[&str]| menu.responses.iter().find(|r| wanted.iter().any(|k| r.key.to_lowercase().contains(&k.to_lowercase()))).map(|r| r.key.clone());
                    match key(&["shop", "buy"]).or_else(|| key(&["no", "leave"])) {
                        Some(k) => Step::act("answer", json!({ "key": k })),
                        None => Step::act("menu_click", json!({})),
                    }
                }
                "DialogueBox" => Step::act("menu_click", json!({})),
                _ => Step::act("menu_close", json!({})),
            };
        }
        if !w.player.can_move {
            return Step::Wait(0.5);
        }
        // the shop's counter, by what its tile says; then whoever keeps a festival's shop
        let counters = fest.spots.iter().filter(|(kind, _)| kind.to_lowercase().contains("shop")).map(|(_, p)| *p);
        let keepers = KEEPERS.iter().filter_map(|k| fest.actors.iter().find(|(n, _)| n == k).map(|(_, p)| *p));
        let next = counters.chain(keepers).find(|p| !self.tried.contains(p));
        match next.filter(|_| !self.shopped && self.looks <= PATIENCE) {
            Some(target) => self.at(ctx, fest, target),
            None => {
                crate::log_info!(
                    log,
                    "leaving {}: shopped {}, clicked {:?}; counters {:?}, people {:?}",
                    self.festival.name,
                    self.shopped,
                    self.tried,
                    fest.spots,
                    fest.actors.iter().map(|(n, _)| n.as_str()).collect::<Vec<_>>()
                );
                self.left = true;
                Step::act("festival_leave", json!({}))
            }
        }
    }
}

impl Task for Booth {
    fn stands_by(&self) -> bool {
        true
    }

    fn name(&self) -> String {
        format!("{BOOTH} {}", self.festival.name)
    }

    fn place(&self) -> Option<String> {
        Some(self.festival.location.to_string())
    }

    /// (the festival's own hour: begun at twenty to nine in the evening for the ten o'clock Spirit's Eve, the farmer
    /// stood on the farm an hour and twenty minutes; the day's other work goes first, the bot's fillers between)
    fn not_before(&self) -> Option<i64> {
        Some(self.festival.open)
    }

    /// (and its end: with none, the farm's chores ran on to noon and the Egg Festival's booth was begun at ten past
    /// two, after the festival had closed: no strawberry seeds, and the raccoons' strawberry jelly waited a year)
    fn deadline(&self) -> Option<i64> {
        Some(self.festival.close)
    }

    fn step(&mut self, ctx: &mut Ctx) -> Step {
        if self.left {
            ctx.maps.to_festival = false;
            return Step::Done;
        }
        // (not before it opens: until then its ground is shut, "Today's festival is being set up. Come back later.",
        // and the farmer is turned back at every step onto it. Set out for two hours early like a shop's errand,
        // the walk into the Forest met that notice again and again, and four of the day's tasks were dropped at it)
        if ctx.world.festival.is_none() && ctx.world.clock.time < self.festival.open {
            ctx.maps.to_festival = false;
            return Step::Wait(1.0);
        }
        // into the festival's ground: walking onto it is what begins it
        ctx.maps.to_festival = true;
        let place = self.festival.location;
        let step = self.goto.get_or_insert_with(|| GoTo::location(place)).step(ctx);
        match step {
            Step::Done => {
                self.goto = None;
                // (there with no festival about: it is over, or it never was)
                self.looks += 1;
                if self.looks > 20 {
                    ctx.maps.to_festival = false;
                    return Step::Fail(format!("no festival in {place}"));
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
        // a thing asked for and now carried was bought (the purse says nothing of which)
        let (bought, refused): (Vec<String>, Vec<String>) = std::mem::take(&mut self.refused)
            .into_iter()
            .partition(|id| ctx.world.count(id) > 0 || ctx.progress.known_crafting.iter().chain(ctx.progress.known_cooking.iter()).any(|r| id.contains(r.as_str())));
        self.bought.extend(bought);
        self.refused = refused;
        Some(self.festival(ctx, &fest))
    }
}
