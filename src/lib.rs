//! A bot that plays Stardew Valley around the clock and works towards 100% Perfection.
//!
//! The game runs a small SMAPI mod (`bridge/`) that reports what the bot can see and carries out simple actions
//! (walk this path, use the tool in front, open this shop, buy this item). Every decision is made here, in Rust:
//!
//! - [`world`] reads the game's state, [`data`] the game's own data files (crops, fish, recipes, bundles, gift tastes),
//! - [`plan`] turns what Perfection still needs into goals and each morning into a day of tasks,
//! - [`tasks`] carries out one task at a time (farm chores, fishing, mining, gifts, shops, crafting, donations),
//! - [`nav`] finds paths inside a location and routes between locations,
//! - [`learn`] tunes the planner's judgement calls from how much Perfection each season gained,
//! - [`supervisor`] keeps the game and the bot alive (launch, freeze and crash detection, mod rebuilds), with the rest
//!   of what touches the machine in [`host`]: the Mods folder kept clean and current, the machine kept awake.

#![allow(clippy::too_many_arguments, clippy::type_complexity)]

pub mod base;
pub mod logging;

pub mod bot;
pub mod cli;
pub mod client;
pub mod data;
pub mod host;
pub mod learn;
pub mod nav;
pub mod plan;
pub mod stalls;
pub mod tasks;
pub mod world;

pub use client::{Action, Game, GameUnavailable};
pub use host::{awake, mods, service, steam, supervisor};
