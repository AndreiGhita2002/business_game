// Models seen from the sun. The ground is not in here: its shadows are traced.

@group(0) @binding(0) var<uniform> g: Globals;
@group(0) @binding(1) var<uniform> cascade: vec4<u32>;

@vertex
fn shadow_vertex(@location(0) v: vec4<u32>, @location(1) at: vec4<f32>, @location(2) turn: vec4<f32>, @location(3) size: f32) -> @builtin(position) vec4<f32> {
    return g.cascades[cascade.x] * vec4<f32>(placed(vec3<f32>(v.xyz) * size, at, turn), 1.0);
}
