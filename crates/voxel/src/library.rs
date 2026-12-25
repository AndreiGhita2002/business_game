//! Structures: models with structure blocks in them, each of which is replaced
//! by a module of the same name, picked at random. A module can have structure
//! blocks of its own.

use std::collections::{BTreeMap, BTreeSet};

use content::Materials;
use glam::{Quat, Vec3};
use sim::{Fnv, Rng};

use crate::{Figure, Module};

/// How far modules can be put inside one another. A module that fits its own
/// structure block would never end otherwise.
pub const MAX_DEPTH: usize = 8;
/// The most models one structure is made of.
pub const MAX_PIECES: usize = 256;

/// One model of a structure and where it goes, in the voxels of the structure
/// and from its origin.
#[derive(Clone, Debug, PartialEq)]
pub struct Piece {
    pub model: String,
    /// The structure block it stands in for. The first piece has none.
    pub block: Option<String>,
    pub at: Vec3,
    pub turn: Quat,
}

/// Which module to use for a name, instead of picking one. For trying things
/// out in the model builder.
pub type Pins = BTreeMap<String, String>;

/// Every model there is, by name.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Library {
    figures: BTreeMap<String, Figure>,
}

impl Library {
    /// The models that come with the game.
    pub fn built_in(materials: &Materials) -> Library {
        let read = |(name, text): &(&str, &str)| {
            let figure = Figure::read(text, materials).unwrap_or_else(|e| panic!("content/models/{name}.ron: {e}"));
            (name.to_string(), figure)
        };
        Library { figures: content::MODELS.iter().map(read).collect() }
    }

    pub fn insert(&mut self, name: &str, figure: Figure) {
        self.figures.insert(name.into(), figure);
    }

    pub fn remove(&mut self, name: &str) -> Option<Figure> {
        self.figures.remove(name)
    }

    pub fn get(&self, name: &str) -> Option<&Figure> {
        self.figures.get(name)
    }

    pub fn iter(&self) -> impl Iterator<Item = (&str, &Figure)> {
        self.figures.iter().map(|(n, f)| (n.as_str(), f))
    }

    /// What can go in place of the structure blocks with this name.
    pub fn modules(&self, block: &str) -> impl Iterator<Item = (&str, &Module)> {
        self.iter().filter_map(move |(n, f)| f.module.as_ref().filter(|m| m.block == block).map(|m| (n, m)))
    }

    /// The names of every structure block that a structure can come to have,
    /// those in its modules included.
    pub fn blocks_in(&self, name: &str) -> BTreeSet<&str> {
        let mut found = BTreeSet::new();
        let mut left = vec![name];
        while let Some(f) = left.pop().and_then(|n| self.get(n)) {
            for b in f.parts().iter().flat_map(|p| &p.blocks) {
                if found.insert(b.name.as_str()) {
                    left.extend(self.modules(&b.name).map(|m| m.0));
                }
            }
        }
        found
    }

    /// How many different structures can come of a model.
    pub fn combinations(&self, name: &str) -> u64 {
        self.count(name, 0, &mut BTreeMap::new())
    }

