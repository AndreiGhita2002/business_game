//! Rules every island keeps, tried over many of them.

mod common;
use common::*;
use sim::*;

fn world(spec: IslandSpec) -> Simulation {
    Simulation::new(&WorldSettings { first_island: Some(spec), cells: (4, 4), ..WorldSettings::ocean(1) })
}

/// A spec of every elevation and biome.
fn every_kind() -> Vec<IslandSpec> {
    let mut all = vec![];
    for (i, elevation) in Elevation::ALL.into_iter().enumerate() {
        for (j, biome) in Biome::ALL.into_iter().enumerate() {
            let n = i * 3 + j;
            all.push(IslandSpec {
                shape: IslandShape::ALL[n % 5],
                rotation: n as u8,
                elevation,
                biome,
                seed: n as u32,
            });
        }
    }
    all
}

#[test]
fn an_island_meets_the_ocean_at_the_sea_floor() {
    for spec in every_kind() {
        let sim = world(spec);
        let t = sim.terrain();
        assert_eq!(t.land().count(), 4, "{spec:?}");
        for (c, _) in t.land() {
            let (x, y) = (c.x * CELL_SIZE, c.y * CELL_SIZE);
            for i in 0..CELL_SIZE {
                let sides = [
                    ((x + i, y), (0, -1)),
                    ((x, y + i), (-1, 0)),
                    ((x + i, y + 255), (0, 1)),
                    ((x + 255, y + i), (1, 0)),
                ];
                for ((px, py), (dx, dy)) in sides {
                    if t.is_ocean(CellPos { x: c.x + dx, y: c.y + dy }) {
                        assert_eq!(t.height(px, py), SEA_FLOOR, "{spec:?} at {px}, {py}");
                    }
                }
            }
        }
    }
}

#[test]
fn an_island_has_land_a_coast_and_nothing_growing_in_the_sea() {
    for spec in every_kind() {
        let sim = world(spec);
        let water = sim.water_level();
        let (mut dry, mut all, mut plants) = (0, 0, 0);
        for (_, cell) in sim.terrain().land() {
            dry += cell.heights().iter().filter(|h| **h > water).count();
            all += CELL_COLUMNS;
            for p in cell.plants() {
                plants += 1;
                assert!(cell.heights()[p.x as usize + p.y as usize * CELL_SIZE as usize] > water);
            }
        }
        assert!((all / 5..all * 9 / 10).contains(&dry), "{spec:?}: {dry} of {all}");
        assert!(plants > 40, "{spec:?}: {plants} plants");
    }
}

#[test]
fn rougher_elevations_stand_taller() {
    let tallest = |elevation| {
        (0..3)
            .map(|seed| {
                let sim = world(IslandSpec { elevation, ..spec(seed) });
                sim.terrain().land().flat_map(|(_, c)| c.heights().iter().copied()).max().unwrap()
            })
            .min()
            .unwrap()
    };
    let (flat, hilly, high) = (tallest(Elevation::Flat), tallest(Elevation::Hilly), tallest(Elevation::Mountainous));
    assert!(flat + 15 < hilly && hilly + 30 < high && high < MAX_HEIGHT, "{flat} {hilly} {high}");
}

#[test]
fn the_same_island_wherever_it_is_put() {
    let mut a = Table::new();
    let mut b = Table::new();
    a.island(0, 0, spec(3)).unwrap();
    b.island(7, 5, spec(3)).unwrap();
    let cells = |t: &Table| t.sim.terrain().land().map(|(_, c)| c.clone()).collect::<Vec<_>>();
    assert!(cells(&a) == cells(&b));
    b.island(0, 0, spec(4)).unwrap();
    assert!(a.sim.terrain().cell(CellPos::default()) != b.sim.terrain().cell(CellPos::default()));
}

#[test]
fn refused_off_the_world_and_over_land() {
    let mut t = Table::new();
    let events = t.island(3, 3, spec(1)).unwrap();
    assert!(events.iter().any(|e| matches!(e, Event::IslandPlaced { cells } if cells.len() == 4)));
    let before = t.sim.checksums().terrain;
    for (x, y) in [(3, 3), (4, 4), (2, 2), (9, 0), (-1, 0)] {
        assert_eq!(t.island(x, y, spec(1)), Err(Reject::InvalidIsland));
    }
    assert_eq!(t.sim.checksums().terrain, before);
    t.island(5, 3, spec(1)).unwrap();
}

#[test]
fn the_first_island_turns_until_it_fits() {
    let line = IslandSpec { shape: IslandShape::Line, ..spec(1) };
    let settings = WorldSettings { cells: (1, 4), first_island: Some(line), ..WorldSettings::ocean(1) };
    assert_eq!(Simulation::new(&settings).terrain().land().count(), 4);
    let settings = WorldSettings { cells: (2, 1), ..settings };
    assert_eq!(Simulation::new(&settings).terrain().land().count(), 0);
}

#[test]
fn off_the_world_is_sea_floor() {
    let t = Terrain::ocean(2, 2);
    for (x, y) in [(-1, 0), (512, 3), (i32::MIN, i32::MAX), (5, 5)] {
        assert_eq!((t.height(x, y), t.material(x, y)), (SEA_FLOOR, Material::SeaBed));
    }
}
