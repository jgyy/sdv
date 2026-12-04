//! The journal's yellow "!" comes before everything: the moment it shows (a new quest, a reward to claim), the journal
//! is read and its rewards are claimed, and the day's quest errands are planned anew from what it now holds.

use super::*;

/// Seconds between two readings of the journal.
const NEWS_EVERY: f64 = 3.0;
/// Seconds between two looks for quests come within reach.
const REACH_EVERY: f64 = 6.0;

/// When the journal was last read and polled for quests within reach.
#[derive(Default)]
pub(super) struct Journal {
    /// when the journal was last read (the bot's clock)
    at: f64,
    /// when the journal was last looked at for quests that have come within reach, and which those were
    polled: f64,
    /// the quests that were within reach at the last look (`None`: not looked yet)
    within_reach: Option<Vec<String>>,
}

impl Bot {
    /// Read the journal's "!" (rewards and news) when it shows, and look for quests that have come within reach.
    pub(super) fn journal_news(&mut self, world: &World) -> Option<Step> {
        if !world.free() || !world.fishing.phase.is_empty() || self.day != world.clock.day_number() || crate::plan::money::on(&self.progress) {
            return None;
        }
        let now = self.now();
        if !world.player.has("quest_news") {
            self.quests_within_reach(world, now);
            return None;
        }
        if self.journal.at > 0.0 && now - self.journal.at < NEWS_EVERY {
            return None;
        }
        self.journal.at = now;
        let answer: Rewards = crate::base::lenient::model(&self.act(&Action::bare("quest_rewards")).ok()?);
        log_info!(LOG, "the journal's \"!\": {} read, {} claimed ({}g)", answer.read, answer.claimed, answer.gold);
        self.replan_quests(world);
        Some(Step::Wait(0.0))
    }

    /// A quest whose item has come to hand since the morning (a parsnip pulled, a fish caught), or whose count is now
    /// full, is not left for tomorrow's plan: the journal is looked at every few seconds, and the errands planned anew
    /// when what can be finished now has changed.
    fn quests_within_reach(&mut self, world: &World, now: f64) {
        if now - self.journal.polled < REACH_EVERY || self.daylog.evening || self.current.as_ref().is_some_and(|t| t.for_quest()) {
            return;
        }
        self.journal.polled = now;
        let Ok(v) = self.game.borrow_mut().get("/quests") else { return };
        let log = crate::data::quests::QuestLog::parse(&v);
        let all = world.with_stored(self.storage.as_ref());
        let reach: Vec<String> = log.open().filter(|q| q.ready() || q.wants().is_some_and(|(item, n)| all.count(item) >= n)).map(|q| format!("{} {}", q.id, q.title)).collect();
        let before = self.journal.within_reach.replace(reach.clone());
        // (the first look of a bot just started, with something to finish and no errand of the journal's waiting: a
        // quest's item bought a minute before the restart is not left in the pack all evening)
        let unplanned = before.is_none() && !reach.is_empty() && !self.queue.iter().chain(self.later.iter()).any(|t| t.for_quest());
        if unplanned || before.is_some_and(|b| reach.iter().any(|r| !b.contains(r))) {
            log_info!(LOG, "a quest has come within reach: {}", reach.join("; "));
            self.replan_quests(world);
        }
    }

    /// The day's quest errands, planned again from the journal as it is now (those still waiting are replaced).
    fn replan_quests(&mut self, world: &World) {
        // (the whole of the progress, not the journal alone: who was spoken to and given a present since the morning,
        // and whose door a friendship made today has opened, decide the errands too. Planned from the morning's
        // picture, a call already made was walked home for a second time, and the shorts behind a door just opened
        // were left for tomorrow)
        let raw = self.game.borrow_mut().progress();
        match raw {
            Ok(raw) => {
                self.progress = Progress::parse(&raw);
                self.refresh_unreachable(world);
                self.maps.set_friends(self.progress.friends.iter().map(|f| (f.name.clone(), f.points)).collect());
            }
            Err(_) => {
                let Ok(v) = self.game.borrow_mut().get("/quests") else { return };
                self.progress.quests = crate::data::quests::QuestLog::parse(&v);
            }
        }
        if self.daylog.evening {
            return;
        }
        let Some(data) = self.data.as_ref() else { return };
        let tasks = plan::quests::errands(world, data, &self.progress, self.storage.as_ref());
        self.queue.retain(|t| !t.for_quest());
        self.later.retain(|t| !t.for_quest());
        let titles: Vec<String> = self.progress.quests.open().map(|q| format!("{} ({})", q.title, q.objective)).collect();
        log_info!(LOG, "the journal now: {}; errands: {}", titles.join("; "), tasks.iter().map(|t| t.name()).collect::<Vec<_>>().join("; "));
        for task in tasks.into_iter().rev() {
            self.queue.push_front(task);
        }
    }
}

/// What claiming the journal's rewards answers.
#[derive(Default, serde::Deserialize)]
#[serde(default)]
struct Rewards {
    /// quests read
    #[serde(deserialize_with = "crate::base::lenient::int")]
    read: i64,
    /// rewards claimed
    #[serde(deserialize_with = "crate::base::lenient::int")]
    claimed: i64,
    /// the gold they paid
    #[serde(deserialize_with = "crate::base::lenient::int")]
    gold: i64,
}
