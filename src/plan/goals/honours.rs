//! The achievements: every one the game keeps count of (its own list, shown on the collections' page) and the ones only
//! the platform shows, with how far each still to earn has got. Perfection takes most of them in passing; the rest
//! (a second house upgrade, two children, fifteen of every crop, the arcade machine) nothing else would ever ask for,
//! so they are counted here every morning, and what the day can do about one goes into its errands.

use crate::data::perfection::{Achievement, Progress};
use crate::world::World;

/// Shipped of each crop for "Polyculture".
pub const POLYCULTURE: i64 = 15;
/// What Robin asks for the farmhouse's second enlargement (the nursery: "Living Large", and room for the two children
/// of "Full House").
pub const NURSERY_GOLD: i64 = 50_000;
/// Hardwood Robin asks for the second enlargement of the farmhouse.
pub const NURSERY_HARDWOOD: i64 = 150;

/// The crops still short of fifteen shipped: (bare id, how many shipped).
pub fn crops_short(progress: &Progress) -> Vec<(String, i64)> {
    let mut out: Vec<(String, i64)> = progress.crops_shipped.iter().filter(|(_, n)| **n < POLYCULTURE).map(|(id, n)| (id.clone(), *n)).collect();
    out.sort();
    out
}

/// How far one still to earn has got, in a few words ("" when there is nothing to count).
pub fn standing(a: &Achievement, all: &World, progress: &Progress) -> String {
    let of = |c: &crate::data::perfection::Collection| format!("{} of {}", c.done.len(), c.total());
    match a.name.as_str() {
        "Legend" => format!("{:.1} of 10 million gold earned", progress.earned as f64 / 1e6),
        "A Complete Collection" => format!("{} given to the museum", of(&progress.museum)),
        "Gourmet Chef" => format!("{} dishes cooked ({} more known)", of(&progress.cooking), progress.cooking.missing.iter().filter(|n| progress.known_cooking.contains(n)).count()),
        "Craft Master" => format!("{} things crafted ({} more known)", of(&progress.crafting), progress.crafting.missing.iter().filter(|n| progress.known_crafting.contains(n)).count()),
        "Master Angler" => format!("{} fish caught", of(&progress.fish)),
        "Full Shipment" => format!("{} things shipped", of(&progress.shipped)),
        "Polyculture" => {
            let short = crops_short(progress);
            format!("{} crops short of {POLYCULTURE} shipped: {}", short.len(), short.iter().map(|(id, n)| format!("{id} ({n})")).collect::<Vec<_>>().join(", "))
        }
        "Moving Up" | "Living Large" => {
            // (what Robin asks for the next enlargement: the kitchen, the nursery, the cellar)
            let next = match progress.house {
                0 => format!("10000 gold and 450 wood, {} wood at hand", all.count("388")),
                1 => format!("{NURSERY_GOLD} gold and {NURSERY_HARDWOOD} hardwood, {} hardwood at hand", all.count("709")),
                _ => "100000 gold".to_string(),
            };
            format!("the house is at its enlargement {}; Robin asks {next} for the next", progress.house)
        }
        "Full House" => format!("{} children, the house at its enlargement {} (a nursery comes with the second)", progress.children, progress.house),
        "Mystery Of The Stardrops" => {
            let missing: Vec<&str> = progress.stardrops.iter().filter(|(_, got)| !**got).map(|(k, _)| k.as_str()).collect();
            format!("{} of {} found; still: {}", progress.stardrops.len() - missing.len(), progress.stardrops.len(), missing.join(", "))
        }
        "Master Of The Five Ways" => {
            let s = &all.player.skills;
            format!("farming {}, fishing {}, foraging {}, mining {}, combat {}", s.farming, s.fishing, s.foraging, s.mining, s.combat)
        }
        "Protector Of The Valley" => {
            let open: Vec<String> = progress.monsters.iter().filter(|m| m.killed < m.count).map(|m| format!("{} {}/{}", m.key, m.killed, m.count)).collect();
            format!("{} of {} of the Guild's lists done; still: {}", progress.monsters.len() - open.len(), progress.monsters.len(), open.join(", "))
        }
        "Joja Co. Member Of The Year" => {
            // (the mixed route: the Center's bundles until the membership, Joja's projects for the rest; see plan::life)
            let joja = &progress.extra.joja;
            let areas = joja.areas.iter().filter(|a| a.cc || a.joja).count();
            format!("{} member; {areas} of 5 of the Joja areas done (by the Center's bundles or Joja's projects)", if joja.member { "a" } else { "not yet a" })
        }
        "A Distant Shore" => format!("the boat takes 200 hardwood, 5 iridium bars and 5 battery packs: {} hardwood, {} bars, {} packs at hand", all.count("709"), all.count("337"), all.count("787")),
        _ => String::new(),
    }
}

