//! What is not in the data files the bridge exports: festival dates, shop counters and opening hours, and the days the
//! TV shows something worth watching.

use crate::world::{Clock, Season};

/// A festival or market: when and where it is, and the hours it runs.
#[derive(Clone, Debug, PartialEq)]
pub struct Festival {
    /// the festival's name
    pub name: &'static str,
    /// the season it falls in
    pub season: Season,
    /// first and last day
    pub days: (i64, i64),
    /// the location it is held in
    pub location: &'static str,
    /// hours the festival runs (hhmm); shops and villagers are away meanwhile
    pub open: i64,
    /// the hhmm time it ends
    pub close: i64,
    /// the day ends when the festival does (the big festivals); otherwise it is a market the bot may just walk past
    pub ends_day: bool,
}

/// Every festival and market the bot knows of.
pub const FESTIVALS: [Festival; 12] = [
    Festival { name: "Egg Festival", season: Season::Spring, days: (13, 13), location: "Town", open: 900, close: 1400, ends_day: true },
    Festival { name: "Desert Festival", season: Season::Spring, days: (15, 17), location: "Desert", open: 1000, close: 2400, ends_day: false },
    Festival { name: "Flower Dance", season: Season::Spring, days: (24, 24), location: "Forest", open: 900, close: 1400, ends_day: true },
    Festival { name: "Luau", season: Season::Summer, days: (11, 11), location: "Beach", open: 900, close: 1400, ends_day: true },
    Festival { name: "Trout Derby", season: Season::Summer, days: (20, 21), location: "Forest", open: 610, close: 2600, ends_day: false },
    Festival { name: "Dance of the Moonlight Jellies", season: Season::Summer, days: (28, 28), location: "Beach", open: 2200, close: 2400, ends_day: true },
    Festival { name: "Stardew Valley Fair", season: Season::Fall, days: (16, 16), location: "Town", open: 900, close: 1500, ends_day: true },
    Festival { name: "Spirit's Eve", season: Season::Fall, days: (27, 27), location: "Town", open: 2200, close: 2350, ends_day: true },
    Festival { name: "Festival of Ice", season: Season::Winter, days: (8, 8), location: "Forest", open: 900, close: 1400, ends_day: true },
    Festival { name: "SquidFest", season: Season::Winter, days: (12, 13), location: "Beach", open: 610, close: 2600, ends_day: false },
    Festival { name: "Night Market", season: Season::Winter, days: (15, 17), location: "Beach", open: 1700, close: 2600, ends_day: false },
    Festival { name: "Feast of the Winter Star", season: Season::Winter, days: (25, 25), location: "Town", open: 900, close: 1400, ends_day: true },
];

/// The festivals on a day.
pub fn festivals_on(season: Season, day: i64) -> impl Iterator<Item = &'static Festival> {
    FESTIVALS.iter().filter(move |f| f.season == season && day >= f.days.0 && day <= f.days.1)
}

/// A festival by its name.
pub fn festival_named(name: &str) -> Option<&'static Festival> {
    FESTIVALS.iter().find(|f| f.name == name)
}

/// The day-ending festival today, if any (shops close for it and the town empties).
pub fn big_festival(clock: &Clock) -> Option<&'static Festival> {
    festivals_on(clock.season, clock.day).find(|f| f.ends_day)
}

/// Is `location` taken over by a festival? It is shut all morning while the festival is set up, and walking in while
/// it runs starts it.
pub fn festival_at(clock: &Clock, location: &str) -> bool {
    // (during the Night Market the beach is another map all day: a walk to the Beach would go in and out for ever)
    // (and during the Desert Festival the desert: the bus set the farmer down in "DesertFestival", from where every
    // errand of the day had "no route", the bus home included)
    festivals_on(clock.season, clock.day).any(|f| (f.ends_day || f.name == "Night Market" || f.name == "Desert Festival") && f.location == location && clock.time < f.close)
}

