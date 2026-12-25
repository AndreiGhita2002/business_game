use std::collections::BTreeMap;
use std::f32::consts::FRAC_PI_2;
use std::fmt;

use content::{MaterialId, Materials};
use glam::{EulerRot, Quat, Vec3};
use serde::{Deserialize, Serialize};

use crate::{VoxelHit, VoxelModel};

pub const MAX_PARTS: usize = 64;
/// How many structure blocks a part can have.
pub const MAX_BLOCKS: usize = 64;
/// How big a model's voxels can be, where 1 is the size of the ground's.
pub const VOXEL_SIZES: std::ops::RangeInclusive<f32> = 0.125..=4.0;
/// The most that a weight can be.
pub const MAX_WEIGHT: u32 = 1000;

/// A model made of parts that hang on one another: a car and its wheels.
#[derive(Clone, Debug, PartialEq)]
pub struct Figure {
    /// How big one of its voxels is in the world. What is put in its structure
    /// blocks takes the same size, whatever its own is.
    pub voxel_size: f32,
    /// Set for what goes in place of a structure block
    pub module: Option<Module>,
    /// A part always comes after the one it hangs on
    parts: Vec<FigurePart>,
    /// The same shape under another name, with some materials swapped
    pub variants: BTreeMap<String, BTreeMap<String, String>>,
}

impl Default for Figure {
    fn default() -> Figure {
        Figure { voxel_size: 1.0, module: None, parts: vec![], variants: BTreeMap::new() }
    }
}

/// What makes a model one of those that a structure block is replaced with.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Module {
    /// The name on the structure blocks it can replace
    pub block: String,
    /// How often it is picked, against the others for that name. At 0 never.
    #[serde(default = "one")]
    pub weight: u32,
    /// The middle of the voxel that lands where the structure block was, from
    /// the figure's origin
    #[serde(default = "first_voxel")]
    pub joint: [f32; 3],
}

fn one() -> u32 {
    1
}

fn first_voxel() -> [f32; 3] {
    [0.5; 3]
}

impl Module {
    pub fn new(block: &str) -> Module {
        Module { block: block.into(), weight: one(), joint: first_voxel() }
    }
}

/// A place in a model where one of several others goes when it is built.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct StructureBlock {
    /// Any module with this name can go here
    pub name: String,
    /// Which voxel of the part it is. May be outside the part's box.
    pub at: [i32; 3],
    /// Quarter turns to the left that the module gets
    #[serde(default)]
    pub turn: u8,
    /// How often nothing goes here, against the weights of the modules
    #[serde(default)]
    pub nothing: u32,
}

#[derive(Clone, Debug, PartialEq)]
pub struct FigurePart {
    pub name: String,
    pub model: VoxelModel,
    /// The point of the model that the part is placed and turned by
    pub pivot: Vec3,
    /// The part this one hangs on
    parent: Option<usize>,
    /// Where the pivot goes, from the parent's pivot and turned with it
    pub at: Vec3,
    pub turn: Quat,
    /// Rolls about its own y axis as the vehicle moves
    pub wheel: bool,
    pub blocks: Vec<StructureBlock>,
}

impl FigurePart {
    pub fn new(name: &str, model: VoxelModel, pivot: Vec3) -> FigurePart {
        FigurePart {
            name: name.into(),
            model,
            pivot,
            parent: None,
            at: Vec3::ZERO,
            turn: Quat::IDENTITY,
            wheel: false,
            blocks: vec![],
        }
    }

    /// Another box round the same voxels, which stay where they are in the
    /// world. `by` is how far they move in the box.
    pub fn rebox(&mut self, size: [i32; 3], by: [i32; 3]) {
        self.model = self.model.resized(size, by);
        self.pivot += Vec3::from(by.map(|v| v as f32));
        for b in &mut self.blocks {
            b.at = std::array::from_fn(|a| b.at[a] + by[a]);
        }
    }

