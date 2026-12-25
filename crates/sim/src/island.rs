//! Growing an island out of the sea.
//!
//! An island follows from its [`IslandSpec`] alone, in its own coordinates, so
//! every machine grows the same one from the same few bytes, wherever it is
//! put. The steps:
//!
//! 1. How far every column is from the edge of the footprint.
//! 2. The coast: that distance pushed inwards and bent by noise at several
//!    scales, so that nothing of the cells' squares is left.
//! 3. The relief, by elevation, rising from the beach.
//! 4. Water: where rain would run to and how much of it, and valleys cut that
//!    deep. This is what makes hills look worn rather than noisy.
//! 5. Slumping: slopes too steep to stand slide until they are not.
//! 6. What the ground is made of, from height, slope, damp and biome.
//! 7. Plants, by the same things.
//!
//! The columns by the footprint's edge stay at the sea floor, so an island
//! fits any free cells.

use serde::{Deserialize, Serialize};

use crate::growing::{Grower, Pace};
use crate::{
    CELL_SIZE, Cell, CellPos, Fixed, MAX_HEIGHT, MAX_PLANTS_PER_CELL, Material, PerlinNoise, Plant, PlantSpecies, Rng,
    SEA_FLOOR, Terrain,
};

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[repr(u8)]
pub enum IslandShape {
    Square,
    Line,
    L,
    T,
    Zigzag,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[repr(u8)]
pub enum Elevation {
    Flat,
    Hilly,
    Mountainous,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[repr(u8)]
pub enum Biome {
    Grassland,
    Desert,
    Snowy,
}

/// How many times as long each side of an island is. The shape stays the same,
/// so twice as long is four times the cells.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[repr(u8)]
pub enum IslandSize {
    #[default]
    X1,
    X2,
    X3,
}

impl IslandSize {
    pub const ALL: [IslandSize; 3] = [IslandSize::X1, IslandSize::X2, IslandSize::X3];

    pub fn name(self) -> &'static str {
        ["x1", "x2", "x3"][self as usize]
    }

    pub fn times(self) -> i32 {
        self as i32 + 1
    }

    /// How long one takes to appear. Long enough for a browser to grow it in
    /// the time it has to spare: 1, 3 and 6 seconds.
    pub fn ticks_to_grow(self) -> u64 {
        [20, 60, 120][self as usize]
    }
}

impl IslandShape {
    pub const ALL: [IslandShape; 5] =
        [IslandShape::Square, IslandShape::Line, IslandShape::L, IslandShape::T, IslandShape::Zigzag];

    pub fn name(self) -> &'static str {
        ["Square", "Line", "L", "T", "Zigzag"][self as usize]
    }
}
impl Elevation {
    pub const ALL: [Elevation; 3] = [Elevation::Flat, Elevation::Hilly, Elevation::Mountainous];

    pub fn name(self) -> &'static str {
        ["Flat", "Hilly", "Mountainous"][self as usize]
    }
}
impl Biome {
    pub const ALL: [Biome; 3] = [Biome::Grassland, Biome::Desert, Biome::Snowy];

    pub fn name(self) -> &'static str {
        ["Grassland", "Desert", "Snowy"][self as usize]
    }
}

/// Everything an island is grown from.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct IslandSpec {
    pub shape: IslandShape,
    /// Quarter turns. Only the remainder by 4 counts.
    pub rotation: u8,
    pub elevation: Elevation,
    pub biome: Biome,
    pub seed: u32,
    pub size: IslandSize,
}

impl IslandSpec {
    /// Everything but the size, which is a choice about the world rather than
    /// about variety.
    pub fn random(seed: u64) -> IslandSpec {
        let mut rng = Rng::new(seed, 0x6973_6c65);
        IslandSpec {
            shape: IslandShape::ALL[rng.below(5) as usize],
            rotation: rng.below(4) as u8,
            elevation: Elevation::ALL[rng.below(3) as usize],
            biome: Biome::ALL[rng.below(3) as usize],
            seed: rng.next_u32(),
            size: IslandSize::X1,
        }
    }

    /// What a new world begins with: always the same kind of island, though no
    /// two are the same.
    pub fn first(seed: u64) -> IslandSpec {
        IslandSpec {
            shape: IslandShape::Square,
            rotation: 0,
            elevation: Elevation::Flat,
            biome: Biome::Grassland,
            size: IslandSize::X2,
            ..IslandSpec::random(seed)
        }
    }
}

