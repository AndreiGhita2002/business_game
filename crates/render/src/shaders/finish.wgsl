// From light to a picture: bloom, exposure, and what a screen can show.

@group(0) @binding(0) var<uniform> g: Globals;
@group(0) @binding(1) var picture: texture_2d<f32>;
@group(0) @binding(2) var smooth_edges: sampler;
@group(0) @binding(3) var bloom: texture_2d<f32>;

struct Screen {
    @builtin(position) at: vec4<f32>,
    @location(0) uv: vec2<f32>,
}

@vertex
fn finish_vertex(@builtin(vertex_index) i: u32) -> Screen {
    var out: Screen;
    out.at = screen_corner(i);
    out.uv = out.at.xy * vec2<f32>(0.5, -0.5) + 0.5;
    return out;
}

fn sample_at(uv: vec2<f32>) -> vec3<f32> {
    return textureSampleLevel(picture, smooth_edges, uv, 0.0).rgb;
}

// Each size of the bloom is half the last. Four samples between texels take in
// sixteen of them.
fn halved(uv: vec2<f32>) -> vec3<f32> {
    let t = 1.0 / vec2<f32>(textureDimensions(picture));
    let c = sample_at(uv) * 4.0;
    return (c + sample_at(uv + t) + sample_at(uv - t) + sample_at(uv + vec2<f32>(t.x, -t.y)) + sample_at(uv + vec2<f32>(-t.x, t.y))) / 8.0;
}

@fragment
fn bright_fragment(in: Screen) -> @location(0) vec4<f32> {
    let c = min(halved(in.uv), vec3<f32>(40.0));
    let most = max(max(c.r, c.g), c.b);
    return vec4<f32>(c * smoothstep(0.9, 3.0, most), 1.0);
}

@fragment
fn smaller_fragment(in: Screen) -> @location(0) vec4<f32> {
    return vec4<f32>(halved(in.uv), 1.0);
}

@fragment
fn larger_fragment(in: Screen) -> @location(0) vec4<f32> {
    let t = 1.0 / vec2<f32>(textureDimensions(picture));
    var c = vec3<f32>(0.0);
    for (var i = 0; i < 9; i++) {
        let o = vec2<f32>(f32(i % 3) - 1.0, f32(i / 3) - 1.0);
        c += sample_at(in.uv + o * t) * (2.0 - abs(o.x)) * (2.0 - abs(o.y));
    }
    return vec4<f32>(c / 16.0, 1.0);
}

// Khronos' neutral curve: colours stay what they are until they get close to
// white, and only then give way.
fn shown(light: vec3<f32>) -> vec3<f32> {
    let start = 0.8 - 0.04;
    let x = min(light.r, min(light.g, light.b));
    let offset = select(0.04, x - 6.25 * x * x, x < 0.08);
    var c = light - offset;
    let peak = max(c.r, max(c.g, c.b));
    if peak >= start {
        let d = 1.0 - start;
        let squeezed = 1.0 - d * d / (peak + d - start);
        c *= squeezed / peak;
        c = mix(c, vec3<f32>(squeezed), 1.0 - 1.0 / (0.15 * (peak - squeezed) + 1.0));
    }
    let clipped = clamp(c, vec3<f32>(0.0), vec3<f32>(1.0));
    return select(1.055 * pow(clipped, vec3<f32>(1.0 / 2.4)) - 0.055, clipped * 12.92, clipped < vec3<f32>(0.0031308));
}

@fragment
fn develop_fragment(in: Screen) -> @location(0) vec4<f32> {
    let glow = textureSampleLevel(bloom, smooth_edges, in.uv, 0.0).rgb;
    let c = shown((sample_at(in.uv) + glow * 0.07) * g.fog.z);
    // The brightness goes along in alpha, for the next pass
    return vec4<f32>(c, dot(c, vec3<f32>(0.299, 0.587, 0.114)));
}

// FXAA, for the edges the multisampling does not know of: shadows and water.
@fragment
fn soften_fragment(in: Screen) -> @location(0) vec4<f32> {
    let t = g.screen.zw;
    let here = textureSampleLevel(picture, smooth_edges, in.uv, 0.0);
    let nw = textureSampleLevel(picture, smooth_edges, in.uv + t * vec2<f32>(-0.5, -0.5), 0.0).a;
    let ne = textureSampleLevel(picture, smooth_edges, in.uv + t * vec2<f32>(0.5, -0.5), 0.0).a;
    let sw = textureSampleLevel(picture, smooth_edges, in.uv + t * vec2<f32>(-0.5, 0.5), 0.0).a;
    let se = textureSampleLevel(picture, smooth_edges, in.uv + t * vec2<f32>(0.5, 0.5), 0.0).a;
    let low = min(here.a, min(min(nw, ne), min(sw, se)));
    let high = max(here.a, max(max(nw, ne), max(sw, se)));
    if high - low < max(0.04, high * 0.12) { return vec4<f32>(here.rgb, 1.0); }
    var way = vec2<f32>((sw + se) - (nw + ne), (nw + sw) - (ne + se));
    let shrink = 1.0 / (min(abs(way.x), abs(way.y)) + max((nw + ne + sw + se) * 0.03125, 0.0078125));
    way = clamp(way * shrink, vec2<f32>(-6.0), vec2<f32>(6.0)) * t;
    let a = 0.5 * (sample_at(in.uv + way * (1.0 / 3.0 - 0.5)) + sample_at(in.uv + way * (2.0 / 3.0 - 0.5)));
    let b = a * 0.5 + 0.25 * (sample_at(in.uv - way * 0.5) + sample_at(in.uv + way * 0.5));
    let l = dot(b, vec3<f32>(0.299, 0.587, 0.114));
    return vec4<f32>(select(b, a, l < low || l > high), 1.0);
}
