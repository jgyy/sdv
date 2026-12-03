//! The island's volcano: ten floors up from its mouth in the island's north to the forge in its caldera. A floor is
//! walked from its way in to its way up; where the way is cut, a gate opens when every one of its switches has been
//! stepped on, a stone falls to the pickaxe, and lava is cooled into ground by the watering can, a tile a splash.
//! The fifth floor is the dwarf's (his shop, and a pool to fill the can at).
//!
//! What it is climbed for: the magma sprites the Adventurer's Guild counts (they fly at the farmer through the
//! rock, and are struck as they come), cinder shards and dragon teeth off its floors, and the dwarf's recipes.

use std::cmp::Reverse;
use std::collections::{BinaryHeap, HashMap, HashSet};

use serde_json::json;

use crate::nav::{self, Avoid};
use crate::tasks::{busy, interact, use_tool, Ctx, GoTo, Step, Task};
use crate::world::map::{distance, Grid, Tile};
use crate::world::{Pos, Tool, World};

/// The log of the volcano.
const LOG: crate::logging::Logger = crate::logging::Logger::new("sdvbot.volcano");

/// The volcano's main way in, a tile of the island's north that warps whoever steps on it (its other way in, to
/// the west, leads to a ledge shut off from the floors until a parrot opens it), and how its floors are named.
pub const MOUTH: (&str, Pos) = ("IslandNorth", (40, 20));
/// The name of a volcano floor, before its number.
const FLOOR: &str = "VolcanoDungeon";
/// The name of the caldera on top.
const CALDERA: &str = "Caldera";
/// The floors above the mouth: nine, and the caldera on top.
const TOP: i64 = 9;
/// What a step over each kind of tile costs when the way through is reckoned (ground is 1): a stone is a blow or
/// three of the pickaxe, lava a splash of the can (and of its water), a weed a swing.
const STONE_COST: i64 = 6;
/// The cost in steps of crossing a tile of lava.
const LAVA_COST: i64 = 9;
/// The cost in steps of crossing a tile of weeds.
const WEED_COST: i64 = 3;
/// Blows at one stone, splashes at one tile of lava, before it is left alone on this floor.
const TRIES: i64 = 6;
/// A monster this near (in steps) is gone for; and the health below which the climb turns back.
const FIGHT_REACH: i64 = 5;
/// The share of health below which the climb turns back.
const HURT: f64 = 0.2;
/// Blows at one monster that take nothing off it before it is left; how far off (in tiles) a sprite is stood for,
/// and for how long (the bot's seconds) from the last blow.
const SHRUGGED: i64 = 4;
/// How far off, in tiles, a sprite is stood for.
const SPRITE_SIGHT: i64 = 7;
/// How long, in real seconds from the last blow, a sprite is stood for.
const SPRITE_WAIT: f64 = 2.5;
/// The dwarf's floor, what he teaches, and the gold carried for it.
const DWARF_FLOOR: i64 = 5;
/// The recipes the dwarf teaches.
const DWARF_RECIPES: [&str; 2] = ["Ginger Ale", "Warp Totem: Island"];
/// The gold carried for the dwarf's recipes.
const DWARF_GOLD: i64 = 12_000;
/// His book of "Well-read", paid for in diamonds.
pub const DIAMOND: &str = "72";
/// Diamonds the dwarf's book costs.
pub const BOOK_DIAMONDS: i64 = 10;
/// The qualified id of the dwarf's book of diamonds.
const DIAMOND_BOOK: &str = "(O)Book_Diamonds";
/// Things lying on the floor this near are picked up on the way.
/// (Far: a dragon's tooth or a magma cap across the floor is what the climb is for. Two teeth on a floor were
/// "seen" in the log for weeks and one came home.)
const PICK_REACH: i64 = 30;
/// The object name of a dragon tooth.
const TOOTH: &str = "Dragon Tooth";
/// Looks waited for a gate to open once its last switch is stepped on.
const GATE_LOOKS: i64 = 16;
/// Under what the opened way out of the volcano's top is remembered.
const SHORTCUT: &str = "volcano_shortcut";
/// However high the climb stands, it turns back at this hour (hhmm).
const LAST_HOUR: i64 = 2000;
/// Game minutes a floor may take before the climb turns back.
const FLOOR_MINUTES: i64 = 100;

