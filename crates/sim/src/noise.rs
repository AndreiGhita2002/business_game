use crate::{Fixed, Rng};

/// Perlin noise in fixed point.
pub struct PerlinNoise {
    perm: [u8; 256],
}

/// Everything in here is close to 1, so 64 bits hold any product and this is
/// a good deal faster than [`Fixed`]'s own, above all on the web.
fn times(a: Fixed, b: Fixed) -> Fixed {
    Fixed((a.0 * b.0) >> Fixed::FRAC_BITS)
}

fn fade(t: Fixed) -> Fixed {
    times(times(times(t, t), t), times(t, t * 6 - Fixed::int(15)) + Fixed::int(10))
}

fn lerp(a: Fixed, b: Fixed, t: Fixed) -> Fixed {
    a + times(b - a, t)
}

/// The dot product of one of eight directions, picked by the hash, with (x, y).
fn grad(hash: u8, x: Fixed, y: Fixed) -> Fixed {
    // The diagonals are longer than the straight ones, so they are brought back
    // to about the same length
    let diagonal = |v: Fixed| times(v, Fixed::ratio(46341, 65536));
    match hash & 7 {
        0 => x,
        1 => -x,
        2 => y,
        3 => -y,
        4 => diagonal(x + y),
        5 => diagonal(x - y),
        6 => diagonal(y - x),
        _ => diagonal(-x - y),
    }
}

impl PerlinNoise {
    pub fn new(seed: u32) -> PerlinNoise {
        let mut perm = [0u8; 256];
        for (i, p) in perm.iter_mut().enumerate() {
            *p = i as u8;
        }
        let mut rng = Rng::new(seed as u64, 0x6e6f_6973);
        for i in (1..256u32).rev() {
            perm.swap(i as usize, rng.below(i + 1) as usize);
        }
        PerlinNoise { perm }
    }

    fn hash(&self, x: i64, y: i64) -> u8 {
        self.perm[((self.perm[(x & 255) as usize] as i64 + y) & 255) as usize]
    }

    /// Roughly in `[-1, 1]`, zero at every whole coordinate, repeating every
    /// 256.
    pub fn at(&self, x: Fixed, y: Fixed) -> Fixed {
        let (cx, cy) = (x.floor(), y.floor());
        let (fx, fy) = (x - Fixed::int(cx), y - Fixed::int(cy));
        let (u, v) = (fade(fx), fade(fy));
        let one = Fixed::ONE;
        let top = lerp(grad(self.hash(cx, cy), fx, fy), grad(self.hash(cx + 1, cy), fx - one, fy), u);
        let bottom =
            lerp(grad(self.hash(cx, cy + 1), fx, fy - one), grad(self.hash(cx + 1, cy + 1), fx - one, fy - one), u);
        lerp(top, bottom, v) * 3 / 2
    }

    /// `octaves` layers, each twice as fine and half as strong as the last.
    pub fn octaves(&self, x: Fixed, y: Fixed, octaves: u32) -> Fixed {
        let (mut total, mut weight) = (Fixed::ZERO, Fixed::HALF);
        let (mut x, mut y) = (x, y);
        for _ in 0..octaves {
            total += self.at(x, y) * weight;
            weight = weight / 2;
            // Shifted as well, so the layers' zeros do not line up
            x = x * 2 + Fixed::ratio(1931, 100);
            y = y * 2 + Fixed::ratio(4717, 100);
        }
        total
    }

    /// Ridgelines: in `[0, 1]`, sharp at the top.
    pub fn ridges(&self, x: Fixed, y: Fixed, octaves: u32) -> Fixed {
        let (mut total, mut weight, mut weights) = (Fixed::ZERO, Fixed::ONE, Fixed::ZERO);
        let (mut x, mut y) = (x, y);
        for _ in 0..octaves {
            let r = (Fixed::ONE - self.at(x, y).abs() * 2).clamp(Fixed::ZERO, Fixed::ONE);
            total += r * r * weight;
            weights += weight;
            weight = weight / 2;
            x = x * 2 + Fixed::ratio(1931, 100);
            y = y * 2 + Fixed::ratio(4717, 100);
        }
        crate::mul_div(total, Fixed::ONE, weights)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn zero_on_the_lattice_and_small_between() {
        let noise = PerlinNoise::new(9);
        let mut widest = Fixed::ZERO;
        for i in 0..4000 {
            assert_eq!(noise.at(Fixed::int(i), Fixed::int(-3 * i)), Fixed::ZERO);
            let v = noise.at(Fixed::ratio(i * 37, 100), Fixed::ratio(i * 91, 100));
            widest = widest.max(v.abs());
        }
        assert!(widest > Fixed::HALF && widest <= Fixed::ratio(3, 2), "{widest:?}");
    }

    #[test]
    fn the_seed_matters() {
        let at = |seed| PerlinNoise::new(seed).at(Fixed::ratio(5, 2), Fixed::ratio(7, 3));
        assert_eq!(at(1), at(1));
        assert_ne!((0..8).map(at).collect::<Vec<_>>(), vec![at(0); 8]);
    }
}
