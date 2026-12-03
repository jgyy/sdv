//! Crops (Data/Crops, keyed by seed) and what one tile of each is worth over the days left to grow it.

use std::collections::HashMap;

use serde::{Deserialize, Deserializer, Serialize};
use serde_json::Value;

use crate::base::{lenient, JsonExt};
use crate::data::Objects;
use crate::world::item::bare;
use crate::world::Season;

/// A crop, by its seed: when it grows, how long it takes, what it yields and what that sells for.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct CropInfo {
    /// the seed's bare id
    pub seed: String,
    /// the seed's name
    pub seed_name: String,
    /// the harvest's bare id
    pub harvest: String,
    /// the harvest's name
    pub harvest_name: String,
    /// the seasons it grows in
    pub seasons: Vec<Season>,
    /// days in each growth phase
    pub phases: Vec<i64>,
    /// days between harvests once grown (-1: harvested once)
    pub regrow: i64,
    /// the fewest items a harvest gives
    pub min_stack: i64,
    /// the most items a harvest gives
    pub max_stack: i64,
    /// chance of each extra harvest item
    pub extra: f64,
    /// harvested with the scythe
    pub scythe: bool,
    /// grows on a trellis (it cannot be walked through)
    pub trellis: bool,
    /// a paddy crop (grows faster near water)
    pub paddy: bool,
    /// shops that sell the seed, with their price
    pub shops: HashMap<String, i64>,
    /// what the harvest sells for (normal quality)
    pub sell: i64,
}

impl CropInfo {
    /// Days from planting to the first harvest (at least 1).
    pub fn grow_days(&self) -> i64 {
        self.phases.iter().sum::<i64>().max(1)
    }

    /// Days the crop grows faster with speed-gro or Agriculturist: `speed` 0.1 is 10%.
    pub fn grow_days_with(&self, speed: f64) -> i64 {
        if speed <= 0.0 {
            return self.grow_days();
        }
        // the game takes whole days off the longest phases first
        let total = self.grow_days();
        let off = ((total as f64) * speed).ceil() as i64;
        (total - off).max(1)
    }

    /// Does it grow in this season?
    pub fn grows_in(&self, season: Season) -> bool {
        self.seasons.contains(&season)
    }

    /// The cheapest price the seed is sold for, and where.
    pub fn cheapest_seed(&self) -> Option<(&str, i64)> {
        self.shops.iter().filter(|(_, p)| **p > 0).min_by_key(|(_, p)| **p).map(|(s, p)| (s.as_str(), *p))
    }

    /// Days the crop could keep growing from `season` day `day` (today counts if it is planted today): this season's
    /// days and every following season it also grows in.
    pub fn days_available(&self, season: Season, day: i64) -> i64 {
        if !self.grows_in(season) {
            return 0;
        }
        let mut days = 28 - day + 1;
        let mut s = season.next();
        while self.grows_in(s) && s != season {
            days += 28;
            s = s.next();
        }
        days
    }

    /// Harvests from one tile planted with `days` days to grow (replanted each time if it does not regrow).
    pub fn harvests(&self, days: i64, speed: f64) -> i64 {
        let grow = self.grow_days_with(speed);
        // planted today, it can be harvested `grow` days later and must be by the last day
        let usable = days - 1;
        if usable < grow {
            return 0;
        }
        if self.regrow > 0 {
            1 + (usable - grow) / self.regrow
        } else {
            usable / grow
        }
    }

    /// Items from one harvest, on average.
    pub fn yield_per_harvest(&self) -> f64 {
        let base = (self.min_stack + self.max_stack.max(self.min_stack)) as f64 / 2.0;
        let extra = if self.extra > 0.0 && self.extra < 1.0 { self.extra / (1.0 - self.extra) } else { 0.0 };
        base.max(1.0) + extra
    }

