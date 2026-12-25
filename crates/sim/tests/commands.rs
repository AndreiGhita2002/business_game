//! Commands going in, and what they do or are refused for.

mod common;
use common::*;
use sim::*;

#[test]
fn a_vehicle_exists_from_its_tick_and_drives() {
    let mut t = Table::new();
    let route = t.route();
    let car = t.car(0, route, Fixed::int(2), Fixed::HALF);
    assert_eq!(t.sim.vehicles().get(car).unwrap().distance, Fixed::ratio(5, 2));
    t.wait(4);
    assert_eq!(t.sim.vehicle_pose(car).unwrap().position.x, Fixed::ratio(9, 2));
}

#[test]
fn vehicles_wrap_round_the_loop_both_ways() {
    let mut t = Table::new();
    let route = t.route();
    let forwards = t.car(0, route, Fixed::int(27), Fixed::int(2));
    assert_eq!(t.sim.vehicles().get(forwards).unwrap().distance, Fixed::ONE);
    let backwards = t.car(0, route, Fixed::int(1), Fixed::int(-2));
    assert_eq!(t.sim.vehicles().get(backwards).unwrap().distance, Fixed::int(27));
    let far = t.car(0, route, Fixed::int(28 * 3 + 5), Fixed::ZERO);
    assert_eq!(t.sim.vehicles().get(far).unwrap().distance, Fixed::int(5));
}

#[test]
fn removing_a_vehicle_leaves_its_handle_naming_nothing() {
    let mut t = Table::new();
    let route = t.route();
    let car = t.car(0, route, Fixed::ZERO, Fixed::ONE);
    let events = t.play(0, Command::RemoveVehicle { vehicle: car }).unwrap();
    assert!(events.contains(&Event::VehicleRemoved(car)));
    assert_eq!(t.play(0, Command::RemoveVehicle { vehicle: car }), Err(Reject::UnknownVehicle));
    let next = t.car(0, route, Fixed::ZERO, Fixed::ONE);
    assert_eq!(next.index, car.index);
    assert!(t.sim.vehicles().get(car).is_none());
}

#[test]
fn commands_run_by_player_and_then_sequence_however_they_arrive() {
    let speeds = |order: [usize; 3]| {
        let mut t = Table::new();
        let route = t.route();
        let car = t.car(0, route, Fixed::ZERO, Fixed::ZERO);
        t.play(0, Command::AddPlayer { player: 1, name: "Ada".into(), company: Some(t.sim.players()[&0].company) })
            .unwrap();
        let tick = t.sim.tick();
        let set = |player, sequence, speed| {
            stamp(tick, player, sequence, Command::SetVehicleSpeed { vehicle: car, speed: Fixed::int(speed) })
        };
        let all = [set(0, 11, 1), set(0, 10, 2), set(1, 3, 3)];
        t.sim.step(&order.map(|i| all[i].clone()));
        (t.sim.vehicles().get(car).unwrap().speed, t.sim.checksum())
    };
    assert_eq!(speeds([0, 1, 2]).0, Fixed::int(3));
    assert_eq!(speeds([0, 1, 2]), speeds([2, 1, 0]));
    assert_eq!(speeds([0, 1, 2]), speeds([1, 2, 0]));
}

#[test]
fn the_same_place_claimed_twice_is_refused_both_times() {
    let mut t = Table::new();
    let a = stamp(0, 0, 4, Command::SetWaterLevel { level: 40 });
    let b = stamp(0, 0, 4, Command::SetWaterLevel { level: 50 });
    t.sim.step(&[a, b]);
    assert_eq!(t.sim.water_level(), DEFAULT_WATER_LEVEL);
    assert_eq!(t.sim.events().len(), 2);
}

#[test]
fn a_command_for_another_tick_is_refused() {
    let mut t = Table::new();
    t.sim.step(&[stamp(5, 0, 0, Command::SetWaterLevel { level: 40 })]);
    assert_eq!(t.sim.events(), [Event::Rejected { player: 0, sequence: 0, reason: Reject::WrongTick }]);
    t.wait(1);
    assert!(t.sim.events().is_empty(), "events last one tick");
}

#[test]
fn what_is_not_yours_is_not_yours_to_change() {
    let mut t = Table::new();
    let route = t.route();
    let car = t.car(0, route, Fixed::ZERO, Fixed::ONE);
    let stop = Command::SetVehicleSpeed { vehicle: car, speed: Fixed::ZERO };
    assert_eq!(t.play(9, stop.clone()), Err(Reject::UnknownPlayer));

    t.play(0, Command::AddPlayer { player: 9, name: "Rival".into(), company: None }).unwrap();
    assert_eq!(t.play(9, stop.clone()), Err(Reject::NotOwner));
    assert_eq!(t.play(9, Command::RemoveVehicle { vehicle: car }), Err(Reject::NotOwner));
    assert_eq!(t.play(9, Command::SetWaterLevel { level: 40 }), Err(Reject::NotHost));
    let friend = Command::AddPlayer { player: 10, name: "Friend".into(), company: None };
    assert_eq!(t.play(9, friend), Err(Reject::NotHost));

    let shared = Some(t.sim.players()[&0].company);
    t.play(0, Command::AddPlayer { player: 11, name: "Partner".into(), company: shared }).unwrap();
    t.play(11, stop).unwrap();
}

/// Every number a stranger could send, at its worst. Overflow panics in every
/// build, so getting through this is the test.
#[test]
fn hostile_numbers_are_refused() {
    let mut t = Table::new();
    let route = t.route();
    let worst = [Fixed(i64::MIN), Fixed(i64::MAX), Fixed(i64::MIN + 1)];
    for v in worst {
        let spawn = |distance, speed, model: String| Command::SpawnVehicle { route, distance, speed, model };
        assert!(t.play(0, spawn(v, Fixed::ONE, "car".into())).is_err());
        assert!(t.play(0, spawn(Fixed::ONE, v, "car".into())).is_err());
        assert!(t.play(0, spawn(Fixed::ONE, Fixed::ONE, "x".repeat(65))).is_err());
        let points = vec![Point { x: v, y: v, z: v }, Point::default()];
        assert!(t.play(0, Command::AddRoute { points }).is_err());
    }
    for at in [i32::MIN, -1, DEFAULT_WORLD_CELLS - 1, DEFAULT_WORLD_CELLS, i32::MAX] {
        assert_eq!(t.island(at, 0, spec(1)), Err(Reject::InvalidIsland));
        assert_eq!(t.island(0, at, spec(1)), Err(Reject::InvalidIsland));
    }
    for level in [0, SEA_FLOOR - 1, u16::MAX] {
        assert_eq!(t.play(0, Command::SetWaterLevel { level }), Err(Reject::InvalidWaterLevel));
    }
    let name = |name: &str| Command::AddPlayer { player: 5, name: name.into(), company: None };
    assert!(
        t.play(0, name("")).is_err() && t.play(0, name("a\nb")).is_err() && t.play(0, name(&"x".repeat(65))).is_err()
    );
}