    fn count<'a>(&'a self, name: &'a str, depth: usize, known: &mut BTreeMap<(&'a str, usize), u64>) -> u64 {
        if let Some(n) = known.get(&(name, depth)) {
            return *n;
        }
        let mut all = 1u64;
        for b in self.get(name).iter().flat_map(|f| f.parts()).flat_map(|p| &p.blocks) {
            let mut here = 0u64;
            if depth < MAX_DEPTH {
                for (module, _) in self.modules(&b.name).filter(|m| m.1.weight > 0) {
                    here = here.saturating_add(self.count(module, depth + 1, known));
                }
            }
            // It stays empty when there is nothing for it, which is one way too
            let empty = b.nothing > 0 || here == 0;
            all = all.saturating_mul(here.saturating_add(empty as u64));
        }
        known.insert((name, depth), all);
        all
    }

    /// Puts a structure together. The same seed always gives the same one, on
    /// every machine, as long as the models are the same.
    ///
    /// Each structure block draws from its own random numbers, so what is
    /// picked for one changes nothing about the next.
    pub fn assemble(&self, name: &str, seed: u64, pins: &Pins) -> Vec<Piece> {
        let mut pieces = Vec::new();
        let first = Piece { model: name.into(), block: None, at: Vec3::ZERO, turn: Quat::IDENTITY };
        self.put(first, seed, 0, 0, pins, &mut pieces);
        pieces
    }

    fn put(&self, piece: Piece, seed: u64, path: u64, depth: usize, pins: &Pins, pieces: &mut Vec<Piece>) {
        if pieces.len() >= MAX_PIECES {
            return;
        }
        let (origin, turned) = (piece.at, piece.turn);
        let figure = self.get(&piece.model);
        pieces.push(piece);
        let Some(figure) = figure.filter(|_| depth < MAX_DEPTH) else { return };
        for (number, (part, i, at, turn)) in figure.blocks().enumerate() {
            let block = &figure.parts()[part].blocks[i];
            let mut inside = Fnv::default();
            inside.word(path);
            inside.word(number as u64 + 1);
            let inside = inside.finish();
            let Some((model, module)) = self.pick(&block.name, block.nothing, seed, inside, pins) else { continue };
            let turn = (turned * turn).normalize();
            let at = origin + turned * at - turn * Vec3::from(module.joint);
            let next = Piece { model: model.into(), block: Some(block.name.clone()), at, turn };
            self.put(next, seed, inside, depth + 1, pins, pieces);
        }
    }

    fn pick(&self, block: &str, nothing: u32, seed: u64, stream: u64, pins: &Pins) -> Option<(&str, &Module)> {
        if let Some(pinned) = pins.get(block).and_then(|p| self.modules(block).find(|m| m.0 == p)) {
            return Some(pinned);
        }
        let all = self.modules(block).fold(nothing, |sum, m| sum.saturating_add(m.1.weight));
        if all == 0 {
            return None;
        }
        let mut drawn = Rng::new(seed, stream).below(all);
        self.modules(block).find(|(_, m)| {
            let this = drawn < m.weight;
            drawn = drawn.saturating_sub(m.weight);
            this
        })
    }

    /// The lowest and the highest corner of what an assembled structure takes
    /// up, in its own voxels.
    pub fn bounds(&self, pieces: &[Piece]) -> (Vec3, Vec3) {
        let mut low = Vec3::INFINITY;
        let mut high = Vec3::NEG_INFINITY;
        for piece in pieces {
            let Some(f) = self.get(&piece.model) else { continue };
            for ((at, turn), part) in f.poses(0.0).into_iter().zip(f.parts()) {
                let size = Vec3::from(part.model.size().map(|v| v as f32));
                for i in 0..8 {
                    let corner = size * Vec3::new((i & 1) as f32, (i >> 1 & 1) as f32, (i >> 2) as f32);
                    let p = piece.at + piece.turn * (at + turn * (corner - part.pivot));
                    (low, high) = (low.min(p), high.max(p));
                }
            }
        }
        if low.x > high.x { (Vec3::ZERO, Vec3::ONE) } else { (low, high) }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{FigurePart, StructureBlock, VoxelModel};
    use content::MaterialId;

    fn cube(size: i32) -> Figure {
        let mut m = VoxelModel::new(size, size, size);
        m.fill([0; 3], [size - 1; 3], MaterialId(1));
        let mut f = Figure::default();
        f.add(FigurePart::new("cube", m, Vec3::ZERO), None).unwrap();
        f
    }

    fn with(mut f: Figure, name: &str, at: [i32; 3], turn: u8, nothing: u32) -> Figure {
        f.part_mut(0).unwrap().blocks.push(StructureBlock { name: name.into(), at, turn, nothing });
        f
    }

    fn module(mut f: Figure, block: &str, weight: u32) -> Figure {
        f.module = Some(Module { weight, ..Module::new(block) });
        f
    }

    /// A base with one of two walls, each with one of three roofs.
    fn houses() -> Library {
        let mut l = Library::default();
        l.insert("house", with(cube(4), "wall", [0, 0, 4], 0, 0));
        l.insert("wall a", module(with(cube(2), "roof", [0, 0, 2], 0, 0), "wall", 1));
        l.insert("wall b", module(with(cube(3), "roof", [0, 0, 3], 0, 0), "wall", 1));
        for r in ["roof a", "roof b", "roof c"] {
            l.insert(r, module(cube(1), "roof", 1));
        }
        l
    }

    fn names(pieces: &[Piece]) -> Vec<&str> {
        pieces.iter().map(|p| p.model.as_str()).collect()
    }

    #[test]
    fn every_combination_turns_up() {
        let l = houses();
        assert_eq!(l.combinations("house"), 6);
        let all: BTreeSet<_> = (0..200).map(|s| names(&l.assemble("house", s, &Pins::new())).join(", ")).collect();
        assert_eq!(all.len(), 6);
        assert_eq!(l.blocks_in("house").into_iter().collect::<Vec<_>>(), ["roof", "wall"]);
        assert_eq!(l.assemble("house", 9, &Pins::new()), l.assemble("house", 9, &Pins::new()));
    }

    /// Two machines that build the same house have to get the same one. If
    /// this changes, so does every structure in every world.
    #[test]
    fn a_seed_keeps_its_structure() {
        let l = houses();
        let picked = |seed| names(&l.assemble("house", seed, &Pins::new()))[1..].join(" ");
        let first: Vec<_> = (1..=4).map(picked).collect();
        assert_eq!(first, PINNED);
    }
    const PINNED: [&str; 4] = ["wall a roof a", "wall b roof b", "wall a roof c", "wall a roof a"];

    #[test]
    fn a_module_lands_with_its_joint_where_the_block_was() {
        let mut l = Library::default();
        l.insert("base", with(cube(4), "arm", [4, 1, 2], 1, 0));
        let mut arm = module(cube(2), "arm", 1);
        arm.module.as_mut().unwrap().joint = [1.5, 0.5, 0.5];
        l.insert("arm", arm);
        let piece = l.assemble("base", 1, &Pins::new()).remove(1);
        let joint = piece.at + piece.turn * Vec3::new(1.5, 0.5, 0.5);
        assert!((joint - Vec3::new(4.5, 1.5, 2.5)).length() < 1e-4);
        // Its other voxel along x is behind it, and a quarter turn left of that
        let other = piece.at + piece.turn * Vec3::new(0.5, 0.5, 0.5);
        assert!((other - Vec3::new(4.5, 0.5, 2.5)).length() < 1e-4);
        let (low, high) = l.bounds(&l.assemble("base", 1, &Pins::new()));
        assert!((low - Vec3::ZERO).length() < 1e-4 && (high - Vec3::new(5.0, 4.0, 4.0)).length() < 1e-4, "{high}");
    }

    #[test]
    fn weights_nothing_and_pins_decide_what_is_picked() {
        let mut l = houses();
        l.insert("wall b", module(cube(3), "wall", 0));
        assert_eq!(l.combinations("house"), 3);
        assert!((0..100).all(|s| l.assemble("house", s, &Pins::new())[1].model == "wall a"));
        let pins = Pins::from([("wall".into(), "wall b".into()), ("roof".into(), "no such".into())]);
        assert_eq!(names(&l.assemble("house", 3, &pins)), ["house", "wall b"]);

        l.insert("house", with(cube(4), "wall", [0, 0, 4], 0, 3));
        assert_eq!(l.combinations("house"), 4);
        let empty = (0..400).filter(|s| l.assemble("house", *s, &Pins::new()).len() == 1).count();
        assert!((250..350).contains(&empty), "three in four, not {empty}");
        l.insert("house", with(cube(4), "chimney", [0, 0, 4], 0, 0));
        assert_eq!((l.assemble("house", 1, &Pins::new()).len(), l.combinations("house")), (1, 1), "nothing fits");
    }

    #[test]
    fn a_module_inside_itself_ends() {
        let mut l = Library::default();
        let f = with(with(cube(2), "branch", [0, 0, 2], 0, 0), "branch", [1, 0, 2], 0, 0);
        l.insert("tree", module(f, "branch", 1));
        assert_eq!(l.assemble("tree", 1, &Pins::new()).len(), MAX_PIECES);
        assert_eq!(l.combinations("tree"), 1);
        assert!(l.assemble("no such", 1, &Pins::new()).len() == 1);
    }

    #[test]
    fn the_structures_that_come_with_the_game_are_whole() {
        let l = Library::built_in(&Materials::built_in());
        for (name, _) in l.iter() {
            for block in l.blocks_in(name) {
                assert!(l.modules(block).count() > 0, "{name}: nothing fits \"{block}\"");
            }
        }
    }
}