/// The climb, until `until` (hhmm): up as far as the hour allows, then down again and out.
pub struct Volcano {
    /// the game time (hhmm) to stop by
    until: i64,
    /// the walk to the next place
    goto: Option<GoTo>,
    /// the climb is over and the way down and out is being walked
    leaving: bool,
    /// the floor stood on, and when it was come to (game minutes)
    floor: Option<(String, i64)>,
    /// tiles that would not give way on this floor, and tries at the one in hand
    hard: HashSet<Pos>,
    /// the tile being struck and the tries at it
    trying: Option<(Pos, i64)>,
    /// things lying on the floor already picked up or given up on
    picked: HashSet<Pos>,
    /// the highest floor reached, and the monsters seen fall
    pub highest: i64,
    /// floors walked
    floors: i64,
    /// blows struck at monsters
    struck: i64,
    /// the monster last struck: (its name, its health then, blows since that changed); and since when a sprite is
    /// stood for
    blows: Option<(String, i64, i64)>,
    /// since when (the bot's seconds) a sprite has been stood for
    stood: Option<f64>,
    /// the parrots of the volcano's mouth (a bridge over its lava, a way out of its top), paid as it is passed
    parrots: Option<super::Perches>,
    /// the mouth's parrots were looked at
    asked_parrots: bool,
    /// the parrot for the way out of the top was looked at
    asked_shortcut: bool,
    /// the way out of the top is looked at next
    look_at_shortcut: bool,
    /// every stone in reach is broken on the way up (and how many blows went on them)
    stones: bool,
    /// the number of blows spent on stones
    pub stoned: i64,
    /// looks still waited for a gate to open after its switch
    gate_wait: i64,
    /// the dwarf's shop on the fifth floor, called at once for the recipes not yet known
    shop: Option<super::stall::Stall>,
    /// the dwarf's shop was called at
    shopped: bool,
    /// blows struck at lava lurkers on this floor (past [`LURK_BLOWS`] they are left alone)
    lurk_blows: i64,
    /// stacks thrown away on this floor to make room
    made_room: i64,
}

/// Stacks thrown away on one floor to make room in a full pack.
const ROOM_TRASHES: i64 = 3;

/// Blows at the lava lurkers of one floor before they are left alone: one rising beside the farmer to spit and
/// sinking again was struck at for two hours, and the climb turned back on its third floor, the dwarf's book unbought.
const LURK_BLOWS: i64 = 8;

impl Volcano {
    /// A climb of the volcano until a game time (hhmm).
    pub fn new(until: i64) -> Volcano {
        Volcano {
            until,
            goto: None,
            leaving: false,
            floor: None,
            hard: HashSet::new(),
            trying: None,
            picked: HashSet::new(),
            highest: 0,
            floors: 0,
            struck: 0,
            blows: None,
            stood: None,
            lurk_blows: 0,
            made_room: 0,
            parrots: None,
            asked_parrots: false,
            asked_shortcut: false,
            look_at_shortcut: false,
            gate_wait: 0,
            shop: None,
            shopped: false,
            stones: false,
            stoned: 0,
        }
    }
}

impl Volcano {
    /// Break every stone that can be walked up to on each floor.
    pub fn stones(mut self, all: bool) -> Volcano {
        self.stones = all;
        self
    }
}

/// Steps a stone may lie off to be gone to for its own sake.
const STONE_WALK: i64 = 30;

/// What stands in the way first on the cheapest way from `from` to `to`, and the tile to deal with it from.
#[derive(Clone, Debug, PartialEq)]
pub enum Way {
    /// open all the way
    Clear,
    /// (the tile in the way, where to stand, what it is)
    Blocked(Pos, Pos, Tile),
}

