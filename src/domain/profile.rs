//! Repairs saves from older versions, and those that name something this version does not have.

use super::{
    catalog::{cats, find_cat, DEFAULT_CAT_ID, MAX_CATS},
    types::{EquipMode, ProfileState},
};

/// Makes sure that a profile can be used: one to `MAX_CATS` known cats are on the desk, and
/// every cat has its own progress. Does nothing to a profile that is already fine.
pub(super) fn normalize(profile: &mut ProfileState) {
    let settings = &mut profile.settings;
    let active = &mut settings.active_cats;
    active.retain(|id| find_cat(id).is_some());
    active.truncate(MAX_CATS);
    if active.is_empty() {
        // Before there could be more than one cat, the choice was stored here.
        let pinned = match &profile.equip_mode {
            EquipMode::Pinned(id) => find_cat(id),
            EquipMode::SmartAutoMorph => None,
        };
        active.push(pinned.map_or_else(|| DEFAULT_CAT_ID.to_string(), |cat| cat.id));
    }
    let lead = active[0].clone();
    settings.scale = settings.scale.clamp(1., 1.5);

    // One outfit used to be shared, and it belongs to the first cat.
    let old_outfit = std::mem::take(&mut settings.old_outfit);
    settings
        .cat_outfits
        .entry(lead.clone())
        .or_insert(old_outfit);

    let all_cats = cats();
    for cat in all_cats.iter() {
        let progress = profile.cat_progress.entry(cat.id.clone()).or_default();
        progress.update_level();
    }
    // The first version had one level for all cats.
    if profile.schema_version < 2 {
        let progress = profile.cat_progress.entry(lead.clone()).or_default();
        if *progress == Default::default() {
            progress.total_xp = profile.total_lifetime_xp;
            progress.update_level();
        }
        profile.schema_version = 2;
    }

    // Version 0.2 still reads these two.
    profile.unlocked_memes = all_cats.iter().map(|cat| cat.id.clone()).collect();
    profile.equip_mode = EquipMode::Pinned(lead);
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::domain::types::CatOutfit;

    #[test]
    fn unknown_cats_are_dropped_and_one_always_stays() {
        let mut profile = ProfileState::default();
        profile.settings.active_cats = vec!["ghost".into(), "popcat".into()];
        normalize(&mut profile);
        assert_eq!(profile.settings.active_cats, ["popcat"]);
        assert_eq!(profile.equip_mode, EquipMode::Pinned("popcat".into()));

        profile.settings.active_cats.clear();
        profile.equip_mode = EquipMode::Pinned("ghost".into());
        normalize(&mut profile);
        assert_eq!(profile.settings.active_cats, [DEFAULT_CAT_ID]);
    }

    #[test]
    fn the_level_of_a_version_1_save_goes_to_its_cat() {
        let mut profile = ProfileState {
            schema_version: 1,
            level: 5,
            current_xp: 320,
            total_lifetime_xp: 13_000,
            equip_mode: EquipMode::Pinned("popcat".into()),
            ..Default::default()
        };
        normalize(&mut profile);
        assert_eq!(profile.settings.active_cats, ["popcat"]);
        assert_eq!(profile.cat_progress["popcat"].level, 5);
        assert_eq!(profile.cat_progress["popcat"].total_xp, 13_000);
        assert_eq!(profile.cat_progress[DEFAULT_CAT_ID].level, 1);
        let once = profile.clone();
        normalize(&mut profile);
        assert_eq!(profile, once);
    }

    #[test]
    fn an_old_shared_outfit_goes_to_the_first_cat_only_once() {
        let old_outfit = CatOutfit {
            hat: Some("sprout".into()),
            ..Default::default()
        };
        let mut profile = ProfileState::default();
        profile.settings.old_outfit = old_outfit.clone();
        normalize(&mut profile);
        assert_eq!(profile.settings.outfit(DEFAULT_CAT_ID), old_outfit);

        let bare = CatOutfit::default();
        let outfits = &mut profile.settings.cat_outfits;
        outfits.insert(DEFAULT_CAT_ID.into(), bare.clone());
        profile.settings.old_outfit = old_outfit;
        normalize(&mut profile);
        assert_eq!(profile.settings.outfit(DEFAULT_CAT_ID), bare);
    }
}
