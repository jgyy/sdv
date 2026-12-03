//! Junimo huts: the Wizard's huts set down among the crops, whose Junimos reap the field by themselves (on every dry
//! day but winter's) and carry the harvest into the hut. The sites are chosen once, the plot laid out: greedily, each
//! the one that would reap the most of the plot no other site reaps, on bare ground inside the plot, and their tiles
//! leave the plot for good. A hut is raised on the next site whenever its makings are at hand (twenty thousand gold,
//! two hundred stone, nine starfruit, a hundred fiber), and the huts are emptied every day they hold something.

use std::collections::HashSet;

use serde_json::json;

use crate::data::perfection::Progress;
use crate::tasks::{Memory, Task};
use crate::world::map::{Grid, Tile};
use crate::world::{Pos, World};

/// The logger of the Junimo huts.
const LOG: crate::logging::Logger = crate::logging::Logger::new("sdvbot.junimo");

/// Where the chosen sites are remembered (the top-left tile of each hut).
pub const SITES: &str = "junimo_sites";
/// Huts at most, and the least of the plot a further one must reap that no other does.
pub const HUTS: usize = 8;
/// The least of the plot a further hut must reap that no other does, in tiles.
const WORTH: usize = 60;
/// A hut is three tiles wide and two deep; its Junimos reap the seventeen by seventeen tiles about its bottom middle.
const WIDE: i64 = 3;
/// Tiles a hut is deep.
const DEEP: i64 = 2;
/// Tiles its Junimos reach to each side of the bottom middle of the hut.
const REACH: i64 = 8;
/// A plot smaller than this is not worth huts yet.
const LEAST_PLOT: usize = 200;
/// What a hut takes beside its gold, and the gold, and what is kept in the purse beside it.
pub const STARFRUIT: &str = "268";
/// Starfruit each hut takes.
pub const STARFRUIT_A_HUT: i64 = 9;
/// What a hut takes beside its gold as (item id, how many).
const MAKINGS: [(&str, i64); 3] = [("390", 200), (STARFRUIT, STARFRUIT_A_HUT), ("771", 100)];
/// Gold a hut costs.
const HUT_GOLD: i64 = 20_000;
/// Gold kept in the purse beside a hut's price.
const SPARE: i64 = 50_000;
/// Sandy's seed for the starfruit, and what one costs her.
pub const STARFRUIT_SEEDS: &str = "Starfruit Seeds";
/// What a starfruit seed costs at Sandy's, in gold.
const SEED_PRICE: i64 = 400;

/// The sites chosen, as remembered.
pub fn sites(mem: &Memory) -> Vec<Pos> {
    crate::tasks::plot::from_json(mem.recall(SITES))
}

/// The tiles a hut at `at` stands on.
pub fn footprint(at: Pos) -> impl Iterator<Item = Pos> {
    (0..DEEP).flat_map(move |dy| (0..WIDE).map(move |dx| (at.0 + dx, at.1 + dy)))
}

/// The tiles a hut at `at` has reaped.
fn reaped(at: Pos) -> impl Iterator<Item = Pos> {
    let (cx, cy) = (at.0 + 1, at.1 + 1);
    (cy - REACH..=cy + REACH).flat_map(move |y| (cx - REACH..=cx + REACH).map(move |x| (x, y)))
}

/// Choose the sites, once the plot is laid out (see the module's note), beside those `had` already. Bare ground only
/// (soil or grass, untilled): a tile with a crop on it would have to wait out its crop, and a dead one stands until it
/// is cut.
pub fn choose(farm: &Grid, plot: &[Pos], had: &[Pos]) -> Vec<Pos> {
    let in_plot: HashSet<Pos> = plot.iter().copied().collect();
    let bare = |p: Pos| in_plot.contains(&p) && farm.diggable(p.0, p.1) && matches!(farm.at(p.0, p.1), Tile::Soil | Tile::Grass);
    let candidates: Vec<Pos> = plot.iter().copied().filter(|&at| footprint(at).all(bare)).collect();
    let mut covered: HashSet<Pos> = had.iter().copied().flat_map(reaped).collect();
    let mut chosen: Vec<Pos> = had.to_vec();
    let mut used: HashSet<Pos> = had.iter().copied().flat_map(footprint).collect();
    while chosen.len() < HUTS {
        let gain = |at: Pos| reaped(at).filter(|p| in_plot.contains(p) && !covered.contains(p) && !used.contains(p)).count();
        let best = candidates.iter().copied().filter(|&at| footprint(at).all(|p| !used.contains(&p))).max_by_key(|&at| (gain(at), -at.1, -at.0));
        let Some(at) = best.filter(|&at| gain(at) >= WORTH) else { break };
        used.extend(footprint(at));
        covered.extend(reaped(at).filter(|p| in_plot.contains(p)));
        chosen.push(at);
    }
    chosen
}

