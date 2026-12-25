use std::collections::BTreeMap;

use bytemuck::{Pod, Zeroable};
use content::Materials;
use glam::{Quat, Vec3};
use sim::PlantSpecies;
use voxel::{Figure, Mesh, Part, Vertex};

/// How many models there are of plants, which come first.
pub(crate) const PLANTS: u32 = PlantSpecies::ALL.len() as u32 * PLANT_VARIANTS;
/// How many models each species of plant has.
pub const PLANT_VARIANTS: u32 = 4;
/// Every model in its own size, and in voxels twice and four times as big.
const DETAILS: usize = 3;

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub struct ModelId(u32);

/// One model somewhere in the world, as the GPU reads it.
#[repr(C)]
#[derive(Clone, Copy, Debug, PartialEq, Pod, Zeroable)]
pub struct Placed {
    /// Where the model's own corner goes, and how much it gives in the wind
    at: [f32; 4],
    turn: [f32; 4],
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
    figures: BTreeMap<String, Shown>,
    /// How many of the models and vertices are plants, which come first
    plants: (usize, usize),
}

/// A figure and the model each of its parts became.
struct Shown {
    figure: Figure,
    models: Vec<ModelId>,
}

impl ModelStore {
    pub fn new(materials: &Materials) -> ModelStore {
        let mut store = ModelStore { models: vec![], vertices: vec![], figures: BTreeMap::new(), plants: (0, 0) };
        for species in PlantSpecies::ALL {
            for variant in 0..PLANT_VARIANTS {
                let plant = voxel::plant(species, variant, materials);
                store.add(&plant);
            }
        }
        store.plants = (store.models.len(), store.vertices.len());
        for (name, text) in content::MODELS {
            let figure = Figure::read(text, materials).unwrap_or_else(|e| panic!("content/models/{name}.ron: {e}"));
            store.insert(name, figure, materials);
        }
        store
    }

    /// Adds a figure and its variants, in place of any that had their names.
    pub(crate) fn insert(&mut self, name: &str, figure: Figure, materials: &Materials) {
        for (variant, swaps) in &figure.variants {
            let painted = figure.repainted(swaps, materials);
            self.figures.insert(variant.clone(), Shown { figure: painted, models: vec![] });
        }
        self.figures.insert(name.into(), Shown { figure, models: vec![] });
        // All of them again: there are few, and it leaves no holes
        self.models.truncate(self.plants.0);
        self.vertices.truncate(self.plants.1);
        let mut figures = std::mem::take(&mut self.figures);
        for shown in figures.values_mut() {
            let parts = shown.figure.parts().iter();
            shown.models = parts.map(|p| self.add(&Part { model: p.model.clone(), pivot: p.pivot })).collect();
        }
        self.figures = figures;
    }

    fn add(&mut self, part: &Part) -> ModelId {
        let mut model = part.model.clone();
        let mut scale = 1;
        let whole = part.model.volume();
        let mut last = (0, 0);
        let details = std::array::from_fn(|_| {
            // Thin things such as a cactus's arms fall through a coarser grid.
            // What would lose much of itself is left as it was.
            if model.volume() * scale as usize * (scale * scale) as usize * 4 < whole * 3 {
                return last;
            }
            let Mesh { vertices } = model.mesh(scale);
            let place = (self.vertices.len() as i32, vertices.len() as u32 / 4 * 6);
            self.vertices.extend(vertices);
            model = model.coarser();
            scale *= 2;
            last = place;
            place
        });
        let size = Vec3::from(part.model.size().map(|v| v as f32));
        self.models.push(Model { details, pivot: part.pivot, middle: size / 2.0, radius: size.length() });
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
        self.figures.get(name).unwrap_or(&self.figures["car.yellow"])
    }

    /// An unknown name gets a car, so that a missing model shows as something
    /// odd rather than as nothing.
    pub fn figure(&self, name: &str) -> &Figure {
        &self.shown(name).figure
    }

    pub fn names(&self) -> impl Iterator<Item = &str> {
        self.figures.keys().map(String::as_str)
    }

    /// `at` is where the model's pivot goes.
    pub fn place(&self, id: ModelId, at: Vec3, turn: Quat, give: f32) -> Placed {
        let corner = at - turn * self.models[id.0 as usize].pivot;
        Placed { at: corner.extend(give).to_array(), turn: turn.to_array() }
    }

    /// Every part of a named figure standing at `at`, its wheels turned
    /// `rolled` radians.
    pub fn place_figure(
        &self,
        name: &str,
        at: Vec3,
        turn: Quat,
        rolled: f32,
    ) -> impl Iterator<Item = (ModelId, Placed)> {
        let shown = self.shown(name);
        let poses = shown.figure.poses(rolled).into_iter();
        poses.zip(&shown.models).map(move |((p, t), id)| (*id, self.place(*id, at + turn * p, turn * t, 0.0)))
    }
}

impl Placed {
    pub(crate) fn position(&self) -> Vec3 {
        Vec3::from_slice(&self.at)
    }
}
