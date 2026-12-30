//! The place behind each cat on the Stats card.

/// The scene of a cat, or of all cats together. A cat without its own gets that one too.
pub fn scene(cat: Option<&str>) -> &'static str {
    match cat {
        Some("bongo_classic") => include_str!("../../assets/scene/bongo_classic.svg"),
        Some("popcat") => include_str!("../../assets/scene/popcat.svg"),
        Some("smudge_table") => include_str!("../../assets/scene/smudge_table.svg"),
        Some("catjam") => include_str!("../../assets/scene/catjam.svg"),
        Some("polite_ollie") => include_str!("../../assets/scene/polite_ollie.svg"),
        Some("loaf_bread") => include_str!("../../assets/scene/loaf_bread.svg"),
        Some("scottish_fold") => include_str!("../../assets/scene/scottish_fold.svg"),
        Some("siamese") => include_str!("../../assets/scene/siamese.svg"),
        Some("tuxedo") => include_str!("../../assets/scene/tuxedo.svg"),
        _ => include_str!("../../assets/scene/all.svg"),
    }
}
