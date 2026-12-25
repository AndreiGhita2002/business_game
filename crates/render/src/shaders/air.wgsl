// Everything that is not solid, over the finished picture of what is: the sea
// and its floor, the sky, the clouds and the haze. No meshes: the sea is a
// plane, so where a ray meets it is a division.

@group(1) @binding(0) var scene: texture_2d<f32>;
@group(1) @binding(1) var scene_depth: texture_depth_multisampled_2d;
@group(1) @binding(2) var cloud_picture: texture_2d<f32>;

struct Screen {
    @builtin(position) at: vec4<f32>,
    @location(0) uv: vec2<f32>,
}

@vertex
fn air_vertex(@builtin(vertex_index) i: u32) -> Screen {
    var out: Screen;
    out.at = screen_corner(i);
    out.uv = out.at.xy * vec2<f32>(0.5, -0.5) + 0.5;
    return out;
}

const FAR: f32 = 1e9;

// Which way a place in the picture is, one long along the middle of the view.
// Out of the turn in the matrix alone: going through places in the world loses
// the last digits far from its corner, and all the water would tremble by a
// pixel when the camera moves.
fn way_to(uv: vec2<f32>) -> vec3<f32> {
    let m = g.view_projection;
    let right = vec3<f32>(m[0].x, m[1].x, m[2].x);
    let up = vec3<f32>(m[0].y, m[1].y, m[2].y);
    let forward = vec3<f32>(m[0].w, m[1].w, m[2].w);
    let at = uv * vec2<f32>(2.0, -2.0) + vec2<f32>(-1.0, 1.0);
    return forward + right * (at.x / dot(right, right)) + up * (at.y / dot(up, up));
}

fn looking(uv: vec2<f32>) -> vec3<f32> {
    return normalize(way_to(uv));
}

// How far it is to whatever is drawn there, FAR for nothing.
fn solid_distance(uv: vec2<f32>) -> f32 {
    let size = vec2<f32>(textureDimensions(scene_depth));
    let d = textureLoad(scene_depth, vec2<i32>(clamp(uv * size, vec2<f32>(0.0), size - 1.0)), 0);
    if d <= 0.0 { return FAR; }
    // Depth is the near plane's distance over this one's
    return g.view_projection[3].z / d * length(way_to(uv));
}

fn plane(direction: vec3<f32>, z: f32) -> f32 {
    return select(FAR, (z - g.camera.z) / direction.z, direction.z < -1e-5 && z < g.camera.z);
}

fn noise(p: vec3<f32>) -> f32 {
    return textureSampleLevel(noise_volume, smooth_sampler, p, 0.0).r;
}

// How many voxels a pixel covers on the water, across the view and along it.
fn footprint(direction: vec3<f32>, distance: f32) -> vec2<f32> {
    let m = g.view_projection;
    let across = distance * 2.0 * g.screen.w / length(vec3<f32>(m[0].y, m[1].y, m[2].y));
    return vec2<f32>(across, across / max(-direction.z, 0.02));
}

// How well something this long can be seen, so that nothing is ever smaller
// than a pixel: it would flicker.
fn visible(length: f32, pixel: f32) -> f32 {
    return 1.0 - smoothstep(0.12, 0.40, pixel / length);
}

