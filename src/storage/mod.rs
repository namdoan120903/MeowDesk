use std::collections::BTreeMap;
use std::fs::{self, File};
use std::io::{ErrorKind, Write};
use std::path::{Path, PathBuf};

use serde::de::DeserializeOwned;
use serde::Serialize;

use crate::domain::types::{DailyStats, ProfileState};

const PROFILE_FILENAME: &str = "profile_v1.json";

#[derive(Clone, Debug)]
pub struct AtomicJsonStore {
    base_dir: PathBuf,
}

fn month_key_for_date(date: &str) -> &str {
    if date.len() >= 7 {
        &date[..7]
    } else {
        "unknown"
    }
}

fn write_json_atomic<T: Serialize>(target: &Path, value: &T) -> std::io::Result<()> {
    let bytes = serde_json::to_vec_pretty(value)
        .map_err(|e| std::io::Error::new(ErrorKind::InvalidData, e))?;
    let tmp_path = target.with_extension("json.tmp");
    {
        let mut f = File::create(&tmp_path)?;
        f.write_all(&bytes)?;
        f.sync_all()?;
    }
    fs::rename(&tmp_path, target)?;
    Ok(())
}

enum LoadOutcome<T> {
    Loaded(T),
    NotFound,
    CorruptRecovered,
    TransientIoError(std::io::Error),
}

fn read_json_classified<T: DeserializeOwned>(target: &Path) -> LoadOutcome<T> {
    let raw = match fs::read(target) {
        Ok(bytes) => bytes,
        Err(e) if e.kind() == ErrorKind::NotFound => return LoadOutcome::NotFound,
        Err(e) => return LoadOutcome::TransientIoError(e),
    };
    match serde_json::from_slice::<T>(&raw) {
        Ok(parsed) => LoadOutcome::Loaded(parsed),
        Err(_) => {
            let backup_name = format!(
                "{}.corrupt.bak",
                target
                    .file_name()
                    .and_then(|n| n.to_str())
                    .unwrap_or("data.json")
            );
            let _ = fs::rename(target, target.with_file_name(backup_name));
            LoadOutcome::CorruptRecovered
        }
    }
}

impl AtomicJsonStore {
    pub fn new(base_dir: PathBuf) -> std::io::Result<Self> {
        fs::create_dir_all(&base_dir)?;
        Ok(Self { base_dir })
    }

    pub fn base_dir(&self) -> &Path {
        &self.base_dir
    }

    fn profile_path(&self) -> PathBuf {
        self.base_dir.join(PROFILE_FILENAME)
    }

    fn monthly_stats_path(&self, date: &str) -> PathBuf {
        let month = month_key_for_date(date);
        self.base_dir.join(format!("stats_{month}.json"))
    }

    pub fn cat_position(&self) -> Option<(i32, i32)> {
        match read_json_classified(&self.base_dir.join("cat_position.json")) {
            LoadOutcome::Loaded(pos) => Some(pos),
            _ => None,
        }
    }

    pub fn save_cat_position(&self, pos: (i32, i32)) -> std::io::Result<()> {
        write_json_atomic(&self.base_dir.join("cat_position.json"), &pos)
    }

    pub fn load_or_default_profile(&self) -> ProfileState {
        match read_json_classified::<ProfileState>(&self.profile_path()) {
            LoadOutcome::Loaded(p) => p,
            _ => ProfileState::default(),
        }
    }

    pub fn save_profile_atomic(&self, profile: &ProfileState) -> std::io::Result<()> {
        write_json_atomic(&self.profile_path(), profile)
    }

    pub fn load_or_default_today(&self, today_date: &str) -> DailyStats {
        let path = self.monthly_stats_path(today_date);
        match read_json_classified::<BTreeMap<String, DailyStats>>(&path) {
            LoadOutcome::Loaded(map) => map
                .get(today_date)
                .cloned()
                .unwrap_or_else(|| DailyStats::new(today_date)),
            _ => DailyStats::new(today_date),
        }
    }

    pub fn save_day_stats_atomic(&self, day: &DailyStats) -> std::io::Result<()> {
        let path = self.monthly_stats_path(&day.date);
        let mut map: BTreeMap<String, DailyStats> = match read_json_classified(&path) {
            LoadOutcome::Loaded(existing) => existing,
            LoadOutcome::NotFound | LoadOutcome::CorruptRecovered => BTreeMap::new(),
            // Never overwrite prior days in the month if AV/OS temporarily locked the file!
            LoadOutcome::TransientIoError(err) => return Err(err),
        };
        map.insert(day.date.clone(), day.clone());
        write_json_atomic(&path, &map)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn round_trips_profile_and_monthly_partitioned_daily_stats() {
        let tmp = tempfile::tempdir().unwrap();
        let store = AtomicJsonStore::new(tmp.path().to_path_buf()).unwrap();

        let mut profile = store.load_or_default_profile();
        assert_eq!(profile.level, 1);
        profile.level = 12;
        profile.current_xp = 450;
        store.save_profile_atomic(&profile).unwrap();
        assert_eq!(store.load_or_default_profile().level, 12);

        let mut d1 = DailyStats::new("2026-12-27");
        d1.keys = 1420;
        store.save_day_stats_atomic(&d1).unwrap();

        let mut d2 = DailyStats::new("2026-12-28");
        d2.keys = 880;
        store.save_day_stats_atomic(&d2).unwrap();

        let mut d_jan = DailyStats::new("2027-01-01");
        d_jan.keys = 310;
        store.save_day_stats_atomic(&d_jan).unwrap();

        assert_eq!(store.load_or_default_today("2026-12-27").keys, 1420);
        assert_eq!(store.load_or_default_today("2026-12-28").keys, 880);
        assert_eq!(store.load_or_default_today("2027-01-01").keys, 310);
    }

    #[test]
    fn restores_position_and_hat_and_accepts_old_saves() {
        let tmp = tempfile::tempdir().unwrap();
        let store = AtomicJsonStore::new(tmp.path().to_path_buf()).unwrap();
        let mut old = serde_json::to_value(ProfileState::default()).unwrap();
        old["settings"].as_object_mut().unwrap().remove("hat");
        old["settings"]
            .as_object_mut()
            .unwrap()
            .remove("followCursor");
        old["level"] = 8.into();
        let mut profile: ProfileState = serde_json::from_value(old).unwrap();
        assert_eq!(profile.settings.hat, None);
        assert!(profile.settings.follow_cursor);
        profile.settings.follow_cursor = false;
        profile.settings.hat = Some("frog".into());
        store.save_profile_atomic(&profile).unwrap();
        store.save_cat_position((-860, 310)).unwrap();
        assert_eq!(store.cat_position(), Some((-860, 310)));
        assert_eq!(store.load_or_default_profile(), profile);
    }

    #[test]
    fn backs_up_corrupted_json_and_recovers_with_clean_defaults() {
        let tmp = tempfile::tempdir().unwrap();
        let store = AtomicJsonStore::new(tmp.path().to_path_buf()).unwrap();

        let profile_path = tmp.path().join("profile_v1.json");
        std::fs::write(&profile_path, b"{\"schemaVersion\": 1, ").unwrap();

        let recovered = store.load_or_default_profile();
        assert_eq!(recovered.level, 1);
        assert_eq!(recovered.unlocked_memes, vec!["bongo_classic".to_string()]);
        assert!(tmp.path().join("profile_v1.json.corrupt.bak").exists());
    }
}
