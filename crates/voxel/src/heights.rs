use glam::Vec3;
use sim::{CELL_SIZE, CellPos, SEA_FLOOR, Terrain};

/// Every level halves the one below, down to one number a cell.
pub const LEVELS: usize = 9;
const _: () = assert!(CELL_SIZE == 1 << (LEVELS - 1));

/// The whole world's heights, and above them the tallest of every 2 by 2, 4 by
/// 4 and so on, which lets a ray step over whole valleys at once. Open sea takes
/// no room: it is all [`SEA_FLOOR`].
///
/// `march()` in `heights.wgsl` is [`HeightMap::cast`] line for line, and a
/// test runs them against each other. Change the two together.
pub struct HeightMap {
    width: i32,
    height: i32,
    /// Every level of every cell of land
    cells: Vec<Option<Box<[Vec<u16>; LEVELS]>>>,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Hit {
    pub t: f32,
    pub x: i32,
    pub y: i32,
    /// The ray came down on top of the column rather than into its side
    pub on_top: bool,
}

impl HeightMap {
    pub fn new(terrain: &Terrain) -> HeightMap {
        let (width, height) = terrain.size();
        let (w, h) = terrain.cells();
        let mut map = HeightMap { width, height, cells: vec![None; (w * h) as usize] };
        terrain.land().for_each(|(c, _)| map.update(terrain, c));
        map
    }

    pub fn size(&self) -> (i32, i32) {
        (self.width, self.height)
    }

    /// One cell's part of a level, row by row. `None` for open sea.
    pub fn level(&self, cell: CellPos, l: usize) -> Option<&[u16]> {
        let at = (cell.y * self.width / CELL_SIZE + cell.x) as usize;
        self.cells[at].as_ref().map(|levels| levels[l].as_slice())
    }

    /// A number of a level, counted from the corner of the world.
    fn at(&self, level: usize, x: i32, y: i32) -> u16 {
        // How many of them there are across a cell, as a power of two
        let bits = LEVELS - 1 - level;
        let inside = (1 << bits) - 1;
        match self.level(CellPos { x: x >> bits, y: y >> bits }, level) {
            Some(cell) => cell[(((y & inside) << bits) + (x & inside)) as usize],
            None => SEA_FLOOR,
        }
    }

    /// Takes one cell from the terrain again.
    pub fn update(&mut self, terrain: &Terrain, cell: CellPos) {
        let Some(land) = terrain.cell(cell) else { return };
        let mut levels: [Vec<u16>; LEVELS] = Default::default();
        levels[0] = land.heights().to_vec();
        for l in 1..LEVELS {
            let size = (CELL_SIZE >> l) as usize;
            let (below, from) = (&levels[l - 1], size * 2);
            let four = |i: usize| below[i].max(below[i + 1]).max(below[i + from]).max(below[i + from + 1]);
            levels[l] = (0..size * size).map(|i| four(i / size * 2 * from + i % size * 2)).collect();
        }
        self.cells[(cell.y * self.width / CELL_SIZE + cell.x) as usize] = Some(Box::new(levels));
    }

