//! Everything that talks to the GPU. Reads the simulation, never changes it.

mod buildings;
mod camera;
mod capture;
mod far;
mod globals;
mod gpu;
mod ground;
mod models;
mod noise;
mod pipelines;
mod renderer;
mod targets;
mod timing;
mod vehicles;

pub use buildings::{Standing, buildings};
pub use camera::{Camera, Frustum};
pub use capture::CAPTURE;
#[cfg(not(target_arch = "wasm32"))]
pub use capture::{capture, read_back};
pub use gpu::Gpu;
pub use models::{ModelId, ModelStore, Placed};
pub use pipelines::heights_source;
pub use renderer::{Frame, Highlight, Renderer, Stats, Studio};
pub use vehicles::{number, vehicle_at, vehicles};

use serde::{Deserialize, Serialize};

/// The light, weather and quality settings a player can change.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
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

impl Look {
    /// Puts the sun where it is at an hour of the day, from 0 to 24.
    pub fn set_hour(&mut self, hour: f32) {
        // Up at 6 in the east, highest at noon in the south, down at 18
        let round = (hour - 6.0) / 24.0 * std::f32::consts::TAU;
        self.sun_elevation = (round.sin() * 0.88).asin().to_degrees();
        self.sun_azimuth = -(hour - 6.0) * 15.0;
    }
}
