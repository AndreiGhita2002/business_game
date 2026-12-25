// Light on the ground and on everything that stands on it.

struct Material {
    colour: vec3<f32>,
    vary: f32,
    roughness: f32,
    reflectance: f32,
    metal: f32,
    glow: f32,
}

@group(0) @binding(0) var<uniform> g: Globals;
@group(0) @binding(1) var<storage, read> materials: array<Material>;
@group(0) @binding(2) var ground_heights: texture_2d<u32>;
@group(0) @binding(3) var ground_materials: texture_2d<u32>;
@group(0) @binding(4) var shadow_maps: texture_depth_2d_array;
@group(0) @binding(5) var shadow_sampler: sampler_comparison;
@group(0) @binding(6) var noise_volume: texture_3d<f32>;
@group(0) @binding(7) var smooth_sampler: sampler;

const CLOUD_THICKNESS: f32 = 170.0;

// How much cloud there is over a place, from 0 to 1. The clouds themselves are
// carved out of this, so their shadows are always under them.
fn cloud_cover(place: vec2<f32>) -> f32 {
    let p = (place - g.clouds.xy) / 2600.0;
    let wide = textureSampleLevel(noise_volume, smooth_sampler, vec3<f32>(p, 0.13), 0.0).r;
    let fine = textureSampleLevel(noise_volume, smooth_sampler, vec3<f32>(p * 3.7, 0.61), 0.0).r;
    let n = wide * 0.72 + fine * 0.28;
    let edge = 0.78 - g.clouds.z * 0.55;
    return smoothstep(edge, edge + 0.16, n);
}

fn cloud_shade(p: vec3<f32>) -> f32 {
    if g.options.y == 0u { return 1.0; }
    let up = (g.clouds.w + CLOUD_THICKNESS * 0.3 - p.z) / max(g.sun.z, 0.12);
    return 1.0 - 0.62 * cloud_cover(p.xy + g.sun.xy * up);
}

fn object_shade(p: vec3<f32>, n: vec3<f32>) -> f32 {
    for (var c = 0; c < 3; c++) {
        let lit = g.cascades[c] * vec4<f32>(p + n * (0.12 + 0.22 * f32(c)), 1.0);
        let uv = lit.xy * vec2<f32>(0.5, -0.5) + 0.5;
        if any(uv < vec2<f32>(0.004)) || any(uv > vec2<f32>(0.996)) { continue; }
        let texel = 1.0 / f32(textureDimensions(shadow_maps).x);
        var sum = 0.0;
        for (var i = 0; i < 9; i++) {
            let o = vec2<f32>(f32(i % 3) - 1.0, f32(i / 3) - 1.0) * texel;
            sum += textureSampleCompareLevel(shadow_maps, shadow_sampler, uv + o, c, lit.z);
        }
        return sum / 9.0;
    }
    return 1.0;
}

fn ground_shade(p: vec3<f32>, steps: i32) -> f32 {
    if g.options.x != 0u { return 1.0; }
    return select(1.0, 0.0, march(p, g.sun.xyz, 2200.0, steps).t >= 0.0);
}

// How much of the sun reaches a point on a surface facing `n`.
fn sunlight(p: vec3<f32>, n: vec3<f32>, size: f32) -> f32 {
    if g.sun.w <= 0.0 { return 0.0; }
    let objects = object_shade(p, n);
    if objects <= 0.0 { return 0.0; }
    // Every slope is a staircase, and if each step cast its shadow on the next
    // a hillside would be all specks. The ray starts over the next step, and
    // higher still where voxels are smaller than pixels. The darkening baked
    // into the mesh marks the steps instead.
    let lift = 1.25 + max(size - 0.3, 0.0) * 1.8;
    return objects * ground_shade(p + n * 0.06 + vec3<f32>(0.0, 0.0, lift), 96) * cloud_shade(p) * g.sun.w;
}

// From above it is the sky, from below what the lit ground throws back.
fn ambient(n: vec3<f32>) -> vec3<f32> {
    let above = mix(g.horizon.rgb, g.zenith.rgb, 0.45);
    let below = (above * 0.35 + g.sun_light.rgb * g.sun.w * max(g.sun.z, 0.0) * 0.10) * vec3<f32>(0.62, 0.58, 0.46);
    return mix(below, above, n.z * 0.5 + 0.5);
}

