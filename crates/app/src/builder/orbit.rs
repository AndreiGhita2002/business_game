use std::f32::consts::FRAC_PI_2;

use glam::Vec3;
use render::Camera;

/// A camera that goes round something and always looks at it.
#[derive(Clone, Copy, Debug)]
pub struct Orbit {
    pub focus: Vec3,
    pub distance: f32,
    yaw: f32,
    pitch: f32,
    /// How low it can go, in radians. Up from below is only for where there is
    /// no ground.
    lowest: f32,
}

const STEEPEST: f32 = FRAC_PI_2 - 0.02;

impl Orbit {
    pub fn all_round() -> Orbit {
        Orbit { focus: Vec3::Z * 4.0, distance: 32.0, yaw: 1.0, pitch: -0.55, lowest: STEEPEST }
    }

    pub fn over_ground() -> Orbit {
        Orbit { yaw: 1.1, pitch: -0.42, lowest: -0.06, ..Orbit::all_round() }
    }

    /// By how far a mouse was dragged.
    pub fn turn(&mut self, x: f32, y: f32) {
        self.yaw -= x * 0.007;
        self.pitch = (self.pitch - y * 0.007).clamp(-STEEPEST, self.lowest);
    }

    /// Along the picture, so that what is under the mouse about stays there.
    pub fn slide(&mut self, x: f32, y: f32) {
        let forward = self.camera().direction();
        let right = forward.cross(Vec3::Z).normalize();
        let up = right.cross(forward);
        self.focus += (up * y - right * x) * self.distance * 0.0011;
        self.focus = self.focus.clamp(Vec3::splat(-256.0), Vec3::splat(256.0));
    }

    /// Notches of a wheel, up being closer.
    pub fn zoom(&mut self, notches: f32) {
        self.distance = (self.distance * 0.9f32.powf(notches)).clamp(3.0, 1200.0);
    }

    /// Puts all of a box in the picture.
    pub fn frame(&mut self, low: Vec3, high: Vec3) {
        self.focus = (low + high) / 2.0;
        self.distance = ((high - low).length() * 1.35).clamp(12.0, 1200.0);
    }

    pub fn camera(&self) -> Camera {
        let camera = Camera { position: self.focus, yaw: self.yaw, pitch: self.pitch, fov: 45f32.to_radians() };
        Camera { position: self.focus - camera.direction() * self.distance, ..camera }
    }
}