/// The cells an island covers, the lowest of each axis being 0.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Footprint {
    pub cells: Vec<CellPos>,
    pub width: i32,
    pub height: i32,
}

pub fn island_footprint(spec: &IslandSpec) -> Footprint {
    let mut cells = match spec.shape {
        IslandShape::Square => [(0, 0), (1, 0), (0, 1), (1, 1)],
        IslandShape::Line => [(0, 0), (1, 0), (2, 0), (3, 0)],
        IslandShape::L => [(0, 0), (0, 1), (0, 2), (1, 2)],
        IslandShape::T => [(0, 0), (1, 0), (2, 0), (1, 1)],
        IslandShape::Zigzag => [(1, 0), (2, 0), (0, 1), (1, 1)],
    };
    for _ in 0..spec.rotation % 4 {
        cells = cells.map(|(x, y)| (-y, x));
    }
    let low = cells.iter().fold((i32::MAX, i32::MAX), |l, c| (l.0.min(c.0), l.1.min(c.1)));
    // Each of the four becomes a block of them
    let times = spec.size.times();
    let block = |(x, y): (i32, i32)| {
        let corner = ((x - low.0) * times, (y - low.1) * times);
        (0..times * times).map(move |i| CellPos { x: corner.0 + i % times, y: corner.1 + i / times })
    };
    let mut cells: Vec<CellPos> = cells.into_iter().flat_map(block).collect();
    cells.sort_by_key(|c| (c.y, c.x));
    Footprint {
        width: cells.iter().map(|c| c.x + 1).max().unwrap(),
        height: cells.iter().map(|c| c.y + 1).max().unwrap(),
        cells,
    }
}

/// Where to put `spec` for it to be in the middle of the world. `None` when it
/// is too big.
pub fn centred_cell(terrain: &Terrain, spec: &IslandSpec) -> Option<CellPos> {
    let f = island_footprint(spec);
    let (w, h) = terrain.cells();
    (f.width <= w && f.height <= h).then_some(CellPos { x: (w - f.width) / 2, y: (h - f.height) / 2 })
}

/// The cells an island would cover with the corner of its footprint at `at`.
/// `None` where it hangs off the world or over land, or where the water leaves
/// no room for it.
pub fn island_cells(terrain: &Terrain, at: CellPos, spec: &IslandSpec, water: u16) -> Option<Vec<CellPos>> {
    let footprint = island_footprint(spec);
    let (w, h) = terrain.cells();
    if !(0..w).contains(&at.x) || !(0..h).contains(&at.y) || !(SEA_FLOOR + 2..=MAX_HEIGHT / 2).contains(&water) {
        return None;
    }
    let cells: Vec<CellPos> = footprint.cells.iter().map(|c| CellPos { x: at.x + c.x, y: at.y + c.y }).collect();
    cells.iter().all(|c| terrain.is_ocean(*c)).then_some(cells)
}

/// Grows an island there at once, if [`island_cells`] says it fits, and says
/// which cells it covered.
pub fn place_island(terrain: &mut Terrain, at: CellPos, spec: &IslandSpec, water: u16) -> Option<Vec<CellPos>> {
    let cells = island_cells(terrain, at, spec, water)?;
    put_island(terrain, &cells, Grower::new(*spec, water).finish());
    Some(cells)
}

pub(crate) fn put_island(terrain: &mut Terrain, cells: &[CellPos], grown: Vec<Cell>) {
    cells.iter().zip(grown).for_each(|(at, cell)| terrain.put_cell(*at, cell));
}

/// The cells of the island, in the order of its footprint's.
pub(crate) async fn grow(spec: IslandSpec, water: u16) -> Vec<Cell> {
    let footprint = island_footprint(&spec);
    let mut pace = Pace::default();
    let grown = Growing::grow(&spec, &footprint, water as i32, &mut pace).await;
    let mut cells = Vec::with_capacity(footprint.cells.len());
    for c in &footprint.cells {
        cells.push(grown.cell(*c));
        pace.spend(CELL_SIZE * CELL_SIZE).await;
    }
    cells
}

/// How an elevation is shaped, in voxels.
struct Relief {
    /// How high the land behind the beach is before any hills
    lift: i32,
    hills: i32,
    mountains: i32,
    /// How far across the hills are
    span: i64,
    /// How deep the largest streams cut
    valleys: i32,
    /// The steepest slope that stands, in 1/256 voxel a voxel
    steepest: i32,
}

