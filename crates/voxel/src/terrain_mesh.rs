use content::MaterialId;
use sim::{SEA_FLOOR, Terrain};

use crate::Mesh;
use crate::mesh::{Side, merge};
use crate::model::{corner_shade, even};

/// How many voxels a piece of terrain is across. Pieces are what is meshed,
/// culled and coarsened at once.
pub const CHUNK: i32 = 64;

/// A voxel's material from what the simulation calls it.
fn id(m: sim::Material) -> u8 {
    // The materials file begins with the simulation's, in order, which a test
    // here holds it to
    MaterialId(m as u8 + 1).0
}

/// The ground from (`x0`, `y0`), one [`CHUNK`] across, in columns `step` voxels
/// wide. Positions in the mesh are from that corner.
///
/// Bare sea floor is left out: the water's shader draws that without a mesh.
pub fn terrain_chunk(terrain: &Terrain, x0: i32, y0: i32, step: i32) -> Mesh {
    let n = (CHUNK / step) as usize;
    let row = n + 2;
    // One column more on every side, for what the edges look onto
    let mut columns = Vec::with_capacity(row * row);
    for j in -1..=n as i32 {
        for i in -1..=n as i32 {
            let (x, y) = (x0 + i * step + step / 2, y0 + j * step + step / 2);
            columns.push((terrain.height(x, y) as i32, terrain.material(x, y)));
        }
    }
    let at = |i: i32, j: i32| columns[(j + 1) as usize * row + (i + 1) as usize];
    let mut mesh = Mesh::default();

    let mut tops = vec![None; n * n];
    for (k, top) in tops.iter_mut().enumerate() {
        let (i, j) = ((k % n) as i32, (k / n) as i32);
        let (h, m) = at(i, j);
        if h <= SEA_FLOOR as i32 {
            continue;
        }
        let over = |di, dj| at(i + di, j + dj).0 > h;
        let shades = std::array::from_fn(|c| {
            let (di, dj) = (if c & 1 == 1 { 1 } else { -1 }, if c >> 1 == 1 { 1 } else { -1 });
            corner_shade(over(di, 0), over(0, dj), over(di, dj))
        });
        *top = Some((h, id(m), shades));
    }
    merge(
        &mut tops,
        n,
        |(_, _, s): &(i32, u8, [u8; 4])| even(s),
        |(h, m, shades), at, size| {
            mesh.quad(Side::ZPos, [at[0] * step, at[1] * step, h], size.map(|v| v * step), m, shades);
        },
    );

    for (side, di, dj) in [(Side::XPos, 1, 0), (Side::XNeg, -1, 0), (Side::YPos, 0, 1), (Side::YNeg, 0, -1)] {
        for line in 0..n as i32 {
            // Runs of equal walls along the line become one
            let wall = |k: i32| {
                let (i, j) = if di != 0 { (line, k) } else { (k, line) };
                let (h, m) = at(i, j);
                let mut foot = at(i + di, j + dj).0;
                // The piece next door may be coarser or finer and so stand a
                // little lower, which a wall down past it hides
                if (if di > 0 || dj > 0 { n as i32 - 1 } else { 0 }) == line {
                    foot = foot.min(h) - 4 * step;
                }
                (h > SEA_FLOOR as i32 && foot < h).then_some((h, foot.max(0), m))
            };
            let mut k = 0;
            while k < n as i32 {
                let Some((h, foot, m)) = wall(k) else {
                    k += 1;
                    continue;
                };
                let mut run = 1;
                while k + run < n as i32 && wall(k + run) == Some((h, foot, m)) {
                    run += 1;
                }
                let (i, j) = if di != 0 { (line, k) } else { (k, line) };
                let corner = [(i + (di > 0) as i32) * step, (j + (dj > 0) as i32) * step];
                let mut top = h;
                while top > foot {
                    let material = m.below(h - top);
                    let mut bottom = top - 1;
                    while bottom > foot && h - bottom < 8 && m.below(h - bottom) == material {
                        bottom -= 1;
                    }
                    if h - bottom >= 8 {
                        bottom = foot;
                    }
                    // Darker towards the ground it stands on
                    let low = if bottom == foot { 1 } else { 3 };
                    let high = if top - foot <= 1 { 2 } else { 3 };
                    mesh.quad(
                        side,
                        [corner[0], corner[1], bottom],
                        [run * step, top - bottom],
                        id(material),
                        [low, low, high, high],
                    );
                    top = bottom;
                }
                k += run;
            }
        }
    }
    mesh
}

#[cfg(test)]
mod tests {
    use super::*;
    use sim::{Simulation, WorldSettings};

    #[test]
    fn the_materials_file_starts_with_the_simulations_own() {
        let materials = content::Materials::built_in();
        for m in sim::Material::ALL {
            assert_eq!(materials.need(&format!("{m:?}")).0, id(m));
        }
    }

    #[test]
    fn every_column_has_exactly_one_top_at_its_height() {
        let sim = Simulation::new(&WorldSettings::new(3));
        let t = sim.terrain();
        let (cell, _) = t.land().next().unwrap();
        let (x0, y0) = (cell.x * sim::CELL_SIZE + 128, cell.y * sim::CELL_SIZE + 128);
        for step in [1, 2, 4, 8] {
            let mesh = terrain_chunk(t, x0, y0, step);
            let mut seen = vec![0; (CHUNK * CHUNK) as usize];
            for q in mesh.vertices.as_chunks::<4>().0.iter().filter(|q| q[0].side() == Side::ZPos as usize) {
                let range = |a: usize| {
                    let v = q.map(|v| v.0[a] as i32);
                    v.into_iter().min().unwrap()..v.into_iter().max().unwrap()
                };
                for y in range(1) {
                    for x in range(0) {
                        seen[(y * CHUNK + x) as usize] += 1;
                        let middle = |v: i32| v / step * step + step / 2;
                        assert_eq!(q[0].0[2], t.height(x0 + middle(x), y0 + middle(y)));
                    }
                }
            }
            assert!(seen.iter().all(|n| *n == 1), "step {step}");
        }
    }

    #[test]
    fn open_ocean_has_no_mesh() {
        assert!(terrain_chunk(&Terrain::ocean(1, 1), 0, 0, 1).is_empty());
    }
}
