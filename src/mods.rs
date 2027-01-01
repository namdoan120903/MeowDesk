//! User mods: custom cats, gear, SVG art overrides, and meow clips loaded from disk.
//!
//! Mods are data-only (JSON, SVG, and WAV). Nothing executable is loaded, invalid files are
//! skipped rather than panicking, and when no `mods/` directory exists startup does a single
//! directory check with zero runtime overhead.

use std::{
    collections::HashMap,
    fs::{self, File},
    io::Read,
    path::{Path, PathBuf},
    sync::{
        atomic::{AtomicU64, Ordering},
        Arc, LazyLock, RwLock,
    },
};

use resvg::usvg::Tree;
use serde::Deserialize;

use crate::{
    diag,
    domain::catalog::{self, Cat, Item},
    platform,
};

const MAX_PACKS: usize = 64;
const MAX_ART_FILES_PER_PACK: usize = 256;
const MAX_MEOW_FILES_PER_PACK: usize = 64;
const MAX_JSON_BYTES: u64 = 256 * 1024;
const MAX_SVG_BYTES: u64 = 512 * 1024;
const MAX_WAV_BYTES: u64 = 2 * 1024 * 1024;

/// Folder names that belong to art layers rather than standalone mod packs when placed directly
/// inside `mods/`.
const RESERVED_ASSET_DIRS: &[&str] = &[
    "hat",
    "glasses",
    "collar",
    "prop",
    "desk",
    "desk_dark",
    "desk_pink",
    "desk_matcha",
    "vfx",
    "gamepad",
    "scene",
    "meow",
    "sounds",
];

/// Optional `mod.json` metadata for a mod pack.
#[derive(Clone, Debug, Default, Deserialize)]
struct ModManifest {
    name: Option<String>,
    author: Option<String>,
    version: Option<String>,
    description: Option<String>,
}

/// Summary of one loaded mod pack.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ModInfo {
    pub folder: String,
    pub name: String,
    pub author: Option<String>,
    pub version: Option<String>,
    pub description: Option<String>,
}

/// All custom cats, gear, SVG art, and meow sounds discovered in the mods folder.
#[derive(Clone, Debug, Default)]
pub struct ModRegistry {
    mods: Vec<ModInfo>,
    cats: Vec<Cat>,
    items: Vec<Item>,
    /// Sorted by asset id (e.g. `"hat/sakura_blossom"`, `"sakura_mochi/coat"`).
    art: Vec<(String, String)>,
    /// Sorted by cat id.
    meows: Vec<(String, Vec<u8>)>,
    warnings: Vec<String>,
}

static REGISTRY: LazyLock<RwLock<Arc<ModRegistry>>> =
    LazyLock::new(|| RwLock::new(Arc::new(ModRegistry::default())));
static GENERATION: AtomicU64 = AtomicU64::new(0);

/// Where user mods live. `MEODESK_MODS_DIR` overrides the default data directory.
pub fn mods_dir() -> Option<PathBuf> {
    if let Some(custom) = std::env::var_os("MEODESK_MODS_DIR") {
        if !custom.is_empty() {
            return Some(PathBuf::from(custom));
        }
    }
    platform::data_dir().ok().map(|dir| dir.join("mods"))
}

/// Monotonic counter incremented every time mods are loaded or reloaded.
pub fn generation() -> u64 {
    GENERATION.load(Ordering::Acquire)
}

/// Replaces the active mod registry, logs diagnostics, and refreshes the catalog.
fn install(loaded: ModRegistry) -> Arc<ModRegistry> {
    for warning in loaded.warnings() {
        diag::warn(&format!("mod warning: {warning}"));
    }
    if !loaded.mods().is_empty() {
        diag::info(&format!(
            "loaded {} mod(s): {} custom cat(s), {} custom gear, {} SVG(s), {} meow(s)",
            loaded.mods().len(),
            loaded.cats().len(),
            loaded.items().len(),
            loaded.art.len(),
            loaded.meows.len(),
        ));
    }
    let arc = Arc::new(loaded);
    let mut guard = REGISTRY
        .write()
        .unwrap_or_else(|poisoned| poisoned.into_inner());
    *guard = Arc::clone(&arc);
    drop(guard);
    catalog::reload();
    GENERATION.fetch_add(1, Ordering::Release);
    arc
}

