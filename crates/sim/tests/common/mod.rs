#![allow(dead_code)]

use sim::*;

pub fn stamp(tick: u64, player: PlayerId, sequence: u32, command: Command) -> StampedCommand {
    StampedCommand { tick, player, sequence, command }
}

/// A game being played by hand: every command runs on the next tick.
pub struct Table {
    pub sim: Simulation,
    pub sent: u32,
    pub log: Vec<StampedCommand>,
}

impl Table {
    pub fn new() -> Table {
        Table::with(&WorldSettings::ocean(1))
    }

    pub fn with(settings: &WorldSettings) -> Table {
        Table { sim: Simulation::new(settings), sent: 0, log: vec![] }
    }

    /// Runs a tick with one command in it and says how that went.
    pub fn play(&mut self, player: PlayerId, command: Command) -> Result<Vec<Event>, Reject> {
        let c = stamp(self.sim.tick(), player, self.sent, command);
        self.sent += 1;
        self.sim.step(std::slice::from_ref(&c));
        self.log.push(c);
        let events = self.sim.events().to_vec();
        match events.iter().find_map(|e| if let Event::Rejected { reason, .. } = e { Some(*reason) } else { None }) {
            Some(reason) => Err(reason),
            None => Ok(events),
        }
    }

    pub fn wait(&mut self, ticks: u32) {
        (0..ticks).for_each(|_| self.sim.step(&[]));
    }

    /// A 10 by 4 rectangle, 28 round.
    pub fn route(&mut self) -> RouteId {
        let points = [(0, 0), (10, 0), (10, 4), (0, 4)].map(|(x, y)| Point::int(x, y, 0)).to_vec();
        let events = self.play(0, Command::AddRoute { points }).unwrap();
        events.iter().find_map(|e| if let Event::RouteAdded(id) = e { Some(*id) } else { None }).unwrap()
    }

    pub fn car(&mut self, player: PlayerId, route: RouteId, distance: Fixed, speed: Fixed) -> VehicleId {
        let events = self.play(player, Command::SpawnVehicle { route, distance, speed, model: "car".into() }).unwrap();
        events.iter().find_map(|e| if let Event::VehicleSpawned(id) = e { Some(*id) } else { None }).unwrap()
    }

    pub fn island(&mut self, x: i32, y: i32, spec: IslandSpec) -> Result<Vec<Event>, Reject> {
        self.play(0, Command::PlaceIsland { cell: CellPos { x, y }, spec })
    }
}

pub fn spec(seed: u32) -> IslandSpec {
    IslandSpec {
        shape: IslandShape::Square,
        rotation: 0,
        elevation: Elevation::Hilly,
        biome: Biome::Grassland,
        seed,
        size: IslandSize::X1,
    }
}

/// A little of everything, for tests that only want a game with things in it.
pub fn busy() -> Table {
    let mut t = Table::new();
    let route = t.route();
    t.car(0, route, Fixed::int(3), Fixed::ratio(1, 3));
    let gone = t.car(0, route, Fixed::int(9), Fixed::ratio(-2, 7));
    t.car(0, route, Fixed::int(20), Fixed::ONE);
    t.play(0, Command::RemoveVehicle { vehicle: gone }).unwrap();
    t.play(0, Command::AddPlayer { player: 7, name: "Ada".into(), company: None }).unwrap();
    t.island(2, 3, spec(5)).unwrap();
    t.play(0, Command::SetWaterLevel { level: 30 }).unwrap();
    t.island(10, 8, IslandSpec { elevation: Elevation::Flat, size: IslandSize::X2, ..spec(7) }).unwrap();
    t.wait(65);
    let village = CitySpec { size: CitySize::Village, seed: 2 };
    t.play(0, Command::PlaceCity { at: TilePos { x: 370, y: 306 }, spec: village }).unwrap();
    // And one that is still on its way
    t.island(8, 3, spec(6)).unwrap();
    t
}
