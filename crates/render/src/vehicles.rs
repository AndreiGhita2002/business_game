use glam::{Mat3, Quat, Vec3};
use sim::{Fixed, Point, Route, Simulation, Vehicle, VehicleId};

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

/// Where every vehicle is, `fraction` of the way from the last tick to the
/// next: which one, its place, how it is turned and how far its wheels are.
fn stances(sim: &Simulation, fraction: f32) -> impl Iterator<Item = (VehicleId, &Vehicle, Vec3, Quat, f32)> {
    let ahead = Fixed((fraction as f64 * Fixed::ONE.0 as f64) as i64);
    sim.vehicles().iter().filter_map(move |(id, v)| {
        let route = sim.routes().get(v.route)?;
        // Speed only changes on a tick, so where it will be is known already
        let distance = v.distance + v.speed * ahead;
        let (at, turn) = stance(route, distance, v.speed < Fixed::ZERO);
        Some((id, v, at, turn, number(distance) / WHEEL_RADIUS * number(v.speed).signum()))
    })
}

/// Every vehicle, as models to draw.
pub fn vehicles(sim: &Simulation, models: &ModelStore, fraction: f32) -> Vec<(ModelId, Placed)> {
    stances(sim, fraction)
        .flat_map(|(_, v, at, turn, rolled)| models.place_figure(&v.model, at, turn, rolled))
        .collect()
}

/// The first vehicle along a ray, and how far that is.
pub fn vehicle_at(
    sim: &Simulation,
    models: &ModelStore,
    fraction: f32,
    origin: Vec3,
    direction: Vec3,
) -> Option<(VehicleId, f32)> {
    let hits = stances(sim, fraction).filter_map(|(id, v, at, turn, _)| {
        let back = turn.inverse();
        let figure = models.figure(&v.model);
        let (_, hit) = figure.cast(back * (origin - at) / figure.voxel_size, back * direction)?;
        Some((id, hit.t * figure.voxel_size))
    });
    hits.min_by(|a, b| a.1.total_cmp(&b.1))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_ray_finds_the_car_it_goes_through() {
        use sim::{Command, StampedCommand, WorldSettings};
        let mut sim = Simulation::new(&WorldSettings::ocean(1));
        let corners = [(100, 100), (300, 100), (300, 200), (100, 200)];
        let route = Command::AddRoute { points: corners.map(|(x, y)| Point::int(x, y, 60)).to_vec() };
        sim.step(&[StampedCommand { tick: 0, player: 0, sequence: 0, command: route }]);
        let route = sim.routes().iter().next().unwrap().0;
        let spawn = |distance| Command::SpawnVehicle {
            route,
            distance: Fixed::int(distance),
            speed: Fixed::ZERO,
            model: "car.red".into(),
        };
        for (i, d) in [40, 80].into_iter().enumerate() {
            sim.step(&[StampedCommand { tick: sim.tick(), player: 0, sequence: i as u32 + 1, command: spawn(d) }]);
        }
        let models = ModelStore::new(&content::Materials::built_in());
        let down = |x| vehicle_at(&sim, &models, 0.0, Vec3::new(x, 100.2, 90.0), -Vec3::Z).map(|(id, _)| id);
        let ids: Vec<_> = sim.vehicles().iter().map(|(id, _)| Some(id)).collect();
        assert_eq!([down(140.2), down(180.2), down(160.0)], [ids[0], ids[1], None]);
        assert_eq!(vehicles(&sim, &models, 0.5).len(), 10, "a body and four wheels each");
    }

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

    #[test]
    fn between_two_ticks_a_car_is_drawn_on_its_way_to_the_next() {
        use sim::{Command, StampedCommand, WorldSettings};
        let mut sim = Simulation::new(&WorldSettings::ocean(1));
        let points = [(100, 100), (300, 100), (300, 200), (100, 200)].map(|(x, y)| Point::int(x, y, 60)).to_vec();
        sim.step(&[StampedCommand { tick: 0, player: 0, sequence: 0, command: Command::AddRoute { points } }]);
        let route = sim.routes().iter().next().unwrap().0;
        let spawn =
            Command::SpawnVehicle { route, distance: Fixed::int(40), speed: Fixed::int(2), model: "car.red".into() };
        sim.step(&[StampedCommand { tick: 1, player: 0, sequence: 1, command: spawn }]);
        let x = |sim: &Simulation, fraction| stances(sim, fraction).next().unwrap().2.x;
        let (now, half, almost) = (x(&sim, 0.0), x(&sim, 0.5), x(&sim, 1.0));
        assert!((half - now - 1.0).abs() < 1e-3);
        sim.step(&[]);
        assert!((x(&sim, 0.0) - almost).abs() < 1e-3, "no jump when the tick comes");
    }
}
