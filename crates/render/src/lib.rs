//! Everything that talks to the GPU. Reads the simulation, never changes it.

mod camera;
mod capture;
mod globals;
mod gpu;
mod ground;
mod models;
mod noise;
mod pipelines;
mod renderer;
mod targets;
mod vehicles;

pub use camera::{Camera, Frustum};
pub use capture::CAPTURE;
#[cfg(not(target_arch = "wasm32"))]
pub use capture::{capture, read_back};
pub use gpu::Gpu;
pub use models::{ModelId, ModelStore, Placed};
pub use pipelines::heights_source;
pub use renderer::{Frame, Highlight, Renderer, Stats};
pub use vehicles::{number, vehicle_at, vehicles};

/// The light, weather and quality settings a player can change.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Look {
    /// Degrees over the horizon
    pub sun_elevation: f32,
    /// Degrees round from east
    pub sun_azimuth: f32,
    /// From 0 to 1
    pub cloud_cover: f32,
    pub clouds: bool,
    pub cloud_height: f32,
    pub exposure: f32,
    /// How far the air is clear
    pub fog_start: f32,
    pub fog_density: f32,
    /// Fewer pixels than the window has are drawn when this is below 1
    pub resolution: f32,
}

impl Default for Look {
    fn default() -> Look {
        Look {
            sun_elevation: 38.0,
            sun_azimuth: 215.0,
            cloud_cover: 0.45,
            clouds: true,
            cloud_height: 620.0,
            exposure: 0.82,
            fog_start: 500.0,
            fog_density: 0.00028,
            resolution: 1.0,
        }
    }
}
