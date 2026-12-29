//! The cats, their gear and the desk themes. Their ids are stored in save files and name the
//! art folders, so never rename one.

use std::sync::LazyLock;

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

/// A cat from `assets/cats.json`.
#[derive(Clone, Debug, Deserialize)]
pub struct Cat {
    pub id: String,
    pub name: String,
    pub personality: Personality,
    pub quirk: Option<Quirk>,
    pub tagline: String,
    #[serde(rename = "deskSkin")]
    pub desk_skin: DeskTheme,
}

/// Every cat, with the default one first.
pub fn cats() -> &'static [Cat] {
    static CATS: LazyLock<Vec<Cat>> = LazyLock::new(|| {
        serde_json::from_str(include_str!("../../assets/cats.json"))
            .expect("the embedded cat list is valid")
    });
    &CATS
}

pub fn find_cat(id: &str) -> Option<&'static Cat> {
    cats().iter().find(|cat| cat.id == id)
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

pub fn items() -> &'static [Item] {
    static ITEMS: LazyLock<Vec<Item>> = LazyLock::new(|| {
        serde_json::from_str(include_str!("../../assets/gear.json"))
            .expect("the embedded gear list is valid")
    });
    &ITEMS
}

pub fn items_for(slot: GearSlot) -> impl Iterator<Item = &'static Item> {
    items().iter().filter(move |item| item.slot == slot)
}

pub fn hat_motion(hat: Option<&str>) -> HatMotion {
    items_for(GearSlot::Hat)
        .find(|item| Some(item.id.as_str()) == hat)
        .map_or_else(HatMotion::default, |item| item.motion)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::HashSet;

    #[test]
    fn ids_are_unique_and_the_default_cat_is_first() {
        let ids: HashSet<_> = cats().iter().map(|cat| &cat.id).collect();
        assert_eq!(ids.len(), cats().len());
        assert_eq!(cats()[0].id, DEFAULT_CAT_ID);
        for slot in GearSlot::ALL {
            let ids: HashSet<_> = items_for(slot).map(|item| &item.id).collect();
            assert_eq!(ids.len(), items_for(slot).count(), "{slot:?}");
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