    pub fn parent(&self) -> Option<usize> {
        self.parent
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ModelError(pub String);

impl fmt::Display for ModelError {
    fn fmt(&self, f: &mut fmt::Formatter) -> fmt::Result {
        f.write_str(&self.0)
    }
}
impl std::error::Error for ModelError {}

fn wrong<T>(what: impl Into<String>) -> Result<T, ModelError> {
    Err(ModelError(what.into()))
}

/// The file: text, a character a voxel, so that a change to a model can be
/// read in a diff.
#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct File {
    #[serde(default = "ordinary_size")]
    voxel_size: f32,
    #[serde(default)]
    module: Option<Module>,
    #[serde(default)]
    variants: BTreeMap<String, BTreeMap<String, String>>,
    parts: Vec<FilePart>,
}

fn ordinary_size() -> f32 {
    1.0
}

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct FilePart {
    name: String,
    /// By number, counted from 0
    #[serde(default)]
    parent: Option<usize>,
    pivot: [f32; 3],
    #[serde(default)]
    at: [f32; 3],
    /// Degrees about z, then y, then x
    #[serde(default)]
    turn: [f32; 3],
    #[serde(default)]
    wheel: bool,
    #[serde(default)]
    blocks: Vec<StructureBlock>,
    materials: BTreeMap<char, String>,
    /// From the bottom up. In each, rows along y, and in each row voxels along
    /// x. A full stop is air.
    layers: Vec<Vec<String>>,
}

const AIR: char = '.';
const LETTERS: &str = "abcdefghijklmnopqrstuvwxyzABCDEFGHIJKLMNOPQRSTUVWXYZ0123456789";

fn letter(i: usize) -> char {
    // Enough letters for any sane model, and then the next few thousand after
    LETTERS.chars().nth(i).unwrap_or_else(|| char::from_u32(0x4e00 + i as u32).unwrap())
}

impl Figure {
    pub fn parts(&self) -> &[FigurePart] {
        &self.parts
    }

    /// Anything about a part but what it hangs on can be changed freely.
    pub fn part_mut(&mut self, i: usize) -> Option<&mut FigurePart> {
        self.parts.get_mut(i)
    }

    /// Adds a part, hung on another. Says which number it got.
    pub fn add(&mut self, mut part: FigurePart, parent: Option<usize>) -> Result<usize, ModelError> {
        if self.parts.len() >= MAX_PARTS {
            return wrong(format!("a model has at most {MAX_PARTS} parts"));
        }
        if parent.is_some_and(|p| p >= self.parts.len()) {
            return wrong("there is no such part to hang it on");
        }
        part.parent = parent;
        self.parts.push(part);
        Ok(self.parts.len() - 1)
    }

    /// Whether `part` is `other`, or hangs on it however indirectly.
    pub fn hangs_on(&self, part: usize, other: usize) -> bool {
        let mut at = Some(part);
        while let Some(i) = at {
            if i == other {
                return true;
            }
            at = self.parts[i].parent;
        }
        false
    }

    /// Takes a part away, and everything that hangs on it.
    pub fn remove(&mut self, part: usize) {
        let gone: Vec<bool> = (0..self.parts.len()).map(|i| self.hangs_on(i, part)).collect();
        let order: Vec<usize> = (0..self.parts.len()).filter(|i| !gone[*i]).collect();
        self.reorder(&order);
    }

    /// Hangs a part on another without moving it. Refused when that would hang
    /// it on itself.
    pub fn hang(&mut self, part: usize, on: Option<usize>) -> Result<usize, ModelError> {
        if part >= self.parts.len() || on.is_some_and(|p| p >= self.parts.len()) {
            return wrong("there is no such part");
        }
        if on.is_some_and(|p| self.hangs_on(p, part)) {
            return wrong("a part cannot hang on itself");
        }
        let poses = self.poses(0.0);
        let (at, turn) = poses[part];
        let (parent_at, parent_turn) = on.map_or((Vec3::ZERO, Quat::IDENTITY), |p| poses[p]);
        let back = parent_turn.inverse();
        self.parts[part].at = back * (at - parent_at);
        self.parts[part].turn = (back * turn).normalize();
        self.parts[part].parent = on;
        // Parents first again
        let mut order: Vec<usize> = Vec::new();
        while order.len() < self.parts.len() {
            for (i, p) in self.parts.iter().enumerate() {
                let ready = p.parent.is_none_or(|p| order.contains(&p));
                if ready && !order.contains(&i) {
                    order.push(i);
                }
            }
        }
        self.reorder(&order);
        Ok(order.iter().position(|i| *i == part).unwrap())
    }

