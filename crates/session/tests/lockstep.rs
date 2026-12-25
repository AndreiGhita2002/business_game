//! Several machines, one game.

use session::{Lockstep, Message, Session, read_message, write_message};
use sim::*;

fn island(x: i32, y: i32, seed: u64) -> Command {
    Command::PlaceIsland { cell: CellPos { x, y }, spec: IslandSpec::random(seed) }
}

/// Players sending at the same time over a network that delays everything
/// differently, one of them joining halfway through.
#[test]
fn everyone_agrees_on_every_check() {
    for lag in [0, 3, 9] {
        let mut game = Lockstep::new(Simulation::new(&WorldSettings::ocean(3)), lag);
        let ada = game.join("Ada");
        let bob = game.join("Bob");
        let square = |n: i64| {
            let points = [(0, 0), (n, 0), (n, n), (0, n)].map(|(x, y)| Point::int(x, y, 0)).to_vec();
            Command::AddRoute { points }
        };
        let mut late = None;
        for t in 0..600i64 {
            if t == 10 {
                game.client(ada).send(square(90));
                game.client(bob).send(square(60));
            }
            // Both want the same cells: one of them has to lose, and everyone
            // has to agree which
            if t == 40 {
                game.client(bob).send(island(2, 2, 1));
                game.client(ada).send(island(2, 2, 2));
            }
            if t == 300 {
                late = Some(game.join("Cleo"));
            }
            if t % 7 == 0 && t > 60 {
                let who = if t % 2 == 0 { ada } else { late.unwrap_or(bob) };
                let me = game.client(who);
                let routes: Vec<_> = me.sim().routes().iter().map(|(id, _)| id).collect();
                let route = routes[t as usize % routes.len()];
                let speed = Fixed::ratio(t % 11 - 5, 3);
                me.send(Command::SpawnVehicle { route, distance: Fixed::int(t), speed, model: "car".into() });
            }
            game.pass().unwrap();
        }
        assert!(game.compared > 60, "{}", game.compared);
        assert_eq!(game.server.sim().players().len(), 3);
        assert_eq!(game.server.sim().terrain().land().count(), 4);
        assert!(game.server.sim().vehicles().len() > 70);
    }
}

#[test]
fn a_client_cannot_speak_for_another_or_repeat_itself() {
    let mut server = session::Server::new(Simulation::new(&WorldSettings::ocean(1)));
    server.welcome(1, "Eve");
    server.tick();
    let flood = write_message(&Message::Do { sequence: 0, command: Command::SetWaterLevel { level: 300 } });
    server.receive(1, &flood);
    server.tick();
    assert_eq!(server.sim().water_level(), DEFAULT_WATER_LEVEL, "only the host may");
    server.receive(0, &flood);
    server.receive(0, &flood);
    server.tick();
    assert_eq!(server.sim().water_level(), 300, "the repeat did not cancel the first");
}

#[test]
fn a_drifting_machine_is_caught_and_the_part_named() {
    let mut session = Session::single_player(Simulation::new(&WorldSettings::ocean(1)));
    let mut other = Simulation::new(&WorldSettings::ocean(1));
    session.send(Command::SetWaterLevel { level: 50 });
    session.step();
    other.step(&[]);
    session.remember_checksums();
    assert_eq!(session.compare(1, &other.checksums()), Some(vec!["core"]));
    assert_eq!(session.compare(9, &other.checksums()), None);
}

#[test]
fn a_command_is_pending_until_it_is_answered() {
    let mut session = Session::single_player(Simulation::new(&WorldSettings::ocean(1)));
    session.set_delay(4);
    session.send(Command::SetWaterLevel { level: 50 });
    for _ in 0..4 {
        assert_eq!(session.pending().count(), 1);
        session.step();
    }
    assert_eq!((session.pending().count(), session.sim().water_level()), (1, DEFAULT_WATER_LEVEL));
    session.step();
    assert_eq!((session.pending().count(), session.sim().water_level()), (0, 50));
}

#[test]
fn a_save_keeps_what_was_still_on_its_way() {
    let mut session = Session::single_player(Simulation::new(&WorldSettings::ocean(1)));
    session.set_delay(10);
    session.send(Command::SetWaterLevel { level: 50 });
    session.step();
    let mut loaded = Session::load(&session.save()).unwrap();
    loaded.step();
    assert_eq!(loaded.sim().water_level(), 50);
}

#[test]
fn time_becomes_whole_ticks_and_a_long_frame_is_not_made_up_for() {
    let mut session = Session::single_player(Simulation::new(&WorldSettings::ocean(1)));
    let mut ran = 0;
    (0..60).for_each(|_| session.advance(1.0 / 60.0, |_| ran += 1));
    assert!((19..=20).contains(&ran), "{ran}");
    session.advance(30.0, |_| ran += 1);
    assert!(ran <= 29);
    session.set_speed(0.0);
    let before = session.sim().tick();
    session.advance(1.0, |_| ());
    assert!(session.sim().tick() <= before + 1);
}

#[test]
fn any_bytes_at_all_can_arrive() {
    let mut rng = Rng::new(3, 3);
    let good = write_message(&Message::Do { sequence: 1, command: island(1, 1, 1) });
    for i in 0..50_000 {
        let mut bytes = if i % 2 == 0 { good.clone() } else { vec![0; rng.below(60) as usize] };
        for b in bytes.iter_mut() {
            if i % 2 == 1 || rng.below(8) == 0 {
                *b = rng.next_u32() as u8;
            }
        }
        let _ = read_message(&bytes, true);
    }
    assert!(read_message(&vec![0; MAX_COMMAND_BYTES + 1], true).is_err());
}

/// The browser has to come to the same number: scripts/check_web_sim.sh.
#[test]
fn the_known_game() {
    let got = session::known_game_total();
    println!("known game: {got:#018x}");
    assert_eq!(got, session::known_game_total());
}
