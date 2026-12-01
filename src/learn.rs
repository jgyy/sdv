//! Learning from its own play. The planner's judgement calls (how much gold is worth against Perfection points, how
//! keen to fish, mine or socialise, how fast to grow the plot) are knobs with a few settings each. Every season plays
//! one setting of each, drawn by Thompson sampling from how much each setting gained in the seasons it was played:
//! Perfection points, plus gold at [`GOLD_PER_POINT`] (the Golden Clock and the obelisks are bought with gold).
//! `seasons.jsonl` keeps one line per season, and `season.json` the one under way (so a restart does not draw anew).

use std::collections::BTreeMap;
use std::io::Write;
use std::path::{Path, PathBuf};

use serde_json::{json, Value};

use crate::base::{JsonExt, Random};
use crate::logging::Logger;
use crate::{log_info, log_warning};

static LOG: Logger = Logger::new("sdvbot.learn");

/// Gold that counts as one Perfection point when judging a season (about what the clock and obelisks cost per point).
pub const GOLD_PER_POINT: f64 = 1_000_000.0;
/// Seasons a setting plays before its own record outweighs the prior.
pub const PRIOR_SEASONS: f64 = 3.0;
/// How far apart two seasons with the same settings usually end, in points.
pub const SPREAD: f64 = 2.0;

/// Each knob: its default and the settings tried.
pub const CHOICES: [(&str, f64, &[f64]); 7] = [
    // Perfection points that 1,000g earned today is worth when the planner compares activities
    ("gold_worth", 1.0, &[0.5, 1.0, 2.0]),
    // multipliers on what fishing, mining and socialising are worth
    ("fish_bias", 1.0, &[0.8, 1.0, 1.3]),
    ("mine_bias", 1.0, &[0.8, 1.0, 1.3]),
    ("social_bias", 1.0, &[0.8, 1.0, 1.3]),
    // how many plot tiles per 100g the plot may grow to
    // (the low settings of these three starved the farm: seeds are the one thing that doubles gold in a week, and a
    // first-year farm with forty tiles earned a few hundred gold a day)
    ("plot_growth", 1.5, &[1.0, 1.5, 2.0]),
    // share of the money spent on seeds at a season's start
    ("seed_budget", 0.65, &[0.5, 0.65, 0.8]),
    // tiles of farmland watered by hand before sprinklers
    // (a hundred by hand was three hours of every morning and half the day's strength)
    ("hand_water_cap", 45.0, &[30.0, 45.0, 60.0]),
];

/// The settings in force.
#[derive(Clone, Debug, PartialEq)]
pub struct Knobs(pub BTreeMap<String, f64>);

impl Default for Knobs {
    fn default() -> Self {
        Knobs(CHOICES.iter().map(|(n, d, _)| (n.to_string(), *d)).collect())
    }
}

impl Knobs {
    pub fn get(&self, name: &str) -> f64 {
        self.0.get(name).copied().or_else(|| CHOICES.iter().find(|(n, _, _)| *n == name).map(|(_, d, _)| *d)).unwrap_or(1.0)
    }

    pub fn set(&mut self, name: &str, value: f64) {
        self.0.insert(name.to_string(), value);
    }

    pub fn to_json(&self) -> Value {
        json!(self.0)
    }

    pub fn from_json(v: &Value) -> Knobs {
        let mut k = Knobs::default();
        for (name, x) in v.entries() {
            k.set(name, x.float());
        }
        k
    }
}

/// One season played.
#[derive(Clone, Debug, PartialEq)]
pub struct Season {
    /// "Y1 spring"
    pub key: String,
    pub knobs: Knobs,
    pub reward: f64,
}

impl Season {
    fn to_json(&self) -> Value {
        json!({"season": self.key, "knobs": self.knobs.to_json(), "reward": self.reward})
    }

    fn from_json(v: &Value) -> Option<Season> {
        Some(Season { key: v["season"].as_str()?.to_string(), knobs: Knobs::from_json(&v["knobs"]), reward: v["reward"].as_f64()? })
    }
}

/// What a season is judged by.
pub fn reward(perfection_gained: f64, gold_gained: f64) -> f64 {
    perfection_gained + gold_gained / GOLD_PER_POINT
}

/// Draw each knob's setting by Thompson sampling over `history`.
pub fn draw(history: &[Season], rng: &mut Random) -> Knobs {
    let mut out = Knobs::default();
    let overall = if history.is_empty() { 0.0 } else { history.iter().map(|s| s.reward).sum::<f64>() / history.len() as f64 };
    for (name, _, settings) in CHOICES {
        let mut best = (f64::MIN, settings[0]);
        for &value in settings {
            let rewards: Vec<f64> = history.iter().filter(|s| (s.knobs.get(name) - value).abs() < 1e-9).map(|s| s.reward).collect();
            let n = rewards.len() as f64;
            // the mean shrinks towards the overall mean; its uncertainty shrinks with seasons played
            let mean = (rewards.iter().sum::<f64>() + overall * PRIOR_SEASONS) / (n + PRIOR_SEASONS);
            let sd = SPREAD / (n + PRIOR_SEASONS).sqrt();
            let draw = rng.gauss(mean, sd);
            if draw > best.0 {
                best = (draw, value);
            }
        }
        out.set(name, best.1);
    }
    out
}

