//! Voxels as shapes: models, meshes and rays. Knows nothing of the GPU.
//!
//! Everything is in the simulation's space: x and y along the ground, z up,
//! one unit a voxel.

mod figure;
mod heights;
mod mesh;
mod model;
mod models;
mod terrain_mesh;

pub use figure::{Figure, FigurePart, MAX_PARTS, ModelError};
pub use heights::{HeightMap, Hit, LEVELS};
pub use mesh::{Mesh, Side, Vertex};
pub use model::{VoxelHit, VoxelModel};
pub use models::{Part, plant};
pub use terrain_mesh::{CHUNK, terrain_chunk};
