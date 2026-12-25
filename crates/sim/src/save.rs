use std::fmt;

use serde::Deserialize;

use crate::{Fnv, Simulation, StampedCommand, World};

/// Goes up whenever anything in [`World`] or a command changes shape. There is
/// no converting: a save from another version is refused.
pub const SAVE_VERSION: u32 = 5;
const MAGIC: &[u8; 4] = b"BGRS";
const HEADER: usize = 16;

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum SaveError {
    NotASave,
    Version(u32),
    Damaged,
}

impl fmt::Display for SaveError {
    fn fmt(&self, f: &mut fmt::Formatter) -> fmt::Result {
        match self {
            SaveError::NotASave => write!(f, "This is not a saved game."),
            SaveError::Version(v) => {
                write!(f, "This game was saved by another version ({v}, and this one reads {SAVE_VERSION}).")
            }
            SaveError::Damaged => write!(f, "This saved game is damaged."),
        }
    }
}
impl std::error::Error for SaveError {}

/// The whole game as bytes: the magic, the version, a hash of the rest, and
/// then the world and the commands still waiting to run. Also what someone
/// joining a game is sent.
pub fn save(sim: &Simulation, waiting: &[StampedCommand]) -> Vec<u8> {
    let body = postcard::to_allocvec(&(&sim.world, waiting)).expect("the world can always be written");
    let mut out = Vec::with_capacity(HEADER + body.len());
    out.extend_from_slice(MAGIC);
    out.extend_from_slice(&SAVE_VERSION.to_le_bytes());
    out.extend_from_slice(&Fnv::of(&body).to_le_bytes());
    out.extend_from_slice(&body);
    out
}

pub fn load(bytes: &[u8]) -> Result<(Simulation, Vec<StampedCommand>), SaveError> {
    let (header, body) = bytes.split_at_checked(HEADER).ok_or(SaveError::NotASave)?;
    if &header[..4] != MAGIC {
        return Err(SaveError::NotASave);
    }
    let version = u32::from_le_bytes(header[4..8].try_into().unwrap());
    if version != SAVE_VERSION {
        return Err(SaveError::Version(version));
    }
    if Fnv::of(body).to_le_bytes() != header[8..16] {
        return Err(SaveError::Damaged);
    }
    let mut reader = postcard::Deserializer::from_bytes(body);
    let (world, waiting) = <(World, Vec<StampedCommand>)>::deserialize(&mut reader).map_err(|_| SaveError::Damaged)?;
    let nothing_left = reader.finalize().is_ok_and(|rest| rest.is_empty());
    if !nothing_left || !sound(&world) {
        return Err(SaveError::Damaged);
    }
    Ok((Simulation::from_world(world), waiting))
}

/// The things that reading alone does not check, and that would panic or go
/// wrong much later.
fn sound(world: &World) -> bool {
    let speeds = world.vehicles.iter().all(|(_, v)| {
        let far = crate::routes::MAX_COORDINATE * 4096;
        v.speed.abs() <= crate::vehicles::MAX_SPEED && v.distance >= crate::Fixed::ZERO && v.distance <= far
    });
    let players = world.players.values().all(|p| world.companies.get(p.company).is_some());
    // Each of them has to fit beside the land and the ones before it
    let mut placed = world.clone();
    placed.growing.clear();
    let growing = world.growing.iter().all(|g| {
        placed.water_level = g.water;
        let fits = placed.room_for(g.cell, &g.spec).is_some();
        placed.growing.push(g.clone());
        fits && (world.tick..=world.tick + g.spec.size.ticks_to_grow()).contains(&g.ready)
    });
    let cities = world.cities.iter().all(|(_, c)| crate::cities::sound(c, &world.terrain));
    speeds && cities && players && growing && world.tick < u64::MAX / 2 && world.water_level <= crate::MAX_HEIGHT
}