/// The sites, chosen and remembered the first time the plot is big enough; their tiles leave the plot. Once every
/// hut chosen stands (`standing`), more are chosen beside them for the plot they do not reach (two were chosen while
/// the plot was small, and two thousand tiles grew beyond their reach, harvested by hand or not at all).
pub fn plan(mem: &mut Memory, farm: &Grid, standing: usize) -> Vec<Pos> {
    let had = sites(mem);
    if had.len() >= HUTS || !had.is_empty() && standing < had.len() {
        return had;
    }
    let plot = crate::tasks::plot::from_json(mem.recall("plot"));
    if plot.len() < LEAST_PLOT {
        return had;
    }
    let chosen = choose(farm, &plot, &had);
    if chosen.len() <= had.len() {
        return had;
    }
    let taken: HashSet<Pos> = chosen.iter().copied().flat_map(footprint).collect();
    let rest: Vec<Pos> = plot.into_iter().filter(|p| !taken.contains(p)).collect();
    crate::log_info!(LOG, "Junimo huts' sites chosen: {chosen:?} (their {} tiles leave the plot of {})", taken.len(), rest.len() + taken.len());
    mem.note("plot", crate::tasks::plot::to_json(&rest));
    mem.note(SITES, crate::tasks::plot::to_json(&chosen));
    chosen
}

/// Huts still to be raised: of those planned (`HUTS` until the sites are chosen), the ones not standing.
pub fn huts_left(progress: &Progress, mem: Option<&Memory>) -> i64 {
    let planned = mem.map_or(HUTS, |m| sites(m).len().min(HUTS)) as i64;
    (planned - progress.junimo_huts.len() as i64).max(0)
}

/// Starfruit still to be had for the huts left.
pub fn starfruit_short(all: &World, progress: &Progress) -> i64 {
    if !progress.has("hasPickedUpMagicInk") {
        return 0;
    }
    (huts_left(progress, None) * STARFRUIT_A_HUT - all.count(STARFRUIT)).max(0)
}

/// What is bought of Sandy's seed `seed`: the starfruit's for the huts, beside the usual few of each.
pub fn seed_want(seed: &str, short: bool, all: &World, progress: &Progress) -> crate::tasks::shop::Want {
    let usual = if short { crate::tasks::bus::SEED_POLY } else { crate::tasks::bus::SEED_SAMPLE };
    let more = if seed == STARFRUIT_SEEDS { starfruit_short(all, progress) - all.count("486") } else { 0 };
    let n = usual.max(more);
    crate::tasks::shop::Want::named(seed, n, (n * SEED_PRICE).max(6000))
}

/// The day's errands for the huts: the next one raised when its makings are at hand, and those holding a harvest
/// emptied.
pub fn errands(w: &World, all: &World, progress: &Progress, mem: &mut Memory, farm: Option<&Grid>) -> Vec<Box<dyn Task>> {
    let mut out: Vec<Box<dyn Task>> = Vec::new();
    if !progress.has("hasPickedUpMagicInk") {
        return out;
    }
    let sites = match farm {
        Some(farm) => plan(mem, farm, progress.junimo_huts.len()),
        None => sites(mem),
    };
    let standing: Vec<Pos> = progress.junimo_huts.iter().map(|h| (h.0, h.1)).collect();
    let full: Vec<Pos> = progress.junimo_huts.iter().filter(|h| h.2 > 0).map(|h| (h.0, h.1)).collect();
    if !full.is_empty() && w.clock.time < 2300 {
        out.push(Box::new(crate::tasks::home::huts::EmptyHuts::new(full)));
    }
    let next = sites.iter().copied().find(|s| !standing.contains(s));
    if let Some(site) = next {
        let makings = MAKINGS.iter().all(|(id, n)| all.count(id) >= *n);
        if makings && w.player.money >= HUT_GOLD + SPARE && w.clock.time < 1700 {
            let order = crate::plan::goals::story::Order::new("have the Wizard raise a Junimo hut", "WizardHouse", "build", json!({ "building": "Junimo Hut", "x": site.0, "y": site.1 }));
            out.push(crate::plan::milestones::fetching(MAKINGS.iter().map(|(id, n)| (id.to_string(), *n)).collect(), Box::new(order)));
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn huts_are_sited_on_bare_plot_to_reap_the_most_of_it() {
        // a plot of forty by twenty bare tiles: two huts reap it between them, and each stands inside it
        let rows: Vec<String> = (0..30).map(|y| (0..60).map(|x| if (5..45).contains(&x) && (5..25).contains(&y) { ',' } else { '#' }).collect()).collect();
        let row_refs: Vec<&str> = rows.iter().map(String::as_str).collect();
        let farm = Grid::from_rows("Farm", &row_refs);
        let plot: Vec<Pos> = (5..25).flat_map(|y| (5..45).map(move |x| (x, y))).collect();
        let chosen = choose(&farm, &plot, &[]);
        assert!(chosen.len() >= 2, "{chosen:?}");
        for at in &chosen {
            assert!(footprint(*at).all(|p| plot.contains(&p)), "{at:?} inside the plot");
        }
        // no two share a tile
        let mut seen = HashSet::new();
        assert!(chosen.iter().flat_map(|at| footprint(*at)).all(|p| seen.insert(p)));
        // a plot too small for one hut's worth: none
        assert!(choose(&farm, &plot[..40], &[]).is_empty() || choose(&farm, &plot[..40], &[]).len() == 1);
        // beside one already standing, the next go where it does not reach, and it is kept
        let more = choose(&farm, &plot, &chosen[..1]);
        assert_eq!(more[0], chosen[0]);
        assert!(more.len() >= 2 && more[1..].iter().all(|at| !reaped(chosen[0]).any(|p| p == *at)), "{more:?}");
    }
}