fn relief_of(elevation: Elevation) -> Relief {
    match elevation {
        Elevation::Flat => Relief { lift: 5, hills: 9, mountains: 0, span: 130, valleys: 5, steepest: 200 },
        Elevation::Hilly => Relief { lift: 9, hills: 58, mountains: 0, span: 150, valleys: 16, steepest: 330 },
        Elevation::Mountainous => Relief { lift: 12, hills: 50, mountains: 135, span: 210, valleys: 30, steepest: 560 },
    }
}

/// How far in from the footprint's edge the coast is on average, how far the
/// noise moves it either way, and how much of the edge stays sea floor
/// whatever the noise does. The first two are for the smallest size and grow
/// with it, or a large island would be a square with a frayed edge.
const COAST_MARGIN: i32 = 60;
const COAST_WOBBLE: i32 = 47;
const EDGE: i32 = 6;
const _: () = assert!(COAST_MARGIN - COAST_WOBBLE > EDGE);

/// Heights here are in 1/256 voxel
const UNIT: i32 = 256;

struct Growing {
    width: i32,
    height: i32,
    biome: Biome,
    elevation: Elevation,
    /// In whole voxels
    tops: Vec<i32>,
    materials: Vec<Material>,
    plants: Vec<(i32, i32, PlantSpecies, u8)>,
}

impl Growing {
    async fn grow(spec: &IslandSpec, footprint: &Footprint, water: i32, pace: &mut Pace) -> Growing {
        let (width, height) = (footprint.width * CELL_SIZE, footprint.height * CELL_SIZE);
        let grid = Grid { width, height };
        let distance = edge_distance(footprint, &grid, pace).await;
        // The same, with the corners rounded off
        let mut rounded = distance.clone();
        let times = spec.size.times();
        blur(&mut rounded, &grid, 34 * times, pace).await;
        blur(&mut rounded, &grid, 34 * times, pace).await;
        let relief = relief_of(spec.elevation);
        let noise = PerlinNoise::new(spec.seed);
        let floor = SEA_FLOOR as i32 * UNIT;

        // 2 and 3
        let mut land = vec![floor; grid.len()];
        for (x, y, i) in grid.columns() {
            if x == 0 {
                pace.spend(width).await;
            }
            let edge = distance[i];
            if edge <= EDGE * 5 {
                continue;
            }
            pace.spend(24).await;
            let (fx, fy) = (Fixed::int(x as i64) + Fixed::HALF, Fixed::int(y as i64) + Fixed::HALF);
            // One more octave when wider, for the coast to be as fine close up
            let (span, octaves) = (155 * times as i64, if times > 1 { 7 } else { 6 });
            let bend = noise.octaves(fx / span + Fixed::int(17), fy / span + Fixed::int(41), octaves) * 5 / 2;
            let bend = bend.clamp(-Fixed::ONE, Fixed::ONE) * (COAST_WOBBLE * times) as i64;
            let inland =
                Fixed::ratio(edge.min(rounded[i]) as i64, 5) - Fixed::int((COAST_MARGIN * times) as i64) + bend;

            let top = if inland <= Fixed::ZERO {
                // The shallows, falling away faster further out
                Fixed::int(water as i64) + inland / 4 - inland * inland / 160
            } else {
                // The beach is wide in some places and hardly there in others
                let beach = Fixed::int(6) + noise.at(fx / 90 + Fixed::int(70), fy / 90 + Fixed::int(3)) * 8;
                let rise = ((inland - beach + Fixed::int(6)) / 70).clamp(Fixed::ZERO, Fixed::ONE);
                let rise = rise * rise * (Fixed::int(3) - rise * 2);
                let (hx, hy) = (fx / relief.span, fy / relief.span);
                let hills = (noise.octaves(hx, hy, 5) + Fixed::HALF).clamp(Fixed::ZERO, Fixed::ratio(5, 4));
                let mut up = Fixed::int(relief.lift as i64) + hills * relief.hills as i64;
                if relief.mountains > 0 {
                    // The ranges themselves wander, so that no ridge is straight
                    let wander = noise.octaves(hx * 2 + Fixed::int(31), hy * 2 + Fixed::int(7), 3) / 4;
                    let ranges = noise.ridges(hx + wander, hy + wander, 5);
                    up += ranges * ranges * hills * (relief.mountains * 2) as i64;
                }
                Fixed::int(water as i64) + inland.min(beach.max(Fixed::ONE)) / 4 + rise * up
            };
            // Wherever the noise wants the coast, the ground climbs out of the
            // sea floor by the edge, so it never ends in a wall there
            let climb = Fixed::int(SEA_FLOOR as i64) + Fixed::ratio((edge - EDGE * 5) as i64, 6);
            let limit = climb.min(Fixed::int(MAX_HEIGHT as i64 - 1));
            land[i] = ((top.min(limit).0 >> (Fixed::FRAC_BITS - 8)) as i32).max(floor);
        }

        carve_valleys(&mut land, &grid, &relief, water * UNIT, pace).await;
        slump(&mut land, &grid, relief.steepest, floor, pace).await;

        let tops: Vec<i32> = land.iter().map(|h| (h / UNIT).clamp(SEA_FLOOR as i32, MAX_HEIGHT as i32)).collect();
        let mut grown = Growing {
            width,
            height,
            biome: spec.biome,
            elevation: spec.elevation,
            materials: vec![Material::SeaBed; grid.len()],
            tops,
            plants: vec![],
        };
        grown.cover(&land, &grid, &noise, water, pace).await;
        grown.plant(&land, &grid, &noise, water, spec.seed, pace).await;
        grown
    }

