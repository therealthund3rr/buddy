// Persistent settings: a small JSON file in the app-data folder.
// Later tasks add fields; `#[serde(default)]` keeps old files loadable when that happens.

use crate::camera::metrics::PostureBaseline;
use crate::camera::state::Mode as CameraMode;
use crate::rules::engine::IntervalOverrides;
use serde::{Deserialize, Serialize};
use std::path::{Path, PathBuf};
use std::sync::Mutex;

/// Top-left corner of the window, in physical pixels.
// `derive` asks the compiler to generate trait implementations for us:
// Debug (printing), Clone/Copy (duplicating), PartialEq (==), and serde's Serialize/Deserialize (JSON).
pub mod panel;

#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct WindowPosition {
    pub x: i32,
    pub y: i32,
}

/// The mascot's body inside the window, as the page reports it: CSS (logical) pixels, relative to
/// the window's top-left corner. Saved with the window position so the next start can check the
/// body, not the window, against the screens.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct BodyRect {
    pub x: f64,
    pub y: f64,
    pub width: f64,
    pub height: f64,
}

// `#[serde(default)]` on the struct: any field missing from the JSON takes its value from
// `Default`. Unknown fields are ignored by serde unless told otherwise.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Settings {
    /// `None` until the user has dragged the mascot once.
    pub window_position: Option<WindowPosition>,
    /// The mascot's body when `window_position` was saved; `None` in files from before (they use the centre rule).
    pub window_body: Option<BodyRect>,
    pub paused: bool,
    /// Name fragments of call apps; a foreground process containing one counts as "in a call".
    pub call_apps: Vec<String>,
    /// Daily water goal in ml; `None` uses the guidelines default (set in the settings panel).
    pub daily_water_goal_ml: Option<u32>,
    /// Size of one glass in ml; `None` uses the guidelines default.
    pub glass_ml: Option<u32>,
    /// Strict mode: a stretch break covers every monitor with an overlay (always with an emergency
    /// exit). Off by default; toggled in the settings panel.
    pub strict_mode: bool,
    /// How the camera is used. `Off` (the default) means never; set in the settings panel.
    pub camera_mode: CameraMode,
    /// The user's explicit consent to use the camera. Without it no code path starts the camera.
    pub camera_consent: bool,
    /// The personal reference from the calibration: three numbers, never an image. `None` until calibrated.
    pub posture_baseline: Option<PostureBaseline>,
    /// The camera mode suggested by the last speed test (done with the calibration); `None` until one succeeded.
    pub camera_suggestion: Option<CameraMode>,
    /// Reminder intervals the user chose, in minutes; `None` keeps the guidelines default. The panel
    /// refuses values outside the ranges of `guidelines.toml`, and the engine clamps them again.
    pub eyes_interval_minutes: Option<u32>,
    pub hydration_interval_minutes: Option<u32>,
    pub movement_interval_minutes: Option<u32>,
    /// The first-run guide was finished or skipped; it is never shown again after that.
    pub onboarding_done: bool,
}

// Written by hand (not derived) because `call_apps` needs a non-empty default.
impl Default for Settings {
    fn default() -> Settings {
        Settings {
            window_position: None,
            window_body: None,
            paused: false,
            call_apps: ["zoom", "teams", "webex", "meet"].map(String::from).to_vec(),
            daily_water_goal_ml: None,
            glass_ml: None,
            strict_mode: false,
            camera_mode: CameraMode::Off,
            camera_consent: false,
            posture_baseline: None,
            camera_suggestion: None,
            eyes_interval_minutes: None,
            hydration_interval_minutes: None,
            movement_interval_minutes: None,
            onboarding_done: false,
        }
    }
}

impl Settings {
    /// The chosen intervals in the form the rules engine takes.
    pub fn interval_overrides(&self) -> IntervalOverrides {
        IntervalOverrides { eyes_minutes: self.eyes_interval_minutes, hydration_minutes: self.hydration_interval_minutes, movement_minutes: self.movement_interval_minutes }
    }

