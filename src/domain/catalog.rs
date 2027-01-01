//! The cats, their gear and the desk themes. Their ids are stored in save files and name the
//! art folders, so never rename one.

use std::sync::{Arc, LazyLock, RwLock};

use serde::{Deserialize, Serialize};

pub const DEFAULT_CAT_ID: &str = "bongo_classic";
/// How many cats fit on the desk.
pub const MAX_CATS: usize = 4;

/// How a cat behaves. The timings are in `assets/personalities.json`.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Personality {
    #[default]
    Gentle,
    Goofy,
    Aloof,
    Curious,
    Playful,
    Lazy,
}

/// The one thing that a cat does in its own way.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum Quirk {
    /// Tilts to one side with a curious look.
    TiltHead,
    /// Sleeps with its tongue out, and wakes with a start.
    SleepBlep,
    /// Looks away while being petted, but its tail wags.
    PlayCool,
    /// Crouches and wiggles at the moving cursor, then hops up.
    Stalk,
    /// Pushes the mouse around when the user stops for a moment.
    PokeMouse,
    /// Nods off in the middle of typing.
    DozeOff,
    /// Lowers its ears and glows for a while after being petted.
    Melt,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum DeskTheme {
    #[default]
    Cream,
    Pink,
    Matcha,
    Dark,
}

impl DeskTheme {
    pub const ALL: [Self; 4] = [Self::Cream, Self::Pink, Self::Matcha, Self::Dark];

    /// The theme the user chose, or else the cat's own.
    pub fn for_cat(cat: &str, chosen: Option<Self>) -> Self {
        chosen
            .or_else(|| find_cat(cat).map(|c| c.desk_skin))
            .unwrap_or_default()
    }

    /// Its folder in `assets`.
    pub fn folder(self) -> &'static str {
        match self {
            Self::Cream => "desk",
            Self::Pink => "desk_pink",
            Self::Matcha => "desk_matcha",
            Self::Dark => "desk_dark",
        }
    }
}

/// A cat from `assets/cats.json` or a user mod.
#[derive(Clone, Debug, Deserialize)]
pub struct Cat {
    pub id: String,
    pub name: String,
    pub personality: Personality,
    pub quirk: Option<Quirk>,
    pub tagline: String,
    #[serde(rename = "deskSkin")]
    pub desk_skin: DeskTheme,
    /// Optional built-in (or other) cat id whose missing SVG layers and meow clip are inherited.
    #[serde(default)]
    pub base: Option<String>,
    /// Vertical offset (in art units) applied to hats on this cat.
    #[serde(default, rename = "hatOffsetY")]
    pub hat_offset_y: f32,
    /// Whether this cat blushes only when happy.
    #[serde(default, rename = "shyBlush")]
    pub shy_blush: bool,
    /// Whether this cat blushes more deeply when happy.
    #[serde(default, rename = "rosyBlush")]
    pub rosy_blush: bool,
}

fn built_in_cats() -> &'static [Cat] {
    static BUILT_IN: LazyLock<Vec<Cat>> = LazyLock::new(|| {
        serde_json::from_str(include_str!("../../assets/cats.json"))
            .expect("the embedded cat list is valid")
    });
    &BUILT_IN
}

fn built_in_items() -> &'static [Item] {
    static BUILT_IN: LazyLock<Vec<Item>> = LazyLock::new(|| {
        serde_json::from_str(include_str!("../../assets/gear.json"))
            .expect("the embedded gear list is valid")
    });
    &BUILT_IN
}

static CATS: LazyLock<RwLock<Arc<[Cat]>>> = LazyLock::new(|| {
    let merged = merge_cats(built_in_cats().to_vec(), crate::mods::registry().cats());
    RwLock::new(Arc::from(merged))
});

static ITEMS: LazyLock<RwLock<Arc<[Item]>>> = LazyLock::new(|| {
    let merged = merge_items(built_in_items().to_vec(), crate::mods::registry().items());
    RwLock::new(Arc::from(merged))
});

