use glam::{Quat, Vec3};
use sim::{Building, BuildingKind, LOT_TILES, TILE_SIZE, Terrain};

use crate::{ModelId, ModelStore, Placed};

fn model(kind: BuildingKind) -> &'static str {
    match kind {
        BuildingKind::ResidentialLow => "residential.low",
        BuildingKind::ResidentialHigh => "residential.high",
        BuildingKind::Commercial => "commercial",
    }
}

/// A building and the spot it stands on. The simulation leaves out how high
/// that is, and finding it takes a while, so it is worth keeping.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Standing {
    kind: BuildingKind,
    at: Vec3,
}

impl Standing {
    /// On the lowest column of its lot, so that no corner hangs in the air.
    pub fn new(terrain: &Terrain, b: &Building) -> Standing {
        const LOT: i32 = LOT_TILES * TILE_SIZE;
        let (x0, y0) = (b.at.x * TILE_SIZE, b.at.y * TILE_SIZE);
        let columns = (0..LOT).flat_map(|y| (0..LOT).map(move |x| (x0 + x, y0 + y)));
        let ground = columns.map(|(x, y)| terrain.height(x, y)).min().unwrap_or(0);
        let middle = LOT as f32 / 2.0;
        Standing { kind: b.kind, at: Vec3::new(x0 as f32 + middle, y0 as f32 + middle, ground as f32) }
    }
}

/// Buildings as models to draw.
pub fn buildings(all: &[Standing], models: &ModelStore) -> impl Iterator<Item = (ModelId, Placed)> {
    all.iter().flat_map(|b| models.place_figure(model(b.kind), b.at, Quat::IDENTITY, 0.0))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_kind_of_building_has_a_model_that_fits_its_lot() {
        let models = ModelStore::new(&content::Materials::built_in());
        for kind in BuildingKind::ALL {
            assert!(models.names().any(|n| n == model(kind)), "{kind:?}");
            let size = models.figure(model(kind)).parts()[0].model.size();
            assert!(size[..2].iter().all(|v| *v <= LOT_TILES * TILE_SIZE), "{kind:?}");
        }
    }
}
