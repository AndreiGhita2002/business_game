/// A cube of noise that repeats without a seam, a byte a texel. Clouds, waves
/// and patches of colour all come out of it.
pub fn volume(size: usize) -> Vec<u8> {
    let layers = [(4, 0.5f32), (8, 0.28), (16, 0.15), (32, 0.07)];
    let mut sum = vec![0f32; size * size * size];
    for (cells, weight) in layers {
        // Soft where values blend and billowing where points stand apart; the
        // two together look like cloud
        let corners: Vec<f32> = (0..cells * cells * cells).map(|i| random(i, cells)).collect();
        let at = |x: usize, y: usize, z: usize| corners[(x % cells) + cells * ((y % cells) + cells * (z % cells))];
        let scale = cells as f32 / size as f32;
        for z in 0..size {
            for y in 0..size {
                for x in 0..size {
                    let p = [x, y, z].map(|v| v as f32 * scale);
                    let c = p.map(|v| v as usize);
                    let f = [0, 1, 2].map(|i| {
                        let t = p[i] - c[i] as f32;
                        t * t * (3.0 - 2.0 * t)
                    });
                    let mut v = 0.0;
                    for i in 0..8 {
                        let o = [i & 1, i >> 1 & 1, i >> 2];
                        let w: f32 = (0..3).map(|a| if o[a] == 1 { f[a] } else { 1.0 - f[a] }).product();
                        v += w * at(c[0] + o[0], c[1] + o[1], c[2] + o[2]);
                    }
                    sum[x + size * (y + size * z)] += v * weight;
                }
            }
        }
    }
    // Stretched to use the whole range
    let (low, high) = sum.iter().fold((f32::MAX, f32::MIN), |(l, h), v| (l.min(*v), h.max(*v)));
    sum.iter().map(|v| ((v - low) / (high - low) * 255.0) as u8).collect()
}

fn random(i: usize, salt: usize) -> f32 {
    let mut h = (i as u32).wrapping_mul(0x9e37_79b9) ^ (salt as u32).wrapping_mul(0x85eb_ca6b);
    h = (h ^ h >> 15).wrapping_mul(0x2c1b_3c6d);
    h = (h ^ h >> 12).wrapping_mul(0x297a_2d39);
    (h ^ h >> 15) as f32 / u32::MAX as f32
}
