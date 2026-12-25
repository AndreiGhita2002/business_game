use serde::{Deserialize, Serialize};

use crate::routes::MAX_COORDINATE;
use crate::vehicles::MAX_SPEED;
use crate::*;

/// The most bytes one command can take up. Longer ones are refused unread.
pub const MAX_COMMAND_BYTES: usize = 64 * 1024;
const MAX_NAME: usize = 64;

/// Something a player asks for, and the only thing that changes the world.
///
/// A request rather than a change: it is checked when it runs, as the world
/// may have moved on since it was sent, and refused if it no longer makes
/// sense. It may come from a stranger, so nothing in it can be trusted.
///
/// The order of these is the save and network format. Only ever append.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum Command {
    /// Someone new is playing, for a company of their own or one that exists.
    /// Host only.
    AddPlayer {
        player: PlayerId,
        name: String,
        company: Option<Handle<Company>>,
    },
    /// Host only.
    SetWaterLevel {
        level: u16,
    },
    /// Only the spec travels. Every machine grows the same island from it.
    PlaceIsland {
        cell: CellPos,
        spec: IslandSpec,
    },
    AddRoute {
        points: Vec<Point>,
    },
    SpawnVehicle {
        route: RouteId,
        distance: Fixed,
        speed: Fixed,
        model: String,
    },
    RemoveVehicle {
        vehicle: VehicleId,
    },
    SetVehicleSpeed {
        vehicle: VehicleId,
        speed: Fixed,
    },
    /// A city with its middle on a tile. Every machine lays out the same one.
    PlaceCity {
        at: TilePos,
        spec: CitySpec,
    },
}

/// A command and its place in the game: the tick it runs on, who sent it, and
/// where it comes among everything they sent.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct StampedCommand {
    pub tick: u64,
    pub player: PlayerId,
    pub sequence: u32,
    pub command: Command,
}

/// Why a command was refused.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum Reject {
    WrongTick,
    /// Two commands claimed the same place in a player's order
    Duplicate,
    UnknownPlayer,
    NotHost,
    NotOwner,
    InvalidPlayer,
    InvalidWaterLevel,
    /// Off the world, over land, or not enough room round the coast
    InvalidIsland,
    InvalidRoute,
    UnknownRoute,
    UnknownVehicle,
    InvalidVehicle,
    /// Too little of it would be on dry, flat and empty land
    InvalidCity,
}

impl Reject {
    /// For the player to read.
    pub fn message(self) -> &'static str {
        match self {
            Reject::WrongTick => "That came too late.",
            Reject::Duplicate => "That was sent twice.",
            Reject::UnknownPlayer => "You are not in this game.",
            Reject::NotHost => "Only the host can change that.",
            Reject::NotOwner => "That belongs to another company.",
            Reject::InvalidPlayer => "That player cannot join.",
            Reject::InvalidWaterLevel => "The water cannot go there.",
            Reject::InvalidIsland => "An island does not fit there.",
            Reject::InvalidRoute => "That route is not possible.",
            Reject::UnknownRoute => "That route no longer exists.",
            Reject::UnknownVehicle => "That vehicle no longer exists.",
            Reject::InvalidVehicle => "That vehicle is not possible.",
            Reject::InvalidCity => "There is not enough room for a city there.",
        }
    }
}

/// What a tick did, for whoever is showing the game. Lasts until the next one.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Event {
    PlayerAdded(PlayerId),
    WaterLevelChanged,
    /// An island has grown, some time after it was asked for
    IslandPlaced {
        cells: Vec<CellPos>,
    },
    /// The cells are those whose ground or plants changed
    CityPlaced {
        city: CityId,
        cells: Vec<CellPos>,
    },
    RouteAdded(RouteId),
    VehicleSpawned(VehicleId),
    VehicleRemoved(VehicleId),
    /// A command did what it asked, or began to. Answers every command that was not refused.
    Accepted {
        player: PlayerId,
        sequence: u32,
    },
    Rejected {
        player: PlayerId,
        sequence: u32,
        reason: Reject,
    },
}

