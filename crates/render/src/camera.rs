// WebGPU clips the way DirectX does
use glam::camera::rh::{proj::directx, view};
use glam::{Mat4, Vec2, Vec3, Vec4};

/// Where the picture is taken from. z is up.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Camera {
    pub position: Vec3,
    /// Radians round from +x
    pub yaw: f32,
    /// Radians up from level
    pub pitch: f32,
    /// Radians, top to bottom
    pub fov: f32,
}

pub const NEAR: f32 = 0.5;

impl Camera {
    pub fn looking_at(position: Vec3, target: Vec3) -> Camera {
        let d = (target - position).normalize();
        Camera { position, yaw: d.y.atan2(d.x), pitch: d.z.clamp(-1.0, 1.0).asin(), fov: 50f32.to_radians() }
    }

    pub fn direction(&self) -> Vec3 {
        let (sy, cy) = self.yaw.sin_cos();
        let (sp, cp) = self.pitch.sin_cos();
        Vec3::new(cy * cp, sy * cp, sp)
    }

    /// Reversed depth: 1 up close and 0 at infinity, which keeps far things
    /// from flickering through each other.
    pub fn matrix(&self, aspect: f32) -> Mat4 {
        let view = view::look_to_mat4(self.position, self.direction(), Vec3::Z);
        directx::perspective_infinite_reverse(self.fov, aspect, NEAR) * view
    }

    /// The way through a place in the picture, from (0, 0) at the top left to
    /// (1, 1).
    pub fn ray(&self, at: Vec2, aspect: f32) -> Vec3 {
        let forward = self.direction();
        let right = forward.cross(Vec3::Z).normalize();
        let up = right.cross(forward);
        let tall = (self.fov / 2.0).tan();
        let (x, y) = (at.x * 2.0 - 1.0, 1.0 - at.y * 2.0);
        (forward + right * x * tall * aspect + up * y * tall).normalize()
    }
}

/// What a camera, or the sun, can see.
#[derive(Clone, Copy)]
pub struct Frustum([Vec4; 5]);

impl Frustum {
    /// From a matrix that goes to clip space. The far side is left open.
    pub fn new(m: Mat4) -> Frustum {
        let (x, y, z, w) = (m.row(0), m.row(1), m.row(2), m.row(3));
        Frustum([w + x, w - x, w + y, w - y, w - z].map(|p| p / p.truncate().length().max(1e-9)))
    }

    pub fn sees(&self, low: Vec3, high: Vec3) -> bool {
        self.0.iter().all(|p| {
            // The corner furthest along the plane's normal
            let n = p.truncate();
            let far = Vec3::select(n.cmpge(Vec3::ZERO), high, low);
            n.dot(far) + p.w >= 0.0
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn cube(at: Vec3) -> (Vec3, Vec3) {
        (at - Vec3::ONE, at + Vec3::ONE)
    }

    #[test]
    fn sees_what_is_in_front_of_it() {
        let camera = Camera::looking_at(Vec3::new(10.0, 0.0, 50.0), Vec3::new(100.0, 0.0, 0.0));
        let f = Frustum::new(camera.matrix(1.6));
        let sees = |at| {
            let (l, h) = cube(at);
            f.sees(l, h)
        };
        assert!(sees(Vec3::new(100.0, 0.0, 0.0)) && sees(Vec3::new(9000.0, 0.0, -4000.0)));
        assert!(sees(camera.position), "a box round the camera");
        assert!(!sees(Vec3::new(-100.0, 0.0, 100.0)) && !sees(Vec3::new(100.0, 300.0, 0.0)));
        assert!(f.sees(Vec3::splat(-5000.0), Vec3::splat(5000.0)), "bigger than the view");
    }

    #[test]
    fn a_ray_goes_where_the_picture_says() {
        let camera = Camera::looking_at(Vec3::new(10.0, 20.0, 50.0), Vec3::new(100.0, -40.0, 0.0));
        let m = camera.matrix(1.6);
        for at in [Vec2::new(0.5, 0.5), Vec2::new(0.1, 0.8), Vec2::new(0.9, 0.2)] {
            let p = m * (camera.position + camera.ray(at, 1.6) * 70.0).extend(1.0);
            let back = Vec2::new(p.x / p.w * 0.5 + 0.5, 0.5 - p.y / p.w * 0.5);
            assert!((back - at).length() < 1e-4, "{at} {back}");
        }
    }
}