/// The cheapest way from `from` to `to` over ground, through stones, weeds and lava where it must (never through a
/// tile in `hard`): what is in the way first. `None`: no way at all.
pub fn way_through(grid: &Grid, from: Pos, to: Pos, hard: &HashSet<Pos>, can_cool: bool) -> Option<Way> {
    let cost = |p: Pos| -> Option<i64> {
        if p == to {
            return Some(1);
        }
        if hard.contains(&p) {
            return None;
        }
        match grid.at(p.0, p.1) {
            t if t.passable() => Some(1),
            Tile::Stone => Some(STONE_COST),
            // (a boulder, which the volcano has none of: the quarry mine's hunt breaks its way through one)
            Tile::Clump => Some(STONE_COST * 6),
            Tile::Weed | Tile::Twig => Some(WEED_COST),
            Tile::Lava if can_cool => Some(LAVA_COST),
            _ => None,
        }
    };
    let mut best: HashMap<Pos, i64> = HashMap::from([(from, 0)]);
    let mut back: HashMap<Pos, Pos> = HashMap::new();
    let mut heap = BinaryHeap::from([Reverse((0i64, from))]);
    while let Some(Reverse((c, at))) = heap.pop() {
        if at == to {
            // walk the way back to the first tile that is not ground
            let mut path = vec![at];
            let mut tail = at;
            while let Some(p) = back.get(&tail) {
                path.push(*p);
                tail = *p;
            }
            path.reverse();
            for pair in path.windows(2) {
                let (stand, next) = (pair[0], pair[1]);
                let t = grid.at(next.0, next.1);
                if next != to && !t.passable() {
                    return Some(Way::Blocked(next, stand, t));
                }
            }
            return Some(Way::Clear);
        }
        if c > *best.get(&at).unwrap_or(&i64::MAX) {
            continue;
        }
        for n in grid.neighbours(at) {
            let Some(step) = cost(n) else { continue };
            let next = c + step;
            if next < *best.get(&n).unwrap_or(&i64::MAX) {
                best.insert(n, next);
                back.insert(n, at);
                heap.push(Reverse((next, n)));
            }
        }
    }
    None
}

impl Volcano {
    /// Starts this walk and takes its first step.
    fn walk(&mut self, ctx: &mut Ctx, goto: GoTo) -> Step {
        self.goto = Some(goto);
        self.step_walk(ctx)
    }

    /// The next step of the walk in hand, ended when it is done or fails.
    fn step_walk(&mut self, ctx: &mut Ctx) -> Step {
        let Some(goto) = self.goto.as_mut() else { return Step::Wait(0.0) };
        match goto.step(ctx) {
            Step::Done | Step::Fail(_) => {
                self.goto = None;
                Step::Wait(0.0)
            }
            other => other,
        }
    }

    /// The fight: a monster beside the farmer is struck, one two tiles off is swung at as it comes, a sprite in
    /// sight is stood for (it flies at the farmer through the rock), and anything else near that can be walked
    /// up to is gone for.
    fn fight(&mut self, w: &World, grid: &Grid) -> Option<Step> {
        let weapon = w.weapon()?;
        let me = w.player.pos();
        let apart = |m: &crate::world::Being| (m.x - me.0).abs().max((m.y - me.1).abs());
        // (a lurker swims in the lava, out of reach but for the moments it rises to spit: never walked after, and
        // struck only when it rises right beside the farmer. Chased along the lava's edge, a floor took three hours)
        let in_lava = |m: &crate::world::Being| m.name.contains("Lava Lurk") || grid.at(m.x, m.y) == Tile::Lava;
        // (and, struck at long enough on this floor, not even then: see `LURK_BLOWS`)
        let lurk_ok = self.lurk_blows < LURK_BLOWS;
        let mut near: Vec<&crate::world::Being> = w.here.monsters.iter().filter(|m| m.health > 0 && !m.downed).filter(|m| !in_lava(m) || apart(m) <= 1 && lurk_ok).collect();
        near.sort_by_key(|m| apart(m));
        let free = !w.player.using_tool && w.player.can_move;
        let now = crate::base::clock();
        if let Some(m) = near.first().filter(|m| apart(m) <= 2) {
            if !free {
                return Some(Step::Wait(0.05));
            }
            // (nothing comes off one that is struck and struck: left, as a lurker in the lava is)
            let blows = match &self.blows {
                Some((name, health, n)) if *name == m.name && *health == m.health => *n,
                _ => 0,
            };
            if blows < SHRUGGED {
                self.blows = Some((m.name.clone(), m.health, blows + 1));
                self.struck += 1;
                if in_lava(m) {
                    self.lurk_blows += 1;
                }
                self.stood = Some(now);
                // (at the tile beside the farmer on its side: a blow at a tile two off is out of reach, and one on the
                // farmer's own tile is struck where it will be thrown)
                let toward = if (m.x, m.y) == me { (me.0, me.1 + 1) } else { (me.0 + (m.x - me.0).signum(), me.1 + (m.y - me.1).signum()) };
                return Some(use_tool(weapon.slot, toward));
            }
        }
        // a sprite in sight: stood for, turned towards, for a few seconds from the last blow (or the first sight)
        if let Some(m) = near.iter().find(|m| m.name.contains("Sprite") || m.name.contains("Sparker")).filter(|m| apart(m) <= SPRITE_SIGHT) {
            let since = *self.stood.get_or_insert(now);
            if now - since < SPRITE_WAIT {
                self.goto = None;
                return Some(if free { crate::tasks::face_monster(w, (m.x, m.y)) } else { Step::Wait(0.05) });
            }
        } else {
            self.stood = None;
        }
        // the nearest that can be walked up to (one swimming in the lava cannot) is gone for
        if self.leaving || self.goto.is_some() {
            return None;
        }
        let at = near.iter().map(|m| (m.x, m.y)).find(|at| distance(me, *at) <= FIGHT_REACH && nav::path_next_to(grid, me, *at, &Avoid::none()).is_some())?;
        self.goto = Some(GoTo::next_to(&w.player.location, at));
        Some(Step::Wait(0.0))
    }
}

