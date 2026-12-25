use std::collections::BTreeMap;

use bytemuck::{Pod, Zeroable};
use content::Materials;
use glam::{Quat, Vec3};
use sim::PlantSpecies;
use voxel::{Figure, Library, Mesh, Piece, Pins, Vertex, VoxelModel};

/// How many models there are of plants, which come first.
pub(crate) const PLANTS: u32 = PlantSpecies::ALL.len() as u32 * PLANT_VARIANTS;
/// How many models each species of plant has.
pub const PLANT_VARIANTS: u32 = 4;
/// Every model in its own size, and in voxels twice and four times as big.
const DETAILS: usize = 3;
/// The most quads any mesh is drawn with. No sane model comes near it.
pub(crate) const MOST_QUADS: usize = 1 << 17;

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub struct ModelId(u32);

/// One model somewhere in the world, as the GPU reads it.
#[repr(C)]
#[derive(Clone, Copy, Debug, PartialEq, Pod, Zeroable)]
pub struct Placed {
    /// Where the model's own corner goes, and how much it gives in the wind
    at: [f32; 4],
    turn: [f32; 4],
    /// How big a voxel is
    size: f32,
}

struct Model {
    /// Where each detail's quads are in the shared vertex buffer
    details: [(i32, u32); DETAILS],
    pivot: Vec3,
    /// Half of its size
    middle: Vec3,
    radius: f32,
}

impl ModelId {
    pub(crate) fn index(self) -> usize {
        self.0 as usize
    }
}

/// Every model there is, in one vertex buffer.
pub struct ModelStore {
    models: Vec<Model>,
    vertices: Vec<Vertex>,
    library: Library,
    /// The library's figures and their variants
    figures: BTreeMap<String, Shown>,
    /// How many of the models and vertices are plants, which come first
    plants: (usize, usize),
}

/// A figure and the model each of its parts became.
struct Shown {
    figure: Figure,
    /// Of every part. Kept, as making them takes much longer than copying them
    meshes: Vec<Meshed>,
    models: Vec<ModelId>,
}

impl Shown {
    fn new(figure: Figure) -> Shown {
        let meshes = figure.parts().iter().map(|p| Meshed::new(&p.model)).collect();
        Shown { figure, meshes, models: vec![] }
    }
}

/// A model's quads, one detail after the other.
struct Meshed {
    vertices: Vec<Vertex>,
    /// The first vertex and the number of indices of each
    details: [(i32, u32); DETAILS],
}

impl Meshed {
    fn new(whole: &VoxelModel) -> Meshed {
        let mut model = whole.clone();
        let mut scale = 1;
        let volume = whole.volume();
        let mut last = (0, 0);
        let mut all = Vec::new();
        let details = std::array::from_fn(|_| {
            // Thin things such as a cactus's arms fall through a coarser grid.
            // What would lose much of itself is left as it was.
            if model.volume() * scale as usize * (scale * scale) as usize * 4 < volume * 3 {
                return last;
            }
            let Mesh { mut vertices } = model.mesh(scale);
            vertices.truncate(MOST_QUADS * 4);
            let place = (all.len() as i32, vertices.len() as u32 / 4 * 6);
            all.extend(vertices);
            model = model.coarser();
            scale *= 2;
            last = place;
            place
        });
        Meshed { vertices: all, details }
    }
}

impl ModelStore {
    pub fn new(materials: &Materials) -> ModelStore {
        let library = Library::built_in(materials);
        let mut store =
            ModelStore { models: vec![], vertices: vec![], library, figures: BTreeMap::new(), plants: (0, 0) };
        for species in PlantSpecies::ALL {
            for variant in 0..PLANT_VARIANTS {
                let plant = voxel::plant(species, variant, materials);
                store.add(&Meshed::new(&plant.model), plant.model.size(), plant.pivot);
            }
        }
        store.plants = (store.models.len(), store.vertices.len());
        store.show_library(materials);
        store
    }

    /// Every figure there is, as they were made.
    pub fn library(&self) -> &Library {
        &self.library
    }

    pub(crate) fn set_library(&mut self, library: Library, materials: &Materials) {
        self.library = library;
        self.show_library(materials);
    }

    fn show_library(&mut self, materials: &Materials) {
        self.figures.clear();
        let library = std::mem::take(&mut self.library);
        library.iter().for_each(|(name, figure)| self.show(name, figure, materials));
        self.library = library;
        self.gather();
    }

    /// With its variants, but where the figure itself goes by one of their
    /// names, that comes first.
    fn show(&mut self, name: &str, figure: &Figure, materials: &Materials) {
        for (variant, swaps) in &figure.variants {
            self.figures.insert(variant.clone(), Shown::new(figure.repainted(swaps, materials)));
        }
        self.figures.insert(name.into(), Shown::new(figure.clone()));
    }

    /// Adds a figure and its variants, in place of any that had their names.
    pub(crate) fn insert(&mut self, name: &str, figure: Figure, materials: &Materials) {
        self.show(name, &figure, materials);
        self.library.insert(name, figure);
        self.gather();
    }

    /// Takes a figure away, and its variants.
    pub(crate) fn remove(&mut self, name: &str) {
        let Some(gone) = self.library.remove(name) else { return };
        gone.variants.keys().map(String::as_str).chain([name]).for_each(|n| {
            self.figures.remove(n);
        });
        self.gather();
    }

