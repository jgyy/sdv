//! The tests against stand-ins: the bot loop against a fake game, the supervisor against a fake machine, and the
//! repository's size caps. (Unit tests live beside the code, in `src/`.)

#![deny(warnings)]
#![allow(dead_code)]

mod fake_game;

mod test_bot;
mod test_size;
mod test_supervisor;