// The open sea's lean, and how high it stands: a low swell, and ripples over it.
//
// The wind only decides how high each train of waves is, never which way it
// runs or how far it has come. The wind turns all the time, and a pattern that
// turned with it would swing round the corner of the world, thousands of voxels
// away, faster than any wave.
fn wave_lean(p: vec2<f32>, direction: vec3<f32>, pixel: vec2<f32>) -> vec3<f32> {
    let time = g.camera.w;
    let view = normalize(direction.xy + vec2<f32>(1e-5, 0.0));
    var lean = vec2<f32>(0.0);
    var lift = 0.0;
    // Rougher here and calmer there, or the trains look drawn with a comb
    let calm = 0.3 + 1.2 * noise(vec3<f32>(p / 710.0, time * 0.002));
    var length = 97.0;
    var way = vec2<f32>(0.94, 0.34);
    for (var i = 0; i < 6; i++) {
        let k = 2.0 * PI / length;
        // Longer waves run faster, as they do
        let phase = dot(p, way) * k + 6.0 * calm - time * sqrt(k * 8.0);
        let along = abs(dot(way, view));
        let seen = visible(length, mix(pixel.x, pixel.y, along));
        let blown = max(dot(way, g.wind.xy) / 16.0, 0.0);
        let high = (0.006 + 0.012 * blown) * seen * calm;
        lean += way * cos(phase) * high;
        lift += sin(phase) * high / k;
        length *= 0.72;
        // Further round by the golden angle, so any wind finds some to push
        way = vec2<f32>(way.x * -0.7374 - way.y * 0.6755, way.x * 0.6755 + way.y * -0.7374);
    }
    let ripples = visible(10.0, pixel.y);
    if ripples <= 0.0 { return vec3<f32>(lean, lift); }
    // The noise's finest grain is a 32nd of its size, and that goes for time too
    let q = vec3<f32>((p - g.clouds.xy * 0.12) / 170.0, time * 0.008);
    let e = 0.02;
    let here = noise(q);
    let slope = vec2<f32>(noise(q + vec3<f32>(e, 0.0, 0.0)) - here, noise(q + vec3<f32>(0.0, e, 0.0)) - here);
    return vec3<f32>(lean + slope * (0.22 + 0.25 * g.wind.z) * ripples, lift);
}

const SHORE_REACH: f32 = 32.0;

// The way to the nearest land and how far it is, SHORE_REACH if there is none
// that close. Goes down through the heights, where each level has the highest
// of four below it, and leaves out every square that is too far away or holds
// no land.
fn shore(p: vec2<f32>, finest: u32) -> vec3<f32> {
    var best = vec3<f32>(0.0, 0.0, SHORE_REACH);
    // Squares still to look into: x, y and level in 13, 13 and 4 bits. No more
    // than three are left behind on each level
    var stack: array<u32, 24>;
    var waiting = 0;
    // Four squares of the first level hold all that is within reach
    let top = 6u;
    let most = vec2<i32>(textureDimensions(ground_heights, i32(top))) - 1;
    let corner = vec2<i32>(floor((p - SHORE_REACH) / f32(1u << top)));
    for (var i = 0; i < 4; i++) {
        let c = corner + vec2<i32>(i & 1, i >> 1u);
        if all(c >= vec2<i32>(0)) && all(c <= most) && ground_height(c, i32(top)) > g.world.z {
            stack[waiting] = u32(c.x) | (u32(c.y) << 13u) | (top << 26u);
            waiting += 1;
        }
    }
    for (var i = 0; i < 128 && waiting > 0; i++) {
        waiting -= 1;
        let square = stack[waiting];
        let level = (square >> 26u) - 1u;
        let c = vec2<i32>(vec2<u32>(square & 0x1fffu, (square >> 13u) & 0x1fffu) * 2u);
        let width = f32(1u << level);
        // Something nearer may have been found since it was put there
        let whole = vec2<f32>(c) * width;
        if distance(clamp(p, whole, whole + 2.0 * width), p) >= best.z { continue; }
        // The nearest of the four goes on last and is looked into first
        let near = vec2<i32>(p >= vec2<f32>(c + 1) * width);
        for (var j = 3; j >= 0; j--) {
            let o = c + abs(near - vec2<i32>(j & 1, j >> 1u));
            let low = vec2<f32>(o) * width;
            let to = clamp(p, low, low + width) - p;
            let far = length(to);
            if far >= best.z || ground_height(o, i32(level)) <= g.world.z { continue; }
            if level <= finest {
                best = vec3<f32>(to, far);
            } else {
                stack[waiting] = u32(o.x) | (u32(o.y) << 13u) | (level << 26u);
                waiting += 1;
            }
        }
    }
    return best;
}

struct Surf {
    lean: vec2<f32>,
    lift: f32,
    foam: f32,
}