/// Loads mods from the default mods directory at startup.
pub fn init_default() {
    let _ = reload();
}

/// Reloads mods from the default mods directory without restarting the app.
pub fn reload() -> Arc<ModRegistry> {
    let loaded = mods_dir()
        .map(|dir| ModRegistry::load_from_dir(&dir))
        .unwrap_or_default();
    install(loaded)
}

/// Loads mods from an explicit directory. Intended for startup overrides and integration tests.
pub fn init_from(dir: &Path) -> Arc<ModRegistry> {
    install(ModRegistry::load_from_dir(dir))
}

/// Clears all loaded mods (intended for tests).
pub fn clear() {
    let _ = install(ModRegistry::default());
}

/// Returns the active mod registry.
pub fn registry() -> Arc<ModRegistry> {
    REGISTRY
        .read()
        .map(|guard| Arc::clone(&guard))
        .unwrap_or_else(|poisoned| Arc::clone(&poisoned.into_inner()))
}

/// Checks that an asset, cat, or gear id is safe to use as a single path segment.
pub fn is_valid_id(id: &str) -> bool {
    !id.is_empty()
        && id.len() <= 48
        && id
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b == b'_' || b == b'-')
}

impl ModRegistry {
    /// Scans `dir` for loose mod files and mod pack subdirectories.
    pub fn load_from_dir(dir: &Path) -> Self {
        if !dir.is_dir() {
            return Self::default();
        }

        let mut mods = Vec::new();
        let mut cats: Vec<Cat> = Vec::new();
        let mut items: Vec<Item> = Vec::new();
        let mut art_map: HashMap<String, String> = HashMap::new();
        let mut meow_map: HashMap<String, Vec<u8>> = HashMap::new();
        let mut warnings = Vec::new();

        // Collect immediate subdirectories sorted by name so load order is deterministic.
        let mut subdirs: Vec<(String, PathBuf)> = Vec::new();
        if let Ok(entries) = fs::read_dir(dir) {
            for entry in entries.flatten() {
                let Ok(ft) = entry.file_type() else {
                    continue;
                };
                if !ft.is_dir() {
                    continue;
                }
                let name = entry.file_name().to_string_lossy().into_owned();
                if name.starts_with('.') {
                    continue;
                }
                subdirs.push((name, entry.path()));
            }
        }
        subdirs.sort_by(|a, b| a.0.cmp(&b.0));

        // 1. Load loose files placed directly inside `mods/`.
        let loose_before = (cats.len(), items.len(), art_map.len(), meow_map.len());
        load_pack_contents(
            dir,
            dir,
            true,
            &mut cats,
            &mut items,
            &mut art_map,
            &mut meow_map,
            &mut warnings,
        );
        if (cats.len(), items.len(), art_map.len(), meow_map.len()) != loose_before {
            mods.push(ModInfo {
                folder: String::new(),
                name: "Custom files".into(),
                author: None,
                version: None,
                description: None,
            });
        }

        // 2. Load each mod pack subdirectory (`mods/<pack>/`).
        let mut loaded_packs = 0;
        for (folder, path) in subdirs {
            if loaded_packs >= MAX_PACKS {
                warnings.push(format!(
                    "skipped mod pack '{folder}': limit of {MAX_PACKS} reached"
                ));
                break;
            }
            if RESERVED_ASSET_DIRS.contains(&folder.as_str()) {
                continue;
            }
            if !is_pack_dir(&path) {
                continue;
            }
            loaded_packs += 1;

            let manifest = read_manifest(dir, &path, &mut warnings);
            let name = manifest
                .name
                .filter(|s| !s.trim().is_empty())
                .unwrap_or_else(|| folder.clone());

            load_pack_contents(
                dir,
                &path,
                false,
                &mut cats,
                &mut items,
                &mut art_map,
                &mut meow_map,
                &mut warnings,
            );

            mods.push(ModInfo {
                folder,
                name,
                author: manifest.author,
                version: manifest.version,
                description: manifest.description,
            });
        }

        let mut art: Vec<(String, String)> = art_map.into_iter().collect();
        art.sort_by(|a, b| a.0.cmp(&b.0));

        let mut meows: Vec<(String, Vec<u8>)> = meow_map.into_iter().collect();
        meows.sort_by(|a, b| a.0.cmp(&b.0));

        Self {
            mods,
            cats,
            items,
            art,
            meows,
            warnings,
        }
    }

