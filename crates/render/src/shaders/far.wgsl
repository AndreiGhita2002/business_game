// Plants far away: each is one flat picture of itself, turned to the camera.

@group(1) @binding(0) var<uniform> shapes: array<vec4<f32>, PLANTS>; // middle, radius
@group(1) @binding(1) var colours: texture_2d<f32>;
@group(1) @binding(2) var facings: texture_2d<f32>;
@group(1) @binding(3) var picture_sampler: sampler;

struct Far {
    @builtin(position) clip: vec4<f32>,
    @location(0) uv: vec2<f32>,
    @location(1) place: vec3<f32>,
    // Quarter turns about the vertical, and how far it is through
    @location(2) @interpolate(flat) turn: vec4<f32>,
    // From its middle, in radii
    @location(3) offset: vec3<f32>,
}

const SHADED: f32 = 0.2;

@vertex
fn far_vertex(@builtin(vertex_index) i: u32, @location(0) at: vec3<f32>, @location(1) what: u32) -> Far {
    let plant = what & 255u;
    let quarters = f32((what >> 8u) & 3u) * 0.25 * PI;
    let turn = vec4<f32>(0.0, 0.0, sin(quarters), cos(quarters));
    let shape = shapes[plant];
    let middle = at + turned(shape.xyz, turn);

    let back = vec4<f32>(-turn.xyz, turn.w);
    let index = nearest_view(turned(g.camera.xyz - middle, back));
    let view = view_of(index);
    var corners = array<vec2<f32>, 6>(
        vec2<f32>(-1.0, -1.0), vec2<f32>(1.0, -1.0), vec2<f32>(-1.0, 1.0),
        vec2<f32>(-1.0, 1.0), vec2<f32>(1.0, -1.0), vec2<f32>(1.0, 1.0),
    );
    let c = corners[i];
    var out: Far;
    out.offset = turned(view.right * c.x + view.up * c.y, turn);
    var p = middle + out.offset * shape.w;
    // In step with the models nearer by, which go by their corner too
    p += sway(at, f32((what >> 10u) & 1u), max(p.z - at.z, 0.0));

    out.clip = g.view_projection * vec4<f32>(p, 1.0);
    out.uv = atlas_place(plant, index, vec2<f32>(c.x, -c.y) * 0.5 + 0.5);
    out.place = p;
    out.turn = vec4<f32>(turn.zw, shape.w, 0.0);
    return out;
}

@fragment
fn far_fragment(in: Far) -> @location(0) vec4<f32> {
    let colour = textureSample(colours, picture_sampler, in.uv);
    let facing = textureSample(facings, picture_sampler, in.uv);
    let size = max(length(fwidth(in.place)) * 0.7, 1e-4);
    // How much of the pixel the plant covers, which is how many samples it gets
    let cover = colour.a;
    if cover < 0.06 { discard; }
    let n = turned(normalize(facing.xyz * 2.0 - 1.0 + vec3<f32>(0.0, 0.0, 1e-3)), vec4<f32>(0.0, 0.0, in.turn.xy));
    // The picture stands in the middle of the plant, whose nearer half would
    // put it in shadow: so the light is asked for on its sunny side
    let lit_at = in.place + g.sun.xyz * in.turn.z;
    let m = Material(vec3<f32>(0.0), 0.0, 0.9, 0.03, 0.0, 0.0);
    let albedo = colour.rgb / cover;
    let open = 0.42 + 0.58 * min(facing.a / cover, 1.0);
    // A plant shades itself, the more the further from the sun
    let sunny = SHADED + (1.0 - SHADED) * smoothstep(-0.5, 0.6, dot(in.offset, g.sun.xyz));
    let c = mix(albedo * ambient(n) * open, lit(m, albedo, lit_at, n, n, open, size, 0.0), sunny);
    return vec4<f32>(highlight(c, in.place), cover);
}
