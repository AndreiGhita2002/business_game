//! Lists the files in content/models, so that a new one only has to be put there.

use std::path::Path;
use std::{env, fs};

fn main() {
    let folder = Path::new(&env::var("CARGO_MANIFEST_DIR").unwrap()).join("../../content/models");
    println!("cargo::rerun-if-changed={}", folder.display());
    let files = fs::read_dir(&folder).unwrap_or_else(|e| panic!("{}: {e}", folder.display()));
    let mut names: Vec<String> = files
        .filter_map(|f| f.unwrap().file_name().into_string().ok())
        .filter_map(|f| f.strip_suffix(".ron").filter(|n| !n.starts_with('.')).map(String::from))
        .collect();
    names.sort();
    let mut text = String::from(
        "/// The models that come with the game: what they are called, and their files.\npub const MODELS: &[(&str, &str)] = &[\n",
    );
    for name in names {
        let path = folder.canonicalize().unwrap().join(format!("{name}.ron"));
        text += &format!("    ({name:?}, include_str!({:?})),\n", path.display().to_string());
    }
    text += "];\n";
    fs::write(Path::new(&env::var("OUT_DIR").unwrap()).join("models.rs"), text).unwrap();
}