    pub fn mods(&self) -> &[ModInfo] {
        &self.mods
    }

    pub fn cats(&self) -> &[Cat] {
        &self.cats
    }

    pub fn items(&self) -> &[Item] {
        &self.items
    }

    pub fn warnings(&self) -> &[String] {
        &self.warnings
    }

    /// Looks up a custom SVG drawing by id, returning its stable index and SVG source.
    pub fn art(&self, id: &str) -> Option<(usize, &str)> {
        let index = self
            .art
            .binary_search_by(|(key, _)| key.as_str().cmp(id))
            .ok()?;
        Some((index, self.art[index].1.as_str()))
    }

    /// Looks up a custom meow WAV clip by cat id.
    pub fn meow(&self, cat_id: &str) -> Option<&[u8]> {
        let index = self
            .meows
            .binary_search_by(|(key, _)| key.as_str().cmp(cat_id))
            .ok()?;
        Some(self.meows[index].1.as_slice())
    }
}

fn is_regular_file(path: &Path) -> bool {
    fs::symlink_metadata(path).is_ok_and(|m| m.file_type().is_file())
}

fn is_real_dir(path: &Path) -> bool {
    fs::symlink_metadata(path).is_ok_and(|m| m.file_type().is_dir())
}

fn is_pack_dir(path: &Path) -> bool {
    is_regular_file(&path.join("mod.json"))
        || is_regular_file(&path.join("cats.json"))
        || is_regular_file(&path.join("gear.json"))
}

/// Formats `path` relative to the mods root so warnings never expose home directories or usernames.
fn rel_label(root: &Path, path: &Path) -> String {
    let rel = path.strip_prefix(root).unwrap_or(path);
    let text = rel.to_string_lossy().replace('\\', "/");
    if text.is_empty() {
        "mods".into()
    } else {
        text
    }
}

fn read_bounded_bytes(
    root: &Path,
    path: &Path,
    max_bytes: u64,
    warnings: &mut Vec<String>,
) -> Option<Vec<u8>> {
    let meta = fs::symlink_metadata(path).ok()?;
    if !meta.file_type().is_file() {
        return None;
    }
    let label = rel_label(root, path);
    if meta.len() > max_bytes {
        warnings.push(format!(
            "skipped {label}: exceeds {} KB limit",
            max_bytes / 1024
        ));
        return None;
    }
    let file = match File::open(path) {
        Ok(file) => file,
        Err(err) => {
            warnings.push(format!("could not read {label}: {err}"));
            return None;
        }
    };
    let mut bytes = Vec::with_capacity(meta.len().min(max_bytes) as usize);
    if let Err(err) = file.take(max_bytes + 1).read_to_end(&mut bytes) {
        warnings.push(format!("could not read {label}: {err}"));
        return None;
    }
    if bytes.len() as u64 > max_bytes {
        warnings.push(format!(
            "skipped {label}: exceeds {} KB limit",
            max_bytes / 1024
        ));
        return None;
    }
    Some(bytes)
}

fn read_manifest(root: &Path, dir: &Path, warnings: &mut Vec<String>) -> ModManifest {
    let path = dir.join("mod.json");
    let Some(bytes) = read_bounded_bytes(root, &path, MAX_JSON_BYTES, warnings) else {
        return ModManifest::default();
    };
    match serde_json::from_slice(&bytes) {
        Ok(manifest) => manifest,
        Err(err) => {
            warnings.push(format!("invalid {}: {err}", rel_label(root, &path)));
            ModManifest::default()
        }
    }
}

