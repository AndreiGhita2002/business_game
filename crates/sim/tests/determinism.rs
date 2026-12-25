//! The same game twice is the same game.

mod common;
use common::*;
use sim::*;

/// What `busy()` comes to. It has to be this on every machine and in every
/// build, the browser's included. If a change is meant to alter it, raise
/// SAVE_VERSION and put the new number here.
const BUSY: u64 = 0x71b9d29c2faf4f89;

#[test]
fn a_known_game_comes_to_a_known_checksum() {
    let got = busy().sim.checksum();
    assert_eq!(got, BUSY, "got {got:#018x}");
}

#[test]
fn replaying_the_log_reproduces_every_tick() {
    let played = busy();
    let bytes = postcard::to_allocvec(&played.log).unwrap();
    let log: Vec<StampedCommand> = postcard::from_bytes(&bytes).unwrap();
    let mut again = Simulation::new(&WorldSettings::ocean(1));
    while again.tick() < played.sim.tick() {
        let tick = again.tick();
        let due: Vec<_> = log.iter().filter(|c| c.tick == tick).cloned().collect();
        again.step(&due);
    }
    assert_eq!(again.checksums(), played.sim.checksums());
}

#[test]
fn the_checksums_name_the_part_that_differs() {
    let base = busy();
    let differs = |command| {
        let mut other = Table { sim: base.sim.clone(), sent: 1000, log: vec![] };
        let mut same = base.sim.clone();
        same.step(&[]);
        other.play(0, command).unwrap();
        other.sim.checksums().differences(&same.checksums())
    };
    let car = base.sim.vehicles().iter().next().unwrap().0;
    assert_eq!(differs(Command::SetWaterLevel { level: 90 }), ["core"]);
    assert_eq!(differs(Command::AddPlayer { player: 3, name: "x".into(), company: None }), ["players"]);
    assert_eq!(differs(Command::PlaceIsland { cell: CellPos { x: 6, y: 6 }, spec: spec(8) }), ["terrain"]);
    assert_eq!(differs(Command::AddRoute { points: vec![Point::int(0, 0, 0), Point::int(4, 0, 0)] }), ["routes"]);
    let city =
        Command::PlaceCity { at: TilePos { x: 400, y: 336 }, spec: CitySpec { size: CitySize::Village, seed: 3 } };
    assert_eq!(differs(city), ["terrain", "cities"]);
    assert_eq!(differs(Command::RemoveVehicle { vehicle: car }), ["vehicles"]);
}

#[test]
fn a_cells_kept_hash_is_the_one_worked_out_from_scratch() {
    let game = busy();
    for (_, cell) in game.sim.terrain().land() {
        assert_eq!(cell.hash(), cell.rehash());
    }
}
