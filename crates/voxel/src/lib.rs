//! Voxels as shapes: models, meshes and rays. Knows nothing of the GPU.
//!
//! Everything is in the simulation's space: x and y along the ground, z up,
//! one unit a voxel.

mod heights;
mod mesh;
mod model;
mod models;
mod terrain_mesh;

pub use heights::{HeightMap, Hit, LEVELS};
pub use mesh::{Mesh, Side, Vertex};
pub use model::VoxelModel;
pub use models::{Part, car, house, plant};
pub use terrain_mesh::{CHUNK, terrain_chunk};
