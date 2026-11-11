// Activity sampling: is the user at the PC, what is in front, is it fullscreen, is it a call.
// This file holds the platform-independent types and the pure classification rules (unit
// tested); the code that actually asks the OS lives in `win.rs`.

#[cfg(windows)]
mod win;

/// What the user is doing right now, as seen by one sample.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ActivitySnapshot {
    /// Seconds since the last keyboard or mouse input.
    pub idle_seconds: u64,
    /// Executable name of the foreground window's process (e.g. `chrome.exe`), if known.
    pub foreground_app: Option<String>,
    pub is_fullscreen: bool,
    pub in_call: bool,
}

impl ActivitySnapshot {
    /// What non-Windows builds report: user present, nothing known about the screen.
    #[cfg(any(not(windows), test))]
    pub fn neutral() -> ActivitySnapshot {
        ActivitySnapshot { idle_seconds: 0, foreground_app: None, is_fullscreen: false, in_call: false }
    }
}

// A `trait` is a set of methods a type promises to provide. The rest of the app will depend on
// `ActivitySource`, not on Windows, so tests can plug in a fake and other OSes a different one.
pub trait ActivitySource {
    /// Takes one sample. `call_apps` is the user's list of call-app name fragments (settings).
    // `&self`: the method only borrows the source to read it. `&[String]` is a borrowed view of a list.
    fn sample(&self, call_apps: &[String]) -> ActivitySnapshot;
}

/// The source for the current platform.
// `impl ActivitySource` as a return type: "some type that implements the trait"; callers need not know which.
#[cfg(windows)]
pub fn system_source() -> impl ActivitySource {
    win::WindowsSource
}

/// Fallback for other platforms: always the neutral snapshot, so the app still compiles and runs.
#[cfg(not(windows))]
pub fn system_source() -> impl ActivitySource {
    struct NeutralSource;
    impl ActivitySource for NeutralSource {
        fn sample(&self, _call_apps: &[String]) -> ActivitySnapshot {
            ActivitySnapshot::neutral()
        }
    }
    NeutralSource
}

/// A screen or window rectangle in pixels (right and bottom are exclusive, as in Win32).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Bounds {
    pub left: i32,
    pub top: i32,
    pub right: i32,
    pub bottom: i32,
}

/// True when `window` covers the whole `monitor` (a maximized window stops at the taskbar, so it does not).
pub fn covers(window: Bounds, monitor: Bounds) -> bool {
    window.left <= monitor.left && window.top <= monitor.top && window.right >= monitor.right && window.bottom >= monitor.bottom
}

/// Window style flags that matter for the fullscreen decision (read from `GWL_STYLE`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct StyleFlags {
    pub has_caption: bool,
    pub is_maximized: bool,
}

/// Rect-based fullscreen: the window covers its monitor AND is not an ordinary framed or maximized window.
pub fn covers_as_fullscreen(window: Bounds, monitor: Bounds, style: StyleFlags) -> bool {
    // A captioned or maximized window is an ordinary app: with an auto-hidden taskbar its rect
    // equals a fullscreen one. Games that go borderless-fullscreen drop the caption.
    covers(window, monitor) && !style.has_caption && !style.is_maximized
}

/// Milliseconds since boot at the last input, versus now, as whole seconds idle.
/// The Windows tick counter is 32-bit and wraps every ~49 days, hence `wrapping_sub`.
pub fn idle_seconds(now_tick_ms: u32, last_input_tick_ms: u32) -> u64 {
    u64::from(now_tick_ms.wrapping_sub(last_input_tick_ms)) / 1000
}

/// Fullscreen decision: the desktop shell and Buddy itself never count; otherwise a window that
/// covers its monitor does, and so does the OS saying "a fullscreen/presentation app is running".
// Heuristic limit: the OS flag is global, not per window, so it can linger a moment after a
// fullscreen app closes; the rect check alone misses exclusive-fullscreen games that report a smaller rect.
pub fn is_fullscreen(ignored_window: bool, covers_monitor: bool, os_says_fullscreen: bool) -> bool {
    !ignored_window && (covers_monitor || os_says_fullscreen)
}

/// Window classes of the desktop shell (wallpaper host, desktop icons, taskbar); never "fullscreen".
pub fn is_shell_class(class: &str) -> bool {
    matches!(class, "Progman" | "WorkerW" | "Shell_TrayWnd" | "Shell_SecondaryTrayWnd")
}

/// True when the process name contains any entry of `call_apps` (case-insensitive, `.exe` ignored).
// Heuristic limits: it only looks at the foreground process name. A call in a browser tab
// (Google Meet) shows as `chrome.exe`, so "meet" never matches there; a call app that is open
// but not in front is missed; and a short entry can match unrelated apps that contain it.
pub fn is_call_app(process_name: &str, call_apps: &[String]) -> bool {
    let name = process_name.to_lowercase();
    let name = name.strip_suffix(".exe").unwrap_or(&name);
    call_apps.iter().map(|a| a.trim().to_lowercase()).any(|a| !a.is_empty() && name.contains(&a))
}