impl Task for Volcano {
    fn name(&self) -> String {
        "climb the island's volcano".to_string()
    }

    fn place(&self) -> Option<String> {
        Some("IslandNorth".to_string())
    }

    fn deadline(&self) -> Option<i64> {
        // (the way down and out is the climb's own: it ends itself)
        None
    }

    fn achieved(&self) -> Option<i64> {
        Some(self.floors)
    }

    /// (A floor's monsters are waited for face to face, like a mine's.)
    fn stands_by(&self) -> bool {
        true
    }

    fn on_menu(&mut self, ctx: &mut Ctx) -> Option<Step> {
        if let Some(shop) = self.shop.as_mut() {
            return shop.on_menu(ctx);
        }
        self.parrots.as_mut().and_then(|p| p.on_menu(ctx))
    }

    fn step(&mut self, ctx: &mut Ctx) -> Step {
        if let Some(wait) = busy(ctx.world) {
            return wait;
        }
        let w = ctx.world;
        let here = w.player.location.clone();
        let inside = here.starts_with(FLOOR) || here == CALDERA;
        let now = crate::world::minutes_of(w.clock.time);
        if !inside {
            if self.leaving || w.clock.time >= self.until {
                crate::log_info!(LOG, "out of the volcano: floor {} reached, {} floors walked, {} blows struck", self.highest, self.floors, self.struck);
                return Step::Done;
            }
            // to its mouth (the walk ends when the farmer stands inside, whatever the map calls the place)
            let goto = self.goto.get_or_insert_with(|| GoTo::tile(MOUTH.0, MOUTH.1));
            return match goto.step(ctx) {
                Step::Done => {
                    self.goto = None;
                    Step::Wait(0.3)
                }
                Step::Fail(why) => Step::Fail(why),
                other => other,
            };
        }
        // a new floor: begun afresh
        if self.floor.as_ref().is_none_or(|(name, _)| *name != here) {
            if let Some((name, since)) = &self.floor {
                crate::log_info!(
                    LOG,
                    "{name}: {} min, {} blows struck so far; on to {here} (health {}, water {})",
                    now - since,
                    self.struck,
                    w.player.health,
                    w.tool(Tool::WateringCan).map_or(0, |c| c.water)
                );
            }
            // (what lies on the new floor, by name: the dragon's teeth the obelisk waits for have yet to be seen)
            let mut things: Vec<(String, usize)> = Vec::new();
            for o in w.here.objects.iter().filter(|o| o.name != "Stone") {
                let key = format!("{} ({})", o.name, o.kind);
                match things.iter_mut().find(|(k, _)| *k == key) {
                    Some((_, n)) => *n += 1,
                    None => things.push((key, 1)),
                }
            }
            if !things.is_empty() {
                crate::log_info!(LOG, "{here} holds {}", things.iter().map(|(k, n)| format!("{n} {k}")).collect::<Vec<_>>().join(", "));
            }
            self.floor = Some((here.clone(), now));
            self.lurk_blows = 0;
            self.made_room = 0;
            // (its map read now, not one read before the floor was laid out)
            ctx.maps.touch(&here);
            self.goto = None;
            self.hard.clear();
            self.trying = None;
            self.picked.clear();
            self.floors += 1;
        }
        let grid = match ctx.here() {
            Ok(g) => g,
            Err(e) => return Step::Fail(e.0),
        };
        let level = if here == CALDERA { TOP + 1 } else { grid.volcano.as_ref().map_or(0, |v| v.level) };
        self.highest = self.highest.max(level);
        let since = self.floor.as_ref().map_or(now, |(_, at)| *at);
        let health = w.player.health as f64 / w.player.max_health.max(1) as f64;
        // (from its upper half the quickest way out is over the top: the caldera's own way down comes out by the
        // mouth, where the way back through every floor climbed was three hours of an afternoon. So the hour turns
        // the climb back only below the dwarf's floor; above it the climb goes on to the top, and out)
        // (only once the ledge that way comes out on is opened: its parrot sits on the dwarf's floor. Before that
        // the farmer came down from the caldera onto it and stood shut in until two in the morning)
        let open = !ctx.mem.recall(SHORTCUT).is_null();
        let over_the_top = open && (DWARF_FLOOR..=TOP).contains(&level) && w.clock.time < LAST_HOUR;
        let hour = w.clock.time >= self.until && !over_the_top;
        // (and the caldera itself is not climbed into while its way out is shut)
        let top = level > TOP || level == TOP && !open;
        if !self.leaving && (hour || health < HURT || now - since > FLOOR_MINUTES || top) {
            self.leaving = true;
            crate::log_info!(
                LOG,
                "turning back on floor {level} at {}: {}",
                w.clock.time,
                if level > TOP {
                    "the caldera is reached"
                } else if health < HURT {
                    "hurt"
                } else if now - since > FLOOR_MINUTES {
                    "this floor has taken too long"
                } else {
                    "the hour"
                }
            );
            self.goto = None;
        }
        // a full pack: the cheapest thing nothing waits for makes way, a few times a floor (with none free the climb
        // spent two hours on its first floor reaching for what it could not take, and turned back short of the dwarf)
        if w.free_slots() == 0 && self.made_room < ROOM_TRASHES {
            if let Some(step) = crate::tasks::make_way(w, ctx.data, ctx.progress, "what the volcano gives") {
                self.made_room += 1;
                return step;
            }
        }
        // what comes at the farmer is struck first
        if let Some(step) = self.fight(w, &grid) {
            return step;
        }
        // at the mouth, once: its parrots, while there are walnuts for them (and on the dwarf's floor the one
        // that opens the way out of the top)
        if level == 0 && !self.asked_parrots && !self.leaving {
            self.asked_parrots = true;
            self.parrots = Some(super::Perches::new(LAST_HOUR, 0));
        }
        if level == DWARF_FLOOR && !self.asked_shortcut {
            self.asked_shortcut = true;
            self.parrots = Some(super::Perches::new(LAST_HOUR, 0));
            self.look_at_shortcut = true;
        }
        // the dwarf's floor, once: his recipes (ginger ale, the island's totem) when one is still unknown, and his book
        // for ten diamonds when they are carried
        if level == DWARF_FLOOR && !self.shopped {
            self.shopped = true;
            let knows = |r: &str| ctx.progress.known_cooking.iter().chain(ctx.progress.known_crafting.iter()).any(|k| k == r);
            let recipes = DWARF_RECIPES.iter().any(|r| !knows(r)) && w.player.money >= DWARF_GOLD;
            let book = !ctx.progress.has("read:Book_Diamonds") && w.count(DIAMOND) >= BOOK_DIAMONDS && w.count("Book_Diamonds") == 0;
            if recipes || book {
                let wants = if book { vec![(DIAMOND_BOOK.to_string(), 1)] } else { Vec::new() };
                self.shop = Some(super::stall::Stall::new("shop at the volcano's dwarf", &here, super::stall::At::Action(""), wants, recipes));
            }
        }
        if let Some(shop) = self.shop.as_mut() {
            match shop.step(ctx) {
                Step::Done | Step::Fail(_) => self.shop = None,
                other => return other,
            }
            return Step::Wait(0.0);
        }
        if let Some(parrots) = self.parrots.as_mut() {
            match parrots.step(ctx) {
                Step::Done | Step::Fail(_) => self.parrots = None,
                other => return other,
            }
            return Step::Wait(0.0);
        }
        // the way out of the top, noted as open once its parrot is seen paid
        if std::mem::take(&mut self.look_at_shortcut) {
            let report = ctx.game.get("/island").ok().map(|v| crate::base::lenient::model::<super::IslandReport>(&v));
            let paid = report.is_some_and(|isle| isle.place(&here).is_some_and(|p| p.perches.iter().any(|p| p.name.contains("Shortcut") && !p.idle)));
            if paid {
                crate::log_info!(LOG, "the way out of the volcano's top is open");
                ctx.mem.note(SHORTCUT, json!(true));
                ctx.mem.save();
            }
        }
        if self.goto.is_some() {
            return self.step_walk(ctx);
        }
        let me = w.player.pos();
        // what lies about within a few steps (a dragon's tooth, a mushroom) is picked up
        if let Some(thing) =
            w.here.objects.iter().filter(|o| o.kind == "forage" && !self.picked.contains(&(o.x, o.y)) && distance(me, (o.x, o.y)) <= PICK_REACH).min_by_key(|o| distance(me, (o.x, o.y)))
        {
            let at = (thing.x, thing.y);
            if distance(me, at) <= 1 {
                self.picked.insert(at);
                return interact(at, None);
            }
            if nav::path_next_to(&grid, me, at, &Avoid::none()).is_some() {
                return self.walk(ctx, GoTo::next_to(&here, at));
            }
            // (no open way to it: a dragon's tooth is gone for through lava and stone below, anything else is left)
            if !thing.name.contains(TOOTH) || self.leaving {
                self.picked.insert(at);
            }
        }
        // (every stone that can be walked up to, while the mummified bat is looked for: it lies under one in two
        // hundred of the volcano's)
        if self.stones && !self.leaving {
            if let Some(pick) = w.tool(Tool::Pickaxe).map(|t| t.slot) {
                let dist = nav::Distances::new(&grid, me, &Avoid::none());
                let near = (0..grid.h)
                    .flat_map(|y| (0..grid.w).map(move |x| (x, y)))
                    .filter(|p| grid.at(p.0, p.1) == Tile::Stone && !self.hard.contains(p))
                    .filter_map(|p| dist.next_to(p).map(|d| (d, p)))
                    .min();
                if let Some((d, at)) = near.filter(|(d, _)| *d <= STONE_WALK) {
                    if d > 0 && distance(me, at) > 1 {
                        return self.walk(ctx, GoTo::next_to(&here, at));
                    }
                    let tries = self.trying.filter(|(p, _)| *p == at).map_or(0, |(_, n)| n);
                    if tries >= TRIES {
                        self.hard.insert(at);
                        self.trying = None;
                        return Step::Wait(0.0);
                    }
                    self.trying = Some((at, tries + 1));
                    self.stoned += 1;
                    ctx.maps.touch(&here);
                    return use_tool(pick, at);
                }
            }
        }
        // the way on: up while climbing, down (and at the mouth, out) when leaving
        let wanted = |to: &str| -> bool {
            if self.leaving {
                // (out of the caldera by its own way down to the mouth; out of the mouth onto the island)
                if here == CALDERA && !open {
                    to == format!("{FLOOR}{TOP}")
                } else if here == CALDERA || level == 0 {
                    to == format!("{FLOOR}0") || to == "IslandNorth"
                } else {
                    to == format!("{FLOOR}{}", level - 1)
                }
            } else if level >= TOP {
                to == CALDERA
            } else {
                to == format!("{FLOOR}{}", level + 1)
            }
        };
        let can = w.tool(Tool::WateringCan).filter(|c| c.water > 0).map(|c| c.slot);
        // (of several ways that lead on, one that can be got to: the mouth has a second way out, on a ledge of its own)
        let ways: Vec<Pos> = grid.warps.iter().filter(|x| wanted(&x.to)).map(|x| (x.x, x.y)).collect();
        if ways.is_empty() {
            return Step::Fail(format!(
                "floor {level} of the volcano shows no way {} (ways: {:?})",
                if self.leaving { "down" } else { "up" },
                grid.warps.iter().map(|x| x.to.as_str()).collect::<Vec<_>>()
            ));
        }
        let goal = ways.iter().copied().find(|g| way_through(&grid, me, *g, &self.hard, can.is_some()).is_some()).unwrap_or(ways[0]);
        let mut way = way_through(&grid, me, goal, &self.hard, can.is_some());
        let mut goal = goal;
        // a dragon's tooth across lava or behind stones (three lay on one floor and none came home: the obelisk, the
        // forge and the banana sapling ask for twenty between them): the way to it is cooled and broken like the way
        // on, as far as the tile beside it
        // (and the floors' treasure chests, opened the same way: one of what they hold is an ostrich egg, the only
        // other than the one buried in the north, and that one was eaten)
        let tooth = if self.leaving {
            None
        } else {
            w.here
                .objects
                .iter()
                .filter(|o| (o.kind == "forage" && o.name.contains(TOOTH) || o.name == "Chest") && !self.picked.contains(&(o.x, o.y)))
                .map(|o| (o.x, o.y))
                .min_by_key(|p| distance(me, *p))
        };
        if let Some(at) = tooth {
            match way_through(&grid, me, at, &self.hard, can.is_some()) {
                Some(Way::Clear) if distance(me, at) <= 1 => {
                    self.picked.insert(at);
                    return interact(at, None);
                }
                Some(Way::Clear) => return self.walk(ctx, GoTo::next_to(&here, at)),
                Some(blocked) => {
                    goal = at;
                    way = Some(blocked);
                }
                None => {
                    self.picked.insert(at);
                }
            }
        }
        if way.is_none() {
            // no way even through stone and lava: a gate's switch still to be stepped on, the nearest that can be got
            // to (through stone and lava too: a switch beyond a strip of lava read as out of reach, and the climb
            // turned back on its second floor day after day)
            let unpressed = grid.volcano.as_ref().map(|v| v.switches.iter().filter(|(p, pressed)| !pressed && !self.hard.contains(p)).map(|(p, _)| *p).collect::<Vec<Pos>>()).unwrap_or_default();
            let switch = unpressed.into_iter().filter_map(|p| way_through(&grid, me, p, &self.hard, can.is_some()).map(|w| (distance(me, p), p, w))).min_by_key(|(d, ..)| *d);
            if let Some((_, switch, to_it)) = switch {
                if me == switch {
                    self.hard.insert(switch);
                    ctx.maps.touch(&here);
                    // (its gate takes a moment to open: looked at again in a while, not given up at once)
                    self.gate_wait = GATE_LOOKS;
                    return Step::Wait(0.5);
                }
                goal = switch;
                way = Some(to_it);
            }
        }
        match way {
            Some(Way::Clear) => self.walk(ctx, GoTo::tile(&here, goal)),
            Some(Way::Blocked(at, stand, tile)) => {
                if me != stand {
                    return self.walk(ctx, GoTo::tile(&here, stand));
                }
                let tries = self.trying.filter(|(p, _)| *p == at).map_or(0, |(_, n)| n);
                if tries >= TRIES {
                    crate::log_info!(LOG, "the {tile:?} at {at:?} on floor {level} will not give way: round it");
                    self.hard.insert(at);
                    self.trying = None;
                    return Step::Wait(0.0);
                }
                self.trying = Some((at, tries + 1));
                let slot = match tile {
                    Tile::Lava => can,
                    Tile::Stone | Tile::Clump => w.tool(Tool::Pickaxe).map(|t| t.slot),
                    _ => w.weapon().map(|t| t.slot),
                };
                match slot {
                    Some(slot) => use_tool(slot, at),
                    None => {
                        self.hard.insert(at);
                        Step::Wait(0.0)
                    }
                }
            }
            None => {
                if self.gate_wait > 0 {
                    self.gate_wait -= 1;
                    ctx.maps.touch(&here);
                    return Step::Wait(0.5);
                }
                if !self.leaving {
                    let reach = nav::Distances::new(&grid, me, &Avoid::none()).reachable().count();
                    let rows: Vec<String> = (me.1 - 6..=me.1 + 2).map(|y| (me.0 - 12..=me.0 + 12).map(|x| grid.at(x, y).to_char()).collect()).collect();
                    crate::log_info!(
                        LOG,
                        "no way up from floor {level} (water left: {}): turning back; at {me:?} in {here} (map {} {}x{}), {reach} tiles in reach, ways {ways:?}, about the farmer:\n{}",
                        w.tool(Tool::WateringCan).map_or(0, |c| c.water),
                        grid.name,
                        grid.w,
                        grid.h,
                        rows.join("\n")
                    );
                    self.leaving = true;
                    self.hard.clear();
                    return Step::Wait(0.0);
                }
                Step::Fail(format!("no way down from floor {level} of the volcano"))
            }
        }
    }
}

