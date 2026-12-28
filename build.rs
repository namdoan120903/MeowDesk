use std::{env, fs, path::Path};

fn main() {
    println!("cargo:rerun-if-changed=assets");
    let mut entries = Vec::new();
    for d in fs::read_dir("assets").unwrap() {
        let dir = d.unwrap().path();
        if !dir.is_dir() {
            continue;
        }
        for f in fs::read_dir(dir).unwrap() {
            let p = f.unwrap().path();
            if p.extension().and_then(|x| x.to_str()) != Some("svg") {
                continue;
            }
            let id = p
                .strip_prefix("assets")
                .unwrap()
                .with_extension("")
                .to_string_lossy()
                .replace('\\', "/");
            entries.push(format!(
                r#"("{id}",include_str!(concat!(env!("CARGO_MANIFEST_DIR"),"/assets/{id}.svg"))),"#
            ));
        }
    }
    entries.sort();
    fs::write(
        Path::new(&env::var("OUT_DIR").unwrap()).join("assets.rs"),
        format!("&[{}]", entries.join("\n")),
    )
    .unwrap();
}