/// Builds the snapshot from raw readings; the only place `in_call` is derived.
pub fn snapshot_from(idle_seconds: u64, foreground_app: Option<String>, is_fullscreen: bool, call_apps: &[String]) -> ActivitySnapshot {
    // `as_deref` turns `&Option<String>` into `Option<&str>` so we can look inside without moving it.
    let in_call = foreground_app.as_deref().is_some_and(|name| is_call_app(name, call_apps));
    ActivitySnapshot { idle_seconds, foreground_app, is_fullscreen, in_call }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn apps() -> Vec<String> {
        ["zoom", "teams", "webex", "meet"].map(String::from).to_vec()
    }
    fn b(l: i32, t: i32, r: i32, bo: i32) -> Bounds {
        Bounds { left: l, top: t, right: r, bottom: bo }
    }

    #[test]
    fn call_app_matches_ignoring_case_and_exe() {
        assert!(is_call_app("Zoom.exe", &apps()));
        assert!(is_call_app("ms-teams.exe", &apps()));
        assert!(is_call_app("CiscoWebex", &apps()));
        assert!(!is_call_app("chrome.exe", &apps()));
        assert!(!is_call_app("zoom.exe", &[]));
    }

    #[test]
    fn empty_call_entries_never_match() {
        assert!(!is_call_app("chrome.exe", &[String::new(), "  ".to_string()]));
    }

    #[test]
    fn maximized_window_is_not_fullscreen_but_a_covering_one_is() {
        let monitor = b(0, 0, 1920, 1080);
        assert!(covers(b(0, 0, 1920, 1080), monitor));
        assert!(covers(b(-8, -8, 1928, 1088), monitor)); // geometry only; style decides in covers_as_fullscreen
        assert!(!covers(b(0, 0, 1920, 1040), monitor)); // taskbar visible
        assert!(!covers(b(100, 100, 900, 700), monitor));
    }

    #[test]
    fn maximized_with_auto_hidden_taskbar_is_not_fullscreen() {
        let monitor = b(0, 0, 1920, 1080);
        // A maximized window overhangs the monitor by the 8 px frame; it has a caption and WS_MAXIMIZE.
        let style = StyleFlags { has_caption: true, is_maximized: true };
        assert!(!covers_as_fullscreen(b(-8, -8, 1928, 1088), monitor, style));
        // Even without WS_MAXIMIZE, a captioned window is a normal app.
        assert!(!covers_as_fullscreen(b(0, 0, 1920, 1080), monitor, StyleFlags { has_caption: true, is_maximized: false }));
    }

    #[test]
    fn borderless_window_covering_the_monitor_is_fullscreen() {
        let monitor = b(0, 0, 1920, 1080);
        let style = StyleFlags { has_caption: false, is_maximized: false };
        assert!(covers_as_fullscreen(b(0, 0, 1920, 1080), monitor, style));
        assert!(!covers_as_fullscreen(b(0, 0, 1920, 1040), monitor, style));
    }

    #[test]
    fn fullscreen_combines_rect_and_os_flag_but_skips_shell_and_buddy() {
        assert!(is_fullscreen(false, true, false));
        assert!(is_fullscreen(false, false, true));
        assert!(!is_fullscreen(false, false, false));
        assert!(!is_fullscreen(true, true, true));
        assert!(is_shell_class("Progman") && is_shell_class("WorkerW"));
        assert!(!is_shell_class("Chrome_WidgetWin_1"));
    }

    #[test]
    fn idle_seconds_survives_tick_counter_wrap() {
        assert_eq!(idle_seconds(10_500, 4_000), 6);
        assert_eq!(idle_seconds(500, u32::MAX - 999), 1); // wrapped: 1 500 ms
        assert_eq!(idle_seconds(5, 5), 0);
    }

    #[test]
    fn snapshot_sets_in_call_only_for_a_matching_foreground_app() {
        let s = snapshot_from(3, Some("Zoom.exe".into()), false, &apps());
        assert!(s.in_call && s.foreground_app.as_deref() == Some("Zoom.exe"));
        assert!(!snapshot_from(3, None, false, &apps()).in_call);
        assert_eq!(snapshot_from(0, None, false, &apps()), ActivitySnapshot::neutral());
    }

    // The trait lets tests (and Task 8's logic) use canned data instead of the real OS.
    struct Fake(ActivitySnapshot);
    impl ActivitySource for Fake {
        fn sample(&self, _call_apps: &[String]) -> ActivitySnapshot {
            self.0.clone()
        }
    }

    #[test]
    fn a_fake_source_can_stand_in_for_the_system() {
        let fake = Fake(ActivitySnapshot { idle_seconds: 90, foreground_app: Some("game.exe".into()), is_fullscreen: true, in_call: false });
        assert_eq!(fake.sample(&apps()).idle_seconds, 90);
    }
}
