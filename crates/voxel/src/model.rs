use std::collections::BTreeMap;

use content::MaterialId;

use crate::Mesh;
use crate::mesh::{Side, merge};

/// A small box of voxels: a tree, a car's body, a house.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct VoxelModel {
    size: [i32; 3],
    voxels: Vec<MaterialId>,
}

impl VoxelModel {
    pub fn new(x: i32, y: i32, z: i32) -> VoxelModel {
        assert!(x > 0 && y > 0 && z > 0 && x.max(y).max(z) <= 256);
        VoxelModel { size: [x, y, z], voxels: vec![MaterialId::AIR; (x * y * z) as usize] }
    }

    pub fn size(&self) -> [i32; 3] {
        self.size
    }

    fn index(&self, p: [i32; 3]) -> Option<usize> {
        let inside = (0..3).all(|a| (0..self.size[a]).contains(&p[a]));
        inside.then(|| (p[0] + self.size[0] * (p[1] + self.size[1] * p[2])) as usize)
    }

    /// Air outside.
    pub fn get(&self, p: [i32; 3]) -> MaterialId {
        self.index(p).map_or(MaterialId::AIR, |i| self.voxels[i])
    }

    /// Outside is ignored, so that shapes can hang over the edge.
    pub fn set(&mut self, p: [i32; 3], m: MaterialId) {
        if let Some(i) = self.index(p) {
            self.voxels[i] = m;
        }
    }

    /// Both corners included.
    pub fn fill(&mut self, from: [i32; 3], to: [i32; 3], m: MaterialId) {
        for z in from[2]..=to[2] {
            for y in from[1]..=to[1] {
                for x in from[0]..=to[0] {
                    self.set([x, y, z], m);
                }
            }
        }
    }

    pub fn positions(&self) -> impl Iterator<Item = [i32; 3]> + use<> {
        let [w, d, h] = self.size;
        (0..h).flat_map(move |z| (0..d).flat_map(move |y| (0..w).map(move |x| [x, y, z])))
    }

    /// The same shape in voxels twice the size, for drawing from far away.
    pub fn coarser(&self) -> VoxelModel {
        let half = self.size.map(|v| (v + 1) / 2);
        let mut out = VoxelModel::new(half[0], half[1], half[2]);
        for p in out.positions() {
            let mut found = BTreeMap::<MaterialId, u32>::new();
            for i in 0..8 {
                let m = self.get([p[0] * 2 + (i & 1), p[1] * 2 + (i >> 1 & 1), p[2] * 2 + (i >> 2)]);
                *found.entry(m).or_default() += 1;
            }
            let air = found.remove(&MaterialId::AIR).unwrap_or(0);
            if air <= 5
                && let Some((m, _)) = found.into_iter().max_by_key(|(_, n)| *n)
            {
                out.set(p, m);
            }
        }
        out
    }

    /// `scale` is how big one voxel is.
    pub fn mesh(&self, scale: i32) -> Mesh {
        let mut mesh = Mesh::default();
        let solid = |p: [i32; 3]| !self.get(p).is_air();
        for side in Side::ALL {
            let axis = side.axis();
            let (u, v) = match axis {
                0 => (1, 2),
                1 => (0, 2),
                _ => (0, 1),
            };
            let out = if side.positive() { 1 } else { -1 };
            let (w, h) = (self.size[u] as usize, self.size[v] as usize);
            for layer in 0..self.size[axis] {
                let place = |a: i32, b: i32, up: i32| {
                    let mut p = [0; 3];
                    (p[axis], p[u], p[v]) = (layer + up * out, a, b);
                    p
                };
                let mut faces = vec![None; w * h];
                for (i, face) in faces.iter_mut().enumerate() {
                    let (a, b) = ((i % w) as i32, (i / w) as i32);
                    let m = self.get(place(a, b, 0));
                    if m.is_air() || solid(place(a, b, 1)) {
                        continue;
                    }
                    let shades = std::array::from_fn(|c| {
                        let (da, db) = (if c & 1 == 1 { 1 } else { -1 }, if c >> 1 == 1 { 1 } else { -1 });
                        corner_shade(
                            solid(place(a + da, b, 1)),
                            solid(place(a, b + db, 1)),
                            solid(place(a + da, b + db, 1)),
                        )
                    });
                    *face = Some((m.0, shades));
                }
                merge(&mut faces, w, |(_, s)| even(s), |(m, shades), at, size| {
                    let mut p = place(at[0], at[1], 0);
                    p[axis] += side.positive() as i32;
                    mesh.quad(side, p.map(|v| v * scale), size.map(|v| v * scale), m, shades);
                });
            }
        }
        mesh
    }
}