/// The watering can filled to the brim at the farm's nearest water, before a day that will pour it over lava.
pub struct Fill {
    /// the walk to the water
    goto: Option<GoTo>,
    /// splashes of the can tried at the water
    tries: i64,
}

impl Fill {
    /// A refilling of the can.
    pub fn new() -> Fill {
        Fill { goto: None, tries: 0 }
    }
}

impl Default for Fill {
    fn default() -> Self {
        Fill::new()
    }
}

impl Task for Fill {
    fn name(&self) -> String {
        "fill the watering can".to_string()
    }

    fn place(&self) -> Option<String> {
        Some("Farm".to_string())
    }

    fn step(&mut self, ctx: &mut Ctx) -> Step {
        if let Some(wait) = busy(ctx.world) {
            return wait;
        }
        let w = ctx.world;
        let Some(can) = w.tool(Tool::WateringCan) else { return Step::Done };
        if can.water >= can.water_max || self.tries > 4 {
            return Step::Done;
        }
        if let Some(goto) = self.goto.as_mut() {
            match goto.step(ctx) {
                Step::Done => self.goto = None,
                Step::Fail(_) => return Step::Done,
                other => return other,
            }
        }
        if w.player.location != "Farm" {
            self.goto = Some(GoTo::location("Farm"));
            return Step::Wait(0.0);
        }
        let grid = match ctx.here() {
            Ok(g) => g,
            Err(_) => return Step::Done,
        };
        let dist = nav::Distances::new(&grid, w.player.pos(), &Avoid::none());
        let Some(water) = crate::tasks::farm::nearest_water(&grid, &dist) else { return Step::Done };
        if distance(w.player.pos(), water) > 1 {
            self.goto = Some(GoTo::next_to("Farm", water));
            return Step::Wait(0.0);
        }
        self.tries += 1;
        use_tool(can.slot, water)
    }
}