fn lit(m: Material, albedo: vec3<f32>, p: vec3<f32>, face: vec3<f32>, n: vec3<f32>, open: f32, size: f32, slope_light: f32) -> vec3<f32> {
    let v = normalize(g.camera.xyz - p);
    let l = g.sun.xyz;
    let f0 = mix(vec3<f32>(m.reflectance), albedo, m.metal);
    let diffuse = albedo * (1.0 - m.metal);
    let n_v = max(dot(n, v), 0.001);

    var c = diffuse * ambient(n) * open;

    // Smooth things mirror the sky. Rough ones only at a glancing angle, and
    // hardly then.
    let smoothness = 1.0 - m.roughness;
    let fresnel = f0 + (max(vec3<f32>(smoothness), f0) - f0) * pow(1.0 - n_v, 5.0);
    let mirrored = reflect(-v, n);
    c += mix(ambient(mirrored), sky(mirrored), smoothness) * fresnel * open;

    // A face turned from the sun gets none, except that the side of a step on a
    // sunny slope gets most of what the slope does, or every step would be a
    // dark dot
    let faces_sun = clamp(dot(face, l) * 6.0, 0.0, 1.0);
    let n_l = max(max(dot(n, l), 0.0) * faces_sun, slope_light);
    if n_l > 0.0 {
        let sun = sunlight(p, face, size) * n_l * mix(1.0, open, 0.35);
        if sun > 0.0 {
            let h = normalize(l + v);
            let a = max(m.roughness * m.roughness, 0.004);
            let n_h = max(dot(n, h), 0.0);
            let spread = n_h * n_h * (a * a - 1.0) + 1.0;
            let k = a * 0.5;
            let masking = 0.25 / ((n_l * (1.0 - k) + k) * (n_v * (1.0 - k) + k));
            let f = f0 + (1.0 - f0) * pow(1.0 - max(dot(h, v), 0.0), 5.0);
            let shine = f * min(a * a / (PI * spread * spread) * masking, 24.0);
            c += (diffuse + shine) * g.sun_light.rgb * sun;
        }
    }
    return c + albedo * m.glow * 2.5;
}

// The slope of the land around a place, looked at from as far off as `size`
// voxels fit in a pixel.
fn land_normal(p: vec2<f32>, size: f32) -> vec3<f32> {
    let level = clamp(i32(log2(max(size, 1.0)) + 0.5), 0, 5);
    let reach = max(f32(1 << u32(level)), 2.0);
    let x = height_near(p + vec2<f32>(reach, 0.0), level) - height_near(p - vec2<f32>(reach, 0.0), level);
    let y = height_near(p + vec2<f32>(0.0, reach), level) - height_near(p - vec2<f32>(0.0, reach), level);
    return normalize(vec3<f32>(-x, -y, reach * 2.0));
}

fn height_near(p: vec2<f32>, level: i32) -> f32 {
    let q = p / f32(1 << u32(level)) - 0.5;
    let c = vec2<i32>(floor(q));
    let f = q - floor(q);
    let most = vec2<i32>(textureDimensions(ground_heights, level)) - 1;
    var at = array<vec2<i32>, 4>(c, c + vec2<i32>(1, 0), c + vec2<i32>(0, 1), c + vec2<i32>(1, 1));
    var h: array<f32, 4>;
    for (var i = 0; i < 4; i++) {
        h[i] = ground_height(clamp(at[i], vec2<i32>(0), most), level);
    }
    return mix(mix(h[0], h[1], f.x), mix(h[2], h[3], f.x), f.y);
}

fn highlight(colour: vec3<f32>, p: vec3<f32>) -> vec3<f32> {
    var c = colour;
    for (var i = 0u; i < min(g.options.z, 36u); i++) {
        let q = p.xy - g.areas[i].xy;
        let size = g.areas[i].zw;
        if all(q >= vec2<f32>(0.0)) && all(q < size) {
            // A border round every area and a softer fill
            let edge = min(min(q.x, q.y), min(size.x - q.x, size.y - q.y));
            c = mix(c, g.highlight.rgb, g.highlight.a * select(0.35, 0.9, edge < 3.0));
        }
    }
    return c;
}