    /// Step 6: what each column is topped with.
    async fn cover(&mut self, land: &[i32], grid: &Grid, noise: &PerlinNoise, water: i32, pace: &mut Pace) {
        for (x, y, i) in grid.columns() {
            let over = self.tops[i] - water;
            if x == 0 {
                pace.spend(self.width).await;
            }
            if self.tops[i] <= SEA_FLOOR as i32 {
                continue;
            }
            pace.spend(12).await;
            let slope = grid.slope(land, x, y);
            // Borders between two kinds of ground wander instead of following
            // a height exactly
            let (fx, fy) = (Fixed::int(x as i64), Fixed::int(y as i64));
            let rough = (noise.octaves(fx / 24 + Fixed::int(90), fy / 24, 3) * 16).floor() as i32;
            let damp = damp(noise, fx, fy);
            let slope_rough = slope + rough * 6;
            self.materials[i] = match self.biome {
                Biome::Grassland => {
                    if over <= 2 + rough / 6 {
                        if slope_rough > 260 { Material::Gravel } else { Material::Sand }
                    } else if slope_rough > 380 {
                        Material::Rock
                    } else if over + rough > 118 && slope_rough < 300 {
                        Material::Snow
                    } else if slope_rough > 290 || over + rough > 100 {
                        if over > 70 { Material::Rock } else { Material::Dirt }
                    } else if damp > 40 {
                        Material::Moss
                    } else if damp < -36 || over + rough > 80 {
                        Material::DryGrass
                    } else {
                        Material::Grass
                    }
                }
                Biome::Desert => {
                    if slope_rough > 330 {
                        Material::Sandstone
                    } else if over > 6 && (damp < -30 || over + rough > 60) {
                        Material::RedSand
                    } else if over > 6 && damp > 62 {
                        Material::DryGrass
                    } else {
                        Material::Sand
                    }
                }
                Biome::Snowy => {
                    if over <= 1 + rough / 6 {
                        if damp > 20 && over >= 0 { Material::Ice } else { Material::Gravel }
                    } else if slope_rough > 350 {
                        Material::Rock
                    } else if damp < -56 && over < 40 {
                        Material::DryGrass
                    } else {
                        Material::Snow
                    }
                }
            };
        }
    }

