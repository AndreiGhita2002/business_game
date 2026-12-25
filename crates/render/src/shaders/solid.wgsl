// The ground, and the models on it.

struct Seen {
    @builtin(position) clip: vec4<f32>,
    @location(0) place: vec3<f32>,
    @location(1) @interpolate(flat) normal: vec3<f32>,
    @location(2) local: vec3<f32>,
    @location(3) shade: f32,
    // Material, side, and a number that differs between two of the same model
    @location(4) @interpolate(flat) detail: vec3<u32>,
}

fn side_normal(side: u32) -> vec3<f32> {
    var n = vec3<f32>(0.0);
    n[side >> 1u] = 1.0 - 2.0 * f32(side & 1u);
    return n;
}

@vertex
fn ground_vertex(@location(0) v: vec4<u32>, @location(1) corner: vec2<f32>) -> Seen {
    var out: Seen;
    let side = (v.w >> 8u) & 7u;
    out.place = vec3<f32>(v.xyz) + vec3<f32>(corner, 0.0);
    out.local = out.place;
    out.normal = side_normal(side);
    out.shade = f32((v.w >> 11u) & 3u) / 3.0;
    out.detail = vec3<u32>(v.w & 255u, side, 0u);
    out.clip = g.view_projection * vec4<f32>(out.place, 1.0);
    return out;
}

@vertex
fn model_vertex(@location(0) v: vec4<u32>, @location(1) at: vec4<f32>, @location(2) turn: vec4<f32>, @location(3) size: f32) -> Seen {
    var out: Seen;
    let side = (v.w >> 8u) & 7u;
    out.local = vec3<f32>(v.xyz);
    out.place = placed(out.local * size, at, turn);
    out.normal = turned(side_normal(side), turn);
    out.shade = f32((v.w >> 11u) & 3u) / 3.0;
    out.detail = vec3<u32>(v.w & 255u, side, bitcast<u32>(at.x * 7.0 + at.y) >> 8u);
    out.clip = g.view_projection * vec4<f32>(out.place, 1.0);
    return out;
}

fn openness(shade: f32) -> f32 {
    return 0.42 + 0.58 * shade;
}

fn surface(in: Seen, soften: f32) -> vec4<f32> {
    let m = materials[in.detail.x];
    let size = max(length(fwidth(in.local)) * 0.7, 1e-4);

    // Which voxel this is, from just inside its face
    let voxel = vec3<i32>(floor(in.local - side_normal(in.detail.y) * 0.5)) + vec3<i32>(i32(in.detail.z & 0xffffu));
    // Too small to see one by one, they are left at their average
    let seen = 1.0 - smoothstep(0.5, 1.6, size);
    let differ = (hash3(voxel) - 0.5) * 2.0 * m.vary * seen;
    var albedo = m.colour * (1.0 + differ);

    var n = in.normal;
    var slope_light = 0.0;
    if soften > 0.0 {
        // A slope is a staircase of flat faces, all lit the same. Leaning each
        // towards the slope it is part of brings the shape of the land out.
        let land = land_normal(in.place.xy, size);
        n = normalize(mix(n, land, mix(soften, 0.92, smoothstep(0.7, 2.5, size))));
        slope_light = max(dot(land, g.sun.xyz), 0.0) * 0.72;
        // Broad patches, so that a meadow is not one flat green
        let patches = textureSampleLevel(noise_volume, smooth_sampler, vec3<f32>(in.place.xy / 420.0, 0.3), 0.0).r;
        albedo *= 0.88 + 0.24 * patches;
        // Wet at the water's edge
        let wet = 1.0 - smoothstep(0.2, 2.2, in.place.z - g.world.z);
        albedo *= 1.0 - 0.38 * wet;
    }
    var c = lit(m, albedo, in.place, in.normal, n, openness(in.shade), size, slope_light);
    if g.options.w != 0u && soften > 0.0 && in.detail.y == 4u {
        let q = abs(fract(in.place.xy / 8.0 + 0.5) - 0.5) * 8.0;
        c = mix(c, vec3<f32>(1.0), 0.45 * (1.0 - smoothstep(0.1, 0.1 + size, min(q.x, q.y))));
    }
    return vec4<f32>(highlight(c, in.place), 1.0);
}

@fragment
fn ground_fragment(in: Seen) -> @location(0) vec4<f32> {
    return surface(in, 0.5);
}

@fragment
fn model_fragment(in: Seen) -> @location(0) vec4<f32> {
    return surface(in, 0.0);
}