pub(crate) fn even(shades: &[u8; 4]) -> bool {
    shades.iter().all(|s| *s == shades[0])
}

/// How open a face's corner is, from the three voxels that crowd it.
pub(crate) fn corner_shade(side_a: bool, side_b: bool, corner: bool) -> u8 {
    if side_a && side_b { 0 } else { 3 - side_a as u8 - side_b as u8 - corner as u8 }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::BTreeSet;

    const A: MaterialId = MaterialId(1);
    const B: MaterialId = MaterialId(2);

    fn model(size: [i32; 3], voxels: &[([i32; 3], MaterialId)]) -> VoxelModel {
        let mut m = VoxelModel::new(size[0], size[1], size[2]);
        voxels.iter().for_each(|(p, id)| m.set(*p, *id));
        m
    }

    #[test]
    fn a_lone_voxel_is_six_open_faces() {
        let mesh = model([3, 3, 3], &[([1, 1, 1], A)]).mesh(1);
        assert_eq!(mesh.quads(), 6);
        assert!(mesh.vertices.iter().all(|v| v.shade() == 3 && v.material() == 1));
        assert_eq!(mesh.vertices.iter().map(|v| v.side()).collect::<BTreeSet<_>>().len(), 6);
    }

    #[test]
    fn a_slab_merges_into_one_quad_a_side_and_colours_do_not() {
        let mut slab = VoxelModel::new(4, 5, 1);
        slab.fill([0, 0, 0], [3, 4, 0], A);
        assert_eq!(slab.mesh(1).quads(), 6);
        slab.fill([0, 0, 0], [1, 4, 0], B);
        assert_eq!(slab.mesh(1).quads(), 6 + 4);
    }

    #[test]
    fn a_step_darkens_the_corner_beneath_it() {
        let mesh = model([2, 1, 2], &[([0, 0, 0], A), ([1, 0, 0], A), ([1, 0, 1], A)]).mesh(1);
        let floor: Vec<_> = mesh.vertices.iter().filter(|v| v.side() == Side::ZPos as usize && v.0[2] == 1).collect();
        assert_eq!(floor.len(), 4);
        assert!(floor.iter().all(|v| (v.shade() < 3) == (v.0[0] == 1)));
    }

    /// However faces are merged, they cover exactly the open ones, and every
    /// triangle turns the right way.
    #[test]
    fn merged_faces_cover_exactly_what_single_ones_would() {
        let mut rng = sim::Rng::new(4, 4);
        for _ in 0..40 {
            let mut m = VoxelModel::new(7, 6, 5);
            for p in m.positions() {
                m.set(p, MaterialId(rng.below(3) as u8));
            }
            let mut want = BTreeSet::new();
            for p in m.positions().filter(|p| !m.get(*p).is_air()) {
                for side in Side::ALL {
                    let mut n = p;
                    n[side.axis()] += if side.positive() { 1 } else { -1 };
                    if m.get(n).is_air() {
                        want.insert((side as usize, p, m.get(p).0));
                    }
                }
            }
            let mut got = BTreeSet::new();
            for q in m.mesh(1).vertices.as_chunks::<4>().0 {
                let at = |i: usize| q[i].position().map(|v| v as i32);
                let side = Side::ALL[q[0].side()];
                for t in [[0, 1, 2], [2, 1, 3]] {
                    let [a, b, c] = t.map(|i| glam::IVec3::from(at(i)));
                    let normal = (b - a).cross(c - a)[side.axis()];
                    assert!((normal > 0) == side.positive() && normal != 0);
                }
                let low: [i32; 3] = std::array::from_fn(|a| (0..4).map(|i| at(i)[a]).min().unwrap());
                let high: [i32; 3] = std::array::from_fn(|a| (0..4).map(|i| at(i)[a]).max().unwrap());
                let mut from = low;
                let mut to = high.map(|v| v - 1);
                from[side.axis()] -= side.positive() as i32;
                to[side.axis()] = from[side.axis()];
                for z in from[2]..=to[2] {
                    for y in from[1]..=to[1] {
                        for x in from[0]..=to[0] {
                            assert!(got.insert((side as usize, [x, y, z], q[0].material())), "covered twice");
                        }
                    }
                }
            }
            assert_eq!(got, want);
        }
    }
}