#[allow(clippy::too_many_arguments)]
fn load_pack_contents(
    root: &Path,
    dir: &Path,
    is_root: bool,
    cats: &mut Vec<Cat>,
    items: &mut Vec<Item>,
    art_map: &mut HashMap<String, String>,
    meow_map: &mut HashMap<String, Vec<u8>>,
    warnings: &mut Vec<String>,
) {
    // cats.json
    let cats_path = dir.join("cats.json");
    if let Some(bytes) = read_bounded_bytes(root, &cats_path, MAX_JSON_BYTES, warnings) {
        match serde_json::from_slice::<Vec<Cat>>(&bytes) {
            Ok(parsed) => {
                for cat in parsed {
                    if !is_valid_id(&cat.id) || RESERVED_ASSET_DIRS.contains(&cat.id.as_str()) {
                        warnings.push(format!("skipped cat with invalid id '{}'", cat.id));
                        continue;
                    }
                    if let Some(base) = &cat.base {
                        if !is_valid_id(base) {
                            warnings.push(format!(
                                "skipped cat '{}' with invalid base '{}'",
                                cat.id, base
                            ));
                            continue;
                        }
                    }
                    upsert_cat(cats, cat);
                }
            }
            Err(err) => warnings.push(format!("invalid {}: {err}", rel_label(root, &cats_path))),
        }
    }

    // gear.json
    let gear_path = dir.join("gear.json");
    if let Some(bytes) = read_bounded_bytes(root, &gear_path, MAX_JSON_BYTES, warnings) {
        match serde_json::from_slice::<Vec<Item>>(&bytes) {
            Ok(parsed) => {
                for item in parsed {
                    if !is_valid_id(&item.id) {
                        warnings.push(format!("skipped gear with invalid id '{}'", item.id));
                        continue;
                    }
                    upsert_item(items, item);
                }
            }
            Err(err) => warnings.push(format!("invalid {}: {err}", rel_label(root, &gear_path))),
        }
    }

    // SVG layers in `<dir>/<folder>/<stem>.svg`.
    let mut art_count = 0usize;
    let Ok(entries) = fs::read_dir(dir) else {
        return;
    };
    let mut folders: Vec<(String, PathBuf)> = entries
        .flatten()
        .filter_map(|entry| {
            let ft = entry.file_type().ok()?;
            if !ft.is_dir() {
                return None;
            }
            let name = entry.file_name().to_string_lossy().into_owned();
            if name.starts_with('.') || !is_valid_id(&name) {
                return None;
            }
            Some((name, entry.path()))
        })
        .collect();
    folders.sort_by(|a, b| a.0.cmp(&b.0));

    for (folder, folder_path) in folders {
        // When scanning the root `mods/` folder, skip pack subdirectories so they are loaded
        // in their own pass.
        if is_root && !RESERVED_ASSET_DIRS.contains(&folder.as_str()) && is_pack_dir(&folder_path) {
            continue;
        }
        if folder == "meow" {
            load_meows(root, &folder_path, meow_map, warnings);
            continue;
        }
        if folder == "sounds" {
            let nested = folder_path.join("meow");
            if is_real_dir(&nested) {
                load_meows(root, &nested, meow_map, warnings);
            }
            continue;
        }

        let Ok(files) = fs::read_dir(&folder_path) else {
            continue;
        };
        let mut svg_files: Vec<(String, PathBuf)> = files
            .flatten()
            .filter_map(|entry| {
                let ft = entry.file_type().ok()?;
                if !ft.is_file() {
                    return None;
                }
                let path = entry.path();
                if path.extension().and_then(|e| e.to_str()) != Some("svg") {
                    return None;
                }
                let stem = path.file_stem()?.to_string_lossy().into_owned();
                if !is_valid_id(&stem) {
                    return None;
                }
                Some((stem, path))
            })
            .collect();
        svg_files.sort_by(|a, b| a.0.cmp(&b.0));

        for (stem, path) in svg_files {
            if art_count >= MAX_ART_FILES_PER_PACK {
                warnings.push(format!(
                    "skipped remaining SVGs in {}: limit of {MAX_ART_FILES_PER_PACK} reached",
                    rel_label(root, dir)
                ));
                return;
            }
            let Some(bytes) = read_bounded_bytes(root, &path, MAX_SVG_BYTES, warnings) else {
                continue;
            };
            match String::from_utf8(bytes) {
                Ok(svg) => {
                    if let Err(err) = Tree::from_str(&svg, &Default::default()) {
                        warnings.push(format!(
                            "skipped invalid SVG {}: {err}",
                            rel_label(root, &path)
                        ));
                        continue;
                    }
                    art_map.insert(format!("{folder}/{stem}"), svg);
                    art_count += 1;
                }
                Err(_) => {
                    warnings.push(format!("skipped non-UTF-8 SVG {}", rel_label(root, &path)))
                }
            }
        }
    }
}