    fn reorder(&mut self, order: &[usize]) {
        let new = |old: usize| order.iter().position(|i| *i == old);
        self.parts = order
            .iter()
            .map(|i| {
                let mut p = self.parts[*i].clone();
                p.parent = p.parent.and_then(new);
                p
            })
            .collect();
    }

    /// Where every part's pivot is and how it is turned, from the figure's own
    /// origin.
    pub fn poses(&self, rolled: f32) -> Vec<(Vec3, Quat)> {
        let mut out: Vec<(Vec3, Quat)> = Vec::with_capacity(self.parts.len());
        for p in &self.parts {
            let (at, turn) = p.parent.map_or((Vec3::ZERO, Quat::IDENTITY), |i| out[i]);
            let own = if p.wheel { p.turn * Quat::from_rotation_y(rolled) } else { p.turn };
            out.push((at + turn * p.at, turn * own));
        }
        out
    }

    /// Every structure block: its part, its number there, the middle of it in
    /// the figure's space and how what goes there is turned.
    pub fn blocks(&self) -> impl Iterator<Item = (usize, usize, Vec3, Quat)> {
        self.poses(0.0).into_iter().zip(&self.parts).enumerate().flat_map(|(part, ((at, turn), p))| {
            p.blocks.iter().enumerate().map(move |(i, b)| {
                let middle = Vec3::from(b.at.map(|v| v as f32 + 0.5));
                let quarter = Quat::from_rotation_z(b.turn as f32 * FRAC_PI_2);
                (part, i, at + turn * (middle - p.pivot), turn * quarter)
            })
        })
    }

    /// The first part and voxel along a ray in the figure's space.
    pub fn cast(&self, origin: Vec3, direction: Vec3) -> Option<(usize, VoxelHit)> {
        let hits = self.poses(0.0).into_iter().zip(&self.parts).enumerate().filter_map(|(i, ((at, turn), p))| {
            let back = turn.inverse();
            p.model.cast(back * (origin - at) + p.pivot, back * direction).map(|h| (i, h))
        });
        hits.min_by(|a, b| a.1.t.total_cmp(&b.1.t))
    }

    /// With the materials of a variant swapped in.
    pub fn repainted(&self, swaps: &BTreeMap<String, String>, materials: &Materials) -> Figure {
        let swaps: Vec<_> = swaps.iter().filter_map(|(a, b)| Some((materials.find(a)?, materials.find(b)?))).collect();
        let mut out = self.clone();
        for part in &mut out.parts {
            for p in part.model.positions() {
                if let Some((_, to)) = swaps.iter().find(|(from, _)| *from == part.model.get(p)) {
                    part.model.set(p, *to);
                }
            }
        }
        out
    }

