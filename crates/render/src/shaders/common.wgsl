// What every pass shares: the frame's numbers, the sky, and small tools.

struct Globals {
    view_projection: mat4x4<f32>,
    unproject: mat4x4<f32>,
    cascades: array<mat4x4<f32>, 3>,
    camera: vec4<f32>,        // position, time in seconds
    sun: vec4<f32>,           // towards it, how much of day it is
    sun_light: vec4<f32>,
    zenith: vec4<f32>,
    horizon: vec4<f32>,
    world: vec4<f32>,         // width, depth, the water's surface, the sea floor
    wind: vec4<f32>,          // voxels a second along x and y, strength from 0 to 1
    clouds: vec4<f32>,        // how far they have drifted along x and y, cover, base height
    screen: vec4<f32>,        // size, and one over it
    fog: vec4<f32>,           // where it starts, density, exposure
    options: vec4<u32>,       // in the studio, clouds on, highlighted areas, grid
    highlight: vec4<f32>,     // colour, strength
    studio: vec4<f32>,        // the colour behind everything there
    areas: array<vec4<f32>, 36>, // corner and size of each highlighted area
}

const PI: f32 = 3.14159265;

fn hash3(p: vec3<i32>) -> f32 {
    var h = (u32(p.x) * 0x8da6b343u) ^ (u32(p.y) * 0xd8163841u) ^ (u32(p.z) * 0xcb1ab31fu);
    h = (h ^ (h >> 15u)) * 0x2c1b3c6du;
    h = (h ^ (h >> 12u)) * 0x297a2d39u;
    return f32((h ^ (h >> 15u)) & 0xffffu) / 65535.0;
}

// The sky without clouds or the sun's disc. Everything that reflects, fades or
// is lit from above uses this, so they always agree.
fn sky(direction: vec3<f32>) -> vec3<f32> {
    let up = max(direction.z, 0.0);
    var c = mix(g.horizon.rgb, g.zenith.rgb, 1.0 - pow(1.0 - up, 3.5));
    let towards = max(dot(direction, g.sun.xyz), 0.0);
    // The haze around the sun, stronger when it is low
    let low = 1.0 - clamp(g.sun.z * 1.6, 0.0, 1.0);
    c += g.sun_light.rgb * (0.05 * pow(towards, 6.0) + 0.09 * pow(towards, 48.0)) * (0.35 + low);
    return c;
}

fn sun_disc(direction: vec3<f32>) -> vec3<f32> {
    return g.sun_light.rgb * smoothstep(0.99945, 0.9997, dot(direction, g.sun.xyz)) * 14.0;
}

fn fogged(colour: vec3<f32>, direction: vec3<f32>, distance: f32) -> vec3<f32> {
    let through = exp(-max(distance - g.fog.x, 0.0) * g.fog.y);
    let haze = sky(normalize(vec3<f32>(direction.xy, max(direction.z, 0.0))));
    return mix(haze, colour, through);
}

// A triangle over the whole screen.
fn screen_corner(i: u32) -> vec4<f32> {
    return vec4<f32>(f32(i & 1u) * 4.0 - 1.0, f32(i >> 1u) * 4.0 - 1.0, 0.0, 1.0);
}
