//! Players that are programs. They see what a person sees and can do no more
//! than one: read the simulation and send commands. No floating point here
//! either, so that a scripted game is the same everywhere.

use sim::{
    CELL_SIZE, CellPos, Command, Fixed, IslandSpec, PlayerId, Point, Rng, Simulation, TICKS_PER_SECOND, Terrain,
    island_cells,
};

pub trait Script {
    /// Called before every tick, for whatever this player wants to do in it.
    fn act(&mut self, sim: &Simulation, me: PlayerId) -> Vec<Command>;
}

/// How far apart the points of a loop are
const STRIDE: i32 = 4;

/// A rectangular way round over dry land, following the ground, as near to
/// `near` as there is a good place for one.
pub fn loop_over_land(terrain: &Terrain, water: u16, near: (i32, i32)) -> Option<Vec<Point>> {
    let mut best: Option<(i32, Vec<(i32, i32)>)> = None;
    for (cell, _) in terrain.land() {
        for i in 0..16 {
            let middle = (cell.x * CELL_SIZE + 32 + i % 4 * 64, cell.y * CELL_SIZE + 32 + i / 4 * 64);
            let away = (middle.0 - near.0).abs().max((middle.1 - near.1).abs());
            for (w, h) in [(15, 10), (10, 15), (8, 6)] {
                let corner = (middle.0 - w * STRIDE, middle.1 - h * STRIDE);
                let mut around = Vec::new();
                around.extend((0..w * 2).map(|i| (i, 0)));
                around.extend((0..h * 2).map(|i| (w * 2, i)));
                around.extend((0..w * 2).map(|i| (w * 2 - i, h * 2)));
                around.extend((0..h * 2).map(|i| (0, h * 2 - i)));
                let around: Vec<_> =
                    around.into_iter().map(|(x, y)| (corner.0 + x * STRIDE, corner.1 + y * STRIDE)).collect();
                if around.iter().any(|p| terrain.height(p.0, p.1) <= water + 1) {
                    continue;
                }
                let climb: i32 = (0..around.len())
                    .map(|i| {
                        let (a, b) = (around[i], around[(i + 1) % around.len()]);
                        (terrain.height(a.0, a.1) as i32 - terrain.height(b.0, b.1) as i32).pow(2)
                    })
                    .sum();
                // Short and steep loses to long and level, and far to near
                let cost = climb * 60 / (w + h) + away;
                if best.as_ref().is_none_or(|(c, _)| cost < *c) {
                    best = Some((cost, around));
                }
            }
        }
    }
    let (_, around) = best?;
    // Over the highest ground a car would touch there
    let top = |x: i32, y: i32| {
        (-3..=3).flat_map(|i| (-3..=3).map(move |j| (i, j))).map(|(i, j)| terrain.height(x + i, y + j)).max()
    };
    Some(around.into_iter().map(|(x, y)| Point::int(x as i64, y as i64, top(x, y).unwrap() as i64)).collect())
}

/// Lays a loop and puts cars on it.
pub struct Traffic {
    pub cars: u32,
    /// Where to look for a place for the loop first
    pub near: (i32, i32),
    asked: bool,
    spawned: u32,
}

impl Traffic {
    pub fn new(cars: u32, near: (i32, i32)) -> Traffic {
        Traffic { cars, near, asked: false, spawned: 0 }
    }
}

const CARS: [&str; 3] = ["car.blue", "car.red", "car.yellow"];

impl Script for Traffic {
    fn act(&mut self, sim: &Simulation, _: PlayerId) -> Vec<Command> {
        if !self.asked {
            let points = loop_over_land(sim.terrain(), sim.water_level(), self.near);
            self.asked = points.is_some();
            return points.map(|points| Command::AddRoute { points }).into_iter().collect();
        }
        let Some((route, r)) = sim.routes().iter().last() else { return vec![] };
        if self.spawned >= self.cars {
            return vec![];
        }
        let i = self.spawned as i64;
        self.spawned += 1;
        vec![Command::SpawnVehicle {
            route,
            distance: r.length() * i / self.cars.max(1) as i64,
            speed: Fixed::ratio(18 + i % 5, TICKS_PER_SECOND as i64),
            model: CARS[i as usize % 3].into(),
        }]
    }
}

/// Puts islands into the sea, one every so often, until none fits any more.
pub struct Settler {
    pub every: u64,
    pub most: u32,
    rng: Rng,
    placed: u32,
}

impl Settler {
    pub fn new(seed: u64, every: u64, most: u32) -> Settler {
        Settler { every: every.max(1), most, rng: Rng::new(seed, 0x7365_7474), placed: 0 }
    }
}

impl Script for Settler {
    fn act(&mut self, sim: &Simulation, _: PlayerId) -> Vec<Command> {
        if !sim.tick().is_multiple_of(self.every) || self.placed >= self.most {
            return vec![];
        }
        let (w, h) = sim.terrain().cells();
        for _ in 0..40 {
            let seed = (self.rng.next_u32() as u64) << 32 | self.rng.next_u32() as u64;
            let spec = IslandSpec::random(seed);
            let cell = CellPos { x: self.rng.below(w as u32) as i32, y: self.rng.below(h as u32) as i32 };
            if island_cells(sim.terrain(), cell, &spec, sim.water_level()).is_some() {
                self.placed += 1;
                return vec![Command::PlaceIsland { cell, spec }];
            }
        }
        vec![]
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::Session;
    use sim::{DEFAULT_WORLD_CELLS, Event, WorldSettings};

    const MIDDLE: (i32, i32) = (DEFAULT_WORLD_CELLS * CELL_SIZE / 2, DEFAULT_WORLD_CELLS * CELL_SIZE / 2);

    #[test]
    fn scripted_players_only_ask_for_what_is_allowed() {
        let mut session = Session::single_player(Simulation::new(&WorldSettings::new(3)));
        let mut scripts: Vec<Box<dyn Script>> =
            vec![Box::new(Settler::new(3, 20, 3)), Box::new(Traffic::new(6, MIDDLE))];
        for _ in 0..200 {
            for s in &mut scripts {
                for c in s.act(session.sim(), 0) {
                    session.send(c);
                }
            }
            session.step();
            assert!(!session.sim().events().iter().any(|e| matches!(e, Event::Rejected { .. })));
        }
        assert_eq!(session.sim().terrain().land().count(), 16);
        assert_eq!(session.sim().vehicles().len(), 6);
    }

    #[test]
    fn a_loop_stays_on_dry_land_on_every_kind_of_island() {
        for seed in 0..12 {
            let sim = Simulation::new(&WorldSettings::new(seed));
            if let Some(points) = loop_over_land(sim.terrain(), sim.water_level(), MIDDLE) {
                assert!(sim::Route::new(points.clone()).is_some());
                assert!(points.iter().all(|p| p.z > Fixed::int(sim.water_level() as i64)));
            }
        }
        assert!(loop_over_land(&Terrain::ocean(3, 3), 24, (0, 0)).is_none());
    }
}
