//! Sowing the field by the thousand: the hoe is held until it has charged (an iridium hoe breaks six tiles by three
//! ahead of the farmer in one swing), and the seeds go into every tilled tile in reach at one stop, fertilizer under
//! them. A plot of two thousand tiles is a day's work this way, not nine days' at one tile a walk.

use std::collections::{HashMap, HashSet};

use serde_json::json;

use super::Lane;
use crate::nav::{Avoid, Distances};
use crate::tasks::{busy, plot, Ctx, GoTo, Step, Task};
use crate::world::map::{Grid, Tile};
use crate::world::{Pos, Tool, World};

/// The log of the sowing.
const LOG: crate::logging::Logger = crate::logging::Logger::new("sdvbot.field");
/// How far ahead a charged hoe breaks ground, and to each side.
const DEEP: i64 = 6;
/// Swings from one stand in one direction before the ground there is left alone.
const SWINGS: i64 = 2;
/// Share of the farmer's strength below which no more ground is broken.
const TIRED: f64 = 0.04;
/// What a power of the hoe's charge takes, in the bot's seconds (its second is two of the game's at the pace its
/// waits are counted in: six tenths of the game's second a power).
const CHARGE: f64 = 0.3;
/// The four ways a swing can face.
const WAYS: [Pos; 4] = [(1, 0), (-1, 0), (0, 1), (0, -1)];

/// Sow the farm's plot with the seed carried, breaking the ground for it.
pub struct Sow {
    /// the seed's qualified id
    seed: String,
    /// the fertilizer put under each seed, if any is carried (a qualified id)
    fertilizer: Option<String>,
    /// the hour (hhmm) the sowing ends by
    until: i64,
    /// the walk to the farm
    goto: Option<GoTo>,
    /// the walk to the stand in hand
    lane: Lane,
    /// the stand walked to
    stop: Option<Pos>,
    /// tiles fertilizer was laid on from here
    fed: HashSet<Pos>,
    /// tiles a seed was laid on, and how often
    tried: HashMap<Pos, i64>,
    /// swings made from a stand in a direction
    swings: HashMap<(Pos, Pos), i64>,
    /// seeds carried when the sowing began
    had: Option<i64>,
    /// swings of the hoe in all
    swung: i64,
    /// the swing the hoe has been held up for (its stand and direction)
    charged: Option<(Pos, Pos)>,
}

impl Sow {
    /// Sow `seed` over the plot until `until`, with `fertilizer` under it when some is carried.
    pub fn new(seed: &str, fertilizer: Option<&str>, until: i64) -> Sow {
        Sow {
            seed: seed.to_string(),
            fertilizer: fertilizer.map(str::to_string),
            until,
            goto: None,
            lane: Lane::default(),
            stop: None,
            fed: HashSet::new(),
            tried: HashMap::new(),
            swings: HashMap::new(),
            had: None,
            swung: 0,
            charged: None,
        }
    }

    /// The plot's tilled tiles with nothing growing in them (a seed was not laid on them twice already).
    fn open(&self, w: &World, plot: &HashSet<Pos>) -> HashSet<Pos> {
        w.here.dirt.iter().filter(|d| d.crop.is_none()).map(|d| (d.x, d.y)).filter(|p| plot.contains(p) && self.tried.get(p).copied().unwrap_or(0) < 2).collect()
    }

    /// Those of `open` within reach of `at` (the eight tiles around, and its own).
    fn beds(open: &HashSet<Pos>, at: Pos) -> Vec<Pos> {
        (-1..=1).flat_map(|dy| (-1..=1).map(move |dx| (at.0 + dx, at.1 + dy))).filter(|p| open.contains(p)).collect()
    }

    /// The ground a swing from `at` facing `way` breaks: six tiles ahead, three wide.
    fn swath(at: Pos, way: Pos) -> impl Iterator<Item = Pos> {
        (1..=DEEP).flat_map(move |d| (-1..=1).map(move |s| (at.0 + way.0 * d + way.1 * s, at.1 + way.1 * d + way.0 * s)))
    }
}

/// The plot's tiles still to be broken: open soil, nothing on it.
fn unbroken(grid: &Grid, plot: &HashSet<Pos>) -> HashSet<Pos> {
    plot.iter().copied().filter(|p| grid.at(p.0, p.1) == Tile::Soil).collect()
}

impl Task for Sow {
    fn place(&self) -> Option<String> {
        Some("Farm".to_string())
    }

    fn name(&self) -> String {
        "sow the field".to_string()
    }

    fn deadline(&self) -> Option<i64> {
        Some(self.until)
    }

    fn achieved(&self) -> Option<i64> {
        self.had
    }

