//! A day's round: errands done one after another in the order given. Unlike a [`Sequence`](crate::tasks::Sequence),
//! an errand that fails or runs out its hours is left behind and the next one begun: the day's later errands do not
//! hang on its earlier ones.

use std::collections::VecDeque;

use crate::tasks::{Ctx, Step, Task};
use crate::world::Pos;

/// The log the round's errands are named in.
const LOG: crate::logging::Logger = crate::logging::Logger::new("sdvbot.round");

/// Errands done in order, each to its own end.
pub struct Round {
    /// what the round is called once nothing is left of it
    label: String,
    /// the errands still to do, in order
    tasks: VecDeque<Box<dyn Task>>,
    /// the first of them has been begun (and said so in the log)
    begun: bool,
    /// errands done or given up so far
    done: i64,
}

impl Round {
    /// A round of `tasks`, in that order.
    pub fn new(label: &str, tasks: Vec<Box<dyn Task>>) -> Round {
        Round { label: label.to_string(), tasks: tasks.into(), begun: false, done: 0 }
    }

    /// The first errand is over: on to the next.
    fn next(&mut self) {
        self.tasks.pop_front();
        self.begun = false;
        self.done += 1;
    }
}

impl Task for Round {
    fn name(&self) -> String {
        self.tasks.front().map_or_else(|| self.label.clone(), |t| t.name())
    }

    fn achieved(&self) -> Option<i64> {
        Some(self.done)
    }

    fn step(&mut self, ctx: &mut Ctx) -> Step {
        let w = ctx.world;
        let Some(first) = self.tasks.front_mut() else { return Step::Done };
        let name = first.name();
        let at = format!("[{:02}:{:02} {} {:?}]", (w.clock.time / 100) % 24, w.clock.time % 100, w.player.location, w.player.pos());
        if first.deadline().is_some_and(|d| w.clock.time >= d) && w.fishing.phase != "minigame" {
            crate::log_info!(LOG, "out of time for \"{name}\" {at}");
            self.next();
            return Step::Wait(0.0);
        }
        if !self.begun {
            self.begun = true;
            crate::log_info!(LOG, "start: {name} {at}");
        }
        match first.step(ctx) {
            Step::Done => {
                crate::log_info!(LOG, "done: {name} {at}");
                self.next();
                Step::Wait(0.0)
            }
            Step::Fail(why) => {
                crate::log_warning!(LOG, "gave up on \"{name}\" {at}: {why}");
                self.next();
                Step::Wait(0.0)
            }
            other => other,
        }
    }

    fn skip_one(&mut self) -> bool {
        self.tasks.front_mut().is_some_and(|t| t.skip_one())
    }

    fn drop_aside(&mut self) -> bool {
        self.tasks.front_mut().is_some_and(|t| t.drop_aside())
    }

    fn fishes(&self) -> bool {
        self.tasks.front().is_some_and(|t| t.fishes())
    }

    fn stands_by(&self) -> bool {
        self.tasks.front().is_some_and(|t| t.stands_by())
    }

    fn place(&self) -> Option<String> {
        self.tasks.front().and_then(|t| t.place())
    }

    fn spot(&self) -> Option<Pos> {
        self.tasks.front().and_then(|t| t.spot())
    }

    fn on_menu(&mut self, ctx: &mut Ctx) -> Option<Step> {
        self.tasks.front_mut().and_then(|t| t.on_menu(ctx))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// An errand that ends at once, well or badly.
    struct Ends(bool);

    impl Task for Ends {
        fn name(&self) -> String {
            "an errand".to_string()
        }

        fn step(&mut self, _ctx: &mut Ctx) -> Step {
            if self.0 {
                Step::Done
            } else {
                Step::Fail("it cannot be done".to_string())
            }
        }
    }

    #[test]
    fn a_failed_errand_does_not_end_the_round() {
        let round = Round::new("the day's round", vec![Box::new(Ends(false)), Box::new(Ends(true))]);
        assert_eq!(round.name(), "an errand");
        assert_eq!(round.tasks.len(), 2);
        assert_eq!(Round::new("the day's round", Vec::new()).name(), "the day's round");
    }
}
