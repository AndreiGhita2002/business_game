//! Where cities go, and what they do to the ground.

mod common;
use common::*;
use sim::*;
use std::collections::BTreeSet;

/// The usual first island, which is large and flat, and the tile in its middle.
fn island() -> (Table, TilePos) {
    let t = Table::with(&WorldSettings::new(8));
    let (w, h) = t.sim.terrain().size();
    (t, TilePos::of(w / 2, h / 2))
}

fn city(size: CitySize) -> CitySpec {
    CitySpec { size, seed: 5 }
}

fn place(t: &mut Table, at: TilePos, spec: CitySpec) -> Result<Vec<CellPos>, Reject> {
    let events = t.play(0, Command::PlaceCity { at, spec })?;
    let cells =
        events.into_iter().find_map(|e| if let Event::CityPlaced { cells, .. } = e { Some(cells) } else { None });
    Ok(cells.unwrap())
}

fn columns(at: TilePos, tiles: i32) -> impl Iterator<Item = (i32, i32)> {
    let across = tiles * TILE_SIZE;
    (0..across * across).map(move |i| (at.x * TILE_SIZE + i % across, at.y * TILE_SIZE + i / across))
}

#[test]
fn a_city_has_paved_roads_and_nothing_growing_on_it() {
    for size in CitySize::ALL {
        let (mut t, at) = island();
        let plan = t.sim.plan_city(at, &city(size)).unwrap();
        let before = t.sim.terrain().clone();
        let cells = place(&mut t, at, city(size)).unwrap();
        let terrain = t.sim.terrain();
        let built = &t.sim.cities().iter().next().unwrap().1.buildings;
        assert_eq!(*built, plan.buildings, "it is what the preview showed");

        let road = |t: &TilePos| columns(*t, 1).all(|(x, y)| terrain.material(x, y) == Material::Road);
        assert!(plan.roads.iter().all(road));
        let same_heights = |c: (CellPos, &Cell)| before.cell(c.0).unwrap().heights() == c.1.heights();
        assert!(terrain.land().all(same_heights), "a flat island is level enough");

        let mut used: BTreeSet<TilePos> = plan.roads.iter().copied().collect();
        assert_eq!(used.len(), plan.roads.len(), "no road twice");
        for b in built {
            used.extend(b.tiles());
        }
        let lots = built.iter().map(|b| b.tiles().count()).sum::<usize>();
        assert_eq!(used.len(), plan.roads.len() + lots, "nothing on top of anything else");
        for (c, cell) in terrain.land() {
            assert_eq!(cell.hash(), cell.rehash());
            assert_eq!(cells.contains(&c), before.cell(c) != Some(cell), "all that changed is told, and no more");
            let tile = |p: &Plant| TilePos::of(c.x * CELL_SIZE + p.x as i32, c.y * CELL_SIZE + p.y as i32);
            assert!(!cell.plants().iter().any(|p| used.contains(&tile(p))));
        }
    }
}

#[test]
fn in_the_hills_lots_are_levelled_and_steep_ones_left_out() {
    let hills = IslandSpec { elevation: Elevation::Hilly, ..IslandSpec::first(8) };
    let mut t = Table::with(&WorldSettings { first_island: Some(hills), ..WorldSettings::ocean(1) });
    let (w, h) = t.sim.terrain().size();
    let middle = TilePos::of(w / 2, h / 2);
    let spots = (-24..24).step_by(4).flat_map(|y| (-24..24).step_by(4).map(move |x| (x, y)));
    let spots = spots.map(|(x, y)| TilePos { x: middle.x + x, y: middle.y + y });
    let lots = |at| t.sim.plan_city(at, &city(CitySize::Town)).map_or(0, |p| p.buildings.len());
    let at = spots.max_by_key(|at| lots(*at)).unwrap();
    assert!((20..100).contains(&lots(at)), "{}", lots(at));
    place(&mut t, at, city(CitySize::Town)).unwrap();
    for b in &t.sim.cities().iter().next().unwrap().1.buildings {
        let heights: BTreeSet<u16> =
            b.tiles().flat_map(|t| columns(t, 1)).map(|(x, y)| t.sim.terrain().height(x, y)).collect();
        assert_eq!(heights.len(), 1);
    }
}