    fn step(&mut self, ctx: &mut Ctx) -> Step {
        if let Some(wait) = busy(ctx.world) {
            return wait;
        }
        if let Some(goto) = self.goto.as_mut() {
            match goto.step(ctx) {
                Step::Done => self.goto = None,
                other => return other,
            }
        }
        if ctx.world.player.location != "Farm" {
            self.goto = Some(GoTo::location("Farm"));
            return Step::Wait(0.0);
        }
        let seeds = ctx.world.count(&self.seed);
        let had = *self.had.get_or_insert(seeds);
        if let Some(stop) = self.stop {
            match self.lane.step(ctx, "Farm", stop) {
                Ok(Some(step)) => return step,
                Ok(None) => self.stop = None,
                Err(_) => {
                    self.stop = None;
                    self.tried.insert(stop, 2);
                }
            }
        }
        let w = ctx.world;
        let at = w.player.pos();
        let grid = match ctx.here() {
            Ok(g) => g,
            Err(e) => return Step::Fail(e.0),
        };
        let plot: HashSet<Pos> = plot::from_json(ctx.mem.recall("plot")).into_iter().collect();
        let finish = |why: &str| {
            crate::log_info!(LOG, "the sowing ends ({why}): {} seeds in the ground, {seeds} still carried, {} swings of the hoe", had - seeds, self.swung);
            Step::Done
        };
        if seeds <= 0 {
            return finish("no seed left");
        }
        // the tilled tiles in reach: fertilizer under them, then the seed
        let open = self.open(w, &plot);
        let here = Sow::beds(&open, at);
        if !here.is_empty() {
            if let Some(f) = self.fertilizer.as_ref().filter(|f| w.count(f) > 0) {
                let bare: Vec<Pos> = here.iter().copied().filter(|p| !self.fed.contains(p) && w.here.dirt_at(p.0, p.1).is_some_and(|d| d.fertilizer.is_empty())).collect();
                if !bare.is_empty() {
                    self.fed.extend(bare.iter().copied());
                    return Step::act("set_down", json!({ "id": f, "tiles": bare }));
                }
            }
            for p in &here {
                *self.tried.entry(*p).or_insert(0) += 1;
            }
            ctx.maps.touch("Farm");
            return Step::act("set_down", json!({ "id": self.seed, "tiles": here }));
        }
        let dist = Distances::new(&grid, at, &Avoid::none());
        // the nearest stand with the most tilled tiles in its reach
        if !open.is_empty() {
            let stands: HashSet<Pos> = open.iter().flat_map(|p| (-1..=1).flat_map(move |dy| (-1..=1).map(move |dx| (p.0 + dx, p.1 + dy)))).collect();
            let best = stands
                .into_iter()
                .filter_map(|s| dist.to(s).map(|steps| (Sow::beds(&open, s).len() as f64 - steps as f64 / 3.0, s)))
                .max_by(|a, b| a.0.total_cmp(&b.0).then((b.1 .1, b.1 .0).cmp(&(a.1 .1, a.1 .0))));
            if let Some((_, stand)) = best {
                self.stop = Some(stand);
                return Step::Wait(0.0);
            }
        }
        // no tilled tile to be had: more ground is broken, a swath at a time
        let Some(hoe) = w.tool(Tool::Hoe) else { return finish("no hoe") };
        if w.player.energy() < TIRED {
            return finish("too tired to break more ground");
        }
        let soil = unbroken(&grid, &plot);
        if soil.is_empty() {
            return finish("the plot is full");
        }
        let count = |s: Pos, way: Pos| Sow::swath(s, way).filter(|p| soil.contains(p)).count();
        let mut best: Option<(f64, Pos, Pos)> = None;
        for t in &soil {
            for way in WAYS {
                // (stood so that the tile is the first ahead, or the first of a side row)
                for side in -1..=1 {
                    let s = (t.0 - way.0 + way.1 * side, t.1 - way.1 + way.0 * side);
                    if self.swings.get(&(s, way)).copied().unwrap_or(0) >= SWINGS {
                        continue;
                    }
                    let Some(steps) = dist.to(s) else { continue };
                    let score = count(s, way) as f64 - steps as f64 / 2.0;
                    if best.is_none_or(|(b, _, _)| score > b) {
                        best = Some((score, s, way));
                    }
                }
            }
        }
        let Some((_, stand, way)) = best else { return finish("no more ground can be broken") };
        if stand != at {
            self.stop = Some(stand);
            return Step::Wait(0.0);
        }
        // (the hoe is held up while it charges, six tenths of a second a power, as a player holds the button: the
        // game charges only a button it sees held, so the time is stood out here and the swing sent at its power)
        if self.charged != Some((stand, way)) {
            self.charged = Some((stand, way));
            return Step::Wait(CHARGE * hoe.level as f64);
        }
        self.charged = None;
        *self.swings.entry((stand, way)).or_insert(0) += 1;
        self.swung += 1;
        ctx.maps.touch("Farm");
        Step::act("set_down", json!({ "till": true, "slot": hoe.slot, "x": at.0 + way.0, "y": at.1 + way.1, "power": hoe.level }))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_swing_breaks_six_tiles_by_three_ahead() {
        let east: HashSet<Pos> = Sow::swath((10, 10), (1, 0)).collect();
        assert_eq!(east.len(), 18);
        assert!(east.contains(&(11, 9)) && east.contains(&(16, 11)) && !east.contains(&(10, 10)) && !east.contains(&(17, 10)));
        let north: HashSet<Pos> = Sow::swath((10, 10), (0, -1)).collect();
        assert!(north.contains(&(9, 9)) && north.contains(&(11, 4)) && !north.contains(&(10, 11)));
    }

    #[test]
    fn only_open_soil_of_the_plot_is_to_be_broken() {
        let grid = Grid::from_rows("Farm", &["#####", "#,=O#", "#,,.#", "#####"]);
        let plot: HashSet<Pos> = [(1, 1), (2, 1), (3, 1), (1, 2)].into_iter().collect();
        let soil = unbroken(&grid, &plot);
        assert_eq!(soil, [(1, 1), (1, 2)].into_iter().collect::<HashSet<Pos>>());
    }
}
