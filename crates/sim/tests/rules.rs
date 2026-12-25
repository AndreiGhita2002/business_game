//! The rules in `lib.rs` that a type checker cannot hold anyone to.

#[test]
fn no_floating_point_and_no_usize_in_what_is_saved() {
    let source = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("src");
    for entry in std::fs::read_dir(source).unwrap() {
        let path = entry.unwrap().path();
        let text = std::fs::read_to_string(&path).unwrap();
        for (n, line) in text.lines().enumerate() {
            let code = line.split("//").next().unwrap();
            let words = || code.split(|c: char| !c.is_alphanumeric() && c != '_');
            assert!(!words().any(|w| w == "f32" || w == "f64"), "{}:{}: {line}", path.display(), n + 1);
            // A public field that wide would be 32 bits in the browser
            let field =
                code.trim_start().starts_with("pub ") && code.trim_end().ends_with("usize,") && !code.contains('(');
            assert!(!field, "{}:{}: {line}", path.display(), n + 1);
        }
    }
}