/// The totem that warps home to the farm, and the walk it saves.
pub const FARM_TOTEM: &str = "(O)688";

/// Home from the island: by a farm totem when one is carried (the boat, and the walk from Willy's shop, are two
/// hours), by the boat otherwise.
pub struct Home {
    /// the boat home
    boat: super::Boat,
    /// the game tick the farm totem was used at
    used: Option<i64>,
    /// the way down and out of the volcano first, when the day ends inside it
    out: Option<Volcano>,
}

impl Home {
    /// A way home from the island.
    pub fn new() -> Home {
        Home { boat: super::Boat::new(true), used: None, out: None }
    }
}

impl Default for Home {
    fn default() -> Self {
        Home::new()
    }
}

/// The game's ticks a totem is given to carry the farmer home.
const TOTEM_TICKS: i64 = 600;

impl Task for Home {
    fn name(&self) -> String {
        "go home from the island".to_string()
    }

    fn stands_by(&self) -> bool {
        true
    }

    fn on_menu(&mut self, ctx: &mut Ctx) -> Option<Step> {
        self.boat.on_menu(ctx)
    }

    fn step(&mut self, ctx: &mut Ctx) -> Step {
        let w = ctx.world;
        if !super::on_island(&w.player.location) {
            return Step::Done;
        }
        if let Some(at) = self.used {
            if (w.tick - at).abs() < TOTEM_TICKS {
                return Step::Wait(0.5);
            }
        }
        if let Some(wait) = busy(w) {
            return wait;
        }
        if let (None, Some(slot)) = (self.used, w.slot_of(FARM_TOTEM)) {
            self.used = Some(w.tick);
            crate::log_info!(LOG, "home by the farm's totem from {} {:?}", w.player.location, w.player.pos());
            return Step::act("use", json!({ "slot": slot }));
        }
        // (no totem, and the climb cut off at its hour inside the volcano: down its floors and out of its mouth before
        // the boat. Walked to from a floor, the dock had "no route", and the farmer was left in the volcano till two)
        if w.player.location.starts_with(FLOOR) || w.player.location == CALDERA {
            let out = self.out.get_or_insert_with(|| Volcano::new(0));
            return match out.step(ctx) {
                Step::Done => {
                    self.out = None;
                    Step::Wait(0.0)
                }
                other => other,
            };
        }
        self.boat.step(ctx)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_way_goes_through_lava_and_stone_where_it_must() {
        let g = Grid::from_rows("VolcanoDungeon1", &["#########", "#...L...#", "#.##L##.#", "#...S...#", "#########"]);
        // straight through the lava (the shorter way), cooled from beside it
        assert_eq!(way_through(&g, (1, 1), (7, 1), &HashSet::new(), true), Some(Way::Blocked((4, 1), (3, 1), Tile::Lava)));
        // with no water in the can: round by the stone, which is struck from beside it
        assert_eq!(way_through(&g, (1, 1), (7, 1), &HashSet::new(), false), Some(Way::Blocked((4, 3), (3, 3), Tile::Stone)));
        // the stone given up and the can dry: no way
        let hard = HashSet::from([(4, 3)]);
        assert_eq!(way_through(&g, (1, 1), (7, 1), &hard, false), None);
        assert_eq!(way_through(&g, (1, 1), (3, 3), &HashSet::new(), true), Some(Way::Clear));
    }
}
