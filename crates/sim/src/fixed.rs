use std::ops::{Add, AddAssign, Div, Mul, Neg, Sub, SubAssign};

use serde::{Deserialize, Serialize};

/// A 48.16 fixed point number, the simulation's only fractional type. One unit
/// is one voxel.
///
/// Integers give the same answer on every machine, which hardware fractional
/// maths does not promise. Products go through 128 bits, so they are right for
/// any value the simulation has a use for.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(transparent)]
pub struct Fixed(pub i64);

impl Fixed {
    pub const FRAC_BITS: u32 = 16;
    pub const ZERO: Fixed = Fixed(0);
    pub const ONE: Fixed = Fixed(1 << Self::FRAC_BITS);
    pub const HALF: Fixed = Fixed(1 << (Self::FRAC_BITS - 1));

    pub const fn int(v: i64) -> Fixed {
        Fixed(v << Self::FRAC_BITS)
    }

    /// `num / den`, rounded towards zero.
    pub const fn ratio(num: i64, den: i64) -> Fixed {
        Fixed((num << Self::FRAC_BITS) / den)
    }

    /// The whole part, rounded towards negative infinity.
    pub const fn floor(self) -> i64 {
        self.0 >> Self::FRAC_BITS
    }

    pub const fn abs(self) -> Fixed {
        Fixed(self.0.abs())
    }

    /// Reads a decimal such as `-1.25` exactly as every other machine does,
    /// which going through a float would not promise.
    pub fn parse(text: &str) -> Option<Fixed> {
        let text = text.trim();
        let (negative, digits) = match text.strip_prefix('-') {
            Some(rest) => (true, rest),
            None => (false, text),
        };
        let (whole, part) = digits.split_once('.').unwrap_or((digits, "0"));
        let all_digits = |s: &str| !s.is_empty() && s.bytes().all(|b| b.is_ascii_digit());
        if !all_digits(whole) || !all_digits(part) || part.len() > 9 {
            return None;
        }
        let whole: i64 = whole.parse().ok().filter(|w| *w < 1 << 40)?;
        let scale = 10i64.pow(part.len() as u32);
        let raw = (whole << Self::FRAC_BITS) + (part.parse::<i64>().ok()? << Self::FRAC_BITS) / scale;
        Some(Fixed(if negative { -raw } else { raw }))
    }
}

impl Add for Fixed {
    type Output = Fixed;
    fn add(self, o: Fixed) -> Fixed {
        Fixed(self.0 + o.0)
    }
}
impl Sub for Fixed {
    type Output = Fixed;
    fn sub(self, o: Fixed) -> Fixed {
        Fixed(self.0 - o.0)
    }
}
impl Neg for Fixed {
    type Output = Fixed;
    fn neg(self) -> Fixed {
        Fixed(-self.0)
    }
}
impl Mul for Fixed {
    type Output = Fixed;
    fn mul(self, o: Fixed) -> Fixed {
        Fixed(((self.0 as i128 * o.0 as i128) >> Self::FRAC_BITS) as i64)
    }
}
impl Mul<i64> for Fixed {
    type Output = Fixed;
    fn mul(self, k: i64) -> Fixed {
        Fixed(self.0 * k)
    }
}
impl Div<i64> for Fixed {
    type Output = Fixed;
    fn div(self, k: i64) -> Fixed {
        Fixed(self.0 / k)
    }
}
impl AddAssign for Fixed {
    fn add_assign(&mut self, o: Fixed) {
        *self = *self + o;
    }
}
impl SubAssign for Fixed {
    fn sub_assign(&mut self, o: Fixed) {
        *self = *self - o;
    }
}

/// `a * b / c` with the product held wide, rounded towards zero.
pub fn mul_div(a: Fixed, b: Fixed, c: Fixed) -> Fixed {
    Fixed((a.0 as i128 * b.0 as i128 / c.0 as i128) as i64)
}

/// `value` brought into `[0, length)`, as a distance along a loop is. Works for
/// negative values. `length` must be positive.
pub fn wrap(value: Fixed, length: Fixed) -> Fixed {
    Fixed(value.0.rem_euclid(length.0))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn integers_and_ratios_are_exact() {
        assert_eq!(Fixed::int(3) + Fixed::ratio(1, 4), Fixed::ratio(13, 4));
        assert_eq!(Fixed::ratio(1, 2) * Fixed::ratio(1, 2), Fixed::ratio(1, 4));
        assert_eq!(Fixed::int(-3) * Fixed::ratio(1, 2), Fixed::ratio(-3, 2));
        assert_eq!(Fixed::int(100_000) * Fixed::int(100_000), Fixed::int(10_000_000_000));
        assert_eq!(mul_div(Fixed::int(10), Fixed::int(3), Fixed::int(4)), Fixed::ratio(15, 2));
    }

    #[test]
    fn floor_rounds_towards_negative_infinity() {
        assert_eq!(Fixed::ratio(5, 2).floor(), 2);
        assert_eq!(Fixed::ratio(-5, 2).floor(), -3);
        assert_eq!(Fixed::int(-2).floor(), -2);
    }

    #[test]
    fn wrap_brings_any_value_onto_a_loop() {
        let ten = Fixed::int(10);
        assert_eq!(wrap(Fixed::int(10), ten), Fixed::ZERO);
        assert_eq!(wrap(Fixed::int(23), ten), Fixed::int(3));
        assert_eq!(wrap(Fixed::int(-1), ten), Fixed::int(9));
    }

    #[test]
    fn decimals_are_read_without_a_float() {
        assert_eq!(Fixed::parse("1.25"), Some(Fixed::ratio(5, 4)));
        assert_eq!(Fixed::parse("-0.5"), Some(Fixed::ratio(-1, 2)));
        assert_eq!(Fixed::parse("7"), Some(Fixed::int(7)));
        for bad in ["", "-", "1.", ".5", "1e3", "1.2.3", "99999999999999", "1.0000000001"] {
            assert_eq!(Fixed::parse(bad), None, "{bad}");
        }
    }
}
