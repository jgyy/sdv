//! What touches the machine around the game: launching and restarting it ([`supervisor`]), its Mods folder
//! ([`mods`]), Steam ([`steam`], and the account's achievements: [`achievements`]), keeping the machine awake while the bot plays ([`awake`]), the background service ([`service`]: systemd on Linux,
//! launchd on macOS), and what differs between those two systems ([`os`]).

pub mod achievements;
pub mod awake;
pub mod mods;
pub mod os;
pub mod service;
pub mod steam;
pub mod supervisor;
