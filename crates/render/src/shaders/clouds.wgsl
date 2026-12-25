// Clouds, marched through at half the picture's size.

@group(1) @binding(0) var scene_depth: texture_depth_multisampled_2d;

@vertex
fn cloud_vertex(@builtin(vertex_index) i: u32) -> @builtin(position) vec4<f32> {
    return screen_corner(i);
}

fn thickness(p: vec3<f32>, fine: bool) -> f32 {
    let up = (p.z - g.clouds.w) / CLOUD_THICKNESS;
    if up <= 0.0 || up >= 1.0 { return 0.0; }
    // Flat underneath and round on top
    let cover = cloud_cover(p.xy) * smoothstep(0.0, 0.12, up) * (1.0 - up * up);
    var d = cover - 0.18;
    if d <= 0.0 { return 0.0; }
    let q = (p - vec3<f32>(g.clouds.xy * 1.15, 0.0)) / 420.0;
    d -= (1.0 - textureSampleLevel(noise_volume, smooth_sampler, q, 0.0).r) * 0.34;
    if fine {
        d -= (1.0 - textureSampleLevel(noise_volume, smooth_sampler, q * 4.3, 0.0).r) * 0.16;
    }
    return max(d, 0.0) * 0.075;
}

@fragment
fn cloud_fragment(@builtin(position) at: vec4<f32>) -> @location(0) vec4<f32> {
    let none = vec4<f32>(0.0);
    if g.options.y == 0u { return none; }
    let full = vec2<f32>(textureDimensions(scene_depth));
    let pixel = min(at.xy * 2.0, full - 1.0);
    let depth = textureLoad(scene_depth, vec2<i32>(pixel), 0);
    let ndc = pixel / full * vec2<f32>(2.0, -2.0) + vec2<f32>(-1.0, 1.0);
    let near = g.unproject * vec4<f32>(ndc, 1.0, 1.0);
    let direction = normalize(near.xyz / near.w - g.camera.xyz);

    // Between the two heights clouds live at, and no further than what is solid
    let low = (g.clouds.w - g.camera.z) / direction.z;
    let high = (g.clouds.w + CLOUD_THICKNESS - g.camera.z) / direction.z;
    var start = max(min(low, high), 0.0);
    var to = min(max(low, high), 9000.0);
    if depth > 0.0 {
        let p = g.unproject * vec4<f32>(ndc, depth, 1.0);
        to = min(to, distance(p.xyz / p.w, g.camera.xyz));
    }
    if direction.z < 0.0 { to = min(to, (g.world.z - g.camera.z) / direction.z); }
    if start >= to { return none; }

    const STEPS: i32 = 40;
    let step = min((to - start) / f32(STEPS), 60.0);
    // A different start for each pixel turns bands into grain, which the
    // blur of being drawn small takes out
    var t = start + step * fract(52.9829189 * fract(dot(at.xy, vec2<f32>(0.06711056, 0.00583715))));
    var light = vec3<f32>(0.0);
    var left = 1.0;
    let towards = dot(direction, g.sun.xyz);
    let glow = 0.75 + 0.9 * pow(max(towards, 0.0), 8.0);
    var first = -1.0;
    for (var i = 0; i < STEPS; i++) {
        let p = g.camera.xyz + direction * t;
        // Nothing is put right in front of someone looking down from above
        let d = thickness(p, true) * smoothstep(150.0, 700.0, t);
        if d > 0.0 {
            if first < 0.0 { first = t; }
            var towards_sun = 0.0;
            for (var j = 1; j <= 4; j++) {
                towards_sun += thickness(p + g.sun.xyz * f32(j) * 17.0, false) * 17.0;
            }
            let up = (p.z - g.clouds.w) / CLOUD_THICKNESS;
            let sun = g.sun_light.rgb * g.sun.w * (exp(-towards_sun * 1.3) * 0.62 + exp(-towards_sun * 0.3) * 0.16) * glow;
            let around = mix(g.horizon.rgb, g.zenith.rgb, 0.4) * (0.55 + 0.6 * up);
            let passed = exp(-d * step);
            light += left * (1.0 - passed) * (sun + around);
            left *= passed;
            if left < 0.02 { left = 0.0; break; }
        }
        t += step;
        if t >= to { break; }
    }
    if first < 0.0 { return none; }
    // Further ones fade into the haze as everything does
    let alpha = 1.0 - left;
    let faded = fogged(light / max(alpha, 1e-3), direction, first * 0.55);
    // Seen from among or above them they would only be in the way
    let above = 1.0 - smoothstep(g.clouds.w * 0.75, g.clouds.w * 1.1, g.camera.z);
    let away = alpha * mix(0.0, 1.0, above) * exp(-max(first - 3000.0, 0.0) * 0.00035);
    return vec4<f32>(faded * away, away);
}
