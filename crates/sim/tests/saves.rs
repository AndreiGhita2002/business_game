//! Saved games, which are also what someone joining a game is sent.

mod common;
use common::*;
use sim::*;

#[test]
fn a_loaded_game_carries_on_exactly_as_the_original_does() {
    let mut original = busy();
    let waiting = vec![stamp(original.sim.tick(), 0, 99, Command::SetWaterLevel { level: 35 })];
    let bytes = save(&original.sim, &waiting);
    let (mut loaded, still_waiting) = load(&bytes).unwrap();
    assert_eq!(still_waiting, waiting);
    assert_eq!(loaded.checksums(), original.sim.checksums());
    assert_eq!(save(&loaded, &still_waiting), bytes);

    original.sim.step(&waiting);
    loaded.step(&still_waiting);
    for _ in 0..200 {
        original.sim.step(&[]);
        loaded.step(&[]);
        assert_eq!(loaded.checksum(), original.sim.checksum());
    }
    // The next object lands in the same slot too, which only holds when the
    // pools' free slots were saved
    let route = original.sim.routes().iter().next().unwrap().0;
    let spawn = Command::SpawnVehicle { route, distance: Fixed::ZERO, speed: Fixed::ONE, model: "car".into() };
    let c = [stamp(loaded.tick(), 0, 100, spawn)];
    original.sim.step(&c);
    loaded.step(&c);
    assert_eq!(loaded.events(), original.sim.events());
    assert_eq!(loaded.checksum(), original.sim.checksum());
}

#[test]
fn what_is_not_a_save_is_refused_with_a_reason() {
    let bytes = save(&busy().sim, &[]);
    let why = |b: &[u8]| load(b).err().unwrap();
    assert_eq!(why(&[]), SaveError::NotASave);
    assert_eq!(why(b"BGSV this was written by the C++ game"), SaveError::NotASave);
    let mut newer = bytes.clone();
    newer[4] = 200;
    assert_eq!(why(&newer), SaveError::Version(200));
    assert_eq!(why(&bytes[..bytes.len() - 1]), SaveError::Damaged);
    let mut flipped = bytes.clone();
    flipped[40] ^= 1;
    assert_eq!(why(&flipped), SaveError::Damaged);
}

/// The hash at the front stops accidents, not someone who writes their own.
/// Reading must cope with anything, and what it lets through must be playable.
#[test]
fn damaged_bytes_with_a_good_hash_never_panic() {
    let small = {
        let mut t = Table::new();
        let route = t.route();
        t.car(0, route, Fixed::int(3), Fixed::ONE);
        save(&t.sim, &[stamp(2, 0, 9, Command::SetWaterLevel { level: 30 })])
    };
    let mut rng = Rng::new(1, 1);
    let mut survived = 0;
    for _ in 0..20_000 {
        let mut bytes = small.clone();
        for _ in 0..=rng.below(3) {
            let i = 16 + rng.below(bytes.len() as u32 - 16) as usize;
            bytes[i] = rng.next_u32() as u8;
        }
        let hash = Fnv::of(&bytes[16..]).to_le_bytes();
        bytes[8..16].copy_from_slice(&hash);
        if let Ok((mut sim, waiting)) = load(&bytes) {
            survived += 1;
            sim.step(&waiting);
            sim.step(&[]);
            sim.checksum();
        }
    }
    assert!(survived > 100, "only {survived} loaded, so this tested little");
}
