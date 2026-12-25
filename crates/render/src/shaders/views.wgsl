// The sides a plant is painted from for its billboard: AZIMUTHS round it at each
// of the HEIGHTS, in radians over the horizon. far.rs puts the numbers in front
// of this.

const VIEWS: u32 = AZIMUTHS * ELEVATIONS;

struct View {
    towards: vec3<f32>, // to whoever is looking
    right: vec3<f32>,
    up: vec3<f32>,
}

fn view_of(index: u32) -> View {
    let a = f32(index % AZIMUTHS) * 2.0 * PI / f32(AZIMUTHS);
    var heights = HEIGHTS;
    let e = heights[index / AZIMUTHS];
    return View(
        vec3<f32>(cos(e) * cos(a), cos(e) * sin(a), sin(e)),
        vec3<f32>(-sin(a), cos(a), 0.0),
        vec3<f32>(-sin(e) * cos(a), -sin(e) * sin(a), cos(e)),
    );
}

// The one painted from nearest to where `towards` points.
fn nearest_view(towards: vec3<f32>) -> u32 {
    let a = round(atan2(towards.y, towards.x + 1e-5) / (2.0 * PI) * f32(AZIMUTHS));
    let e = atan2(towards.z, length(towards.xy));
    var heights = HEIGHTS;
    var nearest = 0u;
    for (var i = 1u; i < ELEVATIONS; i++) {
        if abs(heights[i] - e) < abs(heights[nearest] - e) { nearest = i; }
    }
    return nearest * AZIMUTHS + u32(a + f32(AZIMUTHS)) % AZIMUTHS;
}

// Where in the whole picture a place in one plant's own picture is, both from
// 0 to 1. Every plant has a row.
fn atlas_place(plant: u32, view: u32, uv: vec2<f32>) -> vec2<f32> {
    return (vec2<f32>(f32(view), f32(plant)) + uv) / vec2<f32>(f32(VIEWS), f32(PLANTS));
}