    pub fn write(&self, materials: &Materials) -> String {
        let names: BTreeMap<MaterialId, &str> = materials.iter().map(|(id, m)| (id, m.name.as_str())).collect();
        let parts = self.parts.iter().map(|p| {
            let mut letters = BTreeMap::<MaterialId, char>::new();
            let [w, d, h] = p.model.size();
            let mut voxel = |at| {
                let m = p.model.get(at);
                if m.is_air() || !names.contains_key(&m) {
                    return AIR;
                }
                let next = letters.len();
                *letters.entry(m).or_insert_with(|| letter(next))
            };
            let layers: Vec<Vec<String>> =
                (0..h).map(|z| (0..d).map(|y| (0..w).map(|x| voxel([x, y, z])).collect()).collect()).collect();
            let (z, y, x) = p.turn.to_euler(EulerRot::ZYX);
            FilePart {
                name: p.name.clone(),
                parent: p.parent,
                pivot: p.pivot.to_array(),
                at: p.at.to_array(),
                // The nought makes one out of a -0
                turn: [x, y, z].map(|v| (v.to_degrees() * 1000.0).round() / 1000.0 + 0.0),
                wheel: p.wheel,
                blocks: p.blocks.clone(),
                materials: letters.into_iter().map(|(id, c)| (c, names[&id].to_string())).collect(),
                layers,
            }
        });
        let file = File {
            voxel_size: self.voxel_size,
            module: self.module.clone(),
            variants: self.variants.clone(),
            parts: parts.collect(),
        };
        ron::ser::to_string_pretty(&file, ron::ser::PrettyConfig::new().depth_limit(5)).expect("a model can be written")
    }

