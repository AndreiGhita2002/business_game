//! The game's single source of truth.
//!
//! The same seed and the same commands give the same state, tick for tick, on
//! every machine, native or web. That holds because of a few rules, which
//! `tests/rules.rs` and `clippy.toml` check where they can:
//!
//! - no floating point: anything fractional is a [`Fixed`]
//! - no `usize` in state or commands, as it is 32 bits wide on the web
//! - no hash maps, clocks, threads or outside randomness
//! - only a [`Command`], inside [`Simulation::step`], changes the world

#![forbid(unsafe_code)]
#![deny(clippy::float_arithmetic, clippy::disallowed_types)]

mod cities;
mod command;
mod fixed;
mod growing;
mod hash;
mod island;
mod noise;
mod plants;
mod player;
mod pool;
mod rng;
mod routes;
mod save;
mod simulation;
mod terrain;
mod vehicles;
mod wind;

pub(crate) use island::put_island;

pub use cities::{
    Building, BuildingKind, BuildingShape, Cities, City, CityId, CityPlan, CitySize, CitySpec, LOT_TILES, TilePos,
    city_corner,
};
pub use command::{Command, Event, MAX_COMMAND_BYTES, Reject, StampedCommand};
pub use fixed::{Fixed, mul_div, wrap};
pub use growing::GrowingIsland;
pub use hash::Fnv;
pub use island::{
    Biome, Elevation, Footprint, IslandShape, IslandSize, IslandSpec, centred_cell, island_cells, island_footprint,
    place_island,
};
pub use noise::PerlinNoise;
pub use plants::{MAX_PLANTS_PER_CELL, Plant, PlantSpecies};
pub use player::{Company, Player, PlayerId};
pub use pool::{Handle, Pool};
pub use rng::Rng;
pub use routes::{Point, Route, RouteId, RoutePose, Routes};
pub use save::{SAVE_VERSION, SaveError, load, save};
pub use simulation::{Checksums, Simulation, World, WorldSettings};
pub use terrain::{
    CELL_COLUMNS, CELL_SIZE, Cell, CellPos, DEFAULT_WATER_LEVEL, DEFAULT_WORLD_CELLS, MAX_HEIGHT, MAX_WORLD_CELLS,
    Material, SEA_FLOOR, TILE_SIZE, Terrain,
};
pub use vehicles::{MAX_MODEL_NAME, Vehicle, VehicleId, Vehicles};
pub use wind::{Wind, WindField, wind_at};

/// Ticks in a second of game time at normal speed.
pub const TICKS_PER_SECOND: u32 = 20;