fn good_name(name: &str) -> bool {
    (1..=MAX_NAME).contains(&name.len()) && !name.chars().any(char::is_control)
}

impl Command {
    pub(crate) fn apply(&self, by: PlayerId, world: &mut World) -> Result<(), Reject> {
        let player = world.players.get(&by).ok_or(Reject::UnknownPlayer)?;
        let (company, host) = (player.company, player.host);
        let only_host = || host.then_some(()).ok_or(Reject::NotHost);
        match self {
            Command::AddPlayer { player, name, company } => {
                only_host()?;
                if world.players.contains_key(player) || !good_name(name) {
                    return Err(Reject::InvalidPlayer);
                }
                let company = match company {
                    Some(c) => world.companies.get(*c).map(|_| *c).ok_or(Reject::InvalidPlayer)?,
                    None => world.companies.insert(Company { name: name.clone() }),
                };
                world.players.insert(*player, Player { name: name.clone(), company, host: false });
                world.emit(Event::PlayerAdded(*player));
            }
            Command::SetWaterLevel { level } => {
                only_host()?;
                if !(SEA_FLOOR..=MAX_HEIGHT).contains(level) {
                    return Err(Reject::InvalidWaterLevel);
                }
                world.water_level = *level;
                world.emit(Event::WaterLevelChanged);
            }
            Command::PlaceIsland { cell, spec } => {
                world.room_for(*cell, spec).ok_or(Reject::InvalidIsland)?;
                let ready = world.tick + spec.size.ticks_to_grow();
                world.growing.push(GrowingIsland { cell: *cell, spec: *spec, water: world.water_level, ready });
            }
            Command::AddRoute { points } => {
                let id = world.routes.insert(Route::new(points.clone()).ok_or(Reject::InvalidRoute)?);
                world.emit(Event::RouteAdded(id));
            }
            Command::SpawnVehicle { route, distance, speed, model } => {
                let length = world.routes.get(*route).ok_or(Reject::UnknownRoute)?.length();
                let model_ok = (1..=MAX_MODEL_NAME).contains(&model.len());
                if !model_ok || !good_speed(*speed) || *distance > MAX_COORDINATE || *distance < -MAX_COORDINATE {
                    return Err(Reject::InvalidVehicle);
                }
                let id = world.vehicles.insert(Vehicle {
                    owner: company,
                    route: *route,
                    distance: wrap(*distance, length),
                    speed: *speed,
                    model: model.clone(),
                });
                world.emit(Event::VehicleSpawned(id));
            }
            Command::RemoveVehicle { vehicle } => {
                owned(world, *vehicle, company)?;
                world.vehicles.remove(*vehicle);
                world.emit(Event::VehicleRemoved(*vehicle));
            }
            Command::SetVehicleSpeed { vehicle, speed } => {
                if !good_speed(*speed) {
                    return Err(Reject::InvalidVehicle);
                }
                owned(world, *vehicle, company)?.speed = *speed;
            }
            Command::PlaceCity { at, spec } => {
                let plan = cities::plan(&world.terrain, &world.cities, world.water_level, *at, spec)
                    .ok_or(Reject::InvalidCity)?;
                let cells = cities::build(&mut world.terrain, &plan);
                let city = world.cities.insert(City { at: *at, spec: *spec, buildings: plan.buildings });
                world.emit(Event::CityPlaced { city, cells });
            }
        }
        Ok(())
    }
}

fn good_speed(speed: Fixed) -> bool {
    (-MAX_SPEED..=MAX_SPEED).contains(&speed)
}

fn owned(world: &mut World, id: VehicleId, company: Handle<Company>) -> Result<&mut Vehicle, Reject> {
    let vehicle = world.vehicles.get_mut(id).ok_or(Reject::UnknownVehicle)?;
    if vehicle.owner == company { Ok(vehicle) } else { Err(Reject::NotOwner) }
}
