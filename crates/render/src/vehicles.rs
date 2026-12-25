use glam::{Mat3, Quat, Vec3};
use sim::{Fixed, Point, Route, Simulation};

use crate::{ModelId, ModelStore, Placed};

/// Half the distance between the axles
const AXLE: f32 = 2.5;
const WHEEL_RADIUS: f32 = 1.0;

/// Only for showing: nothing that comes of this may find its way back.
pub fn number(v: Fixed) -> f32 {
    (v.0 as f64 / Fixed::ONE.0 as f64) as f32
}

fn point(p: Point) -> Vec3 {
    Vec3::new(number(p.x), number(p.y), number(p.z))
}

/// Where a car `distance` along is and how it is turned. Each axle follows the
/// route by itself, so the car swings round corners and tips on slopes.
fn stance(route: &Route, distance: Fixed, backwards: bool) -> (Vec3, Quat) {
    let axle = Fixed::ratio((AXLE * 2.0) as i64, 2);
    let front = point(route.pose(distance + axle).position);
    let rear = point(route.pose(distance - axle).position);
    let forward = (front - rear).normalize_or(Vec3::X) * if backwards { -1.0 } else { 1.0 };
    let left = Vec3::Z.cross(forward).normalize_or(Vec3::Y);
    let turn = Quat::from_mat3(&Mat3::from_cols(forward, left, forward.cross(left)));
    ((front + rear) / 2.0, turn)
}

/// Every vehicle, `fraction` of the way from the last tick to the next.
pub fn vehicles(sim: &Simulation, models: &ModelStore, fraction: f32) -> Vec<(ModelId, Placed)> {
    let ahead = Fixed((fraction as f64 * Fixed::ONE.0 as f64) as i64);
    let mut out = Vec::new();
    for (_, v) in sim.vehicles().iter() {
        let Some(route) = sim.routes().get(v.route) else { continue };
        // Speed only changes on a tick, so where it will be is known already
        let distance = v.distance + v.speed * ahead;
        let (at, turn) = stance(route, distance, v.speed < Fixed::ZERO);
        let rolled = number(distance) / WHEEL_RADIUS * number(v.speed).signum();
        out.extend(models.place_car(&v.model, at, turn, rolled));
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_car_faces_along_the_route_and_swings_round_corners() {
        let corners = [(0, 0, 0), (100, 0, 0), (100, 50, 0), (0, 50, 0)];
        let route = Route::new(corners.map(|(x, y, z)| Point::int(x, y, z)).to_vec()).unwrap();
        let facing = |d: i64, back| stance(&route, Fixed::int(d), back).1 * Vec3::X;
        assert!((facing(50, false) - Vec3::X).length() < 1e-4);
        assert!((facing(50, true) + Vec3::X).length() < 1e-4);
        assert!((facing(100, false) - Vec3::new(1.0, 1.0, 0.0).normalize()).length() < 1e-4);
        assert!((facing(125, false) - Vec3::Y).length() < 1e-4);
        assert!((stance(&route, Fixed::int(50), false).1 * Vec3::Z - Vec3::Z).length() < 1e-4);
    }
}
