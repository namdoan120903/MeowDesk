//! End-to-end tests for loading and rendering user mods (specifically `examples/mods/sakura_pack`).

use std::path::Path;

use meodesk::{
    art::{Painter, Pose},
    domain::{
        catalog::{cats, find_cat, items_for, DeskTheme, GearSlot, HatMotion, Personality, Quirk},
        engine::CompanionEngine,
        types::{CatOutfit, DailyStats, ProfileState},
    },
    mods,
    ui::UiPanel,
};

fn init_example_mods() {
    let dir = Path::new(env!("CARGO_MANIFEST_DIR")).join("examples/mods");
    mods::init_from(&dir);
}

#[test]
fn sakura_example_mod_loads_into_catalog_and_renders() {
    init_example_mods();

    let reg = mods::registry();
    assert!(
        reg.warnings().is_empty(),
        "unexpected mod warnings: {:?}",
        reg.warnings()
    );
    assert_eq!(reg.mods().len(), 1);
    assert_eq!(reg.mods()[0].name, "Sakura Pack");

    // Catalog includes the custom cat with its metadata and base inheritance.
    let sakura = find_cat("sakura_mochi").expect("sakura_mochi should be in catalog");
    assert_eq!(sakura.name, "Sakura");
    assert_eq!(sakura.personality, Personality::Gentle);
    assert_eq!(sakura.quirk, Some(Quirk::TiltHead));
    assert_eq!(sakura.desk_skin, DeskTheme::Pink);
    assert_eq!(sakura.base.as_deref(), Some("bongo_classic"));
    assert!(sakura.rosy_blush);
    assert!(cats().len() >= 10);

    // Catalog includes the custom hat and desk prop.
    let hat = items_for(GearSlot::Hat)
        .into_iter()
        .find(|item| item.id == "sakura_blossom")
        .expect("sakura_blossom hat should be in catalog");
    assert_eq!(hat.motion, HatMotion::Sway);

    let prop = items_for(GearSlot::Prop)
        .into_iter()
        .find(|item| item.id == "dango")
        .expect("dango prop should be in catalog");
    assert_eq!(prop.name, "Dango");

    // Meow playback works directly from the library crate and inherits from base cat.
    let meow = meodesk::sfx::render_meow_samples("sakura_mochi", 0.4, 1.0)
        .expect("sakura_mochi should inherit meow from bongo_classic");
    assert!(!meow.is_empty());

    // Render Sakura wearing its custom hat and prop, and verify it draws visibly and differs
    // from Mochi (proving custom SVG layers and gear rendered).
    let custom_outfit = CatOutfit {
        hat: Some("sakura_blossom".into()),
        prop: Some("dango".into()),
        ..Default::default()
    };
    let mut sakura_painter = Painter::new(222, 124);
    sakura_painter.draw("sakura_mochi", &custom_outfit, Pose::default(), None);
    let visible_pixels = sakura_painter
        .pixels
        .pixels()
        .iter()
        .filter(|p| p.alpha() > 0)
        .count();
    assert!(
        visible_pixels > 5000,
        "sakura_mochi rendered too few pixels: {visible_pixels}"
    );

    let mut mochi_painter = Painter::new(222, 124);
    mochi_painter.draw(
        "bongo_classic",
        &CatOutfit::default(),
        Pose::default(),
        Some(DeskTheme::Pink),
    );
    let diff = sakura_painter
        .pixels
        .data()
        .iter()
        .zip(mochi_painter.pixels.data())
        .filter(|(a, b)| a != b)
        .count();
    assert!(
        diff > 1000,
        "sakura_mochi with custom gear should visibly differ from bongo_classic"
    );

    // Also render the UI panel with Sakura active to ensure UI handles custom cats cleanly.
    let mut profile = ProfileState::default();
    profile.settings.active_cats = vec!["sakura_mochi".into()];
    profile
        .settings
        .cat_outfits
        .insert("sakura_mochi".into(), custom_outfit);
    let engine = CompanionEngine::new(profile, DailyStats::new("2027-01-01"));

    let mut panel = UiPanel::new(1.);
    panel.render(&engine.snapshot());
    assert!(panel.pixels().pixels().iter().any(|p| p.alpha() > 0));

    // Hot-reload: clearing mods removes Sakura from catalog and invalidates Painter cache.
    let before_gen = mods::generation();
    mods::clear();
    assert!(mods::generation() > before_gen);
    assert!(find_cat("sakura_mochi").is_none());

    // Re-loading restores Sakura immediately.
    init_example_mods();
    assert!(find_cat("sakura_mochi").is_some());
}
