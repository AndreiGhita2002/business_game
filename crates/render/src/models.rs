use std::collections::BTreeMap;

use bytemuck::{Pod, Zeroable};
use content::Materials;
use glam::{Quat, Vec3};
use sim::PlantSpecies;
use voxel::{Mesh, Part, Vertex};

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
    radius: f32,
}

/// Every model there is, in one vertex buffer.
pub struct ModelStore {
    models: Vec<Model>,
    names: BTreeMap<String, Vec<ModelId>>,
    vertices: Vec<Vertex>,
    car_hubs: [Vec3; 4],
}

impl ModelStore {
    pub fn new(materials: &Materials) -> ModelStore {
        let mut store =
            ModelStore { models: vec![], names: BTreeMap::new(), vertices: vec![], car_hubs: [Vec3::ZERO; 4] };
        for species in PlantSpecies::ALL {
            for variant in 0..PLANT_VARIANTS {
                store.add(&voxel::plant(species, variant, materials));
            }
        }
        for paint in ["blue", "red", "yellow"] {
            let (body, wheel, hubs) = voxel::car(&format!("{paint} paint"), materials);
            let parts = vec![store.add(&body), store.add(&wheel)];
            store.names.insert(format!("car.{paint}"), parts);
            store.car_hubs = hubs;
        }
        let house = store.add(&voxel::house(materials));
        store.names.insert("house".into(), vec![house]);
        store
    }

    fn add(&mut self, part: &Part) -> ModelId {
        let mut model = part.model.clone();
        let mut scale = 1;
        let details = std::array::from_fn(|_| {
            let Mesh { vertices } = model.mesh(scale);
            let place = (self.vertices.len() as i32, vertices.len() as u32 / 4 * 6);
            self.vertices.extend(vertices);
            model = model.coarser();
            scale *= 2;
            place
        });
        let size = Vec3::from(part.model.size().map(|v| v as f32));
        self.models.push(Model { details, pivot: part.pivot, radius: size.length() });
        ModelId(self.models.len() as u32 - 1)
    }

    pub(crate) fn vertices(&self) -> &[Vertex] {
        &self.vertices
    }

    pub(crate) fn radius(&self, id: ModelId) -> f32 {
        self.models[id.0 as usize].radius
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

    /// Everything a named model is made of. An unknown name gets a car, so
    /// that a missing model shows as something odd rather than as nothing.
    pub fn named(&self, name: &str) -> &[ModelId] {
        self.names.get(name).unwrap_or(&self.names["car.yellow"])
    }

    pub fn names(&self) -> impl Iterator<Item = &str> {
        self.names.keys().map(String::as_str)
    }

    /// `at` is where the model's pivot goes.
    pub fn place(&self, id: ModelId, at: Vec3, turn: Quat, give: f32) -> Placed {
        let corner = at - turn * self.models[id.0 as usize].pivot;
        Placed { at: corner.extend(give).to_array(), turn: turn.to_array() }
    }

    /// A car and its wheels, standing at `at` and turned `rolled` radians.
    pub fn place_car(&self, name: &str, at: Vec3, turn: Quat, rolled: f32) -> Vec<(ModelId, Placed)> {
        let parts = self.named(name);
        let mut out = vec![(parts[0], self.place(parts[0], at, turn, 0.0))];
        if let Some(wheel) = parts.get(1) {
            let spin = turn * Quat::from_rotation_y(rolled);
            out.extend(self.car_hubs.iter().map(|hub| (*wheel, self.place(*wheel, at + turn * *hub, spin, 0.0))));
        }
        out
    }
}

impl Placed {
    pub(crate) fn position(&self) -> Vec3 {
        Vec3::from_slice(&self.at)
    }
}
