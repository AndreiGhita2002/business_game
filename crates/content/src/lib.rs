//! The data files, read and checked. Built into the program, so that the web
//! build has nothing to fetch.

use std::fmt;

use serde::Deserialize;

pub const MATERIALS_FILE: &str = "content/materials.ron";
const MATERIALS: &str = include_str!("../../../content/materials.ron");

/// The models that come with the game: what they are called, and their files.
pub const MODELS: [(&str, &str); 14] = [
    ("car.blue", include_str!("../../../content/models/car.blue.ron")),
    ("house", include_str!("../../../content/models/house.ron")),
    // What stands in cities, plain boxes for now: each kind in each shape
    ("residential.low.1x1", include_str!("../../../content/models/residential.low.1x1.ron")),
    ("residential.low.2x1", include_str!("../../../content/models/residential.low.2x1.ron")),
    ("residential.low.2x2", include_str!("../../../content/models/residential.low.2x2.ron")),
    ("residential.low.corner", include_str!("../../../content/models/residential.low.corner.ron")),
    ("residential.high.1x1", include_str!("../../../content/models/residential.high.1x1.ron")),
    ("residential.high.2x1", include_str!("../../../content/models/residential.high.2x1.ron")),
    ("residential.high.2x2", include_str!("../../../content/models/residential.high.2x2.ron")),
    ("residential.high.corner", include_str!("../../../content/models/residential.high.corner.ron")),
    ("commercial.1x1", include_str!("../../../content/models/commercial.1x1.ron")),
    ("commercial.2x1", include_str!("../../../content/models/commercial.2x1.ron")),
    ("commercial.2x2", include_str!("../../../content/models/commercial.2x2.ron")),
    ("commercial.corner", include_str!("../../../content/models/commercial.corner.ron")),
];

/// Names a material in a voxel. 0 is air.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct MaterialId(pub u8);

impl MaterialId {
    pub const AIR: MaterialId = MaterialId(0);

    pub fn is_air(self) -> bool {
        self.0 == 0
    }
}

#[derive(Clone, Debug, PartialEq, Deserialize)]
#[serde(deny_unknown_fields)]
struct RawMaterial {
    name: String,
    colour: String,
    #[serde(default)]
    vary: f32,
    roughness: f32,
    #[serde(default = "ordinary_reflectance")]
    reflectance: f32,
    #[serde(default)]
    metal: bool,
    #[serde(default)]
    glow: f32,
}

fn ordinary_reflectance() -> f32 {
    0.04
}

#[derive(Clone, Debug, PartialEq)]
pub struct Material {
    pub name: String,
    /// Linear, from 0 to 1
    pub colour: [f32; 3],
    pub vary: f32,
    pub roughness: f32,
    pub reflectance: f32,
    pub metal: bool,
    pub glow: f32,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Materials(Vec<Material>);

/// Says which file and which entry is wrong, and how.
#[derive(Clone, Debug, PartialEq)]
pub struct ContentError {
    pub file: &'static str,
    pub problem: String,
}

impl fmt::Display for ContentError {
    fn fmt(&self, f: &mut fmt::Formatter) -> fmt::Result {
        write!(f, "{}: {}", self.file, self.problem)
    }
}
impl std::error::Error for ContentError {}

impl Materials {
    pub fn built_in() -> Materials {
        Materials::read(MATERIALS).unwrap_or_else(|e| panic!("{e}"))
    }

    pub fn read(text: &str) -> Result<Materials, ContentError> {
        let bad = |problem| ContentError { file: MATERIALS_FILE, problem };
        let raw: Vec<RawMaterial> = ron::from_str(text).map_err(|e| bad(e.to_string()))?;
        if raw.len() > 255 {
            return Err(bad(format!("{} materials, and a voxel can only name 255", raw.len())));
        }
        let mut list: Vec<Material> = Vec::with_capacity(raw.len());
        for m in raw {
            let wrong = |what: &str| bad(format!("\"{}\": {what}", m.name));
            if list.iter().any(|o| o.name == m.name) {
                return Err(wrong("the name is taken"));
            }
            let within = |v: f32, high: f32| (0.0..=high).contains(&v);
            if !within(m.vary, 1.0)
                || !within(m.roughness, 1.0)
                || !within(m.reflectance, 1.0)
                || !within(m.glow, 100.0)
            {
                return Err(wrong("vary, roughness and reflectance go from 0 to 1, and glow from 0 to 100"));
            }
            let colour = colour(&m.colour).ok_or_else(|| wrong("the colour is not six hex digits"))?;
            let RawMaterial { name, vary, roughness, reflectance, metal, glow, .. } = m;
            list.push(Material { name, colour, vary, roughness, reflectance, metal, glow });
        }
        Ok(Materials(list))
    }