// Waves that roll in to the nearest shore, and the foam they arrive with.
fn surf(p: vec2<f32>, pixel: vec2<f32>) -> Surf {
    let near = shore(p, u32(clamp(log2(max(pixel.x, 1.0)), 0.0, 4.0)));
    let off = near.z;
    if off >= SHORE_REACH { return Surf(vec2<f32>(0.0), 0.0, 0.0); }
    let time = g.camera.w;
    let shallow = max(g.world.z - height_near(p, 0), 0.0);
    // Not the same all along the coast, nor the next time
    let wide = noise(vec3<f32>(p / 520.0, 0.3 + time * 0.001));
    let some = smoothstep(0.25, 0.7, noise(vec3<f32>(p / 380.0, 0.8 + time * 0.004)));
    let beat = time * 0.95 + wide * 14.0;
    let length = 15.0;
    let phase = off * 2.0 * PI / length + beat;
    // They rise as they come in. Off a steep coast it is too deep to
    let height = (1.0 - smoothstep(12.0, SHORE_REACH - 1.0, off)) * smoothstep(0.0, 4.0, off)
        * (0.35 + 0.65 * some) * (1.0 - 0.6 * smoothstep(6.0, 24.0, shallow)) * visible(length, pixel.y);
    let crest = 0.5 + 0.5 * cos(phase);
    var out: Surf;
    out.lean = near.xy / max(off, 0.5) * sin(phase) * crest * 0.17 * height;
    out.lift = (crest * crest - 0.375) * height;
    out.foam = 0.0;
    if off > 18.0 { return out; }

    let lace = noise(vec3<f32>(p / 60.0, time * 0.006)) * 0.6 + noise(vec3<f32>(p.yx / 97.0, 0.5 - time * 0.005)) * 0.4;
    // Each wave turns white over its last few voxels
    let breaking = crest * crest * crest * (1.0 - smoothstep(4.0, 18.0, off)) * smoothstep(0.36, 0.60, lace + 0.10 * some)
        * (1.0 - smoothstep(5.0, 14.0, shallow)) * visible(length, pixel.y);
    // and runs up the sand, where a rim of it stays
    let arrived = 0.5 + 0.5 * cos(beat - 0.6);
    let rim = 1.0 + 2.8 * arrived * (0.4 + 0.6 * some) + 4.0 * (lace - 0.5);
    let swash = (1.0 - smoothstep(rim - 1.4, rim + 1.4, off)) * (0.45 + 0.4 * arrived);
    out.foam = max(breaking * (0.5 + 0.5 * some), swash);
    return out;
}

// The light on something under or beside the water that is only seen in it.
fn dimly_lit(colour: vec3<f32>, n: vec3<f32>, sun: f32) -> vec3<f32> {
    return colour * (ambient(n) + g.sun_light.rgb * max(dot(n, g.sun.xyz), 0.0) * sun);
}

fn sea_floor(p: vec2<f32>) -> vec3<f32> {
    let voxel = vec3<i32>(vec2<i32>(floor(p)), 0);
    let dunes = noise(vec3<f32>(p / 300.0, 0.7));
    return materials[12].colour * (0.82 + 0.1 * hash3(voxel) + 0.25 * dunes);
}