    /// Profit of one tile over `days`: harvests sold at `quality` x their price, less the seeds bought.
    pub fn profit(&self, days: i64, speed: f64, quality: f64, seed_price: i64) -> f64 {
        let n = self.harvests(days, speed);
        if n == 0 {
            return -(seed_price as f64);
        }
        let seeds = if self.regrow > 0 { 1 } else { n };
        n as f64 * self.yield_per_harvest() * self.sell as f64 * quality - (seeds * seed_price) as f64
    }
}

/// Every crop, by seed.
/// Every crop, by its seed's bare id.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Crops(pub HashMap<String, CropInfo>);

/// A crop as the bridge sends it (its names and its harvest's price come from Data/Objects).
#[derive(Default, Deserialize)]
#[serde(default)]
struct RawCrop {
    /// what it yields (an id)
    #[serde(deserialize_with = "lenient::string")]
    harvest: String,
    /// the seasons it grows in
    #[serde(deserialize_with = "crate::world::seasons")]
    seasons: Vec<Season>,
    /// days in each growth phase
    #[serde(deserialize_with = "phases")]
    phases: Vec<i64>,
    /// days between harvests (-1: harvested once)
    #[serde(default = "lenient::n::<-1>", deserialize_with = "lenient::int")]
    regrow: i64,
    /// the fewest items a harvest gives
    #[serde(default = "lenient::n::<1>", deserialize_with = "lenient::int")]
    min: i64,
    /// the most items a harvest gives
    #[serde(default = "lenient::n::<1>", deserialize_with = "lenient::int")]
    max: i64,
    /// chance of each extra item
    #[serde(deserialize_with = "lenient::float")]
    extra: f64,
    /// harvested with the scythe
    #[serde(deserialize_with = "lenient::flag")]
    scythe: bool,
    /// grows on a trellis
    #[serde(deserialize_with = "lenient::flag")]
    trellis: bool,
    /// a paddy crop
    #[serde(deserialize_with = "lenient::flag")]
    paddy: bool,
    /// shops that sell the seed, with their price
    #[serde(deserialize_with = "lenient::ints")]
    shops: HashMap<String, i64>,
}

/// The days of the growth phases (the game's "never" phase, 99999, and empty ones left out).
fn phases<'de, D: Deserializer<'de>>(d: D) -> Result<Vec<i64>, D::Error> {
    Ok(Value::deserialize(d)?.list().iter().map(JsonExt::int).filter(|p| *p > 0 && *p < 99999).collect())
}

impl Crops {
    /// The crops as the bridge sends them (an object of crops by seed), named and priced from Data/Objects.
    pub fn parse(v: &Value, objects: &Objects) -> Crops {
        let table: lenient::Table<RawCrop> = lenient::model(v);
        Crops(
            table
                .0
                .into_iter()
                .map(|(seed, c)| {
                    let harvest = bare(&c.harvest).to_string();
                    let info = CropInfo {
                        seed_name: objects.name(&seed),
                        harvest_name: objects.name(&harvest),
                        sell: objects.price(&harvest),
                        seed: seed.clone(),
                        harvest,
                        seasons: c.seasons,
                        phases: c.phases,
                        regrow: c.regrow,
                        min_stack: c.min,
                        max_stack: c.max,
                        extra: c.extra,
                        scythe: c.scythe,
                        trellis: c.trellis,
                        paddy: c.paddy,
                        shops: c.shops,
                    };
                    (seed, info)
                })
                .collect(),
        )
    }

    /// A crop by its seed's id (qualified or bare).
    pub fn by_seed(&self, seed: &str) -> Option<&CropInfo> {
        self.0.get(bare(seed))
    }

    /// The crop that yields this item (qualified or bare id).
    pub fn by_harvest(&self, harvest: &str) -> Option<&CropInfo> {
        let h = bare(harvest);
        self.0.values().find(|c| c.harvest == h)
    }