/// Rebuilds the active cat and gear catalogs from built-in assets plus the active mod registry.
pub fn reload() {
    let mods = crate::mods::registry();
    let next_cats: Arc<[Cat]> = Arc::from(merge_cats(built_in_cats().to_vec(), mods.cats()));
    let next_items: Arc<[Item]> = Arc::from(merge_items(built_in_items().to_vec(), mods.items()));
    let mut cats_guard = CATS
        .write()
        .unwrap_or_else(|poisoned| poisoned.into_inner());
    *cats_guard = next_cats;
    drop(cats_guard);
    let mut items_guard = ITEMS
        .write()
        .unwrap_or_else(|poisoned| poisoned.into_inner());
    *items_guard = next_items;
}

/// Every cat, with the default one first.
pub fn cats() -> Arc<[Cat]> {
    CATS.read()
        .map(|guard| Arc::clone(&guard))
        .unwrap_or_else(|poisoned| Arc::clone(&poisoned.into_inner()))
}

pub fn find_cat(id: &str) -> Option<Cat> {
    cats().iter().find(|cat| cat.id == id).cloned()
}

pub(crate) fn merge_cats(mut base: Vec<Cat>, extra: &[Cat]) -> Vec<Cat> {
    for cat in extra {
        if let Some(existing) = base.iter_mut().find(|c| c.id == cat.id) {
            *existing = cat.clone();
        } else {
            base.push(cat.clone());
        }
    }
    base
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum GearSlot {
    Hat,
    Glasses,
    Collar,
    Prop,
}

impl GearSlot {
    pub const ALL: [Self; 4] = [Self::Hat, Self::Glasses, Self::Collar, Self::Prop];

    /// Its folder in `assets`.
    pub fn folder(self) -> &'static str {
        match self {
            Self::Hat => "hat",
            Self::Glasses => "glasses",
            Self::Collar => "collar",
            Self::Prop => "prop",
        }
    }
}

/// How a hat moves with the cat's mood.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum HatMotion {
    #[default]
    Still,
    Bounce,
    Droop,
    Sway,
}

/// A piece of gear from `assets/gear.json`.
#[derive(Clone, Debug, Deserialize)]
pub struct Item {
    pub id: String,
    pub name: String,
    pub slot: GearSlot,
    #[serde(default)]
    pub motion: HatMotion,
}

pub fn items() -> Arc<[Item]> {
    ITEMS
        .read()
        .map(|guard| Arc::clone(&guard))
        .unwrap_or_else(|poisoned| Arc::clone(&poisoned.into_inner()))
}

pub(crate) fn merge_items(mut base: Vec<Item>, extra: &[Item]) -> Vec<Item> {
    for item in extra {
        if let Some(existing) = base
            .iter_mut()
            .find(|i| i.slot == item.slot && i.id == item.id)
        {
            *existing = item.clone();
        } else {
            base.push(item.clone());
        }
    }
    base
}

pub fn items_for(slot: GearSlot) -> Vec<Item> {
    items()
        .iter()
        .filter(|item| item.slot == slot)
        .cloned()
        .collect()
}

pub fn hat_motion(hat: Option<&str>) -> HatMotion {
    items()
        .iter()
        .find(|item| item.slot == GearSlot::Hat && Some(item.id.as_str()) == hat)
        .map_or_else(HatMotion::default, |item| item.motion)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::HashSet;

    #[test]
    fn ids_are_unique_and_the_default_cat_is_first() {
        let all_cats = cats();
        let ids: HashSet<_> = all_cats.iter().map(|cat| &cat.id).collect();
        assert_eq!(ids.len(), all_cats.len());
        assert_eq!(all_cats[0].id, DEFAULT_CAT_ID);
        for slot in GearSlot::ALL {
            let slot_items = items_for(slot);
            let ids: HashSet<_> = slot_items.iter().map(|item| &item.id).collect();
            assert_eq!(ids.len(), slot_items.len(), "{slot:?}");
        }
    }

    #[test]
    fn a_chosen_theme_replaces_the_one_of_the_cat() {
        let own = find_cat("siamese").unwrap().desk_skin;
        assert_eq!(own, DeskTheme::Matcha);
        assert_eq!(DeskTheme::for_cat("siamese", None), own);
        let chosen = Some(DeskTheme::Pink);
        assert_eq!(DeskTheme::for_cat("siamese", chosen), DeskTheme::Pink);
    }
}