fn sea(uv: vec2<f32>, direction: vec3<f32>, distance: f32, behind: f32) -> vec3<f32> {
    let p = g.camera.xyz + direction * distance;
    let pixel = footprint(direction, distance);
    let coast = surf(p.xy, pixel);
    let swell = wave_lean(p.xy, direction, pixel);
    let lean = swell.xy + coast.lean;
    let n = normalize(vec3<f32>(-lean, 1.0));

    // What is seen through it, moved about by the waves. A leaning surface
    // bends what is under it by a quarter of its lean for every voxel of water
    let view = g.view_projection;
    let bent = lean * 0.25 * clamp(behind - distance, 0.0, 40.0) / distance;
    var seen_at = uv + 0.5 * vec2<f32>(
        dot(vec2<f32>(view[0].x, view[1].x), bent),
        -dot(vec2<f32>(view[0].y, view[1].y), bent),
    );
    var bottom = solid_distance(seen_at);
    if bottom < distance {
        // That is something in front of the water, not under it
        seen_at = uv;
        bottom = behind;
    }
    let toward = looking(seen_at);
    var through: vec3<f32>;
    let floor_at = plane(toward, g.world.w);
    let sun = g.sun.w * object_shade(p, vec3<f32>(0.0, 0.0, 1.0)) * ground_shade(p + vec3<f32>(0.0, 0.0, 0.05), 64) * cloud_shade(p);
    if bottom >= floor_at {
        bottom = floor_at;
        through = dimly_lit(sea_floor((g.camera.xyz + toward * floor_at).xy), vec3<f32>(0.0, 0.0, 1.0), sun);
    } else {
        through = textureSampleLevel(scene, smooth_sampler, seen_at, 0.0).rgb;
    }
    let bed = g.camera.xyz + toward * bottom;
    let deep = max(g.world.z - bed.z, 0.0);
    let thick = deep * 0.75 + max(bottom - distance, 0.0) * 0.35;

    // Light dances on the bottom where it is shallow
    let dance = exp(-deep * 0.12) * visible(5.0, pixel.y);
    if dance > 0.01 {
        let caustic = noise(vec3<f32>(bed.xy / 75.0, g.camera.w * 0.012)) - noise(vec3<f32>(bed.yx / 59.0, 0.4 - g.camera.w * 0.010));
        through *= 1.0 + 0.45 * sun * pow(1.0 - min(abs(caustic) * 9.0, 1.0), 3.0) * dance;
    }

    let light = ambient(vec3<f32>(0.0, 0.0, 1.0)) + g.sun_light.rgb * sun * max(g.sun.z, 0.0);
    let kept = exp(-thick * vec3<f32>(0.200, 0.062, 0.046));
    var c = through * kept + vec3<f32>(0.010, 0.095, 0.125) * light * (1.0 - kept) * (1.0 + 0.45 * coast.lift + 0.18 * swell.z);

    // What it mirrors: the land if a ray off it meets some, else the sky
    var r = reflect(direction, n);
    r = normalize(vec3<f32>(r.xy, max(r.z, 0.015)));
    var mirrored = sky(r);
    let land = march(p + vec3<f32>(0.0, 0.0, 0.1), r, 900.0, 56);
    if land.t >= 0.0 {
        let q = p + r * land.t;
        let m = materials[textureLoad(ground_materials, land.column, 0).x];
        mirrored = fogged(dimly_lit(m.colour, land_normal(q.xy, 4.0), g.sun.w * 0.75), r, distance + land.t);
    }
    let fresnel = 0.02 + 0.98 * pow(1.0 - max(dot(n, -direction), 0.0), 5.0);
    c = mix(c, mirrored, min(fresnel, 0.85));

    // The sun on it
    let h = normalize(g.sun.xyz - direction);
    // Waves too far off to see still spread it
    let a = 0.05 + 0.05 * smoothstep(1.0, 12.0, pixel.y);
    let n_h = max(dot(n, h), 0.0);
    let spread = n_h * n_h * (a * a - 1.0) + 1.0;
    c += g.sun_light.rgb * sun * min(a * a / (PI * spread * spread), 60.0) * 0.022;

    // Foam on the shore, and on the crests when it blows. Two patterns that
    // repeat at different lengths and lie at an angle to each other, so that no
    // eye finds the repeat. They go where the wind has gone, like the clouds:
    // its way now times the time would throw them about whenever it turns.
    var foam = coast.foam;
    let windy = smoothstep(0.45, 1.0, g.wind.z) * visible(8.0, pixel.y);
    if windy > 0.0 {
        let blown = p.xy - g.clouds.xy * 0.15;
        let crest = noise(vec3<f32>(blown / 171.0, 0.2)) * 0.5
            + noise(vec3<f32>(blown.x * 0.8 - blown.y * 0.6, blown.x * 0.6 + blown.y * 0.8, 40.0) / 263.0) * 0.5;
        let flecks = smoothstep(0.40, 0.70, noise(vec3<f32>(blown / 64.0, g.camera.w * 0.008)));
        foam += smoothstep(0.66, 0.80, crest) * flecks * windy * 0.4;
    }
    return mix(c, vec3<f32>(0.86, 0.90, 0.92) * light, clamp(foam, 0.0, 1.0) * 0.62);
}