    pub fn read(text: &str, materials: &Materials) -> Result<Figure, ModelError> {
        let file: File = ron::from_str(text).map_err(|e| ModelError(e.to_string()))?;
        let File { voxel_size, module, variants, parts } = file;
        if !VOXEL_SIZES.contains(&voxel_size) {
            return wrong(format!("voxel_size goes from {} to {}", VOXEL_SIZES.start(), VOXEL_SIZES.end()));
        }
        if let Some(m) = &module {
            if m.joint.iter().any(|v| !v.is_finite() || v.abs() > 10_000.0) || m.weight > MAX_WEIGHT {
                return wrong("module: a number is out of range");
            }
            if m.block.is_empty() {
                return wrong("module: the structure block it is for needs a name");
            }
        }
        let mut figure = Figure { voxel_size, module, variants, parts: vec![] };
        if parts.is_empty() {
            return wrong("a model needs at least one part");
        }
        for swaps in figure.variants.values() {
            if let Some(name) = swaps.iter().flat_map(|(a, b)| [a, b]).find(|n| materials.find(n).is_none()) {
                return wrong(format!("there is no material \"{name}\""));
            }
        }
        for p in parts {
            let bad = |what: String| wrong(format!("part \"{}\": {what}", p.name));
            let numbers = [p.pivot, p.at, p.turn];
            if numbers.iter().flatten().any(|v| !v.is_finite() || v.abs() > 10_000.0) {
                return bad("a number is out of range".into());
            }
            if p.blocks.len() > MAX_BLOCKS {
                return bad(format!("at most {MAX_BLOCKS} structure blocks"));
            }
            for b in &p.blocks {
                let far = b.at.iter().any(|v| !(-512..=512).contains(v));
                if b.name.is_empty() || far || b.turn > 3 || b.nothing > MAX_WEIGHT {
                    return bad(format!("structure block \"{}\": no name, or a number is out of range", b.name));
                }
            }
            let mut ids = BTreeMap::new();
            for (c, name) in &p.materials {
                match materials.find(name) {
                    Some(id) => ids.insert(*c, id),
                    None => return bad(format!("there is no material \"{name}\"")),
                };
            }
            let depth = p.layers.first().map_or(0, Vec::len);
            let width = p.layers.first().and_then(|l| l.first()).map_or(0, |r| r.chars().count());
            let size = [width, depth, p.layers.len()];
            if size.iter().any(|s| !(1..=256).contains(s)) {
                return bad("every side has to be between 1 and 256 voxels".into());
            }
            let mut model = VoxelModel::new(size[0] as i32, size[1] as i32, size[2] as i32);
            for (z, layer) in p.layers.iter().enumerate() {
                if layer.len() != depth {
                    return bad(format!("layer {z} has {} rows, not {depth}", layer.len()));
                }
                for (y, row) in layer.iter().enumerate() {
                    if row.chars().count() != width {
                        return bad(format!("layer {z}, row {y} is not {width} long"));
                    }
                    for (x, c) in row.chars().enumerate().filter(|(_, c)| *c != AIR) {
                        let Some(id) = ids.get(&c) else {
                            return bad(format!("'{c}' stands for no material"));
                        };
                        model.set([x as i32, y as i32, z as i32], *id);
                    }
                }
            }
            let [x, y, z] = p.turn.map(f32::to_radians);
            let part = FigurePart {
                at: Vec3::from(p.at),
                turn: Quat::from_euler(EulerRot::ZYX, z, y, x),
                wheel: p.wheel,
                blocks: p.blocks,
                ..FigurePart::new(&p.name, model, Vec3::from(p.pivot))
            };
            // Only on an earlier part, which rules out going in circles
            figure.add(part, p.parent)?;
        }
        Ok(figure)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn cube(name: &str) -> FigurePart {
        let mut m = VoxelModel::new(2, 2, 2);
        m.fill([0; 3], [1; 3], MaterialId(3));
        FigurePart::new(name, m, Vec3::ONE)
    }

    /// base, with an arm turned a quarter to the left, with a hand on that.
    fn arm() -> Figure {
        let mut f = Figure::default();
        f.add(cube("base"), None).unwrap();
        let turn = Quat::from_rotation_z(FRAC_PI_2);
        f.add(FigurePart { at: Vec3::new(5.0, 0.0, 0.0), turn, ..cube("arm") }, Some(0)).unwrap();
        f.add(FigurePart { at: Vec3::new(3.0, 0.0, 1.0), ..cube("hand") }, Some(1)).unwrap();
        f
    }

    fn close(a: Vec3, b: Vec3) -> bool {
        (a - b).length() < 1e-4
    }

    #[test]
    fn a_part_moves_and_turns_with_what_it_hangs_on() {
        let f = arm();
        assert!(close(f.poses(0.0)[2].0, Vec3::new(5.0, 3.0, 1.0)));
        assert!(close(f.poses(0.0)[2].1 * Vec3::X, Vec3::Y));
    }

    #[test]
    fn hanging_a_part_elsewhere_leaves_it_where_it_is() {
        let mut f = arm();
        let before = f.poses(0.0)[2];
        for on in [Some(0), None, Some(1)] {
            let hand = f.hang(2, on).unwrap();
            assert_eq!(f.parts()[hand].name, "hand");
            assert!(close(f.poses(0.0)[hand].0, before.0));
            assert!(close(f.poses(0.0)[hand].1 * Vec3::X, before.1 * Vec3::X));
        }
        assert!(f.hang(0, Some(2)).is_err(), "in a circle");
        assert!(f.hang(0, Some(0)).is_err() && f.hang(9, None).is_err());
        // Hung on one that came after it, it moves behind that one
        let mut f = arm();
        f.add(cube("late"), None).unwrap();
        let moved = f.hang(0, Some(3)).unwrap();
        assert!(f.parts()[moved].parent().unwrap() < moved);
        assert!(f.parts().iter().enumerate().all(|(i, p)| p.parent().is_none_or(|p| p < i)));
    }

    #[test]
    fn removing_a_part_takes_what_hangs_on_it() {
        let mut f = arm();
        f.add(cube("other"), Some(0)).unwrap();
        f.remove(1);
        let names: Vec<_> = f.parts().iter().map(|p| (p.name.as_str(), p.parent())).collect();
        assert_eq!(names, [("base", None), ("other", Some(0))]);
    }

    #[test]
    fn a_ray_finds_the_nearest_part() {
        let f = arm();
        let (part, hit) = f.cast(Vec3::new(5.0, 20.0, 1.0), -Vec3::Y).unwrap();
        assert!(part == 2 && (hit.t - 16.0).abs() < 1e-3);
        assert!(f.cast(Vec3::new(5.0, 20.0, 9.0), -Vec3::Y).is_none());
    }

    #[test]
    fn only_wheels_roll() {
        let mut f = arm();
        f.part_mut(2).unwrap().wheel = true;
        let (still, rolled) = (f.poses(0.0), f.poses(1.0));
        assert_eq!(still[1], rolled[1]);
        assert_ne!(still[2].1, rolled[2].1);
        assert_eq!(still[2].0, rolled[2].0);
    }

    #[test]
    fn written_and_read_it_is_the_same() {
        let materials = Materials::built_in();
        let mut f = arm();
        f.variants.insert("mossy".into(), [("Grass".into(), "Moss".into())].into());
        f.voxel_size = 0.5;
        f.module = Some(Module { weight: 3, joint: [1.5, -2.5, 0.5], ..Module::new("arms") });
        let block = StructureBlock { name: "hat".into(), at: [0, -1, 2], turn: 3, nothing: 2 };
        f.part_mut(1).unwrap().blocks.push(block);
        let text = f.write(&materials);
        let back = Figure::read(&text, &materials).unwrap();
        assert_eq!(back.write(&materials), text);
        assert_eq!((&back.variants, back.voxel_size, &back.module), (&f.variants, 0.5, &f.module));
        for (a, b) in f.parts().iter().zip(back.parts()) {
            assert_eq!((&a.name, &a.model, a.parent, a.pivot, a.at), (&b.name, &b.model, b.parent, b.pivot, b.at));
            assert!(a.turn.angle_between(b.turn) < 1e-3);
            assert_eq!(a.blocks, b.blocks);
        }
        let mossy = back.repainted(&f.variants["mossy"], &materials);
        assert_eq!(mossy.parts()[0].model.get([0; 3]), materials.need("Moss"));
    }

    #[test]
    fn the_models_that_come_with_the_game_are_good() {
        for (name, text) in content::MODELS.iter().copied() {
            Figure::read(text, &Materials::built_in()).unwrap_or_else(|e| panic!("{name}: {e}"));
        }
    }

    #[test]
    fn mistakes_are_explained() {
        let materials = Materials::built_in();
        let why = |part: &str| Figure::read(&format!("(parts: [({part})])"), &materials).unwrap_err().0;
        let base = "name: \"x\", pivot: (0, 0, 0), materials: {'a': \"Rock\"}";
        assert!(why(&format!("{base}, layers: [[\"a.\", \"a\"]]")).contains("row 1"));
        assert!(why(&format!("{base}, layers: [[\"ab\"]]")).contains("'b'"));
        assert!(why(&format!("{base}, layers: []")).contains("256"));
        assert!(why(&format!("{base}, parent: Some(0), layers: [[\"a\"]]")).contains("no such part"));
        assert!(
            why("name: \"x\", pivot: (0, 0, 0), materials: {'a': \"Cheese\"}, layers: [[\"a\"]]").contains("Cheese")
        );
        let block = |b: &str| why(&format!("{base}, blocks: [({b})], layers: [[\"a\"]]"));
        assert!(block("name: \"\", at: (0, 0, 0)").contains("no name"));
        assert!(block("name: \"roof\", at: (0, 0, 0), turn: 4").contains("\"roof\""));
        let whole = |extra: &str| Figure::read(&format!("({extra}, parts: [])"), &materials).unwrap_err().0;
        assert!(whole("voxel_size: 0.0").contains("voxel_size") && whole("voxel_size: NaN").contains("voxel_size"));
        assert!(whole("module: Some((block: \"\"))").contains("needs a name"));
        assert!(Figure::read("(parts: [])", &materials).is_err());
    }

    #[test]
    fn damaged_files_never_panic() {
        let materials = Materials::built_in();
        let text = arm().write(&materials).into_bytes();
        let mut rng = sim::Rng::new(3, 3);
        for _ in 0..3000 {
            let mut t = text.clone();
            for _ in 0..=rng.below(3) {
                let i = rng.below(t.len() as u32) as usize;
                t[i] = 32 + rng.below(95) as u8;
            }
            t.truncate(t.len() - rng.below(2) as usize * rng.below(t.len() as u32) as usize);
            let _ = Figure::read(&String::from_utf8_lossy(&t), &materials);
        }
    }
}