    /// Puts every figure's quads in the one buffer again, which leaves no holes.
    fn gather(&mut self) {
        self.models.truncate(self.plants.0);
        self.vertices.truncate(self.plants.1);
        let mut figures = std::mem::take(&mut self.figures);
        for shown in figures.values_mut() {
            let parts = shown.meshes.iter().zip(shown.figure.parts());
            shown.models = parts.map(|(mesh, p)| self.add(mesh, p.model.size(), p.pivot)).collect();
        }
        self.figures = figures;
    }

    fn add(&mut self, mesh: &Meshed, size: [i32; 3], pivot: Vec3) -> ModelId {
        let first = self.vertices.len() as i32;
        self.vertices.extend(&mesh.vertices);
        let details = mesh.details.map(|(at, indices)| (first + at, indices));
        let size = Vec3::from(size.map(|v| v as f32));
        self.models.push(Model { details, pivot, middle: size / 2.0, radius: size.length() });
        ModelId(self.models.len() as u32 - 1)
    }

    pub(crate) fn vertices(&self) -> &[Vertex] {
        &self.vertices
    }

    pub(crate) fn radius(&self, id: ModelId) -> f32 {
        self.models[id.0 as usize].radius
    }

    /// The middle of every plant, and how far its corners are from there.
    pub(crate) fn plants(&self) -> impl Iterator<Item = (Vec3, f32)> {
        self.models[..PLANTS as usize].iter().map(|m| (m.middle, m.radius / 2.0))
    }

    /// A model in its own size: its first vertex and the number of indices.
    pub(crate) fn whole(&self, index: usize) -> (i32, u32) {
        self.models[index].details[0]
    }

    /// The first vertex and the number of indices for how far away it is.
    /// Both in the model's own voxels.
    pub(crate) fn detail(&self, id: ModelId, distance: f32) -> (i32, u32) {
        let radius = self.models[id.0 as usize].radius;
        let detail = if distance < 260.0 + radius * 4.0 {
            0
        } else if distance < 720.0 + radius * 8.0 {
            1
        } else {
            2
        };
        self.models[id.0 as usize].details[detail]
    }

    pub fn plant(species: PlantSpecies, variant: u8) -> ModelId {
        ModelId(species as u32 * PLANT_VARIANTS + variant as u32 % PLANT_VARIANTS)
    }

    fn shown(&self, name: &str) -> &Shown {
        let odd = || self.figures.get("car.yellow").or_else(|| self.figures.values().next());
        self.figures.get(name).or_else(odd).expect("a game has models")
    }

    /// An unknown name gets a car, so that a missing model shows as something
    /// odd rather than as nothing.
    pub fn figure(&self, name: &str) -> &Figure {
        &self.shown(name).figure
    }

    /// `at` is where the model's pivot goes.
    pub fn place(&self, id: ModelId, at: Vec3, turn: Quat, give: f32) -> Placed {
        self.place_sized(id, at, turn, give, 1.0)
    }

    fn place_sized(&self, id: ModelId, at: Vec3, turn: Quat, give: f32, size: f32) -> Placed {
        let corner = at - turn * self.models[id.0 as usize].pivot * size;
        Placed { at: corner.extend(give).to_array(), turn: turn.to_array(), size }
    }

    /// Every part of a named figure standing at `at`, its wheels turned
    /// `rolled` radians. Its structure blocks are left empty.
    pub fn place_figure(
        &self,
        name: &str,
        at: Vec3,
        turn: Quat,
        rolled: f32,
    ) -> impl Iterator<Item = (ModelId, Placed)> {
        self.place_as(name, at, turn, rolled, self.shown(name).figure.voxel_size)
    }

    /// The same with voxels of another size than the figure asks for.
    pub fn place_as(
        &self,
        name: &str,
        at: Vec3,
        turn: Quat,
        rolled: f32,
        size: f32,
    ) -> impl Iterator<Item = (ModelId, Placed)> {
        let shown = self.shown(name);
        let poses = shown.figure.poses(rolled).into_iter();
        poses
            .zip(&shown.models)
            .map(move |((p, t), id)| (*id, self.place_sized(*id, at + turn * p * size, turn * t, 0.0, size)))
    }

    /// Every piece of an assembled structure, its origin at `at`.
    pub fn place_pieces(
        &self,
        pieces: &[Piece],
        at: Vec3,
        turn: Quat,
        size: f32,
    ) -> impl Iterator<Item = (ModelId, Placed)> {
        pieces.iter().flat_map(move |p| self.place_as(&p.model, at + turn * p.at * size, turn * p.turn, 0.0, size))
    }

    /// A structure put together from this seed.
    pub fn place_structure(&self, name: &str, seed: u64, at: Vec3, turn: Quat) -> Vec<(ModelId, Placed)> {
        let pieces = self.library.assemble(name, seed, &Pins::new());
        self.place_pieces(&pieces, at, turn, self.figure(name).voxel_size).collect()
    }
}

impl Placed {
    pub(crate) fn position(&self) -> Vec3 {
        Vec3::from_slice(&self.at)
    }

    pub(crate) fn size(&self) -> f32 {
        self.size
    }
}