/// The season record on disk and the season being played.
pub struct Learner {
    path: Option<PathBuf>,
    pub history: Vec<Season>,
    pub knobs: Knobs,
    tune: bool,
    rng: Random,
    /// (season key, Perfection %, gold) when the season started
    start: Option<(String, f64, i64)>,
}

impl Learner {
    pub fn new(path: Option<&Path>, tune: bool) -> Learner {
        let history = path
            .and_then(|p| std::fs::read_to_string(p).ok())
            .map(|text| text.lines().filter_map(|l| serde_json::from_str::<Value>(l).ok()).filter_map(|v| Season::from_json(&v)).collect())
            .unwrap_or_default();
        let mut out = Learner { path: path.map(Path::to_path_buf), history, knobs: Knobs::default(), tune, rng: Random::unseeded(), start: None };
        // the season a restart interrupted
        let under_way = out.under_way().and_then(|p| std::fs::read_to_string(p).ok()).and_then(|t| serde_json::from_str::<Value>(&t).ok());
        if let Some(v) = under_way.filter(|_| tune) {
            if let Some(key) = v["season"].as_str() {
                out.knobs = Knobs::from_json(&v["knobs"]);
                out.start = Some((key.to_string(), v["perfection"].float(), v["gold"].int()));
            }
        }
        out
    }

    fn under_way(&self) -> Option<PathBuf> {
        self.path.as_ref().map(|p| p.with_file_name("season.json"))
    }

    pub fn seeded(mut self, seed: i128) -> Learner {
        self.rng = Random::new(seed);
        self
    }

    /// A season begins (or the bot starts in the middle of one): draw its settings.
    pub fn begin(&mut self, key: &str, perfection: f64, gold: i64) {
        if self.start.as_ref().is_some_and(|(k, _, _)| k == key) {
            return;
        }
        self.knobs = if self.tune { draw(&self.history, &mut self.rng) } else { Knobs::default() };
        self.start = Some((key.to_string(), perfection, gold));
        log_info!(LOG, "{key}: settings {}", self.knobs.to_json());
        let now = json!({"season": key, "knobs": self.knobs.to_json(), "perfection": perfection, "gold": gold});
        if let Some(Err(e)) = self.under_way().map(|path| std::fs::write(path, now.to_string())) {
            log_warning!(LOG, "could not note the season under way: {e}");
        }
    }

    /// The season ended: record what it gained.
    pub fn end(&mut self, perfection: f64, gold: i64) -> Option<f64> {
        let (key, p0, g0) = self.start.take()?;
        let r = reward(perfection - p0, (gold - g0) as f64);
        let season = Season { key: key.clone(), knobs: self.knobs.clone(), reward: r };
        log_info!(LOG, "{key} gained {:.2} Perfection points and {}g: reward {:.2}", perfection - p0, gold - g0, r);
        if let Some(path) = &self.path {
            let line = season.to_json().to_string();
            let written = std::fs::OpenOptions::new().create(true).append(true).open(path).and_then(|mut f| writeln!(f, "{line}"));
            if let Err(e) = written {
                log_warning!(LOG, "could not record the season in {}: {e}", path.display());
            }
        }
        self.history.push(season);
        Some(r)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn defaults_and_overrides() {
        let mut k = Knobs::default();
        assert_eq!(k.get("gold_worth"), 1.0);
        assert_eq!(k.get("unknown"), 1.0);
        k.set("fish_bias", 1.3);
        assert_eq!(Knobs::from_json(&k.to_json()), k);
    }

    #[test]
    fn the_better_setting_is_drawn_more_often() {
        let mut history = Vec::new();
        for i in 0..20 {
            let mut k = Knobs::default();
            let good = i % 2 == 0;
            k.set("fish_bias", if good { 1.3 } else { 0.8 });
            history.push(Season { key: format!("s{i}"), knobs: k, reward: if good { 6.0 } else { 1.0 } });
        }
        let mut rng = Random::new(7);
        let picks: Vec<f64> = (0..200).map(|_| draw(&history, &mut rng).get("fish_bias")).collect();
        let good = picks.iter().filter(|v| (**v - 1.3).abs() < 1e-9).count();
        let bad = picks.iter().filter(|v| (**v - 0.8).abs() < 1e-9).count();
        assert!(good > 120, "good {good}");
        assert!(bad < 10, "bad {bad}");
    }

    #[test]
    fn seasons_are_recorded() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("seasons.jsonl");
        let mut l = Learner::new(Some(&path), true).seeded(1);
        l.begin("Y1 spring", 0.0, 500);
        l.begin("Y1 spring", 0.0, 500); // the same season again: nothing changes
        assert_eq!(l.end(3.0, 1_000_500), Some(4.0));
        assert_eq!(l.end(3.0, 0), None);
        l.begin("Y1 summer", 3.0, 0);
        let mut restarted = Learner::new(Some(&path), true);
        restarted.begin("Y1 summer", 9.0, 9);
        assert_eq!(restarted.knobs, l.knobs, "a restart keeps the season's settings");
        assert_eq!(restarted.end(4.0, 0), Some(1.0), "and measures it from where it began");
        let again = Learner::new(Some(&path), true);
        assert_eq!(again.history.len(), 2);
        assert_eq!(again.history[0].reward, 4.0);
        let fixed = Learner::new(None, false);
        assert_eq!(fixed.knobs, Knobs::default());
    }
}
