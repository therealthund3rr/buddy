// Where Buddy keeps its own files (settings.json, buddy.db). Normally the app-data folder chosen by
// the OS; debug builds can point it at another folder so a test run never touches the real one.

use std::path::PathBuf;
use tauri::Manager;

/// Debug builds only: a folder to use instead of the real app-data folder.
const OVERRIDE_VAR: &str = "BUDDY_DATA_DIR";

/// Picks the folder. The override counts only in a debug build and only when it is not empty;
/// a release build ignores it completely, so nobody can redirect a shipped Buddy with a variable.
// `Option<&str>` is "a text, or nothing"; passing the variable's value in (instead of reading the
// environment here) keeps the function testable.
fn choose(default: PathBuf, override_dir: Option<&str>, debug_build: bool) -> PathBuf {
    match override_dir.map(str::trim).filter(|dir| !dir.is_empty()) {
        Some(dir) if debug_build => PathBuf::from(dir),
        _ => default,
    }
}

/// The folder for Buddy's files (see `choose`).
pub fn resolve(app: &tauri::App) -> tauri::Result<PathBuf> {
    let default = app.path().app_data_dir()?;
    let dir = choose(default.clone(), std::env::var(OVERRIDE_VAR).ok().as_deref(), cfg!(debug_assertions));
    if dir != default {
        eprintln!("[data] dev override: Buddy's files are in {}", dir.display());
    }
    Ok(dir)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn real() -> PathBuf {
        PathBuf::from("C:/real/app-data")
    }

    #[test]
    fn a_debug_build_uses_the_override() {
        assert_eq!(choose(real(), Some("D:/scratch/run1"), true), PathBuf::from("D:/scratch/run1"));
        assert_eq!(choose(real(), Some("  D:/scratch/run1 "), true), PathBuf::from("D:/scratch/run1"), "spaces around the value are ignored");
    }

    #[test]
    fn a_release_build_ignores_the_override() {
        assert_eq!(choose(real(), Some("D:/scratch/run1"), false), real());
    }

    #[test]
    fn no_override_or_an_empty_one_keeps_the_real_folder() {
        assert_eq!(choose(real(), None, true), real());
        assert_eq!(choose(real(), Some(""), true), real());
        assert_eq!(choose(real(), Some("   "), true), real());
    }
}