    /// Crops whose seed `shop` sells that can still be harvested if planted today, best first: by the profit of one
    /// tile for each day the crop holds it. (By the profit alone, corn won every summer day: eight ears into the fall
    /// are 250g, a melon in twelve days is 170g, and then the tile is free for the fall's cranberries.)
    pub fn plantable(&self, shop: &str, season: Season, day: i64, speed: f64, quality: f64) -> Vec<(&CropInfo, f64)> {
        let mut out: Vec<(&CropInfo, f64)> = self
            .0
            .values()
            .filter_map(|c| {
                let price = *c.shops.get(shop)?;
                let days = c.days_available(season, day);
                (c.harvests(days, speed) > 0).then(|| (c, c.profit(days, speed, quality, price) / days.max(1) as f64))
            })
            .collect();
        out.sort_by(|a, b| b.1.total_cmp(&a.1).then(a.0.seed.cmp(&b.0.seed)));
        out
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    pub fn crops() -> Crops {
        let objects = Objects::parse(&json!({
            "472": {"name": "Parsnip Seeds", "price": 10}, "24": {"name": "Parsnip", "price": 35},
            "479": {"name": "Melon Seeds", "price": 40}, "254": {"name": "Melon", "price": 250},
            "481": {"name": "Blueberry Seeds", "price": 40}, "258": {"name": "Blueberry", "price": 50},
            "487": {"name": "Corn Seeds", "price": 75}, "270": {"name": "Corn", "price": 50}
        }));
        Crops::parse(
            &json!({
                "472": {"harvest": "(O)24", "seasons": ["spring"], "phases": [1, 1, 1, 1, 99999], "regrow": -1, "shops": {"SeedShop": 20}},
                "479": {"harvest": "254", "seasons": ["summer"], "phases": [1, 2, 3, 3, 3], "regrow": -1, "shops": {"SeedShop": 80}},
                "481": {"harvest": "258", "seasons": ["summer"], "phases": [1, 3, 3, 4, 2], "regrow": 4, "min": 3, "max": 3, "extra": 0.02, "shops": {"SeedShop": 80}},
                "487": {"harvest": "270", "seasons": ["summer", "fall"], "phases": [2, 3, 3, 3, 3], "regrow": 4, "shops": {"SeedShop": 150}}
            }),
            &objects,
        )
    }

    #[test]
    fn growth_and_harvests() {
        let c = crops();
        let parsnip = c.by_seed("(O)472").unwrap();
        assert_eq!(parsnip.grow_days(), 4);
        assert_eq!(parsnip.harvest_name, "Parsnip");
        assert_eq!(parsnip.sell, 35);
        // planted on day 1: harvests on 5, 9, ..., 25 (replanting each time)
        assert_eq!(parsnip.harvests(parsnip.days_available(Season::Spring, 1), 0.0), 6);
        assert_eq!(parsnip.harvests(parsnip.days_available(Season::Spring, 25), 0.0), 0);
        let blueberry = c.by_harvest("258").unwrap();
        assert_eq!(blueberry.grow_days(), 13);
        // day 1: first harvest on day 14, then 18, 22, 26
        assert_eq!(blueberry.harvests(28, 0.0), 4);
        assert!(blueberry.yield_per_harvest() > 3.0);
        let corn = c.by_seed("487").unwrap();
        assert_eq!(corn.days_available(Season::Summer, 1), 56);
        assert_eq!(corn.days_available(Season::Fall, 1), 28);
        assert_eq!(corn.days_available(Season::Spring, 1), 0);
        // 12 days, speed-gro takes ceil(1.2) = 2 off
        assert_eq!(c.by_seed("479").unwrap().grow_days_with(0.1), 10);
    }

    #[test]
    fn best_crop_first() {
        let c = crops();
        let summer = c.plantable("SeedShop", Season::Summer, 1, 0.0, 1.0);
        assert_eq!(summer[0].0.harvest_name, "Blueberry");
        assert!(summer.iter().all(|(crop, _)| crop.grows_in(Season::Summer)));
        assert!(c.plantable("SeedShop", Season::Winter, 1, 0.0, 1.0).is_empty());
        assert!(c.plantable("SeedShop", Season::Spring, 26, 0.0, 1.0).is_empty());
    }
}
