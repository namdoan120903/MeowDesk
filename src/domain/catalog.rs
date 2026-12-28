use serde::Deserialize;

// Core curated cat catalog shared with the frontend.
// Legacy save IDs are preserved for the core roster so existing profiles stay compatible.
#[derive(Clone, Debug, Deserialize)]
pub struct Cat {
    pub id: String,
    pub name: String,
    #[serde(default = "default_personality")]
    pub personality: String,
    #[serde(default)]
    pub tagline: String,
    #[serde(rename = "deskSkin", default)]
    pub desk_skin: Option<String>,
}

fn default_personality() -> String {
    "gentle".to_string()
}

pub const DEFAULT_CAT_ID: &str = "bongo_classic";

pub fn cats() -> Vec<Cat> {
    serde_json::from_str(include_str!("../../assets/cats.json")).expect("invalid cat catalog")
}

pub fn desk_folder(cat_id: &str, pref: Option<&str>) -> &'static str {
    let resolved = match pref {
        Some("cream" | "pink" | "matcha" | "dark") => pref,
        _ => None,
    };
    let skin = resolved.map(str::to_string).or_else(|| {
        cats()
            .into_iter()
            .find(|c| c.id == cat_id)
            .and_then(|c| c.desk_skin)
    });
    match skin.as_deref() {
        Some("pink") => "desk_pink",
        Some("matcha") => "desk_matcha",
        Some("dark") => "desk_dark",
        _ => "desk",
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::HashSet;

    #[test]
    fn curated_catalog_has_unique_ids_and_default_first() {
        let all = cats();
        assert!(!all.is_empty());
        assert_eq!(
            all.iter().map(|c| &c.id).collect::<HashSet<_>>().len(),
            all.len()
        );
        assert_eq!(all[0].id, DEFAULT_CAT_ID);
    }
}
