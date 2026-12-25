//! The little island that a structure is tried out on.

use glam::Vec3;
use sim::{
    Biome, CELL_SIZE, Cell, DEFAULT_WATER_LEVEL, Elevation, IslandShape, IslandSize, IslandSpec, Terrain, centred_cell,
    place_island,
};

/// How many cells the world is across: the island, and some sea round it.
const CELLS: i32 = 4;
const MIDDLE: i32 = CELLS * CELL_SIZE / 2;
/// From level ground to how the island was
const SLOPE: f32 = 40.0;
/// The space cleared grows in steps, as making the ground anew takes a moment
const STEP: i32 = 24;
const MOST: i32 = 192;

pub struct SmallWorld {
    pub biome: Biome,
    /// The island as it grew
    natural: Terrain,
    /// With a level place in the middle of it
    pub terrain: Terrain,
    /// How far that reaches
    clear: i32,
}

impl SmallWorld {
    pub fn new(biome: Biome) -> SmallWorld {
        let spec = IslandSpec {
            shape: IslandShape::Square,
            size: IslandSize::X1,
            elevation: Elevation::Flat,
            biome,
            ..IslandSpec::first(3)
        };
        let mut natural = Terrain::ocean(CELLS, CELLS);
        if let Some(cell) = centred_cell(&natural, &spec) {
            place_island(&mut natural, cell, &spec, DEFAULT_WATER_LEVEL);
        }
        let mut world = SmallWorld { biome, terrain: natural.clone(), natural, clear: 0 };
        world.make_room(1.0);
        world
    }

    /// Levels the ground this far round the middle, and takes the plants away.
    /// Says whether anything changed.
    pub fn make_room(&mut self, reach: f32) -> bool {
        let clear = (((reach.max(1.0).min(MOST as f32) as i32 + 4) / STEP + 1) * STEP).min(MOST);
        if clear == self.clear {
            return false;
        }
        self.clear = clear;
        let level = self.level();
        let cells = self.natural.land().filter_map(|(c, cell)| {
            let from_middle = |i: i32| {
                let (x, y) = (c.x * CELL_SIZE + i % CELL_SIZE - MIDDLE, c.y * CELL_SIZE + i / CELL_SIZE - MIDDLE);
                ((x * x + y * y) as f32).sqrt()
            };
            let height = |(i, h): (usize, &u16)| {
                let t = ((from_middle(i as i32) - clear as f32) / SLOPE).clamp(0.0, 1.0);
                let t = t * t * (3.0 - 2.0 * t);
                (level + (*h as f32 - level) * t).round() as u16
            };
            let heights = cell.heights().iter().enumerate().map(height).collect();
            let far = |p: &&sim::Plant| from_middle(p.x as i32 + p.y as i32 * CELL_SIZE) > clear as f32;
            let plants = cell.plants().iter().filter(far).copied().collect();
            // Where the sea's edge was levelled there is sand and rock left
            let materials = cell.materials().to_vec();
            Some((c, Cell::new(cell.biome, cell.elevation, heights, materials, plants)?))
        });
        self.terrain = Terrain::from_cells(CELLS, CELLS, cells);
        true
    }

    fn level(&self) -> f32 {
        self.natural.height(MIDDLE, MIDDLE).max(DEFAULT_WATER_LEVEL + 3) as f32
    }

    /// The middle of the level ground.
    pub fn middle(&self) -> Vec3 {
        Vec3::new(MIDDLE as f32, MIDDLE as f32, self.level())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn there_is_level_ground_to_build_on_in_every_climate() {
        for biome in Biome::ALL {
            let mut w = SmallWorld::new(biome);
            assert!(!w.make_room(2.0));
            assert!(w.make_room(90.0));
            let level = w.middle().z as u16;
            assert!(level > DEFAULT_WATER_LEVEL);
            for (x, y) in [(0, 0), (90, 0), (0, -90), (-63, 63)] {
                assert_eq!(w.terrain.height(MIDDLE + x, MIDDLE + y), level, "{biome:?}");
            }
            assert_eq!(w.terrain.land().count(), 4);
        }
    }

    #[test]
    fn however_much_room_is_asked_for() {
        let mut w = SmallWorld::new(Biome::Grassland);
        assert!(w.make_room(1e12) && !w.make_room(f32::INFINITY));
        assert!(w.make_room(f32::NAN));
    }
}