    /// Reads `path` and says what happened. Only a file that is really not there is `Missing`;
    /// a file that cannot be parsed is renamed to `*.corrupt` (so nothing is lost) and reported
    /// as `Corrupt`; any other read error (locked, no permission, a folder in the way) is `Unreadable`.
    // `&Path` borrows the path: we only read it, so the caller keeps ownership.
    pub fn read(path: &Path) -> Loaded {
        // Raw bytes, so a file with broken UTF-8 counts as corrupt, not as unreadable.
        let bytes = match std::fs::read(path) {
            Ok(bytes) => bytes,
            // `ErrorKind` is the kind of failure; `NotFound` is the only one that means "no file yet".
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Loaded::Missing,
            Err(_) => return Loaded::Unreadable,
        };
        match serde_json::from_slice(&bytes) {
            Ok(settings) => Loaded::Read(settings),
            Err(_) => {
                let _ = std::fs::rename(path, path.with_extension("json.corrupt"));
                Loaded::Corrupt
            }
        }
    }

    /// Settings from `path`, or defaults when there is nothing usable. Never fails.
    /// (`SettingsStore` uses `read` instead, because it must know *why* it got defaults,
    /// so only the tests call this one: `cfg(test)` keeps it out of the real build.)
    #[cfg(test)]
    pub fn load(path: &Path) -> Settings {
        // `match` must cover every variant of the enum; `_` stands for all the others.
        match Settings::read(path) {
            Loaded::Read(settings) => settings,
            _ => Settings::default(),
        }
    }

    /// Writes atomically: temp file first, then rename over the real file, so a crash
    /// mid-write can never leave a half-written settings file.
    pub fn save(&self, path: &Path) -> std::io::Result<()> {
        if let Some(dir) = path.parent() {
            std::fs::create_dir_all(dir)?;
        }
        let tmp = path.with_extension("json.tmp");
        let json = serde_json::to_string_pretty(self)?;
        std::fs::write(&tmp, json)?;
        std::fs::rename(&tmp, path)
    }
}

/// What reading the settings file gave. The difference matters: only `Missing` and `Corrupt`
/// mean there is nothing worth keeping; `Unreadable` means the file may be fine and must not be replaced.
// An enum is a value that is exactly one of several variants; `Read` carries data along with it.
#[derive(Debug)]
pub enum Loaded {
    Read(Settings),
    Missing,
    Corrupt,
    Unreadable,
}

/// How many times `open` tries a file it cannot read, and the pause between tries (a virus
/// scanner or a sync tool may hold the file for a moment). Technical values, not health values.
const READ_ATTEMPTS: u32 = 3;
const READ_RETRY_MS: u64 = 100;

/// Settings shared across threads (tray callbacks, commands) plus the file they live in.
pub struct SettingsStore {
    path: PathBuf,
    // `Mutex` lets only one thread touch the value at a time; `lock()` waits for its turn.
    current: Mutex<Settings>,
    // True when the file existed but could not be read at start-up: `current` is then only
    // defaults, and the file must be read again (never overwritten blindly) before the first save.
    file_unread: Mutex<bool>,
}

impl SettingsStore {
    pub fn open(path: PathBuf) -> SettingsStore {
        let mut loaded = Settings::read(&path);
        for _ in 1..READ_ATTEMPTS {
            if !matches!(loaded, Loaded::Unreadable) {
                break;
            }
            std::thread::sleep(std::time::Duration::from_millis(READ_RETRY_MS));
            loaded = Settings::read(&path);
        }
        let file_unread = matches!(loaded, Loaded::Unreadable);
        let settings = match loaded {
            Loaded::Read(settings) => settings,
            Loaded::Missing | Loaded::Corrupt | Loaded::Unreadable => Settings::default(),
        };
        SettingsStore { path, current: Mutex::new(settings), file_unread: Mutex::new(file_unread) }
    }

    pub fn get(&self) -> Settings {
        self.current.lock().expect("settings lock poisoned").clone()
    }

