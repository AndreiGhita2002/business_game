//! Cities: a grid of roads with buildings between them.

use std::collections::{BTreeMap, BTreeSet};

use serde::{Deserialize, Serialize};

use crate::*;

/// How many tiles across a road is.
const ROAD: i32 = 2;
/// How many tiles across a lot is. A building has one to four of them.
pub const LOT_TILES: i32 = 2;
/// How many lots there are from one road to the next.
const BLOCK: i32 = 3;
/// The same in tiles, with the road
const PERIOD: i32 = BLOCK * LOT_TILES + ROAD;
/// Off flat islands, how much the ground may rise within a tile of road, and
/// under a building, which is levelled there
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
            CitySize::Village => (2, 2),
            CitySize::Town => (4, 4),
            CitySize::City => (7, 7),
        }
    }

    /// How many tiles it covers along x and along y, with the roads round it.
    pub fn tiles(self) -> (i32, i32) {
        let (x, y) = self.blocks();
        (x * PERIOD + ROAD, y * PERIOD + ROAD)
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
    /// The corner with the lowest x and y of the lots it reaches over
    pub at: TilePos,
    pub shape: BuildingShape,
    /// Quarter turns anticlockwise. Unturned, its front is towards -y.
    pub turn: u8,
}

impl Building {
    /// The tiles it stands on.
    pub fn tiles(&self) -> impl Iterator<Item = TilePos> + use<> {
        let at = self.at;
        let lots = self.shape.lots(self.turn);
        lots.flat_map(move |(x, y)| {
            rect(TilePos { x: at.x + x * LOT_TILES, y: at.y + y * LOT_TILES }, LOT_TILES, LOT_TILES)
        })
    }

    /// How many tiles it reaches over along x and along y.
    pub fn size(&self) -> (i32, i32) {
        let (w, h) = self.shape.size(self.turn);
        (w * LOT_TILES, h * LOT_TILES)
    }
}

/// Which lots a building stands on. Saved by number: only ever append.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[repr(u8)]
pub enum BuildingShape {
    /// One by one
    Single,
    /// Two by one, with its front along the road
    Row,
    /// Two by two
    Square,
    /// Two by two without the lot at the back: round the corner of a block.
    /// Unturned that corner is towards -x and -y
    Corner,
}

impl BuildingShape {
    pub const ALL: [BuildingShape; 4] =
        [BuildingShape::Single, BuildingShape::Row, BuildingShape::Square, BuildingShape::Corner];

    /// How many lots it reaches over along x and along y.
    fn size(self, turn: u8) -> (i32, i32) {
        match self {
            BuildingShape::Single => (1, 1),
            BuildingShape::Row if turn.is_multiple_of(2) => (2, 1),
            BuildingShape::Row => (1, 2),
            BuildingShape::Square | BuildingShape::Corner => (2, 2),
        }
    }

    /// The lots it stands on, from its own corner.
    fn lots(self, turn: u8) -> impl Iterator<Item = (i32, i32)> + use<> {
        let (w, h) = self.size(turn);
        let gap = match turn % 4 {
            0 => (1, 1),
            1 => (0, 1),
            2 => (0, 0),
            _ => (1, 0),
        };
        let all = (0..h).flat_map(move |y| (0..w).map(move |x| (x, y)));
        all.filter(move |l| self != BuildingShape::Corner || *l != gap)
    }