// How much of a line every `apart` voxels is in a pixel.
fn ruled(p: vec2<f32>, apart: f32, pixel: vec2<f32>) -> f32 {
    let off = abs(fract(p / apart + 0.5) - 0.5) * apart;
    let lines = 1.0 - smoothstep(vec2<f32>(0.0), pixel * 1.5, off);
    // Closer together than pixels they would only flicker
    let seen = 1.0 - smoothstep(vec2<f32>(0.15), vec2<f32>(0.45), pixel / apart);
    return max(lines.x * seen.x, lines.y * seen.y);
}

// Where models are built: nothing but the model, and squares at its feet that
// can be seen through from below.
fn studio(uv: vec2<f32>, direction: vec3<f32>, solid: f32) -> vec3<f32> {
    let steep = select(min(direction.z, -1e-4), max(direction.z, 1e-4), direction.z >= 0.0);
    let t = -g.camera.z / steep;
    let p = g.camera.xy + direction.xy * t;
    let pixel = max(fwidth(p), vec2<f32>(1e-4));
    var c = g.studio.rgb * (1.0 + 0.25 * direction.z);
    if solid < FAR { c = textureSampleLevel(scene, smooth_sampler, uv, 0.0).rgb; }
    if t <= 0.0 || t > solid + 0.02 { return c; }
    let near = 1.0 - smoothstep(60.0, 260.0, length(p));
    let lines = max(ruled(p, 1.0, pixel) * 0.10, ruled(p, 8.0, pixel) * 0.30) * near;
    c = mix(c, vec3<f32>(0.8), lines);
    // x in red and y in green, from the origin
    let axes = (1.0 - smoothstep(vec2<f32>(0.0), pixel * 2.0, abs(p.yx))) * step(vec2<f32>(0.0), p) * near;
    c = mix(c, vec3<f32>(0.75, 0.10, 0.08), axes.x * 0.8);
    return mix(c, vec3<f32>(0.12, 0.55, 0.12), axes.y * 0.8);
}

@fragment
fn air_fragment(in: Screen) -> @location(0) vec4<f32> {
    let direction = looking(in.uv);
    let solid = solid_distance(in.uv);
    if g.options.x != 0u { return vec4<f32>(studio(in.uv, direction, solid), 1.0); }
    let surface = plane(direction, g.world.z);
    var c: vec3<f32>;
    var distance = min(solid, surface);
    if surface < solid {
        c = sea(in.uv, direction, surface, solid);
        c = highlight(c, g.camera.xyz + direction * surface);
    } else if solid < FAR {
        c = textureSampleLevel(scene, smooth_sampler, in.uv, 0.0).rgb;
    } else {
        c = sky(direction) + sun_disc(direction);
    }
    if distance < FAR {
        c = fogged(c, direction, distance);
    }
    if g.options.y != 0u {
        // Averaged over the grain the clouds were marched with
        let t = 1.0 / vec2<f32>(textureDimensions(cloud_picture));
        var cloud = vec4<f32>(0.0);
        for (var i = 0; i < 9; i++) {
            let o = vec2<f32>(f32(i % 3) - 1.0, f32(i / 3) - 1.0) * 1.35;
            cloud += textureSampleLevel(cloud_picture, smooth_sampler, clamp(in.uv + o * t, t * 0.5, 1.0 - t * 0.5), 0.0) / 9.0;
        }
        c = c * (1.0 - cloud.a) + cloud.rgb;
    }
    return vec4<f32>(c, 1.0);
}
