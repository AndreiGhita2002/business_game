use bytemuck::{Pod, Zeroable};
use glam::camera::rh::{proj::directx, view};
use glam::{Mat4, Vec3, Vec4};

use crate::{Camera, Look};

/// `Globals` in common.wgsl, field for field.
#[repr(C)]
#[derive(Clone, Copy, Debug, Pod, Zeroable)]
pub struct Globals {
    pub view_projection: Mat4,
    pub unproject: Mat4,
    pub cascades: [Mat4; CASCADES],
    pub camera: Vec4,
    pub sun: Vec4,
    pub sun_light: Vec4,
    pub zenith: Vec4,
    pub horizon: Vec4,
    pub world: Vec4,
    pub wind: Vec4,
    pub clouds: Vec4,
    pub screen: Vec4,
    pub fog: Vec4,
    pub options: [u32; 4],
    pub highlight: Vec4,
    pub studio: Vec4,
    pub cells: [Vec4; MAX_HIGHLIGHTED],
}

/// As many as the largest island covers
pub const MAX_HIGHLIGHTED: usize = 36;
pub const CASCADES: usize = 3;
pub const SHADOW_SIZE: u32 = 2048;

pub fn sun_direction(look: &Look) -> Vec3 {
    let (se, ce) = look.sun_elevation.to_radians().sin_cos();
    let (sa, ca) = look.sun_azimuth.to_radians().sin_cos();
    Vec3::new(ca * ce, sa * ce, se)
}

/// The colours of a time of day: the sun's light, straight up, and level.
pub fn daylight(elevation: f32) -> (Vec3, Vec3, Vec3) {
    // By degrees over the horizon
    let table = [
        (-12.0, Vec3::ZERO, Vec3::new(0.006, 0.010, 0.030), Vec3::new(0.016, 0.022, 0.046)),
        (-3.0, Vec3::ZERO, Vec3::new(0.030, 0.050, 0.130), Vec3::new(0.240, 0.140, 0.130)),
        (3.0, Vec3::new(1.90, 0.76, 0.26), Vec3::new(0.090, 0.150, 0.320), Vec3::new(0.620, 0.360, 0.230)),
        (14.0, Vec3::new(3.00, 1.95, 1.05), Vec3::new(0.110, 0.220, 0.500), Vec3::new(0.560, 0.510, 0.480)),
        (38.0, Vec3::new(3.30, 2.80, 2.15), Vec3::new(0.105, 0.255, 0.620), Vec3::new(0.460, 0.610, 0.760)),
        (90.0, Vec3::new(3.45, 3.10, 2.55), Vec3::new(0.095, 0.250, 0.640), Vec3::new(0.440, 0.610, 0.790)),
    ];
    let e = elevation.clamp(-12.0, 90.0);
    let i = table.iter().rposition(|r| r.0 <= e).unwrap_or(0).min(table.len() - 2);
    let (a, b) = (table[i], table[i + 1]);
    let t = (e - a.0) / (b.0 - a.0);
    (a.1.lerp(b.1, t), a.2.lerp(b.2, t), a.3.lerp(b.3, t))
}

/// What each shadow map covers: a ball round part of the view, seen from the
/// sun. Moved in whole texels, so that edges do not crawl with the camera.
pub fn cascades(camera: &Camera, sun: Vec3, ground: f32) -> [Mat4; CASCADES] {
    let up = if sun.z > 0.99 { Vec3::X } else { Vec3::Z };
    let turn = view::look_to_mat4(Vec3::ZERO, -sun, up);
    // From high up the nearest thing to cast a shadow is already far away
    let height = (camera.position.z - ground).max(20.0);
    let forward = camera.direction();
    let steep = (-forward.z).max(0.12);
    let to_ground = (height / steep).min(height * 3.0 + 200.0);
    [0.55, 1.35, 3.6].map(|size| {
        let radius = (to_ground * size).clamp(60.0 * size, 2600.0);
        let middle = camera.position + forward * to_ground * (0.75 + size * 0.25);
        let seen = turn.transform_point3(middle);
        let texel = 2.0 * radius / SHADOW_SIZE as f32;
        let snapped = (seen / texel).round() * texel;
        let depth = radius + 500.0;
        let p = directx::orthographic(
            snapped.x - radius,
            snapped.x + radius,
            snapped.y - radius,
            snapped.y + radius,
            -snapped.z - depth,
            -snapped.z + depth,
        );
        p * turn
    })
}