    /// How often it is chosen where all of them fit, against the others.
    fn weight(self, kind: BuildingKind) -> u32 {
        let [single, row, square, corner] = match kind {
            BuildingKind::ResidentialLow => [5, 4, 1, 2],
            BuildingKind::ResidentialHigh => [2, 4, 3, 4],
            BuildingKind::Commercial => [2, 3, 4, 4],
        };
        match self {
            BuildingShape::Single => single,
            BuildingShape::Row => row,
            BuildingShape::Square => square,
            BuildingShape::Corner => corner,
        }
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

/// The corner of the area a city covers when its middle is at `at`.
pub fn city_corner(at: TilePos, size: CitySize) -> TilePos {
    let (w, h) = size.tiles();
    TilePos { x: at.x.saturating_sub(w / 2), y: at.y.saturating_sub(h / 2) }
}

/// Lays out a city round `at`. Whatever would be in water, on a slope or on
/// another city is left out, and so is what that cuts off from the rest.
/// `None` if less than a quarter of the lots are left.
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
    let crossing = |i: i32, j: i32| TilePos { x: corner.x + i * PERIOD, y: corner.y + j * PERIOD };
    let along_x = |i, j| rect(TilePos { x: crossing(i, j).x + ROAD, ..crossing(i, j) }, PERIOD - ROAD, ROAD);
    let along_y = |i, j| rect(TilePos { y: crossing(i, j).y + ROAD, ..crossing(i, j) }, ROAD, PERIOD - ROAD);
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

    let mut buildings = Vec::new();
    for j in 0..by {
        for i in 0..bx {
            let start = TilePos { x: crossing(i, j).x + ROAD, y: crossing(i, j).y + ROAD };
            let mut lots = BTreeMap::new();
            for y in 0..BLOCK {
                for x in 0..BLOCK {
                    let at = TilePos { x: start.x + x * LOT_TILES, y: start.y + y * LOT_TILES };
                    let ground = rect(at, LOT_TILES, LOT_TILES).map(|t| free.get(&t).copied());
                    if let Some(ground) = ground.collect::<Option<Vec<_>>>() {
                        let low = ground.iter().map(|g| g.0).min().unwrap_or(0);
                        lots.insert((x, y), (low, ground.iter().map(|g| g.1).max().unwrap_or(0)));
                    }
                }
            }
            // Which of its sides have a road, by the turns that face them
            let road = |stretches: &BTreeSet<_>, at| city.contains(&at) && stretches.contains(&at);
            let roads = [road(&xs, (i, j)), road(&ys, (i + 1, j)), road(&xs, (i, j + 1)), road(&ys, (i, j))];
            // Each block has its own, so that what one leaves out does not
            // change the others
            let mut rng = Rng::new(spec.seed as u64, 0xc17 + (j * 64 + i) as u64);
            // Doubled, as it may be half a tile
            let place = |middle: (i32, i32)| {
                [(start.x - corner.x, middle.0, w), (start.y - corner.y, middle.1, h)]
                    .map(|(block, m, across)| (2 * block + m * LOT_TILES - across) * 100 / across)
            };
            let usual = kind(place((BLOCK, BLOCK)), 0);
            for (shape, turn, (x, y)) in fill(lots, roads, usual, &mut rng) {
                let (across, deep) = shape.size(turn);
                let kind = kind(place((2 * x + across, 2 * y + deep)), rng.range(-1200, 1200));
                let at = TilePos { x: start.x + x * LOT_TILES, y: start.y + y * LOT_TILES };
                buildings.push(Building { kind, at, shape, turn });
            }
        }
    }
    let built: i32 = buildings.iter().map(|b| b.shape.lots(b.turn).count() as i32).sum();
    if built < bx * by * BLOCK * BLOCK / 4 {
        return None;
    }

    let mut roads: Vec<TilePos> = city.iter().flat_map(|(i, j)| rect(crossing(*i, *j), ROAD, ROAD)).collect();
    roads.extend(xs.iter().filter(|e| city.contains(e)).flat_map(|(i, j)| along_x(*i, *j)));
    roads.extend(ys.iter().filter(|e| city.contains(e)).flat_map(|(i, j)| along_y(*i, *j)));
    Some(CityPlan { roads, buildings })
}

/// Shops in the middle, then flats, then houses, with some of each strayed
/// into the next. `place` goes from 0 in the middle to 100 at the edge.
fn kind(place: [i32; 2], stray: i32) -> BuildingKind {
    match place[0].pow(2) + place[1].pow(2) + stray {
        ..1100 => BuildingKind::Commercial,
        1100..4500 => BuildingKind::ResidentialHigh,
        _ => BuildingKind::ResidentialLow,
    }
}

/// Fills a block with buildings, each with its front at a road, until no more
/// fit. A lot in the middle that is left over stays green. `lots` are the ones
/// that can be built on, with their lowest and highest column.
fn fill(
    mut lots: BTreeMap<(i32, i32), (u16, u16)>,
    roads: [bool; 4],
    kind: BuildingKind,
    rng: &mut Rng,
) -> Vec<(BuildingShape, u8, (i32, i32))> {
    let mut out = Vec::new();
    loop {
        let fits = |shape: BuildingShape, turn: u8, (x, y): (i32, i32)| {
            let (w, h) = shape.size(turn);
            let sides = [y == 0, x + w == BLOCK, y + h == BLOCK, x == 0];
            // A corner has two fronts, and goes round the corner of the block
            let fronts = if shape == BuildingShape::Corner { vec![turn, (turn + 3) % 4] } else { vec![turn] };
            let own = shape.lots(turn).map(|(i, j)| lots.get(&(x + i, y + j)));
            let Some(own) = own.collect::<Option<Vec<_>>>() else { return false };
            let low = own.iter().map(|g| g.0).min().unwrap_or(0);
            let high = own.iter().map(|g| g.1).max().unwrap_or(0);
            // Half on a flat island and half on another, it is not level
            fronts.iter().all(|f| sides[*f as usize] && roads[*f as usize]) && high - low <= STEEPEST_LOT
        };
        let ways = |shape| {
            let all = (0..4).flat_map(|t| (0..BLOCK * BLOCK).map(move |i| (t, (i % BLOCK, i / BLOCK))));
            all.filter(|(t, at)| fits(shape, *t, *at)).collect::<Vec<_>>()
        };
        let choices = BuildingShape::ALL.map(|s| (s, ways(s), s.weight(kind)));
        let whole: u32 = choices.iter().filter(|c| !c.1.is_empty()).map(|c| c.2).sum();
        if whole == 0 {
            return out;
        }
        let mut pick = rng.below(whole);
        for (shape, ways, weight) in choices.into_iter().filter(|c| !c.1.is_empty()) {
            if pick < weight {
                let (turn, (x, y)) = ways[rng.below(ways.len() as u32) as usize];
                shape.lots(turn).for_each(|(i, j)| {
                    lots.remove(&(x + i, y + j));
                });
                out.push((shape, turn, (x, y)));
                break;
            }
            pick -= weight;
        }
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
    city.buildings.len() as i32 <= x * y * BLOCK * BLOCK
        && terrain.contains_cell(city.at.cell())
        // The corner first, as the sums for the others might not go well
        && city.buildings.iter().all(|b| b.turn < 4 && inside(b.at) && b.tiles().all(inside))
}