/// The count and the list of those still to earn, one to a line.
pub fn report(all: &World, progress: &Progress) -> Vec<String> {
    let earned = progress.achievements.iter().filter(|a| a.earned).count();
    let mut out = vec![format!("achievements: {earned} of {} earned", progress.achievements.len())];
    for a in progress.achievements.iter().filter(|a| !a.earned) {
        let how = standing(a, all, progress);
        out.push(format!("  still to earn: {} ({}){}", a.name, a.what, if how.is_empty() { String::new() } else { format!(": {how}") }));
    }
    out
}

/// Cherry bombs for a dive into the Skull Cavern: a mummy struck down rises again in ten seconds unless a blast ends
/// it, and the hundred of them the Adventurer's Guild asks for count only when ended. So many are carried on a dive;
/// what each is made of (copper ore, coal), and the coal left alone for everything else.
pub const BOMBS_A_DIVE: i64 = 8;
/// ... and by a farm with gold to spare, which blasts its way down (see `Mining::blast`): bombs proper, of four iron
/// ore and a lump of coal each, the ore and coal bought at Clint's when less than a dive's worth is by.
pub const BOMBS_RICH: i64 = 40;
/// Coal kept for everything else when bombs are made.
const BOMB_COAL_KEPT: i64 = 10;
/// Bombs for a dive: (how many the chests and the pack hold already, how many more to craft first, of which recipe,
/// made of which ore).
pub fn bombs_for_dive(all: &World, progress: &Progress) -> (i64, i64, &'static str, &'static str) {
    let had: i64 = crate::tasks::mine::BOMBS.iter().map(|id| all.count(id)).sum();
    let knows = |name: &str| progress.known_crafting.iter().any(|r| r == name);
    let rich = all.player.money >= crate::plan::activities::DIVE_RICH;
    // (the bomb proper when it is known and its iron is by; else the cherry bomb, of copper)
    let (recipe, ore, most) = if rich && knows("Bomb") && all.count("380") >= 4 { ("Bomb", "380", BOMBS_RICH) } else { ("Cherry Bomb", "378", BOMBS_A_DIVE) };
    let short = (most - had).max(0);
    let craft = if knows(recipe) { short.min(all.count(ore) / 4).min((all.count("382") - BOMB_COAL_KEPT).max(0)) } else { 0 };
    (had.min(most), craft, recipe, ore)
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn what_is_still_to_earn_says_how_far_it_has_got() {
        let progress = Progress::parse(&json!({
            "earned": 5_100_000, "house": 1, "children": 0,
            "crops_shipped": {"24": 300, "280": 4, "284": 0},
            "achievements": [
                {"id": 3, "name": "Millionaire", "what": "Earn 1,000,000g", "earned": true},
                {"id": 4, "name": "Legend", "what": "Earn 10,000,000g", "earned": false},
                {"id": 31, "name": "Polyculture", "what": "Ship 15 of each crop.", "earned": false},
                {"id": -1, "name": "Full House", "what": "Get married and have two kids.", "earned": false}
            ]
        }));
        assert_eq!(crops_short(&progress), vec![("280".to_string(), 4), ("284".to_string(), 0)]);
        let lines = report(&World::default(), &progress);
        assert_eq!(lines[0], "achievements: 1 of 4 earned");
        assert!(lines[1].contains("Legend") && lines[1].contains("5.1 of 10 million"), "{}", lines[1]);
        assert!(lines[2].contains("2 crops short of 15") && lines[2].contains("280 (4)"), "{}", lines[2]);
        assert!(lines[3].contains("0 children"), "{}", lines[3]);
    }
}
