//! Moves the camera about: it looks at a place on the ground and circles it.

use std::collections::BTreeSet;
use std::f32::consts::FRAC_PI_2;

use glam::{Vec2, Vec3};
use render::Camera;
use winit::keyboard::KeyCode;

pub struct Rig {
    /// Where it is going, which the picture follows a little behind
    aim: Place,
    now: Place,
    keys: BTreeSet<KeyCode>,
    pub turning: bool,
    pub sliding: bool,
}

#[derive(Clone, Copy)]
struct Place {
    focus: Vec3,
    distance: f32,
    yaw: f32,
    pitch: f32,
}

const NEAREST: f32 = 14.0;
const FURTHEST: f32 = 2600.0;

impl Rig {
    pub fn over(focus: Vec2) -> Rig {
        let place = Place { focus: focus.extend(30.0), distance: 420.0, yaw: 0.8, pitch: -0.62 };
        Rig { aim: place, now: place, keys: BTreeSet::new(), turning: false, sliding: false }
    }

    pub fn focus(&self) -> Vec3 {
        self.now.focus
    }

    pub fn look_at(&mut self, focus: Vec3, distance: f32) {
        self.aim.focus = focus;
        self.aim.distance = distance;
    }

    pub fn key(&mut self, key: KeyCode, down: bool) {
        if down {
            self.keys.insert(key)
        } else {
            self.keys.remove(&key)
        };
    }

    /// Keys let go of while the window was not looking would stay down.
    pub fn let_go(&mut self) {
        self.keys.clear();
        (self.turning, self.sliding) = (false, false);
    }

    /// Notches of a wheel, up being closer.
    pub fn zoom(&mut self, notches: f32) {
        self.aim.distance = (self.aim.distance * 0.88f32.powf(notches)).clamp(NEAREST, FURTHEST);
    }

    pub fn mouse(&mut self, x: f32, y: f32) {
        if self.turning {
            self.aim.yaw -= x * 0.005;
            self.aim.pitch -= y * 0.005;
        } else if self.sliding {
            let scale = self.aim.distance * 0.0016;
            self.slide(Vec2::new(-x, y) * scale);
        }
    }

    /// Right and forward, as the camera looks.
    fn slide(&mut self, by: Vec2) {
        let forward = Vec2::from_angle(self.aim.yaw);
        self.aim.focus += (forward * by.y - forward.perp() * by.x).extend(0.0);
    }

    /// `ground` is how high it is somewhere, the sea included.
    pub fn update(&mut self, seconds: f32, world: Vec2, ground: impl Fn(Vec2) -> f32) {
        let held = |a: KeyCode, b: KeyCode| self.keys.contains(&a) as i32 as f32 - self.keys.contains(&b) as i32 as f32;
        let mut go = Vec2::new(
            held(KeyCode::KeyD, KeyCode::KeyA) + held(KeyCode::ArrowRight, KeyCode::ArrowLeft),
            held(KeyCode::KeyW, KeyCode::KeyS) + held(KeyCode::ArrowUp, KeyCode::ArrowDown),
        )
        .clamp_length_max(1.0);
        go *= if self.keys.contains(&KeyCode::ShiftLeft) { 2.5 } else { 1.0 };
        let (turn, tilt) = (held(KeyCode::KeyQ, KeyCode::KeyE), held(KeyCode::KeyC, KeyCode::KeyF));
        self.slide(go * (self.aim.distance * 0.9 + 20.0) * seconds);
        self.aim.yaw += turn * 1.6 * seconds;
        self.aim.pitch = (self.aim.pitch + tilt * 1.1 * seconds).clamp(-FRAC_PI_2 + 0.02, -0.03);
        let flat = self.aim.focus.truncate().clamp(Vec2::ZERO, world);
        self.aim.focus = flat.extend(ground(flat) + 3.0);

        let t = 1.0 - (-seconds * 14.0).exp();
        self.now.focus = self.now.focus.lerp(self.aim.focus, t);
        self.now.distance += (self.aim.distance - self.now.distance) * t;
        self.now.yaw += (self.aim.yaw - self.now.yaw) * t;
        self.now.pitch += (self.aim.pitch - self.now.pitch) * t;
    }

    pub fn camera(&self, ground: impl Fn(Vec2) -> f32) -> Camera {
        let Place { focus, distance, yaw, pitch } = self.now;
        let mut camera = Camera { position: focus, yaw, pitch, fov: 50f32.to_radians() };
        camera.position -= camera.direction() * distance;
        // A hill in the way is flown over rather than into
        let p = camera.position;
        let around = [Vec2::ZERO, Vec2::X, Vec2::NEG_X, Vec2::Y, Vec2::NEG_Y];
        let floor = around.map(|o| ground(p.truncate() + o * 3.0)).into_iter().fold(0.0, f32::max) + 3.0;
        if p.z < floor {
            camera = Camera::looking_at(p.truncate().extend(floor), focus);
        }
        camera
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn settle(rig: &mut Rig) {
        (0..200).for_each(|_| rig.update(0.05, Vec2::splat(1000.0), |_| 24.0));
    }

    #[test]
    fn forward_is_up_the_picture_and_the_world_has_an_end() {
        let mut rig = Rig::over(Vec2::splat(500.0));
        settle(&mut rig);
        let before = rig.focus();
        let camera = rig.camera(|_| 24.0);
        rig.key(KeyCode::KeyW, true);
        rig.update(0.2, Vec2::splat(1000.0), |_| 24.0);
        let moved = (rig.focus() - before).truncate();
        assert!(moved.normalize().dot(camera.direction().truncate().normalize()) > 0.999);
        settle(&mut rig);
        assert!(rig.focus().max_element() <= 1000.0);
    }

    #[test]
    fn looks_at_its_focus_and_never_from_under_ground() {
        let mut rig = Rig::over(Vec2::splat(500.0));
        settle(&mut rig);
        let camera = rig.camera(|_| 24.0);
        let to_focus = (rig.focus() - camera.position).normalize();
        assert!(to_focus.dot(camera.direction()) > 0.999);
        assert!(rig.camera(|_| 900.0).position.z >= 903.0);
    }
}
