use std::{env, fs, path::Path};

/// Gives the .exe its icon, and its name in Task Manager and file properties.
#[cfg(windows)]
fn embed_windows_resources() {
    if env::var("CARGO_CFG_TARGET_OS").as_deref() != Ok("windows") {
        return;
    }
    winresource::WindowsResource::new()
        .set_icon("assets/icon.ico")
        .set("ProductName", "MeowDesk")
        .set("FileDescription", "MeowDesk")
        .set("OriginalFilename", "meodesk.exe")
        .set("LegalCopyright", "MIT License")
        .compile()
        .unwrap();
}

fn main() {
    println!("cargo:rerun-if-changed=assets");
    #[cfg(windows)]
    embed_windows_resources();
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
    let out_dir = Path::new(&env::var("OUT_DIR").unwrap()).to_path_buf();
    fs::write(
        out_dir.join("assets.rs"),
        format!("&[{}]", entries.join("\n")),
    )
    .unwrap();

    // Auto-embed cat voice clips from `assets/sounds/meow/*.wav` so adding a new cat needs no
    // hardcoded match arm in `src/sfx/mod.rs`. Sort by ID first so `binary_search_by_key` is
    // guaranteed to match regardless of ID characters.
    let mut meow_ids = Vec::new();
    for f in fs::read_dir("assets/sounds/meow").unwrap() {
        let p = f.unwrap().path();
        if p.extension().and_then(|x| x.to_str()) != Some("wav") {
            continue;
        }
        meow_ids.push(p.file_stem().unwrap().to_string_lossy().into_owned());
    }
    meow_ids.sort();
    let meows: Vec<String> = meow_ids
        .into_iter()
        .map(|id| {
            format!(
                r#"("{id}",include_bytes!(concat!(env!("CARGO_MANIFEST_DIR"),"/assets/sounds/meow/{id}.wav")).as_slice()),"#
            )
        })
        .collect();
    fs::write(out_dir.join("meows.rs"), format!("&[{}]", meows.join("\n"))).unwrap();
}
