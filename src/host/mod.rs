//! What touches the machine around the game: launching and restarting it ([`supervisor`]), its Mods folder
//! ([`mods`]), Steam ([`steam`]), keeping the machine awake while the bot plays ([`awake`]) and the systemd user service ([`service`]).

pub mod awake;
pub mod mods;
pub mod service;
pub mod steam;
pub mod supervisor;
