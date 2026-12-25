use serde::{Deserialize, Serialize};

use crate::Handle;

/// Who sent a command. The session gives these out; 0 is whoever started the
/// game.
pub type PlayerId = u32;

/// Someone playing. What they have on screen is not here, only what the game
/// itself has to know.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Player {
    pub name: String,
    pub company: Handle<Company>,
    /// May change what affects everyone, such as the water level
    pub host: bool,
}

/// Owns things. More than one player can run one.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Company {
    pub name: String,
}
