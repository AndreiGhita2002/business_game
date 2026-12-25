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

fn unprojected(uv: vec2<f32>, depth: f32) -> vec3<f32> {
    let p = g.unproject * vec4<f32>(uv * vec2<f32>(2.0, -2.0) + vec2<f32>(-1.0, 1.0), depth, 1.0);
    return p.xyz / p.w;
}

fn looking(uv: vec2<f32>) -> vec3<f32> {
    return normalize(unprojected(uv, 1.0) - g.camera.xyz);
}

// How far it is to whatever is drawn there, FAR for nothing.
fn solid_distance(uv: vec2<f32>) -> f32 {
    let size = vec2<f32>(textureDimensions(scene_depth));
    let d = textureLoad(scene_depth, vec2<i32>(clamp(uv * size, vec2<f32>(0.0), size - 1.0)), 0);
    if d <= 0.0 { return FAR; }
    return distance(unprojected(uv, d), g.camera.xyz);
}

fn plane(direction: vec3<f32>, z: f32) -> f32 {
    return select(FAR, (z - g.camera.z) / direction.z, direction.z < -1e-5 && z < g.camera.z);
}

fn noise(p: vec3<f32>) -> f32 {
    return textureSampleLevel(noise_volume, smooth_sampler, p, 0.0).r;
}

// The surface's lean. Four trains of waves that run roughly with the wind, and
// ripples over them.
fn wave_lean(p: vec2<f32>, distance: f32) -> vec2<f32> {
    let time = g.camera.w;
    let wind = normalize(g.wind.xy + vec2<f32>(1e-3, 0.0));
    let rough = 0.35 + g.wind.z;
    var lean = vec2<f32>(0.0);
    // Rougher here and calmer there, or the trains look drawn with a comb
    let calm = 0.25 + 1.3 * noise(vec3<f32>(p / 390.0, time * 0.01));
    var length = 34.0;
    var angle = 0.35;
    for (var i = 0; i < 4; i++) {
        let s = sin(angle);
        let c = cos(angle);
        let way = vec2<f32>(wind.x * c - wind.y * s, wind.x * s + wind.y * c);
        let k = 2.0 * PI / length;
        // Longer waves run faster, as they do
        let phase = dot(p, way) * k + 5.0 * calm - time * sqrt(k * 26.0);
        // Waves smaller than a pixel would only sparkle
        let seen = 1.0 - smoothstep(length * 12.0, length * 42.0, distance);
        lean += way * cos(phase) * 0.055 * rough * seen * calm;
        length *= 0.62;
        angle = -angle * 1.7;
    }
    let near = 1.0 - smoothstep(120.0, 900.0, distance);
    let drift = wind * time * 0.02;
    let q = vec3<f32>(p / 46.0 - drift, time * 0.045);
    let e = 0.02;
    let here = noise(q);
    lean += vec2<f32>(noise(q + vec3<f32>(e, 0.0, 0.0)) - here, noise(q + vec3<f32>(0.0, e, 0.0)) - here) * 1.5 * rough * near;
    return lean;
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
    let lean = wave_lean(p.xy, distance);
    let n = normalize(vec3<f32>(-lean, 1.0));

    // What is seen through it, moved about by the waves
    var seen_at = uv + lean * 0.30 * min(60.0 / distance, 0.12) * vec2<f32>(1.0, -1.0) * 4.0;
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
    let caustic = noise(vec3<f32>(bed.xy / 30.0, g.camera.w * 0.09)) - noise(vec3<f32>(bed.yx / 23.0, 0.4 - g.camera.w * 0.07));
    through *= 1.0 + 0.55 * sun * pow(1.0 - min(abs(caustic) * 9.0, 1.0), 3.0) * exp(-deep * 0.12);

    let light = ambient(vec3<f32>(0.0, 0.0, 1.0)) + g.sun_light.rgb * sun * max(g.sun.z, 0.0);
    let kept = exp(-thick * vec3<f32>(0.200, 0.062, 0.046));
    var c = through * kept + vec3<f32>(0.010, 0.095, 0.125) * light * (1.0 - kept);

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
    let a = 0.035 + 0.05 * smoothstep(200.0, 2500.0, distance);
    let n_h = max(dot(n, h), 0.0);
    let spread = n_h * n_h * (a * a - 1.0) + 1.0;
    c += g.sun_light.rgb * sun * min(a * a / (PI * spread * spread), 60.0) * 0.022;

    // Foam where it runs up the shore, and on the crests when it blows
    let shallow = g.world.z - height_near(p.xy, 0);
    let ragged = noise(vec3<f32>(p.xy / 26.0, g.camera.w * 0.05));
    let swash = 0.5 + 0.5 * sin(g.camera.w * 0.9 + shallow * 1.7 + ragged * 9.0);
    let inside = all(p.xy >= vec2<f32>(0.0)) && all(p.xy < g.world.xy);
    var foam = (1.0 - smoothstep(0.1, 0.8 + 1.3 * swash, shallow)) * smoothstep(0.35, 0.6, ragged + 0.12);
    foam = select(0.0, foam, inside);
    // Two patterns that repeat at different lengths and lie at an angle to
    // each other, so that no eye finds the repeat
    let blown = p.xy - normalize(g.wind.xy + vec2<f32>(1e-3)) * g.camera.w * 2.2;
    let crest = noise(vec3<f32>(blown / 71.0, 0.2)) * 0.5
        + noise(vec3<f32>(blown.x * 0.8 - blown.y * 0.6, blown.x * 0.6 + blown.y * 0.8, 40.0) / 113.0) * 0.5;
    let flecks = smoothstep(0.35, 0.65, noise(vec3<f32>(blown / 19.0, g.camera.w * 0.06)));
    foam += smoothstep(0.66, 0.78, crest) * flecks * smoothstep(0.4, 1.0, g.wind.z) * 0.7 * (1.0 - smoothstep(500.0, 1800.0, distance));
    return mix(c, vec3<f32>(0.86, 0.90, 0.92) * light, clamp(foam, 0.0, 1.0) * 0.62);
}

@fragment
fn air_fragment(in: Screen) -> @location(0) vec4<f32> {
    let direction = looking(in.uv);
    let solid = solid_distance(in.uv);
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