    /// Step 7: one try in every few voxels, more likely to take where it suits.
    async fn plant(&mut self, land: &[i32], grid: &Grid, noise: &PerlinNoise, water: i32, seed: u32, pace: &mut Pace) {
        const SPACING: i32 = 9;
        let mut rng = Rng::new(seed as u64, 0x7472_6565);
        for gy in 0..self.height / SPACING {
            pace.spend(self.width * 2).await;
            for gx in 0..self.width / SPACING {
                // Drawn whether or not they are used, so one place never
                // changes what grows in the next
                let (jx, jy) = (rng.below(SPACING as u32) as i32, rng.below(SPACING as u32) as i32);
                let (luck, pick, variant) = (rng.below(100) as i32, rng.below(100), rng.below(256) as u8);
                let (x, y) = (gx * SPACING + jx, gy * SPACING + jy);
                let i = grid.index(x, y);
                let over = self.tops[i] - water;
                if over < 3 || grid.slope(land, x, y) > 300 {
                    continue;
                }
                let (fx, fy) = (Fixed::int(x as i64), Fixed::int(y as i64));
                let damp = damp(noise, fx, fy);
                // Woods and clearings
                let woods =
                    (noise.octaves(fx / 70 + Fixed::int(120), fy / 70 + Fixed::int(60), 3) * 200).floor() as i32;
                use Material as M;
                use PlantSpecies as P;
                let (chance, species) = match (self.biome, self.materials[i]) {
                    (Biome::Grassland, M::Sand) if over < 9 => (7, P::Palm),
                    (Biome::Grassland, M::Grass | M::Moss | M::DryGrass) => {
                        let tree = match pick {
                            _ if over > 62 => P::Pine,
                            0..50 if damp > 0 => P::Oak,
                            0..35 => P::Birch,
                            35..70 => P::Oak,
                            70..96 => P::Shrub,
                            _ => P::Boulder,
                        };
                        (14 + woods + damp / 3 - over / 6, tree)
                    }
                    (Biome::Grassland, M::Rock | M::Dirt) => (4, P::Boulder),
                    (Biome::Desert, M::DryGrass) => (40, if pick < 45 { P::Palm } else { P::DryShrub }),
                    (Biome::Desert, _) => (
                        5 + woods / 12,
                        if pick < 45 {
                            P::Cactus
                        } else if pick < 85 {
                            P::DryShrub
                        } else {
                            P::Boulder
                        },
                    ),
                    (Biome::Snowy, M::Snow | M::DryGrass) => {
                        (10 + woods, if pick < 92 { P::SnowyPine } else { P::Boulder })
                    }
                    _ => (0, P::Boulder),
                };
                if luck < chance.min(78) {
                    self.plants.push((x, y, species, variant));
                }
            }
        }
    }

    fn cell(&self, at: CellPos) -> Cell {
        let (ox, oy) = (at.x * CELL_SIZE, at.y * CELL_SIZE);
        let rows = || (0..CELL_SIZE).map(|y| ((oy + y) * self.width + ox) as usize);
        let row = CELL_SIZE as usize;
        let heights = rows().flat_map(|r| self.tops[r..r + row].iter().map(|h| *h as u16)).collect();
        let materials = rows().flat_map(|r| self.materials[r..r + row].iter().copied()).collect();
        let mine = |v: i32, o: i32| u8::try_from(v - o).ok();
        let plants = self
            .plants
            .iter()
            .filter_map(|(x, y, species, variant)| {
                Some(Plant { x: mine(*x, ox)?, y: mine(*y, oy)?, species: *species, variant: *variant })
            })
            .take(MAX_PLANTS_PER_CELL)
            .collect();
        Cell::new(self.biome, self.elevation, heights, materials, plants).expect("an island grows whole cells")
    }
}

/// Roughly -100 to 100.
fn damp(noise: &PerlinNoise, x: Fixed, y: Fixed) -> i32 {
    (noise.octaves(x / 180 + Fixed::int(200), y / 180 + Fixed::int(33), 3) * 170).floor() as i32
}

struct Grid {
    width: i32,
    height: i32,
}

impl Grid {
    fn len(&self) -> usize {
        (self.width * self.height) as usize
    }

    fn index(&self, x: i32, y: i32) -> usize {
        (y * self.width + x) as usize
    }

    fn columns(&self) -> impl Iterator<Item = (i32, i32, usize)> + use<> {
        let (w, h) = (self.width, self.height);
        (0..h).flat_map(move |y| (0..w).map(move |x| (x, y, (y * w + x) as usize)))
    }

    /// How steep the ground is, in 1/256 voxel a voxel.
    fn slope(&self, land: &[i32], x: i32, y: i32) -> i32 {
        let at = |x: i32, y: i32| land[self.index(x.clamp(0, self.width - 1), y.clamp(0, self.height - 1))];
        let (dx, dy) = ((at(x + 2, y) - at(x - 2, y)) / 4, (at(x, y + 2) - at(x, y - 2)) / 4);
        ((dx * dx + dy * dy) as u32).isqrt() as i32
    }