    /// Applies `change` to the settings and saves them. Returns the updated settings.
    /// The change is made on a copy and committed only if saving succeeds, so memory never
    /// disagrees with the file. If the file could not be read at start-up it is read again first:
    /// when it is still unreadable this fails and writes nothing, so the real file is never lost.
    // `impl FnOnce(&mut Settings)`: accepts any closure that gets a mutable borrow of the
    // settings and runs once, so callers write `store.update(|s| s.paused = true)`.
    pub fn update(&self, change: impl FnOnce(&mut Settings)) -> std::io::Result<Settings> {
        let mut guard = self.current.lock().expect("settings lock poisoned");
        let mut file_unread = self.file_unread.lock().expect("settings lock poisoned");
        let mut next = guard.clone();
        if *file_unread {
            match Settings::read(&self.path) {
                // The file is readable now: the change goes on top of what it really contains.
                Loaded::Read(from_file) => next = from_file,
                // Nothing worth keeping on disk: the in-memory settings are the right base.
                Loaded::Missing | Loaded::Corrupt => {}
                Loaded::Unreadable => {
                    return Err(std::io::Error::other("il file delle impostazioni non si riesce a leggere: non lo sovrascrivo"));
                }
            }
        }
        change(&mut next);
        next.save(&self.path)?;
        *guard = next.clone();
        *file_unread = false;
        Ok(next)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    // A fresh empty folder per test, removed when the guard goes out of scope.
    struct TempDir(PathBuf);
    impl TempDir {
        fn new(name: &str) -> TempDir {
            let dir = std::env::temp_dir().join(format!("buddy-test-{name}-{}", std::process::id()));
            let _ = std::fs::remove_dir_all(&dir);
            std::fs::create_dir_all(&dir).unwrap();
            TempDir(dir)
        }
    }
    impl Drop for TempDir {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.0);
        }
    }

    #[test]
    fn the_posture_baseline_is_numbers_only_and_survives_a_save_and_load() {
        let dir = TempDir::new("baseline");
        let path = dir.0.join("settings.json");
        assert_eq!(Settings::default().posture_baseline, None);
        let baseline = PostureBaseline { eye_distance: Some(0.1), shoulder_width: 0.4, neck_ratio: 0.5, head_width: Some(0.2) };
        let settings = Settings { posture_baseline: Some(baseline), ..Settings::default() };
        settings.save(&path).unwrap();
        assert_eq!(Settings::load(&path).posture_baseline, Some(baseline));
        // Four numbers and nothing else is written for it.
        let json: serde_json::Value = serde_json::from_str(&std::fs::read_to_string(&path).unwrap()).unwrap();
        let written = json["posture_baseline"].as_object().unwrap();
        assert_eq!(written.len(), 4);
        assert!(written.values().all(|v| v.is_f64()));
    }

    #[test]
    fn water_settings_default_to_none_and_an_old_file_without_them_still_loads() {
        let dir = TempDir::new("water");
        let path = dir.0.join("settings.json");
        std::fs::write(&path, r#"{"paused": false}"#).unwrap();
        let loaded = Settings::load(&path);
        assert_eq!((loaded.daily_water_goal_ml, loaded.glass_ml), (None, None));
        std::fs::write(&path, r#"{"daily_water_goal_ml": 2500, "glass_ml": 330}"#).unwrap();
        let loaded = Settings::load(&path);
        assert_eq!((loaded.daily_water_goal_ml, loaded.glass_ml), (Some(2500), Some(330)));
    }

    #[test]
    fn strict_mode_is_off_by_default_and_an_old_file_without_it_still_loads() {
        assert!(!Settings::default().strict_mode);
        let dir = TempDir::new("strict");
        let path = dir.0.join("settings.json");
        std::fs::write(&path, r#"{"paused": false}"#).unwrap();
        assert!(!Settings::load(&path).strict_mode);
        std::fs::write(&path, r#"{"strict_mode": true}"#).unwrap();
        assert!(Settings::load(&path).strict_mode);
    }

    #[test]
    fn the_camera_is_off_without_consent_by_default_and_an_old_file_still_loads() {
        let defaults = Settings::default();
        assert_eq!((defaults.camera_mode, defaults.camera_consent), (CameraMode::Off, false));
        let dir = TempDir::new("camera");
        let path = dir.0.join("settings.json");
        std::fs::write(&path, r#"{"paused": false}"#).unwrap();
        let loaded = Settings::load(&path);
        assert_eq!((loaded.camera_mode, loaded.camera_consent), (CameraMode::Off, false));
        std::fs::write(&path, r#"{"camera_mode": "always", "camera_consent": true}"#).unwrap();
        let loaded = Settings::load(&path);
        assert_eq!((loaded.camera_mode, loaded.camera_consent), (CameraMode::Always, true));
    }

    #[test]
    fn intervals_and_onboarding_default_to_unset_and_an_old_file_still_loads() {
        let defaults = Settings::default();
        assert_eq!((defaults.eyes_interval_minutes, defaults.hydration_interval_minutes, defaults.movement_interval_minutes, defaults.onboarding_done), (None, None, None, false));
        let dir = TempDir::new("intervals");
        let path = dir.0.join("settings.json");
        std::fs::write(&path, r#"{"paused": true}"#).unwrap();
        assert!(!Settings::load(&path).onboarding_done);
        std::fs::write(&path, r#"{"eyes_interval_minutes": 40, "onboarding_done": true}"#).unwrap();
        let loaded = Settings::load(&path);
        assert_eq!((loaded.eyes_interval_minutes, loaded.onboarding_done), (Some(40), true));
        let overrides = loaded.interval_overrides();
        assert_eq!((overrides.eyes_minutes, overrides.hydration_minutes, overrides.movement_minutes), (Some(40), None, None));
    }

    #[test]
    fn missing_file_gives_defaults() {
        let dir = TempDir::new("missing");
        assert_eq!(Settings::load(&dir.0.join("settings.json")), Settings::default());
    }

    #[test]
    fn missing_fields_fall_back_and_unknown_fields_are_ignored() {
        let dir = TempDir::new("partial");
        let path = dir.0.join("settings.json");
        std::fs::write(&path, r#"{"paused": true, "from_the_future": 42}"#).unwrap();
        let loaded = Settings::load(&path);
        assert!(loaded.paused);
        assert_eq!(loaded.window_position, None);
    }

    #[test]
    fn call_apps_default_when_missing_from_the_file() {
        let dir = TempDir::new("callapps");
        let path = dir.0.join("settings.json");
        std::fs::write(&path, r#"{"paused": true}"#).unwrap();
        assert_eq!(Settings::load(&path).call_apps, ["zoom", "teams", "webex", "meet"]);
    }

    #[test]
    fn corrupt_file_is_renamed_aside_and_defaults_are_used() {
        let dir = TempDir::new("corrupt");
        let path = dir.0.join("settings.json");
        std::fs::write(&path, "{ not json").unwrap();
        assert_eq!(Settings::load(&path), Settings::default());
        assert!(!path.exists());
        assert_eq!(std::fs::read_to_string(dir.0.join("settings.json.corrupt")).unwrap(), "{ not json");
    }

    #[test]
    fn wrong_field_type_counts_as_corrupt() {
        let dir = TempDir::new("wrongtype");
        let path = dir.0.join("settings.json");
        std::fs::write(&path, r#"{"paused": "yes"}"#).unwrap();
        assert_eq!(Settings::load(&path), Settings::default());
        assert!(dir.0.join("settings.json.corrupt").exists());
    }

    #[test]
    fn save_then_load_round_trips_and_leaves_no_temp_file() {
        let dir = TempDir::new("roundtrip");
        let path = dir.0.join("nested").join("settings.json");
        let settings = Settings { window_position: Some(WindowPosition { x: -30, y: 640 }), paused: true, call_apps: vec!["skype".into()], daily_water_goal_ml: Some(2500), glass_ml: Some(330), strict_mode: true, camera_mode: CameraMode::Sometimes, camera_consent: true, posture_baseline: Some(PostureBaseline { eye_distance: Some(0.1), shoulder_width: 0.4, neck_ratio: 0.5, head_width: Some(0.2) }), camera_suggestion: Some(CameraMode::Always), eyes_interval_minutes: Some(30), hydration_interval_minutes: Some(90), movement_interval_minutes: Some(45), onboarding_done: true, window_body: Some(BodyRect { x: 1.0, y: 2.0, width: 3.0, height: 4.0 }) };
        settings.save(&path).unwrap();
        assert_eq!(Settings::load(&path), settings);
        assert!(!path.with_extension("json.tmp").exists());
    }

    #[test]
    fn a_file_without_a_window_body_loads_and_the_body_round_trips() {
        let dir = TempDir::new("windowbody");
        let path = dir.0.join("settings.json");
        std::fs::write(&path, r#"{"window_position": {"x": 5, "y": 6}}"#).unwrap();
        assert_eq!(Settings::load(&path).window_body, None);
        let settings = Settings { window_position: Some(WindowPosition { x: -182, y: 40 }), window_body: Some(BodyRect { x: 182.0, y: 256.0, width: 156.0, height: 154.0 }), ..Settings::default() };
        settings.save(&path).unwrap();
        assert_eq!(Settings::load(&path), settings);
    }

    #[test]
    fn store_update_persists_to_disk() {
        let dir = TempDir::new("store");
        let path = dir.0.join("settings.json");
        let store = SettingsStore::open(path.clone());
        store.update(|s| s.paused = true).unwrap();
        assert!(store.get().paused);
        assert!(Settings::load(&path).paused);
    }

    #[test]
    fn failed_save_leaves_memory_unchanged() {
        let dir = TempDir::new("failsave");
        // The parent of the settings path is a regular file, so saving must fail.
        let blocker = dir.0.join("blocker");
        std::fs::write(&blocker, "x").unwrap();
        let store = SettingsStore::open(blocker.join("settings.json"));
        assert!(store.update(|s| s.paused = true).is_err());
        assert!(!store.get().paused);
    }

    // A folder where the file should be gives a read error that is not "not found", on every system.
    #[test]
    fn a_file_that_cannot_be_read_is_never_overwritten() {
        let dir = TempDir::new("unreadable");
        let path = dir.0.join("settings.json");
        std::fs::create_dir(&path).unwrap();
        let store = SettingsStore::open(path.clone());
        assert!(store.update(|s| s.paused = true).is_err());
        assert!(path.is_dir());
        assert!(!path.with_extension("json.tmp").exists());
        assert!(!store.get().paused);
    }

    // A real file that another handle holds exclusively (no sharing at all) cannot be read: it must not be overwritten.
    #[cfg(windows)]
    #[test]
    fn a_locked_file_is_never_overwritten() {
        use std::os::windows::fs::OpenOptionsExt;
        let dir = TempDir::new("locked");
        let path = dir.0.join("settings.json");
        let written = br#"{"camera_consent": true}"#;
        std::fs::write(&path, written).unwrap();
        // `share_mode(0)`: nobody else may open the file while this handle lives.
        let lock = std::fs::OpenOptions::new().read(true).share_mode(0).open(&path).unwrap();
        let store = SettingsStore::open(path.clone());
        assert!(store.update(|s| s.paused = true).is_err());
        drop(lock);
        assert_eq!(std::fs::read(&path).unwrap(), written);
        assert!(!path.with_extension("json.tmp").exists());
    }

    #[test]
    fn a_file_that_becomes_readable_is_adopted_before_the_first_save() {
        let dir = TempDir::new("adopted");
        let path = dir.0.join("settings.json");
        std::fs::create_dir(&path).unwrap();
        let store = SettingsStore::open(path.clone());
        std::fs::remove_dir(&path).unwrap();
        std::fs::write(&path, r#"{"camera_consent": true}"#).unwrap();
        let updated = store.update(|s| s.glass_ml = Some(300)).unwrap();
        assert!(updated.camera_consent);
        assert_eq!(updated.glass_ml, Some(300));
        let on_disk = Settings::load(&path);
        assert!(on_disk.camera_consent);
        assert_eq!(on_disk.glass_ml, Some(300));
        // Once the file has been read and saved, the store no longer re-reads it.
        assert_eq!(store.get(), on_disk);
    }

    #[test]
    fn a_missing_file_still_gives_defaults_and_saves() {
        let dir = TempDir::new("missing-save");
        let path = dir.0.join("settings.json");
        let store = SettingsStore::open(path.clone());
        assert_eq!(store.get(), Settings::default());
        store.update(|s| s.glass_ml = Some(250)).unwrap();
        assert_eq!(Settings::load(&path).glass_ml, Some(250));
    }

    #[test]
    fn read_tells_missing_corrupt_unreadable_and_good_files_apart() {
        let dir = TempDir::new("read-kinds");
        let path = dir.0.join("settings.json");
        assert!(matches!(Settings::read(&path), Loaded::Missing));
        std::fs::write(&path, r#"{"paused": true}"#).unwrap();
        assert!(matches!(Settings::read(&path), Loaded::Read(s) if s.paused));
        std::fs::write(&path, [0xff, 0xfe, 0x00]).unwrap();
        assert!(matches!(Settings::read(&path), Loaded::Corrupt));
        assert!(dir.0.join("settings.json.corrupt").exists());
        let folder = dir.0.join("folder.json");
        std::fs::create_dir(&folder).unwrap();
        assert!(matches!(Settings::read(&folder), Loaded::Unreadable));
        assert!(folder.is_dir());
    }

    #[test]
    fn a_file_that_turns_corrupt_after_start_up_is_set_aside_and_the_save_goes_ahead() {
        let dir = TempDir::new("unread-then-corrupt");
        let path = dir.0.join("settings.json");
        std::fs::create_dir(&path).unwrap();
        let store = SettingsStore::open(path.clone());
        std::fs::remove_dir(&path).unwrap();
        std::fs::write(&path, "{ not json").unwrap();
        store.update(|s| s.paused = true).unwrap();
        assert_eq!(std::fs::read_to_string(dir.0.join("settings.json.corrupt")).unwrap(), "{ not json");
        assert!(Settings::load(&path).paused);
    }
}
