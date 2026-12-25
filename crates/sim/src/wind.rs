use crate::{Fixed, PerlinNoise, TICKS_PER_SECOND};

/// Voxels a second along each axis.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Wind {
    pub x: Fixed,
    pub y: Fixed,
}

impl Wind {
    pub fn strength(self) -> Fixed {
        let square = |v: Fixed| (v.0 as i128 * v.0 as i128) as u128;
        Fixed((square(self.x) + square(self.y)).isqrt() as i64)
    }
}

/// The wind at a place and time. Follows from the seed alone, so it is never
/// saved or sent, and nothing about it can go out of step.
#[derive(Clone)]
pub struct WindField(std::sync::Arc<PerlinNoise>);

/// The strongest either axis can blow
const PEAK: i64 = 16;
/// How long the wind takes to become unrelated to what it was
const CHANGE_SECONDS: i64 = 240;
/// How far apart two places have to be to have unrelated wind
const REACH: i64 = 3000;

impl WindField {
    pub fn new(seed: u64) -> WindField {
        WindField(std::sync::Arc::new(PerlinNoise::new((seed ^ (seed >> 32)) as u32 ^ 0x7769_6e64)))
    }

    pub fn at(&self, tick: u64, x: Fixed, y: Fixed) -> Wind {
        // The noise repeats every 256 of its own units, so the tick can be
        // brought into one repeat and never overflows
        let change = CHANGE_SECONDS * TICKS_PER_SECOND as i64;
        let time = Fixed::ratio((tick % (change as u64 * 256)) as i64, change);
        let place = (x + y / 2) / REACH;
        let axis = |lane: i64| {
            let n = self.0.octaves(time + place, Fixed::int(lane) + Fixed::HALF + place / 3, 3);
            (n * (2 * PEAK)).clamp(Fixed::int(-PEAK), Fixed::int(PEAK))
        };
        Wind { x: axis(11), y: axis(97) }
    }
}

/// [`WindField::at`] for a single look. Keep a field to ask more than once.
pub fn wind_at(seed: u64, tick: u64, x: Fixed, y: Fixed) -> Wind {
    WindField::new(seed).at(tick, x, y)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn changes_slowly_and_stays_within_its_peak() {
        let field = WindField::new(5);
        let mut strongest = Fixed::ZERO;
        let mut last = field.at(0, Fixed::ZERO, Fixed::ZERO);
        for tick in (20..400_000).step_by(20) {
            let now = field.at(tick, Fixed::ZERO, Fixed::ZERO);
            assert!((now.x - last.x).abs() < Fixed::ONE && (now.y - last.y).abs() < Fixed::ONE);
            strongest = strongest.max(now.strength());
            last = now;
        }
        assert!(strongest > Fixed::int(6) && strongest <= Fixed::int(23), "{strongest:?}");
    }

    #[test]
    fn a_very_old_game_still_has_wind() {
        wind_at(1, u64::MAX, Fixed::int(8000), Fixed::int(8000));
    }
}