fn load_meows(
    root: &Path,
    dir: &Path,
    meow_map: &mut HashMap<String, Vec<u8>>,
    warnings: &mut Vec<String>,
) {
    let Ok(files) = fs::read_dir(dir) else {
        return;
    };
    let mut wav_files: Vec<(String, PathBuf)> = files
        .flatten()
        .filter_map(|entry| {
            let ft = entry.file_type().ok()?;
            if !ft.is_file() {
                return None;
            }
            let path = entry.path();
            if path.extension().and_then(|e| e.to_str()) != Some("wav") {
                return None;
            }
            let stem = path.file_stem()?.to_string_lossy().into_owned();
            if !is_valid_id(&stem) {
                return None;
            }
            Some((stem, path))
        })
        .collect();
    wav_files.sort_by(|a, b| a.0.cmp(&b.0));

    for (loaded, (stem, path)) in wav_files.into_iter().enumerate() {
        if loaded >= MAX_MEOW_FILES_PER_PACK {
            warnings.push(format!(
                "skipped remaining WAVs in {}: limit of {MAX_MEOW_FILES_PER_PACK} reached",
                rel_label(root, dir)
            ));
            break;
        }
        if let Some(bytes) = read_bounded_bytes(root, &path, MAX_WAV_BYTES, warnings) {
            meow_map.insert(stem, bytes);
        }
    }
}

fn upsert_cat(cats: &mut Vec<Cat>, incoming: Cat) {
    if let Some(existing) = cats.iter_mut().find(|c| c.id == incoming.id) {
        *existing = incoming;
    } else {
        cats.push(incoming);
    }
}

