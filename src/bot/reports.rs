//! What the bridge reports besides the state, each new one logged once with the errand at hand:
//!
//! - the game's red messages, "Inventory Full" above all (the user's rule: fewer of them, each one's cause found and
//!   fixed): `full:` lines, the rest `red:`;
//! - the clock's ten-minute steps that took more than a second of the wall's (the user's rule: never slower than
//!   that), with where the time went: `pace:` lines.

use super::*;

/// The full pack's message, as the game words it.
const FULL: &str = "Inventory Full";

impl Bot {
    pub(super) fn reports(&mut self, world: &World) {
        let task = self.current.as_ref().map(|t| t.name()).unwrap_or_else(|| self.block.as_ref().map(|b| format!("block {}", b.0)).unwrap_or_default());
        for e in fresh(&world.watch["red"], &mut self.red_seen) {
            let text = e["text"].text();
            let at = format!("{} ({}, {}) {:04}", e["location"].text(), e["x"].int(), e["y"].int(), e["time"].int());
            let what = format!("from {} at {at} during \"{task}\" ({} slots free, holding {})", e["from"].text(), e["free"].int(), e["held"].as_str().unwrap_or("nothing"));
            if text.contains(FULL) {
                log_warning!(LOG, "full: \"{text}\" {what}");
            } else {
                log_info!(LOG, "red: \"{text}\" {what}");
            }
        }
        for e in fresh(&world.watch["slow"], &mut self.slow_seen) {
            let asked: Vec<String> = e["asked"].list().iter().map(|a| format!("{} x{} {}ms", a[0].text(), a[1].int(), a[2].int())).collect();
            log_warning!(
                LOG,
                "pace: {:04}-{:04} took {:.1}s at {} during \"{task}\": game updates {}ms ({} extra), answering the bot {}ms ({} requests: {}), waiting on the bot {}ms, clock stopped {} of {} frames {:?}, speed {}",
                e["from"].int(),
                e["to"].int(),
                e["ms"].int() as f64 / 1000.0,
                e["location"].text(),
                e["update"].int(),
                e["extra"].int(),
                e["serve"].int(),
                e["requests"].int(),
                asked.join(", "),
                e["wait"].int(),
                e["stopped"].int(),
                e["drawn"].int(),
                e["stops"].strings(),
                e["speed"].int(),
            );
        }
    }
}

/// The entries numbered past `seen`. None the first time (what came before the bot started is not its own), and
/// all of them after a restarted game numbers from one again.
fn fresh(list: &serde_json::Value, seen: &mut i64) -> Vec<serde_json::Value> {
    let entries = list.list();
    let top = entries.iter().map(|e| e["n"].int()).max().unwrap_or(0);
    if *seen < 0 {
        *seen = top;
        return Vec::new();
    }
    if top < *seen {
        *seen = 0;
    }
    let out = entries.iter().filter(|e| e["n"].int() > *seen).cloned().collect();
    *seen = top;
    out
}
