use serde::{Deserialize, Serialize};

use crate::{Company, Fixed, Handle, Pool, RouteId, Routes, wrap};

pub type VehicleId = Handle<Vehicle>;
pub type Vehicles = Pool<Vehicle>;

pub const MAX_MODEL_NAME: usize = 64;
/// Units a tick. Faster is refused.
pub const MAX_SPEED: Fixed = Fixed::int(64);

/// Something driving round a route. A placeholder until there are roads.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Vehicle {
    pub owner: Handle<Company>,
    pub route: RouteId,
    /// How far along the route, in `[0, length)`
    pub distance: Fixed,
    /// Units a tick. Negative goes backwards.
    pub speed: Fixed,
    /// Which model draws it. The simulation never looks at what that is.
    pub model: String,
}

pub(crate) fn advance(vehicles: &mut Vehicles, routes: &Routes) {
    for (_, v) in vehicles.iter_mut() {
        if let Some(route) = routes.get(v.route) {
            v.distance = wrap(v.distance + v.speed, route.length());
        }
    }
}
