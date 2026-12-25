use serde::{Deserialize, Deserializer, Serialize};

use crate::{Fixed, Handle, Pool, mul_div, wrap};

/// A place in the world: x and y along the ground, z up.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Point {
    pub x: Fixed,
    pub y: Fixed,
    pub z: Fixed,
}

impl Point {
    pub fn int(x: i64, y: i64, z: i64) -> Point {
        Point { x: Fixed::int(x), y: Fixed::int(y), z: Fixed::int(z) }
    }
}

pub type RouteId = Handle<Route>;
pub type Routes = Pool<Route>;

pub const MAX_ROUTE_POINTS: usize = 1024;
/// Coordinates further out than this are refused, which keeps sums of them far
/// from overflowing.
pub const MAX_COORDINATE: Fixed = Fixed::int(1 << 20);

/// A closed loop whose segments each run along x or y, so that lengths are
/// exact. A placeholder until there are roads.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct Route {
    points: Vec<Point>,
    /// How far round each point is, and then the full length
    #[serde(skip)]
    along: Vec<Fixed>,
}

/// Where something on a route is.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct RoutePose {
    pub position: Point,
    /// The way the segment runs: one of these is 1 or -1 and the other 0
    pub dir: (i8, i8),
    pub segment: u32,
}

impl Route {
    pub fn new(points: Vec<Point>) -> Option<Route> {
        if !(2..=MAX_ROUTE_POINTS).contains(&points.len()) {
            return None;
        }
        let mut along = vec![Fixed::ZERO];
        for (i, a) in points.iter().enumerate() {
            if [a.x, a.y, a.z].iter().any(|v| *v > MAX_COORDINATE || *v < -MAX_COORDINATE) {
                return None;
            }
            let b = points[(i + 1) % points.len()];
            // Both would be a diagonal, neither a segment with no direction
            if (a.x != b.x) == (a.y != b.y) {
                return None;
            }
            along.push(along[i] + (b.x - a.x).abs() + (b.y - a.y).abs());
        }
        Some(Route { points, along })
    }

    pub fn points(&self) -> &[Point] {
        &self.points
    }

    pub fn length(&self) -> Fixed {
        self.along[self.points.len()]
    }

    /// Where `distance` along the loop is, wrapped onto it either way.
    pub fn pose(&self, distance: Fixed) -> RoutePose {
        let d = wrap(distance, self.length());
        let segment = self.along.partition_point(|a| *a <= d) - 1;
        let (a, b) = (self.points[segment], self.points[(segment + 1) % self.points.len()]);
        let (into, length) = (d - self.along[segment], self.along[segment + 1] - self.along[segment]);
        let dir = ((b.x - a.x).0.signum(), (b.y - a.y).0.signum());
        RoutePose {
            position: Point {
                x: a.x + into * dir.0,
                y: a.y + into * dir.1,
                z: a.z + mul_div(b.z - a.z, into, length),
            },
            dir: (dir.0 as i8, dir.1 as i8),
            segment: segment as u32,
        }
    }
}

impl<'de> Deserialize<'de> for Route {
    fn deserialize<D: Deserializer<'de>>(d: D) -> Result<Route, D::Error> {
        #[derive(Deserialize)]
        struct Raw {
            points: Vec<Point>,
        }
        Route::new(Raw::deserialize(d)?.points).ok_or_else(|| serde::de::Error::custom("a route is damaged"))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A 10 by 4 rectangle, 28 round.
    fn rectangle() -> Vec<Point> {
        [(0, 0), (10, 0), (10, 4), (0, 4)].map(|(x, y)| Point::int(x, y, 0)).to_vec()
    }

    #[test]
    fn what_makes_a_route() {
        assert_eq!(Route::new(rectangle()).unwrap().length(), Fixed::int(28));
        assert!(Route::new(vec![Point::int(0, 0, 0), Point::int(5, 0, 0)]).is_some(), "there and back");
        for bad in [
            vec![],
            vec![Point::int(0, 0, 0)],
            vec![Point::int(0, 0, 0), Point::int(10, 0, 0), Point::int(0, 4, 0)],
            vec![Point::int(0, 0, 0), Point::int(0, 0, 5), Point::int(10, 0, 0)],
            vec![Point::int(0, 0, 0), Point { x: Fixed(i64::MAX), ..Default::default() }],
        ] {
            assert!(Route::new(bad).is_none());
        }
    }

    #[test]
    fn poses_along_the_loop() {
        let route = Route::new(rectangle()).unwrap();
        let at = |d| route.pose(d);
        assert_eq!(at(Fixed::ZERO).position, Point::int(0, 0, 0));
        assert_eq!(at(Fixed::ratio(5, 2)).position.x, Fixed::ratio(5, 2));
        // A corner belongs to the segment leaving it
        assert_eq!((at(Fixed::int(10)).segment, at(Fixed::int(10)).dir), (1, (0, 1)));
        assert_eq!((at(Fixed::int(25)).position, at(Fixed::int(25)).dir), (Point::int(0, 3, 0), (0, -1)));
        assert_eq!(at(Fixed::int(30)).position, Point::int(2, 0, 0));
        assert_eq!(at(Fixed::int(-1)).position, Point::int(0, 1, 0));
    }

    #[test]
    fn height_is_interpolated_along_a_segment() {
        let points = [(0, 0, 0), (8, 0, 4), (8, 2, 4), (0, 2, 0)].map(|(x, y, z)| Point::int(x, y, z));
        let route = Route::new(points.to_vec()).unwrap();
        for (d, z) in [(2, 1), (4, 2), (9, 4), (14, 2)] {
            assert_eq!(route.pose(Fixed::int(d)).position.z, Fixed::int(z));
        }
    }
}
