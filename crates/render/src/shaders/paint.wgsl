// Paints every plant from every side, once, for the billboards.

struct Material {
    colour: vec3<f32>,
    vary: f32,
    rest: vec4<f32>,
}

// Only there because common.wgsl names it: nothing here looks at the frame
@group(3) @binding(0) var<uniform> g: Globals;
@group(0) @binding(0) var<storage, read> materials: array<Material>;
@group(0) @binding(1) var<uniform> shapes: array<vec4<f32>, PLANTS>; // middle, radius

struct Paint {
    @builtin(position) clip: vec4<f32>,
    @location(0) local: vec3<f32>,
    @location(1) shade: f32,
    @location(2) @interpolate(flat) detail: vec2<u32>,
}

@vertex
fn paint_vertex(@location(0) v: vec4<u32>, @builtin(instance_index) which: u32) -> Paint {
    let plant = which / VIEWS;
    let index = which % VIEWS;
    let view = view_of(index);
    let shape = shapes[plant];
    let p = (vec3<f32>(v.xyz) - shape.xyz) / shape.w;
    let uv = vec2<f32>(dot(p, view.right), -dot(p, view.up)) * 0.5 + 0.5;
    let at = atlas_place(plant, index, uv);
    var out: Paint;
    out.clip = vec4<f32>(at.x * 2.0 - 1.0, 1.0 - at.y * 2.0, dot(p, view.towards) * 0.5 + 0.5, 1.0);
    out.local = vec3<f32>(v.xyz);
    out.shade = f32((v.w >> 11u) & 3u) / 3.0;
    out.detail = vec2<u32>(v.w & 255u, (v.w >> 8u) & 7u);
    return out;
}

fn side_normal(side: u32) -> vec3<f32> {
    var n = vec3<f32>(0.0);
    n[side >> 1u] = 1.0 - 2.0 * f32(side & 1u);
    return n;
}

@fragment
fn paint_colour(in: Paint) -> @location(0) vec4<f32> {
    let m = materials[in.detail.x];
    let voxel = vec3<i32>(floor(in.local - side_normal(in.detail.y) * 0.5));
    return vec4<f32>(m.colour * (1.0 + (hash3(voxel) - 0.5) * 2.0 * m.vary), 1.0);
}

// Which way it faces, and how open it is.
@fragment
fn paint_facing(in: Paint) -> @location(0) vec4<f32> {
    return vec4<f32>(side_normal(in.detail.y) * 0.5 + 0.5, in.shade);
}

// The same picture at half the size.
@group(0) @binding(0) var larger: texture_2d<f32>;

@vertex
fn halve_vertex(@builtin(vertex_index) i: u32) -> @builtin(position) vec4<f32> {
    return screen_corner(i);
}

@fragment
fn halve_fragment(@builtin(position) at: vec4<f32>) -> @location(0) vec4<f32> {
    let p = vec2<i32>(at.xy) * 2;
    return (textureLoad(larger, p, 0) + textureLoad(larger, p + vec2<i32>(1, 0), 0)
        + textureLoad(larger, p + vec2<i32>(0, 1), 0) + textureLoad(larger, p + vec2<i32>(1, 1), 0)) * 0.25;
}
