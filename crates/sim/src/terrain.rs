use std::collections::BTreeMap;

use serde::{Deserialize, Deserializer, Serialize};

use crate::{Biome, Elevation, Fixed, Fnv, MAX_PLANTS_PER_CELL, Plant};

/// How many voxels a cell of the world is across.
pub const CELL_SIZE: i32 = 256;
pub const CELL_COLUMNS: usize = (CELL_SIZE * CELL_SIZE) as usize;
/// How many voxels a tile of the build grid is across.
pub const TILE_SIZE: i32 = 8;
/// The tallest a column can be.
pub const MAX_HEIGHT: u16 = 400;
/// How tall an ocean cell's columns are.
pub const SEA_FLOOR: u16 = 4;
/// Voxels below this height are under water.
pub const DEFAULT_WATER_LEVEL: u16 = 24;
/// As large as it goes: sea with nothing in it takes no time, and hardly any
/// memory outside the GPU. The limit is how wide a WebGPU texture may be.
pub const DEFAULT_WORLD_CELLS: i32 = 32;
pub const MAX_WORLD_CELLS: i32 = 32;

/// What the top of a column is made of. Saved by number: only ever append.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[repr(u8)]
pub enum Material {
    Rock,
    Dirt,
    Grass,
    DryGrass,
    Moss,
    Sand,
    RedSand,
    Sandstone,
    Gravel,
    Snow,
    Ice,
    SeaBed,
    Road,
}

impl Material {
    pub const ALL: [Material; 13] = [
        Material::Rock,
        Material::Dirt,
        Material::Grass,
        Material::DryGrass,
        Material::Moss,
        Material::Sand,
        Material::RedSand,
        Material::Sandstone,
        Material::Gravel,
        Material::Snow,
        Material::Ice,
        Material::SeaBed,
        Material::Road,
    ];

    /// What is `depth` voxels under a column topped with this, as seen where
    /// the ground drops away.
    pub fn below(self, depth: i32) -> Material {
        use Material::*;
        match (self, depth) {
            (m, ..=0) => m,
            (Grass | DryGrass | Moss | Road, 1..=5) => Dirt,
            (Snow, 1..=2) => Snow,
            (Sand, 1..=4) => Sand,
            (Sand | RedSand | Sandstone, _) => Sandstone,
            (Dirt | Gravel, 1..=4) => self,
            (Ice, _) => Ice,
            _ => Rock,
        }
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
pub struct CellPos {
    pub x: i32,
    pub y: i32,
}

/// One cell of land. Ocean cells are not stored at all.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct Cell {
    pub biome: Biome,
    /// What the island was made as. A flat one counts as level, whatever its
    /// columns are: its bumps are only there to be looked at
    pub elevation: Elevation,
    heights: Vec<u16>,
    materials: Vec<Material>,
    /// In the order they were scattered
    plants: Vec<Plant>,
    /// Of everything above. Kept so that a checksum does not go over every
    /// island's columns again each time.
    #[serde(skip)]
    hash: u64,
}

impl Cell {
    /// `None` when the parts do not make a cell.
    pub fn new(
        biome: Biome,
        elevation: Elevation,
        heights: Vec<u16>,
        materials: Vec<Material>,
        plants: Vec<Plant>,
    ) -> Option<Cell> {
        let sound = heights.len() == CELL_COLUMNS
            && materials.len() == CELL_COLUMNS
            && plants.len() <= MAX_PLANTS_PER_CELL
            && heights.iter().all(|h| (1..=MAX_HEIGHT).contains(h));
        sound.then(|| {
            let mut cell = Cell { biome, elevation, heights, materials, plants, hash: 0 };
            cell.hash = cell.rehash();
            cell
        })
    }

    /// Row by row, `x + y * CELL_SIZE`.
    pub fn heights(&self) -> &[u16] {
        &self.heights
    }

    pub fn materials(&self) -> &[Material] {
        &self.materials
    }

    pub fn plants(&self) -> &[Plant] {
        &self.plants
    }

    pub fn hash(&self) -> u64 {
        self.hash
    }

    /// The hash worked out from scratch, which must always equal [`Self::hash`].
    pub fn rehash(&self) -> u64 {
        let mut h = Fnv::default();
        h.word((self.elevation as u64) << 8 | self.biome as u64);
        for four in self.heights.as_chunks::<4>().0 {
            h.word(four.iter().fold(0, |w, v| w << 16 | *v as u64));
        }
        for eight in self.materials.as_chunks::<8>().0 {
            h.word(eight.iter().fold(0, |w, m| w << 8 | *m as u64));
        }
        h.word(self.plants.len() as u64);
        for p in &self.plants {
            h.word(u32::from_le_bytes([p.x, p.y, p.species as u8, p.variant]) as u64);
        }
        h.finish()
    }
}

impl<'de> Deserialize<'de> for Cell {
    fn deserialize<D: Deserializer<'de>>(d: D) -> Result<Cell, D::Error> {
        #[derive(Deserialize)]
        struct Raw {
            biome: Biome,
            elevation: Elevation,
            heights: Vec<u16>,
            materials: Vec<Material>,
            plants: Vec<Plant>,
        }
        let raw = Raw::deserialize(d)?;
        Cell::new(raw.biome, raw.elevation, raw.heights, raw.materials, raw.plants)
            .ok_or_else(|| serde::de::Error::custom("a terrain cell is damaged"))
    }
}

