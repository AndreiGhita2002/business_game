use bytemuck::{Pod, Zeroable};

/// Which way a face looks. The number is what the shaders know it by.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[repr(u8)]
pub enum Side {
    XPos,
    XNeg,
    YPos,
    YNeg,
    ZPos,
    ZNeg,
}

impl Side {
    pub const ALL: [Side; 6] = [Side::XPos, Side::XNeg, Side::YPos, Side::YNeg, Side::ZPos, Side::ZNeg];

    pub fn axis(self) -> usize {
        self as usize / 2
    }

    pub fn positive(self) -> bool {
        (self as usize).is_multiple_of(2)
    }
}

/// Eight bytes: x, y, z, and then the material in the low byte, the side in
/// the next three bits and the shade in the two after that.
#[repr(C)]
#[derive(Clone, Copy, Debug, PartialEq, Eq, Pod, Zeroable)]
pub struct Vertex(pub [u16; 4]);

impl Vertex {
    pub fn position(self) -> [u16; 3] {
        [self.0[0], self.0[1], self.0[2]]
    }

    pub fn material(self) -> u8 {
        self.0[3] as u8
    }

    pub fn side(self) -> usize {
        (self.0[3] >> 8 & 7) as usize
    }

    /// 3 is open to the sky, 0 is deep in a corner.
    pub fn shade(self) -> u8 {
        (self.0[3] >> 11 & 3) as u8
    }
}

/// Quads, four vertices each. All meshes share one index buffer, which draws
/// 0 1 2 and 2 1 3 of every four.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Mesh {
    pub vertices: Vec<Vertex>,
}

impl Mesh {
    pub fn quads(&self) -> usize {
        self.vertices.len() / 4
    }

    pub fn is_empty(&self) -> bool {
        self.vertices.is_empty()
    }

    /// A flat rectangle. `at` is its lowest corner, and it reaches `size` along
    /// the other two axes, in x, y, z order. `shades` are for the corners at
    /// (0, 0), (1, 0), (0, 1) and (1, 1) of those.
    pub(crate) fn quad(&mut self, side: Side, at: [i32; 3], size: [i32; 2], material: u8, shades: [u8; 4]) {
        let axis = side.axis();
        let (u, v) = ((axis + 1) % 3, (axis + 2) % 3);
        // In x, y, z order rather than turning with the axis
        let swapped = u > v;
        let (u, v) = (u.min(v), u.max(v));
        let corner = |i: usize| {
            let mut p = at;
            p[u] += size[0] * (i as i32 & 1);
            p[v] += size[1] * (i as i32 >> 1);
            let detail = material as u16 | (side as u16) << 8 | (shades[i] as u16) << 11;
            Vertex([p[0] as u16, p[1] as u16, p[2] as u16, detail])
        };
        // Both triangles wind anticlockwise seen from outside
        let order = if side.positive() != swapped { [0, 1, 2, 3] } else { [0, 2, 1, 3] };
        // The seam between the triangles goes along the darker diagonal, or a
        // shaded corner is smeared across the whole face
        let order = if shades[0] + shades[3] > shades[1] + shades[2] {
            [order[1], order[3], order[0], order[2]]
        } else {
            order
        };
        self.vertices.extend(order.map(corner));
    }
}

/// Covers a `w` by `h` grid of faces with as few rectangles as it can find.
/// `None` is no face. Faces only merge when their keys are equal and `flat`
/// says the key looks the same all over.
pub(crate) fn merge<K: Copy + PartialEq>(
    grid: &mut [Option<K>],
    w: usize,
    flat: impl Fn(&K) -> bool,
    mut emit: impl FnMut(K, [i32; 2], [i32; 2]),
) {
    let h = grid.len() / w;
    for y in 0..h {
        let mut x = 0;
        while x < w {
            let Some(key) = grid[y * w + x] else {
                x += 1;
                continue;
            };
            let (mut across, mut down) = (1, 1);
            if flat(&key) {
                while x + across < w && grid[y * w + x + across] == Some(key) {
                    across += 1;
                }
                while y + down < h && grid[(y + down) * w + x..][..across].iter().all(|k| *k == Some(key)) {
                    down += 1;
                }
            }
            for row in 0..down {
                grid[(y + row) * w + x..][..across].fill(None);
            }
            emit(key, [x as i32, y as i32], [across as i32, down as i32]);
            x += across;
        }
    }
}
