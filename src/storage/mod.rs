use std::collections::BTreeMap;
use std::fs::{self, File, TryLockError};
use std::io::{ErrorKind, Write};
use std::path::{Path, PathBuf};
use std::time::Duration;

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
            let backup = target.with_file_name(backup_name);
            // Without a backup the next save would destroy the only copy, so report it instead.
            match fs::rename(target, &backup).or_else(|_| fs::copy(target, &backup).map(|_| ())) {
                Ok(()) => LoadOutcome::CorruptRecovered,
                Err(e) => LoadOutcome::TransientIoError(e),
            }
        }
    }
}

/// Antivirus and backup tools can lock a file briefly, so retry before giving up.
fn read_json_or_default<T: DeserializeOwned>(
    target: &Path,
    default: impl FnOnce() -> T,
) -> std::io::Result<T> {
    let mut attempts = 0;
    loop {
        match read_json_classified(target) {
            LoadOutcome::Loaded(value) => return Ok(value),
            LoadOutcome::NotFound | LoadOutcome::CorruptRecovered => return Ok(default()),
            // Falling back to defaults here would overwrite real data on the next save.
            LoadOutcome::TransientIoError(err) if attempts >= 10 => return Err(err),
            LoadOutcome::TransientIoError(_) => {
                attempts += 1;
                std::thread::sleep(Duration::from_millis(100));
            }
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

    /// Claims this data directory for one running app. Keep the file alive while running.
    /// Returns `None` when another instance already owns it.
    pub fn lock_instance(&self) -> std::io::Result<Option<File>> {
        let file = File::create(self.base_dir.join("meodesk.lock"))?;
        match file.try_lock() {
            Ok(()) => Ok(Some(file)),
            Err(TryLockError::WouldBlock) => Ok(None),
            // Some network filesystems cannot lock; still let the app start there.
            Err(TryLockError::Error(_)) => Ok(Some(file)),
        }
    }

    /// Asks the running instance to show its cats, for a second launch while they are hidden.
    pub fn request_show(&self) -> std::io::Result<()> {
        File::create(self.base_dir.join("show.request")).map(|_| ())
    }

    pub fn take_show_request(&self) -> bool {
        fs::remove_file(self.base_dir.join("show.request")).is_ok()
    }

    pub fn load_positions(&self) -> std::io::Result<BTreeMap<String, (i32, i32)>> {
        read_json_or_default(&self.base_dir.join("positions.json"), BTreeMap::new)
    }

    pub fn save_positions(&self, positions: &BTreeMap<String, (i32, i32)>) -> std::io::Result<()> {
        write_json_atomic(&self.base_dir.join("positions.json"), positions)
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

    pub fn load_or_default_profile(&self) -> std::io::Result<ProfileState> {
        read_json_or_default(&self.profile_path(), ProfileState::default)
    }

    pub fn save_profile_atomic(&self, profile: &ProfileState) -> std::io::Result<()> {
        write_json_atomic(&self.profile_path(), profile)
    }

    pub fn load_or_default_today(&self, today_date: &str) -> std::io::Result<DailyStats> {
        let mut month: BTreeMap<String, DailyStats> =
            read_json_or_default(&self.monthly_stats_path(today_date), BTreeMap::new)?;
        Ok(month
            .remove(today_date)
            .unwrap_or_else(|| DailyStats::new(today_date)))
    }

    /// When the date changes, queues `today` for saving and returns the stats to continue with.
    /// The clock can move back to a day that already has data, so never assume an empty day.
    /// Returns `None` while the date is unchanged or its file cannot be read yet.
    pub fn change_day(
        &self,
        today: &DailyStats,
        date: &str,
        unsaved: &mut Vec<DailyStats>,
    ) -> Option<DailyStats> {
        if today.date == date {
            return None;
        }
        let next = if let Some(i) = unsaved.iter().position(|d| d.date == date) {
            unsaved.remove(i)
        } else {
            match read_json_classified::<BTreeMap<String, DailyStats>>(
                &self.monthly_stats_path(date),
            ) {
                LoadOutcome::Loaded(mut month) => month.remove(date),
                LoadOutcome::NotFound | LoadOutcome::CorruptRecovered => None,
                LoadOutcome::TransientIoError(_) => return None,
            }
            .unwrap_or_else(|| DailyStats::new(date))
        };
        unsaved.push(today.clone());
        Some(next)
    }

    /// Tries both files even if one fails, then reports the first error.
    pub fn save_all(&self, profile: &ProfileState, today: &DailyStats) -> std::io::Result<()> {
        let saved = self.save_profile_atomic(profile);
        saved.and(self.save_day_stats_atomic(today))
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

        let mut profile = store.load_or_default_profile().unwrap();
        assert_eq!(profile.level, 1);
        profile.level = 12;
        profile.current_xp = 450;
        store.save_profile_atomic(&profile).unwrap();
        assert_eq!(store.load_or_default_profile().unwrap().level, 12);

        let mut d1 = DailyStats::new("2026-12-27");
        d1.keys = 1420;
        store.save_day_stats_atomic(&d1).unwrap();

        let mut d2 = DailyStats::new("2026-12-28");
        d2.keys = 880;
        store.save_day_stats_atomic(&d2).unwrap();

        let mut d_jan = DailyStats::new("2027-01-01");
        d_jan.keys = 310;
        store.save_day_stats_atomic(&d_jan).unwrap();

        assert_eq!(store.load_or_default_today("2026-12-27").unwrap().keys, 1420);
        assert_eq!(store.load_or_default_today("2026-12-28").unwrap().keys, 880);
        assert_eq!(store.load_or_default_today("2027-01-01").unwrap().keys, 310);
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
        assert_eq!(store.load_or_default_profile().unwrap(), profile);
    }

    #[test]
    fn backs_up_corrupted_json_and_recovers_with_clean_defaults() {
        let tmp = tempfile::tempdir().unwrap();
        let store = AtomicJsonStore::new(tmp.path().to_path_buf()).unwrap();

        let profile_path = tmp.path().join("profile_v1.json");
        std::fs::write(&profile_path, b"{\"schemaVersion\": 1, ").unwrap();

        let recovered = store.load_or_default_profile().unwrap();
        assert_eq!(recovered.level, 1);
        assert_eq!(recovered.unlocked_memes, vec!["bongo_classic".to_string()]);
        assert!(tmp.path().join("profile_v1.json.corrupt.bak").exists());
    }

    #[test]
    fn unreadable_save_is_an_error_instead_of_defaults() {
        let tmp = tempfile::tempdir().unwrap();
        let store = AtomicJsonStore::new(tmp.path().to_path_buf()).unwrap();
        // A directory in place of the file fails to read without being missing or corrupt.
        std::fs::create_dir(tmp.path().join("profile_v1.json")).unwrap();
        std::fs::create_dir(tmp.path().join("stats_2026-12.json")).unwrap();
        assert!(store.load_or_default_profile().is_err());
        assert!(store.load_or_default_today("2026-12-29").is_err());
    }

    #[test]
    fn only_one_instance_owns_a_data_directory() {
        let tmp = tempfile::tempdir().unwrap();
        let store = AtomicJsonStore::new(tmp.path().to_path_buf()).unwrap();
        let first = store.lock_instance().unwrap();
        assert!(first.is_some());
        assert!(store.lock_instance().unwrap().is_none());
        drop(first);
        assert!(store.lock_instance().unwrap().is_some());
    }

    #[test]
    fn positions_round_trip_and_read_the_old_format() {
        let tmp = tempfile::tempdir().unwrap();
        let store = AtomicJsonStore::new(tmp.path().to_path_buf()).unwrap();
        assert!(store.load_positions().unwrap().is_empty());
        std::fs::write(tmp.path().join("positions.json"), br#"{"popcat":[-860,310]}"#).unwrap();
        let mut positions = store.load_positions().unwrap();
        assert_eq!(positions["popcat"], (-860, 310));
        positions.insert("catjam".into(), (2000, 5));
        store.save_positions(&positions).unwrap();
        assert_eq!(store.load_positions().unwrap(), positions);
        std::fs::remove_file(tmp.path().join("positions.json")).unwrap();
        std::fs::create_dir(tmp.path().join("positions.json")).unwrap();
        assert!(store.load_positions().is_err());
    }

    #[test]
    fn moving_the_clock_back_keeps_saved_stats() {
        let tmp = tempfile::tempdir().unwrap();
        let store = AtomicJsonStore::new(tmp.path().to_path_buf()).unwrap();
        let mut unsaved = Vec::new();
        let mut day = DailyStats::new("2026-12-28");
        day.keys = 5000;
        store.save_day_stats_atomic(&day).unwrap();
        let mut next = DailyStats::new("2026-12-29");
        next.keys = 7;
        assert!(store.change_day(&next, "2026-12-29", &mut unsaved).is_none());
        // Back to a saved day, then forward to one that is still only queued.
        let back = store.change_day(&next, "2026-12-28", &mut unsaved).unwrap();
        assert_eq!(back.keys, 5000);
        let again = store.change_day(&back, "2026-12-29", &mut unsaved).unwrap();
        assert_eq!(again.keys, 7);
        assert_eq!(unsaved, vec![day]);
    }

    #[test]
    fn a_failing_profile_does_not_block_daily_stats() {
        let tmp = tempfile::tempdir().unwrap();
        let store = AtomicJsonStore::new(tmp.path().to_path_buf()).unwrap();
        std::fs::create_dir(tmp.path().join("profile_v1.json")).unwrap();
        let mut day = DailyStats::new("2026-12-29");
        day.keys = 42;
        assert!(store.save_all(&ProfileState::default(), &day).is_err());
        assert_eq!(store.load_or_default_today("2026-12-29").unwrap().keys, 42);
    }

    #[test]
    fn corrupt_file_without_a_backup_is_an_error() {
        let tmp = tempfile::tempdir().unwrap();
        let store = AtomicJsonStore::new(tmp.path().to_path_buf()).unwrap();
        let profile = tmp.path().join("profile_v1.json");
        std::fs::write(&profile, b"{broken").unwrap();
        // A non-empty directory at the backup path makes both rename and copy fail.
        std::fs::create_dir_all(tmp.path().join("profile_v1.json.corrupt.bak/x")).unwrap();
        assert!(store.load_or_default_profile().is_err());
        assert_eq!(std::fs::read(&profile).unwrap(), b"{broken");
    }

    #[test]
    fn show_request_is_taken_once() {
        let tmp = tempfile::tempdir().unwrap();
        let store = AtomicJsonStore::new(tmp.path().to_path_buf()).unwrap();
        assert!(!store.take_show_request());
        store.request_show().unwrap();
        assert!(store.take_show_request());
        assert!(!store.take_show_request());
    }
}
