// Where a model's vertex goes. The shadow pass uses it too, so that a tree and
// its shadow sway as one.

fn turned(v: vec3<f32>, q: vec4<f32>) -> vec3<f32> {
    let t = 2.0 * cross(q.xyz, v);
    return v + q.w * t + cross(q.xyz, t);
}

fn placed(local: vec3<f32>, at: vec4<f32>, turn: vec4<f32>) -> vec3<f32> {
    return at.xyz + turned(local, turn) + sway(at.xyz, at.w, local.z);
}

// How far the wind moves what is `z` over the foot of something at `at`.
fn sway(at: vec3<f32>, give: f32, z: f32) -> vec3<f32> {
    if give > 0.0 {
        // The top moves and the foot does not. Gusts travel with the wind, so
        // a whole wood ripples rather than shaking in step.
        let time = g.camera.w;
        let along = dot(at.xy, normalize(g.wind.xy + vec2<f32>(1e-4))) * 0.045;
        let gust = 0.55 + 0.45 * sin(time * 1.1 - along * 0.6);
        let shiver = sin(time * 3.1 - along * 3.0 + at.x) * 0.35;
        let bend = give * g.wind.z * (gust + shiver) * z * z * 0.0042;
        return vec3<f32>(normalize(g.wind.xy + vec2<f32>(1e-4)) * bend, -bend * bend * 0.05);
    }
    return vec3<f32>(0.0);
}
