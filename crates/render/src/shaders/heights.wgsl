// Rays through the ground. HeightMap::cast() in voxel/src/heights.rs is the
// same thing line for line, and tests/heights.rs runs the two against each
// other. Change them together.

struct GroundHit {
    t: f32,            // below zero when nothing was hit
    column: vec2<i32>,
    on_top: bool,
}

// Only land is ever written to the texture. The rest is still 0.
fn ground_height(at: vec2<i32>, level: i32) -> f32 {
    return f32(max(textureLoad(ground_heights, at, level).x, SEA_FLOOR));
}

fn march(origin: vec3<f32>, direction: vec3<f32>, reach: f32, most_steps: i32) -> GroundHit {
    let nothing = GroundHit(-1.0, vec2<i32>(0), false);
    let d = select(direction, vec3<f32>(1e-7), abs(direction) < vec3<f32>(1e-7));
    let inverse = 1.0 / d;
    let size = vec2<i32>(textureDimensions(ground_heights, 0));

    let a = -origin.xy * inverse.xy;
    let b = (vec2<f32>(size) - origin.xy) * inverse.xy;
    let near = min(a, b);
    let far = max(a, b);
    var t = max(max(near.x, near.y), 0.0);
    let end = min(min(far.x, far.y), reach);

    var level = 3;
    for (var i = 0; i < most_steps; i++) {
        if t >= end { return nothing; }
        let p = origin + d * t;
        let at = clamp(vec2<i32>(p.xy + sign(d.xy) * 1e-3), vec2<i32>(0), size - 1);
        let shift = vec2<u32>(u32(level));
        let c = at >> shift;
        let top = ground_height(c, level);

        let next = vec2<f32>((c + select(vec2<i32>(0), vec2<i32>(1), d.xy > vec2<f32>(0.0))) << shift);
        let leave = (next - origin.xy) * inverse.xy;
        let out = max(min(leave.x, leave.y), t + 1e-4);
        let lowest = min(p.z, origin.z + d.z * min(out, end));
        if lowest >= top {
            t = out;
            level = min(level + 1, HEIGHT_LEVELS - 1);
        } else if level > 0 {
            level -= 1;
        } else if p.z < top {
            return GroundHit(t, at, false);
        } else {
            return GroundHit((top - origin.z) * inverse.z, at, true);
        }
    }
    return nothing;
}