    /// Eight neighbours, the straight ones first.
    fn around(&self) -> [i32; 8] {
        let w = self.width;
        [-1, 1, -w, w, -w - 1, -w + 1, w - 1, w + 1]
    }
}

/// How far each column is from the nearest one off the footprint, in fifths of
/// a voxel: 5 for a step across and 7 for a diagonal one.
async fn edge_distance(footprint: &Footprint, grid: &Grid, pace: &mut Pace) -> Vec<i32> {
    let mut inside = vec![false; (footprint.width * footprint.height) as usize];
    footprint.cells.iter().for_each(|c| inside[(c.y * footprint.width + c.x) as usize] = true);
    let mut d = Vec::with_capacity(grid.len());
    for (x, y, _) in grid.columns() {
        let land = inside[(y / CELL_SIZE * footprint.width + x / CELL_SIZE) as usize];
        let border = x == 0 || y == 0 || x == grid.width - 1 || y == grid.height - 1;
        d.push(match (land, border) {
            (false, _) => 0,
            (true, true) => 5,
            (true, false) => i32::MAX / 2,
        });
        if x == 0 {
            pace.spend(grid.width).await;
        }
    }
    let w = grid.width;
    let pass = |d: &mut [i32], i: usize, steps: [(i32, i32); 4]| {
        for (o, cost) in steps {
            d[i] = d[i].min(d[(i as i32 + o) as usize] + cost);
        }
    };
    for y in 1..grid.height - 1 {
        for x in 1..w - 1 {
            pass(&mut d, grid.index(x, y), [(-1, 5), (-w, 5), (-w - 1, 7), (-w + 1, 7)]);
        }
        pace.spend(w).await;
    }
    for y in (1..grid.height - 1).rev() {
        for x in (1..w - 1).rev() {
            pass(&mut d, grid.index(x, y), [(1, 5), (w, 5), (w + 1, 7), (w - 1, 7)]);
        }
        pace.spend(w).await;
    }
    d
}

/// Step 4: lets a drop of rain on every column run to the sea and cuts a valley
/// along the way it goes, deeper the more water comes through.
async fn carve_valleys(land: &mut [i32], grid: &Grid, relief: &Relief, water: i32, pace: &mut Pace) {
    // Small dips would swallow the water at once, so it runs over a smoothed
    // copy of the ground
    let mut smooth = land.to_vec();
    blur(&mut smooth, grid, 4, pace).await;
    let order = highest_first(&smooth, water, pace).await;
    let around = grid.around();
    let mut flow = vec![1u32; land.len()];
    for (n, i) in order.iter().enumerate() {
        if n % 1024 == 0 {
            pace.spend(8192).await;
        }
        let i = *i as usize;
        // Land never reaches the edge of the grid, so there is always a
        // neighbour on every side
        let (mut best, mut to) = (0, None);
        for (n, o) in around.iter().enumerate() {
            let j = (i as i32 + o) as usize;
            // A diagonal step is longer, so the same drop is gentler
            let drop = (smooth[i] - smooth[j]) * if n < 4 { 7 } else { 5 };
            if drop > best {
                (best, to) = (drop, Some(j));
            }
        }
        if let Some(j) = to {
            flow[j] += flow[i];
        }
    }
    let mut cut: Vec<i32> = flow
        .iter()
        .zip(&smooth)
        .map(|(f, h)| {
            if *h <= water {
                return 0;
            }
            // Water over 4000 columns cuts all the way
            let depth = (f.saturating_sub(24).min(4000) * 256).isqrt() as i32 * relief.valleys * UNIT / 1012;
            // Never below the shore, and hardly at all close to it
            depth.min((h - water) * 2 / 3)
        })
        .collect();
    // From a scratch one column wide to a valley with sides
    let peak = cut.clone();
    blur(&mut cut, grid, 5, pace).await;
    for ((h, c), p) in land.iter_mut().zip(&cut).zip(&peak) {
        *h -= (c * 5 / 2).min(relief.valleys * UNIT) + p / 6;
    }
}