#[test]
fn roads_all_hang_together_and_every_building_faces_one() {
    // Over the coast, where much of it is left out
    let (t, at) = island();
    let mut trimmed = 0;
    let whole = t.sim.plan_city(at, &city(CitySize::City)).unwrap();
    for x in (0..60).step_by(3) {
        let Some(plan) = t.sim.plan_city(TilePos { x: at.x + x, y: at.y + x / 2 }, &city(CitySize::City)) else {
            continue;
        };
        trimmed += (plan.roads.len() < whole.roads.len()) as u32;
        let beside = |t: &TilePos| [(1, 0), (-1, 0), (0, 1), (0, -1)].map(|(x, y)| TilePos { x: t.x + x, y: t.y + y });
        let mut left: BTreeSet<TilePos> = plan.roads.iter().copied().collect();
        let mut open = vec![left.pop_first().unwrap()];
        while let Some(t) = open.pop() {
            open.extend(beside(&t).into_iter().filter(|n| left.remove(n)));
        }
        assert!(left.is_empty());
        let roads: BTreeSet<TilePos> = plan.roads.iter().copied().collect();
        for b in &plan.buildings {
            // All along its front, whichever way that is
            let ((w, h), at) = (b.size(), b.at);
            let front: Vec<(i32, i32)> = match b.turn {
                0 => (0..w).map(|i| (i, -1)).collect(),
                1 => (0..h).map(|i| (w, i)).collect(),
                2 => (0..w).map(|i| (i, h)).collect(),
                _ => (0..h).map(|i| (-1, i)).collect(),
            };
            assert!(front.iter().all(|(x, y)| roads.contains(&TilePos { x: at.x + x, y: at.y + y })), "{b:?}");
        }
    }
    assert!(trimmed > 0);
}

#[test]
fn there_are_buildings_of_every_kind_in_every_shape() {
    let (t, at) = island();
    let plan = t.sim.plan_city(at, &city(CitySize::City)).unwrap();
    for kind in BuildingKind::ALL {
        for shape in BuildingShape::ALL {
            assert!(plan.buildings.iter().any(|b| (b.kind, b.shape) == (kind, shape)), "{kind:?} {shape:?}");
        }
    }
    let lots: usize = plan.buildings.iter().map(|b| b.tiles().count()).sum::<usize>() / 4;
    assert!(lots >= 7 * 7 * 8, "only the middle of a block may stay empty: {lots}");
}

#[test]
fn larger_cities_have_more_of_everything() {
    let (t, at) = island();
    let counts = CitySize::ALL.map(|size| {
        let plan = t.sim.plan_city(at, &city(size)).unwrap();
        BuildingKind::ALL.map(|k| plan.buildings.iter().filter(|b| b.kind == k).count())
    });
    assert!(counts[0].iter().all(|n| *n > 0), "{counts:?}");
    for i in 0..3 {
        assert!(counts[0][i] < counts[1][i] && counts[1][i] < counts[2][i], "{counts:?}");
    }
}

#[test]
fn cities_are_refused_at_sea_on_each_other_and_out_of_the_world() {
    let (mut t, at) = island();
    let spec = city(CitySize::Town);
    place(&mut t, at, spec).unwrap();
    let before = t.sim.checksums();
    for (x, y) in [(at.x, at.y), (at.x + 1, at.y), (3, 3), (-1, 0), (i32::MAX, i32::MIN), (i32::MIN, i32::MAX)] {
        assert_eq!(place(&mut t, TilePos { x, y }, spec), Err(Reject::InvalidCity), "{x}, {y}");
    }
    assert_eq!(before.differences(&t.sim.checksums()), ["core"], "only the clock went on");
}

#[test]
fn a_city_survives_being_saved() {
    let (mut t, at) = island();
    place(&mut t, at, city(CitySize::Town)).unwrap();
    let (again, _) = load(&save(&t.sim, &[])).unwrap();
    assert_eq!(again.checksums(), t.sim.checksums());
    assert_eq!(again.plan_city(at, &city(CitySize::Village)), None, "it is still in the way");
}