    /// The first column a ray runs into, no further than `reach`. Outside the
    /// world there is nothing to hit.
    pub fn cast(&self, origin: Vec3, direction: Vec3, reach: f32) -> Option<Hit> {
        // A ray exactly along an axis would divide by zero
        let nudge = |v: f32| if v.abs() < 1e-7 { 1e-7 } else { v };
        let d = Vec3::new(nudge(direction.x), nudge(direction.y), nudge(direction.z));
        let inverse = d.recip();
        let (w, h) = (self.width as f32, self.height as f32);

        // Where it is over the world at all
        let (ax, bx) = (-origin.x * inverse.x, (w - origin.x) * inverse.x);
        let (ay, by) = (-origin.y * inverse.y, (h - origin.y) * inverse.y);
        let mut t = ax.min(bx).max(ay.min(by)).max(0.0);
        let end = ax.max(bx).min(ay.max(by)).min(reach);

        let mut level = 3;
        for _ in 0..512 {
            if t >= end {
                return None;
            }
            let p = origin + d * t;
            // Just past the border it stopped on, on the side it is going to
            let x = ((p.x + d.x.signum() * 1e-3) as i32).clamp(0, self.width - 1);
            let y = ((p.y + d.y.signum() * 1e-3) as i32).clamp(0, self.height - 1);
            let (cx, cy) = (x >> level, y >> level);
            let top = self.at(level, cx, cy) as f32;

            let next_x = ((cx + (d.x > 0.0) as i32) << level) as f32;
            let next_y = ((cy + (d.y > 0.0) as i32) << level) as f32;
            let out = ((next_x - origin.x) * inverse.x).min((next_y - origin.y) * inverse.y).max(t + 1e-4);
            let lowest = p.z.min(origin.z + d.z * out.min(end));
            if lowest >= top {
                // Clear over all of it
                t = out;
                level = (level + 1).min(LEVELS - 1);
            } else if level > 0 {
                level -= 1;
            } else if p.z < top {
                return Some(Hit { t, x, y, on_top: false });
            } else {
                return Some(Hit { t: (top - origin.z) * inverse.z, x, y, on_top: true });
            }
        }
        None
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use sim::{Rng, Simulation, WorldSettings};

    fn number(rng: &mut Rng, low: f32, high: f32) -> f32 {
        low + (high - low) * (rng.next_u32() as f32 / u32::MAX as f32)
    }

    /// The same question answered by taking very small steps.
    fn slow_cast(t: &Terrain, origin: Vec3, d: Vec3, reach: f32) -> bool {
        (0..(reach * 50.0) as i32).any(|i| {
            let p = origin + d * (i as f32 / 50.0);
            let (w, h) = t.size();
            let over = p.x >= 0.0 && p.y >= 0.0 && p.x < w as f32 && p.y < h as f32;
            over && p.z < t.height(p.x as i32, p.y as i32) as f32
        })
    }

    #[test]
    fn agrees_with_walking_in_tiny_steps() {
        let sim = Simulation::new(&WorldSettings { cells: (4, 4), ..WorldSettings::new(11) });
        let map = HeightMap::new(sim.terrain());
        let mut rng = Rng::new(5, 5);
        let (mut hits, mut differ) = (0, 0);
        const RAYS: i32 = 3000;
        for _ in 0..RAYS {
            let origin = Vec3::new(
                number(&mut rng, -50.0, 1070.0),
                number(&mut rng, -50.0, 1070.0),
                number(&mut rng, 5.0, 140.0),
            );
            let d = Vec3::new(number(&mut rng, -1.0, 1.0), number(&mut rng, -1.0, 1.0), number(&mut rng, -0.7, 0.7))
                .normalize();
            let hit = map.cast(origin, d, 300.0);
            hits += hit.is_some() as i32;
            // Tiny steps can jump over the very corner of a column
            differ += (hit.is_some() != slow_cast(sim.terrain(), origin, d, 300.0)) as i32;
            if let Some(h) = hit {
                let top = sim.terrain().height(h.x, h.y) as f32;
                let z = origin.z + d.z * h.t;
                assert!(if h.on_top { (z - top).abs() < 0.01 } else { z < top + 0.01 }, "{h:?} {z} {top}");
            }
        }
        assert!(hits > RAYS / 5 && hits < RAYS * 9 / 10, "{hits}");
        assert!(differ <= RAYS / 300, "{differ} of {RAYS}");
    }

    #[test]
    fn straight_down_finds_the_column_it_is_over() {
        let sim = Simulation::new(&WorldSettings::new(2));
        let map = HeightMap::new(sim.terrain());
        let (c, _) = sim.terrain().land().next().unwrap();
        let (x, y) = (c.x * CELL_SIZE + 200, c.y * CELL_SIZE + 190);
        let hit = map.cast(Vec3::new(x as f32 + 0.5, y as f32 + 0.5, 900.0), -Vec3::Z, 2000.0).unwrap();
        assert_eq!((hit.x, hit.y, hit.on_top), (x, y, true));
        assert_eq!(900.0 - hit.t, sim.terrain().height(x, y) as f32);
    }
}