/// A shop: where it is, how to open it and when it is open.
#[derive(Clone, Debug, PartialEq)]
pub struct Shop {
    /// the game's shop id (Data/Shops)
    pub id: &'static str,
    /// the location it is in
    pub location: &'static str,
    /// the counter: action tiles whose action is one of these, or starts with one followed by a space
    pub counter: &'static [&'static str],
    /// the answer to give when the counter asks what the player wants ("" if it opens the shop at once)
    pub answer: &'static str,
    /// the hhmm time it opens
    pub open: i64,
    /// the hhmm time it shuts
    pub close: i64,
    /// weekdays it is closed (1 Monday .. 7 Sunday)
    pub closed: &'static [i64],
}

/// Every shop the bot knows of.
pub const SHOPS: [Shop; 16] = [
    Shop { id: "SeedShop", location: "SeedShop", counter: &["Buy General"], answer: "", open: 900, close: 1700, closed: &[3] },
    // the backpack on Pierre's shelf: sold without Pierre
    Shop { id: "Backpack", location: "SeedShop", counter: &["BuyBackpack"], answer: "", open: 900, close: 1700, closed: &[3] },
    Shop { id: "Blacksmith", location: "Blacksmith", counter: &["Blacksmith"], answer: "Shop", open: 900, close: 1600, closed: &[] },
    Shop { id: "ClintUpgrade", location: "Blacksmith", counter: &["Blacksmith"], answer: "Upgrade", open: 900, close: 1600, closed: &[] },
    Shop { id: "Geodes", location: "Blacksmith", counter: &["Blacksmith"], answer: "Process", open: 900, close: 1600, closed: &[] },
    Shop { id: "Carpenter", location: "ScienceHouse", counter: &["Carpenter"], answer: "Shop", open: 900, close: 1700, closed: &[2] },
    Shop { id: "AnimalShop", location: "AnimalShop", counter: &["AnimalShop"], answer: "Supplies", open: 900, close: 1400, closed: &[1, 2] },
    Shop { id: "FishShop", location: "FishShop", counter: &["Buy Fish"], answer: "", open: 900, close: 1700, closed: &[6] },
    Shop { id: "Saloon", location: "Saloon", counter: &["Saloon"], answer: "", open: 1200, close: 2400, closed: &[] },
    Shop { id: "Joja", location: "JojaMart", counter: &["JojaShop"], answer: "", open: 900, close: 2300, closed: &[] },
    Shop { id: "ShadowShop", location: "Sewer", counter: &["ShadowShop"], answer: "", open: 600, close: 2600, closed: &[] },
    Shop { id: "Dwarf", location: "Mine", counter: &["Dwarf"], answer: "", open: 600, close: 2600, closed: &[] },
    // (Mrs. Raccoon, by the Forest's mended stump: a shop of barter, opened by talking to her)
    Shop { id: "Raccoon", location: "Forest", counter: &[], answer: "", open: 600, close: 1900, closed: &[] },
    Shop { id: "AdventureShop", location: "AdventureGuild", counter: &["AdventureShop"], answer: "Shop", open: 1400, close: 2600, closed: &[] },
    Shop { id: "Sandy", location: "SandyHouse", counter: &["Buy SandyShop"], answer: "", open: 900, close: 2300, closed: &[] },
    // (the Night Market's magic boat, winter 15 to 17 from five in the afternoon: the bridge names its tile)
    Shop { id: "MagicBoat", location: "BeachNightMarket", counter: &["MagicBoat"], answer: "", open: 1700, close: 2600, closed: &[] },
];

/// The shop with this id.
pub fn shop(id: &str) -> Option<&'static Shop> {
    SHOPS.iter().find(|s| s.id == id)
}

impl Shop {
    /// Is a map's action tile this shop's counter?
    pub fn is_counter(&self, action: &str) -> bool {
        self.counter.iter().any(|c| action == *c || action.strip_prefix(c).is_some_and(|rest| rest.starts_with(' ')))
    }

    /// Is it open at this time today (and not closed for a festival)?
    pub fn open_at(&self, clock: &Clock) -> bool {
        if self.closed.contains(&clock.weekday()) || clock.time < self.open || clock.time >= self.close {
            return false;
        }
        // (Willy and Clint go off to the Desert Festival)
        let away = matches!(self.location, "FishShop" | "Blacksmith") && festivals_on(clock.season, clock.day).any(|f| f.name == "Desert Festival");
        // (and Willy's shop is behind the Night Market, which takes the beach)
        let away = away || self.location == "FishShop" && festivals_on(clock.season, clock.day).any(|f| f.name == "Night Market");
        !away && !(big_festival(clock).is_some() && !matches!(self.location, "Sewer" | "Mine" | "SandyHouse"))
    }