fn upsert_item(items: &mut Vec<Item>, incoming: Item) {
    if let Some(existing) = items
        .iter_mut()
        .find(|i| i.slot == incoming.slot && i.id == incoming.id)
    {
        *existing = incoming;
    } else {
        items.push(incoming);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::domain::catalog::GearSlot;

    #[test]
    fn missing_dir_returns_empty_registry() {
        let dir = tempfile::tempdir().unwrap();
        let reg = ModRegistry::load_from_dir(&dir.path().join("does_not_exist"));
        assert!(reg.mods().is_empty());
        assert!(reg.cats().is_empty());
        assert!(reg.items().is_empty());
    }

    #[test]
    fn loads_mod_pack_cats_gear_art_and_meow() {
        let dir = tempfile::tempdir().unwrap();
        let pack = dir.path().join("alpha_pack");
        fs::create_dir_all(pack.join("hat")).unwrap();
        fs::create_dir_all(pack.join("meow")).unwrap();
        fs::write(
            pack.join("mod.json"),
            r#"{"name":"Alpha Pack","author":"Tester","version":"1.0"}"#,
        )
        .unwrap();
        fs::write(
            pack.join("cats.json"),
            r#"[{"id":"test_cat","name":"Testy","personality":"gentle","tagline":"Sweet","deskSkin":"pink","base":"bongo_classic"}]"#,
        )
        .unwrap();
        fs::write(
            pack.join("gear.json"),
            r#"[{"id":"test_hat","name":"Test Hat","slot":"hat","motion":"sway"}]"#,
        )
        .unwrap();
        fs::write(
            pack.join("hat/test_hat.svg"),
            r#"<svg xmlns="http://www.w3.org/2000/svg" width="222" height="124"><circle cx="100" cy="20" r="8" fill="pink"/></svg>"#,
        )
        .unwrap();
        fs::write(pack.join("meow/test_cat.wav"), b"RIFFtest").unwrap();

        let reg = ModRegistry::load_from_dir(dir.path());
        assert_eq!(reg.mods().len(), 1);
        assert_eq!(reg.mods()[0].name, "Alpha Pack");
        assert_eq!(reg.cats().len(), 1);
        assert_eq!(reg.cats()[0].id, "test_cat");
        assert_eq!(reg.cats()[0].base.as_deref(), Some("bongo_classic"));
        assert_eq!(reg.items().len(), 1);
        assert_eq!(reg.items()[0].slot, GearSlot::Hat);
        assert!(reg.art("hat/test_hat").is_some());
        assert_eq!(reg.meow("test_cat"), Some(b"RIFFtest".as_slice()));
        assert!(reg.warnings().is_empty());
    }

    #[test]
    fn rejects_invalid_ids_and_broken_json_without_panicking() {
        let dir = tempfile::tempdir().unwrap();
        let pack = dir.path().join("bad_pack");
        fs::create_dir_all(&pack).unwrap();
        fs::write(pack.join("mod.json"), b"{not valid json").unwrap();
        fs::write(
            pack.join("cats.json"),
            r#"[{"id":"../escape","name":"Bad","personality":"gentle","tagline":"No","deskSkin":"cream"}]"#,
        )
        .unwrap();
        fs::write(
            pack.join("gear.json"),
            r#"[{"id":"has space","name":"Bad","slot":"hat"}]"#,
        )
        .unwrap();

        let reg = ModRegistry::load_from_dir(dir.path());
        assert_eq!(reg.mods().len(), 1);
        assert!(reg.cats().is_empty());
        assert!(reg.items().is_empty());
        assert!(reg.warnings().len() >= 3);
    }

    #[test]
    fn later_pack_overrides_earlier_pack_art_and_metadata() {
        let dir = tempfile::tempdir().unwrap();
        for (pack_name, cat_name, svg) in [
            (
                "01_first",
                "First",
                r#"<svg xmlns="http://www.w3.org/2000/svg" width="10" height="10"><rect width="5" height="5" fill="red"/></svg>"#,
            ),
            (
                "02_second",
                "Second",
                r#"<svg xmlns="http://www.w3.org/2000/svg" width="10" height="10"><rect width="5" height="5" fill="blue"/></svg>"#,
            ),
        ] {
            let pack = dir.path().join(pack_name);
            fs::create_dir_all(pack.join("hat")).unwrap();
            fs::write(
                pack.join("cats.json"),
                format!(
                    r#"[{{"id":"shared_cat","name":"{cat_name}","personality":"gentle","tagline":"Hi","deskSkin":"cream"}}]"#
                ),
            )
            .unwrap();
            fs::write(pack.join("hat/shared_hat.svg"), svg).unwrap();
        }

        let reg = ModRegistry::load_from_dir(dir.path());
        assert_eq!(reg.cats().len(), 1);
        assert_eq!(reg.cats()[0].name, "Second");
        assert!(reg.art("hat/shared_hat").unwrap().1.contains("blue"));
    }

    #[test]
    fn skips_invalid_svg_and_reserved_cat_ids() {
        let dir = tempfile::tempdir().unwrap();
        let pack = dir.path().join("bad_art");
        fs::create_dir_all(pack.join("hat")).unwrap();
        fs::write(
            pack.join("cats.json"),
            r#"[{"id":"hat","name":"Reserved","personality":"gentle","tagline":"No","deskSkin":"cream"}]"#,
        )
        .unwrap();
        fs::write(pack.join("hat/broken.svg"), "<svg><not closed").unwrap();

        let reg = ModRegistry::load_from_dir(dir.path());
        assert!(reg.cats().is_empty());
        assert!(reg.art("hat/broken").is_none());
        assert_eq!(reg.warnings().len(), 2);
    }
}
