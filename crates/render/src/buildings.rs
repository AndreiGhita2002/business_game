use glam::Vec3;
use sim::{Building, BuildingKind, BuildingShape, TILE_SIZE, Terrain};

use crate::far::quarter_turn;
use crate::{ModelId, ModelStore, Placed};

/// Models are made as if unturned, with the front towards -y.
fn model(kind: BuildingKind, shape: BuildingShape) -> String {
    let kind = match kind {
        BuildingKind::ResidentialLow => "residential.low",
        BuildingKind::ResidentialHigh => "residential.high",
        BuildingKind::Commercial => "commercial",
    };
    let shape = match shape {
        BuildingShape::Single => "1x1",
        BuildingShape::Row => "2x1",
        BuildingShape::Square => "2x2",
        BuildingShape::Corner => "corner",
    };
    format!("{kind}.{shape}")
}

/// A building and the spot it stands on. The simulation leaves out how high
/// that is, and finding it takes a while, so it is worth keeping.
#[derive(Clone, Debug, PartialEq)]
pub struct Standing {
    model: String,
    turn: u8,
    /// Under the middle of all it reaches over
    at: Vec3,
}

impl Standing {
    /// On the lowest column it covers, so that no corner hangs in the air.
    pub fn new(terrain: &Terrain, b: &Building) -> Standing {
        let columns = b.tiles().flat_map(|t| {
            (0..TILE_SIZE * TILE_SIZE).map(move |i| (t.x * TILE_SIZE + i % TILE_SIZE, t.y * TILE_SIZE + i / TILE_SIZE))
        });
        let ground = columns.map(|(x, y)| terrain.height(x, y)).min().unwrap_or(0);
        let middle = |at: i32, across: i32| (at as f32 + across as f32 / 2.0) * TILE_SIZE as f32;
        let (w, h) = b.size();
        let at = Vec3::new(middle(b.at.x, w), middle(b.at.y, h), ground as f32);
        Standing { model: model(b.kind, b.shape), turn: b.turn, at }
    }
}

/// Buildings as models to draw.
pub fn buildings(all: &[Standing], models: &ModelStore) -> impl Iterator<Item = (ModelId, Placed)> {
    all.iter().flat_map(|b| models.place_figure(&b.model, b.at, quarter_turn(b.turn), 0.0))
}

#[cfg(test)]
mod tests {
    use super::*;
    use sim::TilePos;

    #[test]
    fn every_building_has_a_model_that_stays_on_its_own_tiles() {
        let models = ModelStore::new(&content::Materials::built_in());
        for kind in BuildingKind::ALL {
            for shape in BuildingShape::ALL {
                let name = model(kind, shape);
                assert!(models.names().any(|n| n == name), "{name}");
                let part = &models.figure(&name).parts()[0];
                for turn in 0..4 {
                    let b = Building { kind, at: TilePos { x: 4, y: 7 }, shape, turn };
                    let stands = Standing::new(&Terrain::ocean(1, 1), &b);
                    let tiles: Vec<TilePos> = b.tiles().collect();
                    for p in part.model.positions().filter(|p| !part.model.get(*p).is_air()) {
                        let middle = Vec3::from(p.map(|v| v as f32 + 0.5)) - part.pivot;
                        let at = stands.at + quarter_turn(turn) * middle;
                        let tile = TilePos::of(at.x.floor() as i32, at.y.floor() as i32);
                        assert!(tiles.contains(&tile), "{name} turned {turn}");
                    }
                }
            }
        }
    }
}
