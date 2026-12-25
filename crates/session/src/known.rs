use sim::*;

/// A short game with some of everything in it, for checking that two builds
/// play the same: this one and the browser's, above all.
pub fn known_game() -> Simulation {
    let mut sim = Simulation::new(&WorldSettings::new(7));
    let mut sequence = 0;
    let mut play = |sim: &mut Simulation, command| {
        sim.step(&[StampedCommand { tick: sim.tick(), player: 0, sequence, command }]);
        sequence += 1;
    };
    for (i, elevation) in Elevation::ALL.into_iter().enumerate() {
        let spec = IslandSpec { elevation, ..IslandSpec::random(i as u64 + 20) };
        play(&mut sim, Command::PlaceIsland { cell: CellPos { x: 0, y: i as i32 * 3 }, spec });
    }
    let points = [(0, 0), (900, 0), (900, 70), (0, 70)].map(|(x, y)| Point::int(x, y, x / 9)).to_vec();
    play(&mut sim, Command::AddRoute { points });
    let route = sim.routes().iter().next().expect("the route just added").0;
    for i in 1..40 {
        let (distance, speed) = (Fixed::int(i * 31), Fixed::ratio(i, 7));
        play(&mut sim, Command::SpawnVehicle { route, distance, speed, model: format!("car.{i}") });
    }
    (0..500).for_each(|_| sim.step(&[]));
    sim
}

#[cfg(target_arch = "wasm32")]
#[unsafe(no_mangle)]
pub extern "C" fn known_game_checksum() -> u64 {
    known_game_total()
}

/// [`known_game`]'s checksum, with the wind added, which is not part of it.
pub fn known_game_total() -> u64 {
    let sim = known_game();
    let mut h = Fnv::default();
    h.word(sim.checksum());
    for i in 0..200 {
        let wind = wind_at(i, i * 777, Fixed::int(i as i64 * 50), Fixed::int(3));
        h.word(wind.x.0 as u64);
        h.word(wind.strength().0 as u64);
    }
    h.finish()
}