/// The columns above the water from the highest down, and from the first where
/// they are level. Counts how many there are of every height instead of
/// comparing them, as that can be stopped halfway.
async fn highest_first(land: &[i32], water: i32, pace: &mut Pace) -> Vec<u32> {
    const ROW: usize = 4096;
    let top = land.iter().copied().max().unwrap_or(water).max(water);
    let place = |h: i32| (top - h) as usize;
    let mut next = vec![0u32; place(water) + 1];
    for some in land.chunks(ROW) {
        some.iter().filter(|h| **h > water).for_each(|h| next[place(*h)] += 1);
        pace.spend(ROW as i32).await;
    }
    let mut before = 0;
    for n in &mut next {
        before += std::mem::replace(n, before);
    }
    let mut order = vec![0; before as usize];
    for (row, some) in land.chunks(ROW).enumerate() {
        for (i, h) in some.iter().enumerate().filter(|(_, h)| **h > water) {
            let to = &mut next[place(*h)];
            order[*to as usize] = (row * ROW + i) as u32;
            *to += 1;
        }
        pace.spend(ROW as i32 * 2).await;
    }
    order
}

/// A box blur `reach` columns each way, along x and then y.
async fn blur(field: &mut [i32], grid: &Grid, reach: i32, pace: &mut Pace) {
    let (w, h) = (grid.width, grid.height);
    let mut line = Vec::new();
    let mut run = |start: i32, step: i32, count: i32, field: &mut [i32]| {
        line.clear();
        line.extend((0..count).map(|i| field[(start + i * step) as usize]));
        let at = |i: i32| line[i.clamp(0, count - 1) as usize] as i64;
        let mut sum: i64 = (-reach..=reach).map(at).sum();
        for i in 0..count {
            field[(start + i * step) as usize] = (sum / (2 * reach + 1) as i64) as i32;
            sum += at(i + reach + 1) - at(i - reach);
        }
    };
    for y in 0..h {
        run(y * w, 1, w, field);
        pace.spend(w).await;
    }
    for x in 0..w {
        run(x, w, h, field);
        // Down the columns every number is far from the last in memory
        pace.spend(h * 2).await;
    }
}

/// Step 5: moves ground from slopes that are too steep to the foot of them.
async fn slump(land: &mut [i32], grid: &Grid, steepest: i32, floor: i32, pace: &mut Pace) {
    let around = grid.around();
    let mut change = vec![0i32; land.len()];
    for _ in 0..12 {
        for (x, y, i) in grid.columns() {
            if x == 0 {
                pace.spend(grid.width * 2).await;
            }
            if land[i] <= floor || x == 0 || y == 0 || x == grid.width - 1 || y == grid.height - 1 {
                continue;
            }
            let (mut steep, mut to) = (0, 0);
            for (n, o) in around.iter().enumerate() {
                let j = (i as i32 + o) as usize;
                let over = land[i] - land[j] - if n < 4 { steepest } else { steepest * 7 / 5 };
                if over > steep {
                    (steep, to) = (over, j);
                }
            }
            // What slides into the sea outside the island is gone
            if steep > 0 {
                change[i] -= steep / 4;
                if land[to] > floor {
                    change[to] += steep / 4;
                }
            }
        }
        for (h, c) in land.iter_mut().zip(change.iter_mut()) {
            *h = (*h + *c).max(floor);
            *c = 0;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_footprint_is_four_blocks_from_zero() {
        let all = IslandShape::ALL.into_iter().flat_map(|shape| IslandSize::ALL.map(|size| (shape, size)));
        for (shape, size) in all {
            let of = |rotation| island_footprint(&IslandSpec { shape, rotation, size, ..IslandSpec::random(1) });
            let n = size.times();
            for rotation in 0..4 {
                let f = of(rotation);
                assert_eq!(f.cells.len() as i32, 4 * n * n);
                assert_eq!(f.cells.iter().map(|c| c.x).min(), Some(0));
                assert_eq!(f.cells.iter().map(|c| c.y).min(), Some(0));
                assert!(f.cells.windows(2).all(|p| p[0] != p[1]));
                assert!(f.width * f.height <= 6 * n * n && f.width <= 4 * n && f.height <= 4 * n);
            }
            assert_eq!(of(4), of(0));
        }
    }

    #[test]
    fn every_choice_of_spec_comes_up() {
        let specs: Vec<_> = (0..200).map(IslandSpec::random).collect();
        assert!(IslandShape::ALL.iter().all(|s| specs.iter().any(|p| p.shape == *s)));
        assert!(Elevation::ALL.iter().all(|e| specs.iter().any(|p| p.elevation == *e)));
        assert!(Biome::ALL.iter().all(|b| specs.iter().any(|p| p.biome == *b)));
    }
}
