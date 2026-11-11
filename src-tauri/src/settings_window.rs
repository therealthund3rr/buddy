// The settings window (a second webview, page `settings.html`) and the first-run guide inside it.
// Opened from the tray, and by itself at the first start; only one exists at a time.

use tauri::{AppHandle, Manager, WebviewUrl, WebviewWindowBuilder};

/// The window label; `capabilities/settings.json` names it too.
pub const LABEL: &str = "settings";

/// Opens the window, or brings the open one to the front. `first_run` makes the page show the
/// guide instead of the settings (the page reads `?view=onboarding`).
pub fn open(app: &AppHandle, first_run: bool) {
    if let Some(window) = app.get_webview_window(LABEL) {
        // `let _ =` ignores the result: a failure to focus is not worth interrupting the user for.
        let _ = window.unminimize();
        let _ = window.show();
        let _ = window.set_focus();
        return;
    }
    // The guide is a small fixed card in the middle of the screen (never fullscreen: only the strict
    // break, which the user chose, may cover the screen); the settings are a normal resizable window.
    let built = if first_run {
        WebviewWindowBuilder::new(app, LABEL, WebviewUrl::App("settings.html?view=onboarding".into()))
            .title("Benvenuto in Buddy")
            .inner_size(560.0, 780.0)
            .resizable(false)
            .maximizable(false)
            .center()
            .build()
    } else {
        WebviewWindowBuilder::new(app, LABEL, WebviewUrl::App("settings.html".into()))
            .title("Buddy - Impostazioni")
            .inner_size(620.0, 780.0)
            .min_inner_size(480.0, 520.0)
            .center()
            .build()
    };
    if let Err(e) = built {
        eprintln!("settings: could not open the window: {e}");
    }
}

/// Hands `url` to Windows, which opens it in the default browser. Only the guidelines' own links get
/// here (the command checks), and only after a click.
// `#[cfg(windows)]` compiles the next item only on Windows (Buddy's only platform for now).
#[cfg(windows)]
pub fn open_in_browser(url: &str) -> Result<(), String> {
    // `rundll32 url.dll,FileProtocolHandler <url>` is how Windows opens an address without a shell:
    // the address is one argument, never parsed as a command line, so characters like & cannot run anything.
    std::process::Command::new("rundll32")
        .args(["url.dll,FileProtocolHandler", url])
        .spawn()
        .map(|_| ())
        .map_err(|e| format!("non sono riuscito ad aprire il browser: {e}"))
}

#[cfg(not(windows))]
pub fn open_in_browser(_url: &str) -> Result<(), String> {
    Err("aprire i link non è supportato su questo sistema".to_string())
}

/// Closes the window at once (after the guide was finished or skipped).
pub fn close(app: &AppHandle) {
    if let Some(window) = app.get_webview_window(LABEL)
        && let Err(e) = window.destroy()
    {
        eprintln!("settings: could not close the window: {e}");
    }
}
