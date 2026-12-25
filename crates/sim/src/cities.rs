//! Cities: a grid of roads with buildings between them.

use std::collections::{BTreeMap, BTreeSet};

use serde::{Deserialize, Serialize};

use crate::*;

/// How many tiles across a road is.
const ROAD: i32 = 2;
/// How many tiles across the ground of one building is.
pub const LOT_TILES: i32 = 2;
/// How many lots there are between two roads. Never more than two deep, so
/// that every one of them is at a road.
const BLOCK: (i32, i32) = (3, 2);
/// From one road to the next, in tiles
const PERIOD: (i32, i32) = (BLOCK.0 * LOT_TILES + ROAD, BLOCK.1 * LOT_TILES + ROAD);
/// Off flat islands, how much the ground may rise within a tile of road, and
/// within a lot, which is levelled there
const STEEPEST_ROAD: u16 = 8;
const STEEPEST_LOT: u16 = 16;
/// Plants this near to a road or a lot are cleared too, in voxels
const CLEARING: i32 = 2;

/// A tile of the build grid.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
pub struct TilePos {
    pub x: i32,
    pub y: i32,
}

impl TilePos {
    /// The tile a column is in.
    pub fn of(x: i32, y: i32) -> TilePos {
        TilePos { x: x.div_euclid(TILE_SIZE), y: y.div_euclid(TILE_SIZE) }
    }

    fn cell(self) -> CellPos {
        const TILES: i32 = CELL_SIZE / TILE_SIZE;
        CellPos { x: self.x.div_euclid(TILES), y: self.y.div_euclid(TILES) }
    }

    /// The columns of the tile, by their number in its cell.
    fn columns(self) -> impl Iterator<Item = usize> {
        let c = self.cell();
        let (x0, y0) = (self.x * TILE_SIZE - c.x * CELL_SIZE, self.y * TILE_SIZE - c.y * CELL_SIZE);
        (y0..y0 + TILE_SIZE).flat_map(move |y| (x0..x0 + TILE_SIZE).map(move |x| (x + y * CELL_SIZE) as usize))
    }
}

/// Saved by number: only ever append.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[repr(u8)]
pub enum CitySize {
    Village,
    Town,
    City,
}

impl CitySize {
    pub const ALL: [CitySize; 3] = [CitySize::Village, CitySize::Town, CitySize::City];

    pub fn name(self) -> &'static str {
        match self {
            CitySize::Village => "Village",
            CitySize::Town => "Town",
            CitySize::City => "City",
        }
    }

    /// How many blocks there are along x and along y.
    fn blocks(self) -> (i32, i32) {
        match self {
            CitySize::Village => (2, 3),
            CitySize::Town => (4, 5),
            CitySize::City => (7, 9),
        }
    }

    /// How many tiles it covers along x and along y, with the roads round it.
    pub fn tiles(self) -> (i32, i32) {
        let (x, y) = self.blocks();
        (x * PERIOD.0 + ROAD, y * PERIOD.1 + ROAD)
    }
}

/// Everything a city is made from.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct CitySpec {
    pub size: CitySize,
    pub seed: u32,
}

/// Saved by number: only ever append.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[repr(u8)]
pub enum BuildingKind {
    ResidentialLow,
    ResidentialHigh,
    Commercial,
}

impl BuildingKind {
    pub const ALL: [BuildingKind; 3] =
        [BuildingKind::ResidentialLow, BuildingKind::ResidentialHigh, BuildingKind::Commercial];
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Building {
    pub kind: BuildingKind,
    /// The corner of its lot
    pub at: TilePos,
}

impl Building {
    fn tiles(&self) -> impl Iterator<Item = TilePos> + use<> {
        lot(self.at)
    }
}

/// Its roads are not listed here: they are what the ground is made of.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct City {
    /// The tile its middle was put on
    pub at: TilePos,
    pub spec: CitySpec,
    pub buildings: Vec<Building>,
}

pub type CityId = Handle<City>;
pub type Cities = Pool<City>;

/// What a city would be if it were placed now.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CityPlan {
    pub roads: Vec<TilePos>,
    pub buildings: Vec<Building>,
}

fn rect(at: TilePos, w: i32, h: i32) -> impl Iterator<Item = TilePos> + use<> {
    (0..h).flat_map(move |y| (0..w).map(move |x| TilePos { x: at.x + x, y: at.y + y }))
}

fn lot(at: TilePos) -> impl Iterator<Item = TilePos> + use<> {
    rect(at, LOT_TILES, LOT_TILES)
}

/// The corner of the area a city covers when its middle is at `at`.
pub fn city_corner(at: TilePos, size: CitySize) -> TilePos {
    let (w, h) = size.tiles();
    TilePos { x: at.x.saturating_sub(w / 2), y: at.y.saturating_sub(h / 2) }
}