    /// Does it open at all on this day?
    pub fn opens_today(&self, clock: &Clock) -> bool {
        // (the first year's green rain keeps the whole town behind its doors: Willy's counter was waited at for an
        // hour and a half, and the Saloon, the smithy and the rest are the same)
        if clock.weather == crate::world::Weather::GreenRain && clock.year <= 1 {
            return false;
        }
        self.open_at(&Clock { time: self.open, ..clock.clone() })
    }

    /// Minutes of opening left today.
    #[cfg(test)]
    pub fn minutes_open_left(&self, clock: &Clock) -> i64 {
        if !self.open_at(clock) {
            return 0;
        }
        crate::world::minutes_of(self.close) - clock.minutes()
    }
}

/// The Queen of Sauce teaches a new recipe on Sundays and repeats an old one on Wednesdays.
pub fn queen_of_sauce(clock: &Clock) -> bool {
    matches!(clock.weekday(), 7 | 3)
}

/// The Traveling Cart is in the Forest on Fridays and Sundays (and during the Night Market).
#[cfg(test)]
pub fn traveling_cart(clock: &Clock) -> bool {
    matches!(clock.weekday(), 5 | 7) || (clock.season == Season::Winter && (15..=17).contains(&clock.day))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn festivals() {
        let egg = Clock { season: Season::Spring, day: 13, time: 1000, ..Clock::default() };
        assert_eq!(big_festival(&egg).unwrap().name, "Egg Festival");
        assert!(festival_at(&egg, "Town"));
        assert!(!festival_at(&egg, "Beach"));
        let after = Clock { time: 1500, ..egg.clone() };
        assert!(!festival_at(&after, "Town"));
        let derby = Clock { season: Season::Summer, day: 20, ..Clock::default() };
        assert!(big_festival(&derby).is_none(), "the Trout Derby does not end the day");
        assert_eq!(festivals_on(Season::Winter, 16).next().unwrap().name, "Night Market");
    }

    #[test]
    fn the_night_market_takes_the_beach_all_day() {
        let day = Clock { season: Season::Winter, day: 15, time: 800, ..Clock::default() };
        assert!(festival_at(&day, "Beach") && !festival_at(&day, "Town"));
    }

    #[test]
    fn counters_by_their_action() {
        let pierre = shop("SeedShop").unwrap();
        assert!(pierre.is_counter("Buy General"));
        // a signpost's text, and the shelf the backpacks are on, are not Pierre's counter
        assert!(!pierre.is_counter("Message \"SeedShop.10\""));
        assert!(!pierre.is_counter("BuyBackpack"));
        assert!(shop("Backpack").unwrap().is_counter("BuyBackpack"));
        assert!(shop("Carpenter").unwrap().is_counter("Carpenter"));
        assert!(!shop("Joja").unwrap().is_counter("JoinJoja"));
        assert!(shop("FishShop").unwrap().is_counter("Buy Fish"));
    }

    #[test]
    fn shop_hours() {
        let pierre = shop("SeedShop").unwrap();
        let monday = Clock { day: 1, time: 1000, ..Clock::default() };
        let wednesday = Clock { day: 3, time: 1000, ..Clock::default() };
        assert!(pierre.open_at(&monday));
        assert!(!pierre.open_at(&wednesday));
        assert!(!pierre.open_at(&Clock { time: 1700, ..monday.clone() }));
        assert_eq!(pierre.minutes_open_left(&monday), 420);
        let festival = Clock { season: Season::Spring, day: 13, time: 1000, ..Clock::default() };
        assert!(!pierre.open_at(&festival));
        assert!(shop("ShadowShop").unwrap().open_at(&festival));
        assert!(queen_of_sauce(&Clock { day: 7, ..Clock::default() }));
        assert!(traveling_cart(&Clock { day: 5, ..Clock::default() }));
    }
}