/// The ground: a grid of cells, ocean unless there is an island on them.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct Terrain {
    cells_x: i32,
    cells_y: i32,
    land: BTreeMap<CellPos, Cell>,
}

impl Terrain {
    /// All ocean. Sizes are brought into `1..=MAX_WORLD_CELLS`.
    pub fn ocean(cells_x: i32, cells_y: i32) -> Terrain {
        Terrain {
            cells_x: cells_x.clamp(1, MAX_WORLD_CELLS),
            cells_y: cells_y.clamp(1, MAX_WORLD_CELLS),
            land: BTreeMap::new(),
        }
    }

    /// Out of cells made elsewhere, for worlds that no game is played in. What
    /// lies outside is left out.
    pub fn from_cells(cells_x: i32, cells_y: i32, land: impl IntoIterator<Item = (CellPos, Cell)>) -> Terrain {
        let mut terrain = Terrain::ocean(cells_x, cells_y);
        let inside = land.into_iter().filter(|(c, _)| terrain.contains_cell(*c)).collect();
        terrain.land = inside;
        terrain
    }

    pub fn cells(&self) -> (i32, i32) {
        (self.cells_x, self.cells_y)
    }

    /// The size of the world in voxels.
    pub fn size(&self) -> (i32, i32) {
        (self.cells_x * CELL_SIZE, self.cells_y * CELL_SIZE)
    }

    pub fn contains_cell(&self, c: CellPos) -> bool {
        (0..self.cells_x).contains(&c.x) && (0..self.cells_y).contains(&c.y)
    }

    pub fn is_ocean(&self, c: CellPos) -> bool {
        self.contains_cell(c) && !self.land.contains_key(&c)
    }

    /// The land cells, in a fixed order.
    pub fn land(&self) -> impl Iterator<Item = (CellPos, &Cell)> {
        self.land.iter().map(|(p, c)| (*p, c))
    }

    pub fn cell(&self, c: CellPos) -> Option<&Cell> {
        self.land.get(&c)
    }

    pub(crate) fn put_cell(&mut self, pos: CellPos, cell: Cell) {
        debug_assert!(self.contains_cell(pos));
        self.land.insert(pos, cell);
    }

    /// Changes a cell of land in place. `change` says whether it did, and so
    /// does this. It may not add columns or go past what [`Cell::new`] allows.
    pub(crate) fn alter_cell(
        &mut self,
        pos: CellPos,
        change: impl FnOnce(&mut [u16], &mut [Material], &mut Vec<Plant>) -> bool,
    ) -> bool {
        let Some(cell) = self.land.get_mut(&pos) else { return false };
        let changed = change(&mut cell.heights, &mut cell.materials, &mut cell.plants);
        if changed {
            cell.hash = cell.rehash();
        }
        changed
    }

    fn column(x: i32, y: i32) -> (CellPos, usize) {
        let pos = CellPos { x: x.div_euclid(CELL_SIZE), y: y.div_euclid(CELL_SIZE) };
        (pos, (x.rem_euclid(CELL_SIZE) + y.rem_euclid(CELL_SIZE) * CELL_SIZE) as usize)
    }

    /// How tall the column at (x, y) is. The ocean goes on past the world's edge.
    pub fn height(&self, x: i32, y: i32) -> u16 {
        let (pos, i) = Self::column(x, y);
        self.land.get(&pos).map_or(SEA_FLOOR, |c| c.heights[i])
    }

    pub fn material(&self, x: i32, y: i32) -> Material {
        let (pos, i) = Self::column(x, y);
        self.land.get(&pos).map_or(Material::SeaBed, |c| c.materials[i])
    }

    /// The height of the ground under a point.
    pub fn ground(&self, x: Fixed, y: Fixed) -> Fixed {
        Fixed::int(self.height(x.floor() as i32, y.floor() as i32) as i64)
    }

    pub(crate) fn hash(&self) -> u64 {
        let mut h = Fnv::default();
        h.word((self.cells_x as u64) << 32 | self.cells_y as u64);
        for (p, c) in &self.land {
            h.word((p.x as u64) << 32 | p.y as u64);
            h.word(c.hash);
        }
        h.finish()
    }
}

impl<'de> Deserialize<'de> for Terrain {
    fn deserialize<D: Deserializer<'de>>(d: D) -> Result<Terrain, D::Error> {
        #[derive(Deserialize)]
        struct Raw {
            cells_x: i32,
            cells_y: i32,
            land: BTreeMap<CellPos, Cell>,
        }
        let raw = Raw::deserialize(d)?;
        let mut terrain = Terrain::ocean(raw.cells_x, raw.cells_y);
        let same_size = terrain.cells() == (raw.cells_x, raw.cells_y);
        if !same_size || !raw.land.keys().all(|c| terrain.contains_cell(*c)) {
            return Err(serde::de::Error::custom("the terrain is damaged"));
        }
        terrain.land = raw.land;
        Ok(terrain)
    }
}
