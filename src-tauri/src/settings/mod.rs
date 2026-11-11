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

// `#[serde(default)]` on the struct: any field missing from the JSON takes its value from
// `Default`. Unknown fields are ignored by serde unless told otherwise.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Settings {
    /// `None` until the user has dragged the mascot once.
    pub window_position: Option<WindowPosition>,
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

    /// Reads settings from `path`. A missing file gives defaults; a file that cannot be parsed
    /// is renamed to `*.corrupt` (so nothing is lost) and defaults are used. Never fails.
    // `&Path` borrows the path: we only read it, so the caller keeps ownership.
    pub fn load(path: &Path) -> Settings {
        let Ok(text) = std::fs::read_to_string(path) else {
            return Settings::default();
        };
        match serde_json::from_str(&text) {
            Ok(settings) => settings,
            Err(_) => {
                let _ = std::fs::rename(path, path.with_extension("json.corrupt"));
                Settings::default()
            }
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

/// Settings shared across threads (tray callbacks, commands) plus the file they live in.
pub struct SettingsStore {
    path: PathBuf,
    // `Mutex` lets only one thread touch the value at a time; `lock()` waits for its turn.
    current: Mutex<Settings>,
}

impl SettingsStore {
    pub fn open(path: PathBuf) -> SettingsStore {
        let current = Mutex::new(Settings::load(&path));
        SettingsStore { path, current }
    }

    pub fn get(&self) -> Settings {
        self.current.lock().expect("settings lock poisoned").clone()
    }

    /// Applies `change` to the settings and saves them. Returns the updated settings.
    /// The change is made on a copy and committed only if saving succeeds, so memory never
    /// disagrees with the file.
    // `impl FnOnce(&mut Settings)`: accepts any closure that gets a mutable borrow of the
    // settings and runs once, so callers write `store.update(|s| s.paused = true)`.
    pub fn update(&self, change: impl FnOnce(&mut Settings)) -> std::io::Result<Settings> {
        let mut guard = self.current.lock().expect("settings lock poisoned");
        let mut next = guard.clone();
        change(&mut next);
        next.save(&self.path)?;
        *guard = next.clone();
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
        let settings = Settings { window_position: Some(WindowPosition { x: -30, y: 640 }), paused: true, call_apps: vec!["skype".into()], daily_water_goal_ml: Some(2500), glass_ml: Some(330), strict_mode: true, camera_mode: CameraMode::Sometimes, camera_consent: true, posture_baseline: Some(PostureBaseline { eye_distance: Some(0.1), shoulder_width: 0.4, neck_ratio: 0.5, head_width: Some(0.2) }), camera_suggestion: Some(CameraMode::Always), eyes_interval_minutes: Some(30), hydration_interval_minutes: Some(90), movement_interval_minutes: Some(45), onboarding_done: true };
        settings.save(&path).unwrap();
        assert_eq!(Settings::load(&path), settings);
        assert!(!path.with_extension("json.tmp").exists());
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
}
