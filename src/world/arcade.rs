//! The arcade cabinet's game (Journey of the Prairie King) as the bridge reports it: the game being played, and the
//! cabinet's saved game.

use serde::{Deserialize, Serialize};

use crate::base::lenient;

/// The arcade game being played.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Minigame {
    /// the world (1 to 3)
    #[serde(deserialize_with = "lenient::int")]
    pub world: i64,
    /// the wave within it
    #[serde(deserialize_with = "lenient::int")]
    pub wave: i64,
    /// lives left
    #[serde(deserialize_with = "lenient::int")]
    pub lives: i64,
    /// coins held
    #[serde(deserialize_with = "lenient::int")]
    pub coins: i64,
    /// deaths so far
    #[serde(deserialize_with = "lenient::int")]
    pub deaths: i64,
    /// a life has been lost in this game
    #[serde(deserialize_with = "lenient::flag")]
    pub died: bool,
    /// monsters on the field
    #[serde(deserialize_with = "lenient::int")]
    pub monsters: i64,
    /// what the cowboy is doing, as the bridge's autopilot tells it
    #[serde(deserialize_with = "lenient::string")]
    pub doing: String,
    /// the cowboy's column
    #[serde(deserialize_with = "lenient::int")]
    pub x: i64,
    /// the cowboy's row
    #[serde(deserialize_with = "lenient::int")]
    pub y: i64,
    /// the game's phase (between waves, a shop, a boss ...)
    #[serde(deserialize_with = "lenient::string")]
    pub phase: String,
    /// the monsters on the field, by kind
    #[serde(deserialize_with = "lenient::strings")]
    pub foes: Vec<String>,
    /// the field drawn as text, a row a line
    #[serde(deserialize_with = "lenient::strings")]
    pub map: Vec<String>,
    /// how the last life was lost
    #[serde(deserialize_with = "lenient::text")]
    pub last_death: String,
    /// the game is over
    #[serde(deserialize_with = "lenient::flag")]
    pub game_over: bool,
    /// the game was won (its last boss beaten)
    #[serde(deserialize_with = "lenient::flag")]
    pub the_end: bool,
    /// the bridge's own reading of the simulation (for the log)
    #[serde(deserialize_with = "lenient::string")]
    pub sim: String,
    /// the game's frame counter (it moves while the game runs)
    #[serde(deserialize_with = "lenient::int")]
    pub frame: i64,
    /// the bridge's autopilot is playing it
    #[serde(deserialize_with = "lenient::flag")]
    pub on: bool,
}

/// The arcade cabinet's saved game.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct ArcadeSave {
    /// a life was lost in it
    #[serde(deserialize_with = "lenient::flag")]
    pub died: bool,
    /// the world it was saved in
    #[serde(deserialize_with = "lenient::int")]
    pub world: i64,
    /// the wave it was saved at
    #[serde(deserialize_with = "lenient::int")]
    pub wave: i64,
    /// the lives left in it
    #[serde(deserialize_with = "lenient::int")]
    pub lives: i64,
}
