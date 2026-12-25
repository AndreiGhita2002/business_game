use render::Look;
use serde::{Deserialize, Serialize};

pub const FILE: &str = "settings.ron";

/// What a player has set for themselves. No part of the game: two people in
/// one world can have different ones.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Prefs {
    pub look: Look,
    pub hour: f32,
    /// Real minutes a day takes, or 0 for the sun to stand still
    pub day_minutes: f32,
    /// How big the interface is
    pub scale: f32,
}

impl Default for Prefs {
    fn default() -> Prefs {
        Prefs { look: Look::default(), hour: 9.5, day_minutes: 0.0, scale: 1.0 }
    }
}