    pub fn find(&self, name: &str) -> Option<MaterialId> {
        self.0.iter().position(|m| m.name == name).map(|i| MaterialId(i as u8 + 1))
    }

    /// For names the code itself depends on.
    pub fn need(&self, name: &str) -> MaterialId {
        self.find(name).unwrap_or_else(|| panic!("{MATERIALS_FILE}: there has to be a \"{name}\""))
    }

    /// Whether everything made with the old list still means the same with this
    /// one: models hold numbers, so names may only be added at the end.
    pub fn follows(&self, old: &Materials) -> bool {
        self.0.len() >= old.0.len() && self.0.iter().zip(&old.0).all(|(a, b)| a.name == b.name)
    }

    pub fn iter(&self) -> impl Iterator<Item = (MaterialId, &Material)> {
        self.0.iter().enumerate().map(|(i, m)| (MaterialId(i as u8 + 1), m))
    }
}

/// Six hex digits of sRGB into linear light.
fn colour(hex: &str) -> Option<[f32; 3]> {
    if hex.len() != 6 || !hex.bytes().all(|b| b.is_ascii_hexdigit()) {
        return None;
    }
    let n = u32::from_str_radix(hex, 16).ok()?;
    Some([n >> 16, n >> 8, n].map(|v| {
        let v = (v & 255) as f32 / 255.0;
        if v <= 0.04045 { v / 12.92 } else { ((v + 0.055) / 1.055).powf(2.4) }
    }))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_built_in_files_are_good() {
        let m = Materials::built_in();
        assert_eq!(m.need("Rock"), MaterialId(1));
        assert_eq!(m.find("cheese"), None);
    }

    #[test]
    fn mistakes_are_pointed_at() {
        let why = |text: &str| Materials::read(text).unwrap_err().to_string();
        let one = |body: &str| why(&format!("[(name: \"x\", {body})]"));
        assert!(one("colour: \"12345\", roughness: 1.0").contains("\"x\": the colour"));
        assert!(one("colour: \"123456\", roughness: 2.0").contains("from 0 to 1"));
        assert!(one("colour: \"123456\", roughness: 1.0, shiny: 3").contains("shiny"));
        let twice = "(name: \"x\", colour: \"123456\", roughness: 1.0)";
        assert!(why(&format!("[{twice}, {twice}]")).contains("taken"));
    }

    #[test]
    fn a_list_may_only_grow_at_its_end_while_playing() {
        let list = |names: &[&str]| {
            let one = |n: &&str| format!("(name: \"{n}\", colour: \"123456\", roughness: 1.0)");
            Materials::read(&format!("[{}]", names.iter().map(one).collect::<Vec<_>>().join(", "))).unwrap()
        };
        let old = list(&["a", "b"]);
        assert!(list(&["a", "b"]).follows(&old) && list(&["a", "b", "c"]).follows(&old));
        assert!(!list(&["a"]).follows(&old) && !list(&["b", "a"]).follows(&old));
    }

    #[test]
    fn a_damaged_file_never_panics() {
        // Every byte of it in turn, made into something else that RON uses
        for (i, with) in (0..MATERIALS.len()).step_by(3).zip(b"(\"]-9e:,\\ ".iter().cycle()) {
            let mut bytes = MATERIALS.as_bytes().to_vec();
            bytes[i] = *with;
            let _ = Materials::read(&String::from_utf8_lossy(&bytes));
            let _ = Materials::read(&String::from_utf8_lossy(&bytes[..i]));
        }
    }
}