/// Lays out a city round `at`. Whatever would be in water, on a slope or on
/// another city is left out, and so is what that cuts off from the rest.
/// `None` if less than a quarter of the buildings are left.
pub(crate) fn plan(terrain: &Terrain, cities: &Cities, water: u16, at: TilePos, spec: &CitySpec) -> Option<CityPlan> {
    // Before any sums with it, as it may come from a stranger
    if !terrain.contains_cell(at.cell()) {
        return None;
    }
    let corner = city_corner(at, spec.size);
    let (w, h) = spec.size.tiles();
    let taken: BTreeSet<TilePos> = cities.iter().flat_map(|(_, c)| &c.buildings).flat_map(Building::tiles).collect();
    // The lowest and highest column of every tile that can be built on. All of
    // a flat island is as good as level
    let free: BTreeMap<TilePos, (u16, u16)> = rect(corner, w, h)
        .filter(|t| !taken.contains(t))
        .filter_map(|t| {
            let cell = terrain.cell(t.cell())?;
            let (mut low, mut high) = (u16::MAX, 0);
            for i in t.columns() {
                if cell.materials()[i] == Material::Road {
                    return None;
                }
                low = low.min(cell.heights()[i]);
                high = high.max(cell.heights()[i]);
            }
            let range = if cell.elevation == Elevation::Flat { (0, 0) } else { (low, high) };
            (low > water).then_some((t, range))
        })
        .collect();
    let drivable = |mut tiles: Box<dyn Iterator<Item = TilePos>>| {
        tiles.all(|t| free.get(&t).is_some_and(|(low, high)| high - low <= STEEPEST_ROAD))
    };

    // Crossings by (i, j), and the stretches of road from each to the next
    let (bx, by) = spec.size.blocks();
    let crossing = |i: i32, j: i32| TilePos { x: corner.x + i * PERIOD.0, y: corner.y + j * PERIOD.1 };
    let along_x = |i, j| rect(TilePos { x: crossing(i, j).x + ROAD, ..crossing(i, j) }, PERIOD.0 - ROAD, ROAD);
    let along_y = |i, j| rect(TilePos { y: crossing(i, j).y + ROAD, ..crossing(i, j) }, ROAD, PERIOD.1 - ROAD);
    let nodes: BTreeSet<(i32, i32)> = (0..=by)
        .flat_map(|j| (0..=bx).map(move |i| (i, j)))
        .filter(|(i, j)| drivable(Box::new(rect(crossing(*i, *j), ROAD, ROAD))))
        .collect();
    let both = |a, b| nodes.contains(&a) && nodes.contains(&b);
    let xs: BTreeSet<(i32, i32)> =
        nodes.iter().copied().filter(|&(i, j)| both((i, j), (i + 1, j)) && drivable(Box::new(along_x(i, j)))).collect();
    let ys: BTreeSet<(i32, i32)> =
        nodes.iter().copied().filter(|&(i, j)| both((i, j), (i, j + 1)) && drivable(Box::new(along_y(i, j)))).collect();

    // Only the largest part that hangs together
    let mut left = nodes.clone();
    let mut city = BTreeSet::new();
    while let Some(first) = left.pop_first() {
        let mut part = BTreeSet::from([first]);
        let mut open = vec![first];
        while let Some((i, j)) = open.pop() {
            let ways = [
                ((i + 1, j), xs.contains(&(i, j))),
                ((i - 1, j), xs.contains(&(i - 1, j))),
                ((i, j + 1), ys.contains(&(i, j))),
                ((i, j - 1), ys.contains(&(i, j - 1))),
            ];
            for (next, _) in ways.into_iter().filter(|w| w.1) {
                if left.remove(&next) {
                    part.insert(next);
                    open.push(next);
                }
            }
        }
        if part.len() > city.len() {
            city = part;
        }
    }

    let mut rng = Rng::new(spec.seed as u64, 0xc17);
    let mut buildings = Vec::new();
    for j in 0..by * BLOCK.1 {
        for i in 0..bx * BLOCK.0 {
            let (block_x, block_y) = (i / BLOCK.0, j / BLOCK.1);
            let start = crossing(block_x, block_y);
            let at =
                TilePos { x: start.x + ROAD + i % BLOCK.0 * LOT_TILES, y: start.y + ROAD + j % BLOCK.1 * LOT_TILES };
            // Drawn for lots that are left out too, so that those do not
            // change what the others are
            let kind = kind(&mut rng, (at.x - corner.x, w), (at.y - corner.y, h));
            let road = (block_x, block_y + j % BLOCK.1);
            if !city.contains(&road) || !xs.contains(&road) {
                continue;
            }
            let Some(ground) = lot(at).map(|t| free.get(&t).copied()).collect::<Option<Vec<_>>>() else { continue };
            let low = ground.iter().map(|g| g.0).min().unwrap_or(0);
            let high = ground.iter().map(|g| g.1).max().unwrap_or(0);
            // Half on a flat island and half on another, it is not level
            if high - low <= STEEPEST_LOT {
                buildings.push(Building { kind, at });
            }
        }
    }
    let lots = bx * BLOCK.0 * by * BLOCK.1;
    if (buildings.len() as i32) < lots / 4 {
        return None;
    }

    let mut roads: Vec<TilePos> = city.iter().flat_map(|(i, j)| rect(crossing(*i, *j), ROAD, ROAD)).collect();
    roads.extend(xs.iter().filter(|e| city.contains(e)).flat_map(|(i, j)| along_x(*i, *j)));
    roads.extend(ys.iter().filter(|e| city.contains(e)).flat_map(|(i, j)| along_y(*i, *j)));
    Some(CityPlan { roads, buildings })
}

