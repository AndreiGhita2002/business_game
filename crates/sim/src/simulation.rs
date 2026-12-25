use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};

use crate::*;

/// What a new game starts from.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct WorldSettings {
    pub seed: u64,
    pub cells: (i32, i32),
    pub water_level: u16,
    /// Put in the middle of the world, turned if it has to be to fit
    pub first_island: Option<IslandSpec>,
    pub host_name: String,
}

impl WorldSettings {
    /// The usual world, with a square grassland island drawn from the seed.
    pub fn new(seed: u64) -> WorldSettings {
        WorldSettings { first_island: Some(IslandSpec::first(seed)), ..WorldSettings::ocean(seed) }
    }

    pub fn ocean(seed: u64) -> WorldSettings {
        WorldSettings {
            seed,
            cells: (DEFAULT_WORLD_CELLS, DEFAULT_WORLD_CELLS),
            water_level: DEFAULT_WATER_LEVEL,
            first_island: None,
            host_name: "Player".into(),
        }
    }
}

/// Everything there is, in a form that can be changed. Only commands and the
/// systems in [`Simulation::step`] ever hold one.
///
/// All of it is saved and all of it is in the checksum, the events aside.
#[derive(Clone, Serialize, Deserialize)]
pub struct World {
    pub(crate) tick: u64,
    pub(crate) seed: u64,
    pub(crate) water_level: u16,
    pub(crate) players: BTreeMap<PlayerId, Player>,
    pub(crate) companies: Pool<Company>,
    pub(crate) terrain: Terrain,
    pub(crate) routes: Routes,
    pub(crate) vehicles: Vehicles,
    #[serde(skip)]
    events: Vec<Event>,
}

impl World {
    pub(crate) fn emit(&mut self, event: Event) {
        self.events.push(event);
    }
}

/// A hash for each part of the world, so that two machines that disagree can
/// tell what they disagree about.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Checksums {
    pub core: u64,
    pub players: u64,
    pub terrain: u64,
    pub routes: u64,
    pub vehicles: u64,
}

impl Checksums {
    pub fn parts(&self) -> [(&'static str, u64); 5] {
        [
            ("core", self.core),
            ("players", self.players),
            ("terrain", self.terrain),
            ("routes", self.routes),
            ("vehicles", self.vehicles),
        ]
    }

    pub fn total(&self) -> u64 {
        let mut h = Fnv::default();
        self.parts().iter().for_each(|(_, v)| h.word(*v));
        h.finish()
    }

    /// The names of the parts the two do not agree on.
    pub fn differences(&self, other: &Checksums) -> Vec<&'static str> {
        self.parts().iter().zip(other.parts()).filter(|(a, b)| a.1 != b.1).map(|(a, _)| a.0).collect()
    }
}

#[derive(Clone)]
pub struct Simulation {
    pub(crate) world: World,
    wind: WindField,
}

impl Simulation {
    pub fn new(settings: &WorldSettings) -> Simulation {
        let mut terrain = Terrain::ocean(settings.cells.0, settings.cells.1);
        if let Some(mut spec) = settings.first_island {
            for _ in 0..4 {
                if let Some(cell) = centred_cell(&terrain, &spec) {
                    place_island(&mut terrain, cell, &spec, settings.water_level);
                    break;
                }
                spec.rotation = (spec.rotation + 1) % 4;
            }
        }
        let mut companies = Pool::default();
        let company = companies.insert(Company { name: settings.host_name.clone() });
        let host = Player { name: settings.host_name.clone(), company, host: true };
        Simulation::from_world(World {
            tick: 0,
            seed: settings.seed,
            water_level: settings.water_level.clamp(SEA_FLOOR, MAX_HEIGHT),
            players: BTreeMap::from([(0, host)]),
            companies,
            terrain,
            routes: Routes::default(),
            vehicles: Vehicles::default(),
            events: Vec::new(),
        })
    }

    pub(crate) fn from_world(world: World) -> Simulation {
        Simulation { wind: WindField::new(world.seed), world }
    }

    /// Runs one tick: the commands, in an order that does not depend on how
    /// they arrived, and then every system.
    pub fn step(&mut self, commands: &[StampedCommand]) {
        let world = &mut self.world;
        world.events.clear();

        let mut ordered: Vec<&StampedCommand> = commands.iter().collect();
        ordered.sort_by_key(|c| (c.player, c.sequence));
        let same = |a: &StampedCommand, b: &StampedCommand| (a.player, a.sequence) == (b.player, b.sequence);
        for (i, c) in ordered.iter().enumerate() {
            let twice = (i > 0 && same(ordered[i - 1], c)) || ordered.get(i + 1).is_some_and(|n| same(n, c));
            let result = if c.tick != world.tick {
                Err(Reject::WrongTick)
            } else if twice {
                // Both are refused: running the first would make the outcome
                // depend on which arrived first
                Err(Reject::Duplicate)
            } else {
                c.command.apply(c.player, world)
            };
            let (player, sequence) = (c.player, c.sequence);
            world.emit(match result {
                Ok(()) => Event::Accepted { player, sequence },
                Err(reason) => Event::Rejected { player, sequence, reason },
            });
        }

        vehicles::advance(&mut world.vehicles, &world.routes);
        world.tick += 1;
    }

    /// How many ticks have run, and so the one the next step runs.
    pub fn tick(&self) -> u64 {
        self.world.tick
    }

    pub fn seed(&self) -> u64 {
        self.world.seed
    }

    /// What the last step did, in order.
    pub fn events(&self) -> &[Event] {
        &self.world.events
    }

    pub fn terrain(&self) -> &Terrain {
        &self.world.terrain
    }

    pub fn water_level(&self) -> u16 {
        self.world.water_level
    }

    pub fn players(&self) -> &BTreeMap<PlayerId, Player> {
        &self.world.players
    }

    pub fn companies(&self) -> &Pool<Company> {
        &self.world.companies
    }

    pub fn routes(&self) -> &Routes {
        &self.world.routes
    }

    pub fn vehicles(&self) -> &Vehicles {
        &self.world.vehicles
    }

    pub fn vehicle_pose(&self, id: VehicleId) -> Option<RoutePose> {
        let v = self.world.vehicles.get(id)?;
        Some(self.world.routes.get(v.route)?.pose(v.distance))
    }

    pub fn wind(&self, x: Fixed, y: Fixed) -> Wind {
        self.wind.at(self.world.tick, x, y)
    }

    pub fn checksums(&self) -> Checksums {
        // Taken apart by name, so that a new field cannot be forgotten here
        let World { tick, seed, water_level, players, companies, terrain, routes, vehicles, events: _ } = &self.world;
        Checksums {
            core: hash(&(tick, seed, water_level)),
            players: hash(&(players, companies)),
            terrain: terrain.hash(),
            routes: hash(routes),
            vehicles: hash(vehicles),
        }
    }

    pub fn checksum(&self) -> u64 {
        self.checksums().total()
    }
}

fn hash(part: &impl Serialize) -> u64 {
    Fnv::of(&postcard::to_allocvec(part).expect("the world can always be written"))
}
