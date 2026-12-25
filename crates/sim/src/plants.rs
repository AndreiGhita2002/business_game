use serde::{Deserialize, Serialize};

/// Saved by number: only ever append.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[repr(u8)]
pub enum PlantSpecies {
    Oak,
    Birch,
    Pine,
    SnowyPine,
    Palm,
    Cactus,
    Shrub,
    DryShrub,
    Boulder,
}

impl PlantSpecies {
    pub const ALL: [PlantSpecies; 9] = [
        PlantSpecies::Oak,
        PlantSpecies::Birch,
        PlantSpecies::Pine,
        PlantSpecies::SnowyPine,
        PlantSpecies::Palm,
        PlantSpecies::Cactus,
        PlantSpecies::Shrub,
        PlantSpecies::DryShrub,
        PlantSpecies::Boulder,
    ];
}

/// Something growing, or lying, on one column of a cell. How it looks is the
/// renderer's business.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Plant {
    /// Within the cell
    pub x: u8,
    pub y: u8,
    pub species: PlantSpecies,
    /// Picks between a species' models and turns
    pub variant: u8,
}

pub const MAX_PLANTS_PER_CELL: usize = 4096;