/// Shops in the middle, then flats, then houses, with some of each strayed
/// into the next. `x` and `y` are a lot's place and how far that goes.
fn kind(rng: &mut Rng, x: (i32, i32), y: (i32, i32)) -> BuildingKind {
    // From the middle to the edge is 100
    let off = |(at, across): (i32, i32)| (2 * at + LOT_TILES - across) * 100 / across;
    let far = off(x).pow(2) + off(y).pow(2) + rng.range(-1200, 1200);
    match far {
        ..1100 => BuildingKind::Commercial,
        1100..4500 => BuildingKind::ResidentialHigh,
        _ => BuildingKind::ResidentialLow,
    }
}

/// How high to make a lot, or `None` on a flat island, which is left as it is.
fn level(terrain: &Terrain, b: &Building) -> Option<u16> {
    let (mut low, mut high) = (u16::MAX, 0);
    for t in b.tiles() {
        let cell = terrain.cell(t.cell()).filter(|c| c.elevation != Elevation::Flat)?;
        for i in t.columns() {
            low = low.min(cell.heights()[i]);
            high = high.max(cell.heights()[i]);
        }
    }
    Some((low + high).div_ceil(2))
}

/// Paves the roads, levels the lots where they need it and clears both. Says which cells that
/// changed.
pub(crate) fn build(terrain: &mut Terrain, plan: &CityPlan) -> Vec<CellPos> {
    #[derive(Clone, Copy)]
    enum Becomes {
        Road,
        Lot(Option<u16>),
    }
    let mut work = BTreeMap::<CellPos, Vec<(TilePos, Becomes)>>::new();
    let roads = plan.roads.iter().map(|t| (*t, Becomes::Road));
    let lots = plan.buildings.iter().flat_map(|b| {
        let ground = level(terrain, b);
        b.tiles().map(move |t| (t, Becomes::Lot(ground)))
    });
    let all: BTreeMap<TilePos, Becomes> = roads.chain(lots).collect();
    for (tile, what) in &all {
        work.entry(tile.cell()).or_default().push((*tile, *what));
    }
    // A plant may stand a cell away from the tile it is too near to
    for cell in work.clone().into_keys() {
        for (x, y) in [(1, 0), (-1, 0), (0, 1), (0, -1)] {
            work.entry(CellPos { x: cell.x + x, y: cell.y + y }).or_default();
        }
    }
    let mut changed = Vec::new();
    for (pos, tiles) in work {
        let near = |p: &Plant| {
            let (x, y) = (pos.x * CELL_SIZE + p.x as i32, pos.y * CELL_SIZE + p.y as i32);
            let corners = [(-1, -1), (1, -1), (-1, 1), (1, 1)];
            corners.iter().any(|(i, j)| all.contains_key(&TilePos::of(x + i * CLEARING, y + j * CLEARING)))
        };
        let altered = terrain.alter_cell(pos, |heights, materials, plants| {
            for (tile, what) in &tiles {
                for i in tile.columns() {
                    match what {
                        Becomes::Road => materials[i] = Material::Road,
                        Becomes::Lot(Some(ground)) => heights[i] = *ground,
                        Becomes::Lot(None) => {}
                    }
                }
            }
            let before = plants.len();
            plants.retain(|p| !near(p));
            !tiles.is_empty() || plants.len() != before
        });
        if altered {
            changed.push(pos);
        }
    }
    changed
}

/// Whether a city out of a save can be one that was placed in this world.
pub(crate) fn sound(city: &City, terrain: &Terrain) -> bool {
    let inside = |t: TilePos| terrain.cell(t.cell()).is_some();
    let (x, y) = city.spec.size.blocks();
    city.buildings.len() as i32 <= x * y * BLOCK.0 * BLOCK.1
        && terrain.contains_cell(city.at.cell())
        // The corner first, as the sums for the others might not go well
        && city.buildings.iter().all(|b| inside(b.at) && b.tiles().all(inside))
}
