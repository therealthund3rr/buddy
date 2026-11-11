// Windows implementation of `ActivitySource`, calling the Win32 API through `windows-sys`.
// Why not `user-idle` / `active-win-pos-rs`: we need the foreground window handle itself
// (for the fullscreen rect check and to skip Buddy's own process), and `windows-sys` is
// already in the dependency tree, so this adds no new crate, only a few feature flags.

use super::{covers_as_fullscreen, idle_seconds, is_fullscreen, is_shell_class, snapshot_from, ActivitySnapshot, ActivitySource, Bounds, StyleFlags};
use windows_sys::Win32::Foundation::{CloseHandle, HWND, RECT};
use windows_sys::Win32::Graphics::Gdi::{GetMonitorInfoW, MonitorFromWindow, MONITORINFO, MONITOR_DEFAULTTONEAREST};
use windows_sys::Win32::System::SystemInformation::GetTickCount;
use windows_sys::Win32::System::Threading::{GetCurrentProcessId, OpenProcess, QueryFullProcessImageNameW, PROCESS_QUERY_LIMITED_INFORMATION};
use windows_sys::Win32::UI::Input::KeyboardAndMouse::{GetLastInputInfo, LASTINPUTINFO};
use windows_sys::Win32::UI::Shell::{SHQueryUserNotificationState, QUNS_BUSY, QUNS_PRESENTATION_MODE, QUNS_RUNNING_D3D_FULL_SCREEN};
use windows_sys::Win32::UI::WindowsAndMessaging::{GetClassNameW, GetForegroundWindow, GetWindowLongPtrW, GetWindowRect, GetWindowThreadProcessId, GWL_STYLE, WS_CAPTION, WS_MAXIMIZE};

// A unit struct: a type with no data, used only to hang the trait implementation on.
pub struct WindowsSource;

impl ActivitySource for WindowsSource {
    fn sample(&self, call_apps: &[String]) -> ActivitySnapshot {
        // SAFETY (all `unsafe` below): plain Win32 queries that only read system state; every
        // out-parameter is a local we own and size correctly, and we check each return value.
        let idle = unsafe { idle_now() };
        let foreground = unsafe { GetForegroundWindow() };
        // A null handle means "no foreground window" (e.g. during a desktop switch).
        if foreground.is_null() {
            return snapshot_from(idle, None, false, call_apps);
        }
        let (pid, app) = unsafe { process_of(foreground) };
        let fullscreen = unsafe { fullscreen_state(foreground, pid) };
        snapshot_from(idle, app, fullscreen, call_apps)
    }
}

unsafe fn idle_now() -> u64 {
    let mut info = LASTINPUTINFO { cbSize: size_of::<LASTINPUTINFO>() as u32, dwTime: 0 };
    // `&mut info` hands Windows a mutable borrow (a pointer) to fill in.
    if unsafe { GetLastInputInfo(&mut info) } == 0 {
        return 0;
    }
    idle_seconds(unsafe { GetTickCount() }, info.dwTime)
}

/// Process id and executable file name (not full path) of the window's owner.
unsafe fn process_of(window: HWND) -> (u32, Option<String>) {
    let mut pid = 0u32;
    unsafe { GetWindowThreadProcessId(window, &mut pid) };
    let handle = unsafe { OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, 0, pid) };
    if handle.is_null() {
        return (pid, None); // e.g. an elevated process we may not inspect
    }
    let mut buf = [0u16; 1024];
    let mut len = buf.len() as u32;
    let ok = unsafe { QueryFullProcessImageNameW(handle, 0, buf.as_mut_ptr(), &mut len) };
    unsafe { CloseHandle(handle) };
    if ok == 0 {
        return (pid, None);
    }
    let path = String::from_utf16_lossy(&buf[..len as usize]);
    // `rsplit` walks the path from the right, so `next()` is the last segment: the file name.
    (pid, path.rsplit(['\\', '/']).next().map(str::to_string))
}

unsafe fn fullscreen_state(window: HWND, pid: u32) -> bool {
    let mut class = [0u16; 256];
    let n = unsafe { GetClassNameW(window, class.as_mut_ptr(), class.len() as i32) };
    let class = String::from_utf16_lossy(&class[..n.max(0) as usize]);
    let ignored = is_shell_class(&class) || pid == unsafe { GetCurrentProcessId() };

    let mut rect = RECT { left: 0, top: 0, right: 0, bottom: 0 };
    let mut info = MONITORINFO { cbSize: size_of::<MONITORINFO>() as u32, rcMonitor: rect, rcWork: rect, dwFlags: 0 };
    let monitor = unsafe { MonitorFromWindow(window, MONITOR_DEFAULTTONEAREST) };
    let covers_monitor = unsafe { GetWindowRect(window, &mut rect) } != 0
        && unsafe { GetMonitorInfoW(monitor, &mut info) } != 0
        && covers_as_fullscreen(to_bounds(rect), to_bounds(info.rcMonitor), unsafe { style_of(window) });

    let mut state = 0;
    let os_says = unsafe { SHQueryUserNotificationState(&mut state) } >= 0
        && matches!(state, QUNS_BUSY | QUNS_RUNNING_D3D_FULL_SCREEN | QUNS_PRESENTATION_MODE);
    is_fullscreen(ignored, covers_monitor, os_says)
}

unsafe fn style_of(window: HWND) -> StyleFlags {
    // WS_CAPTION is the title bar (WS_BORDER | WS_DLGFRAME); test both bits so a bare border does not count.
    let style = unsafe { GetWindowLongPtrW(window, GWL_STYLE) } as u32;
    StyleFlags { has_caption: style & WS_CAPTION == WS_CAPTION, is_maximized: style & WS_MAXIMIZE != 0 }
}

fn to_bounds(r: RECT) -> Bounds {
    Bounds { left: r.left, top: r.top, right: r.right, bottom: r.bottom }
}
