// The mascot's own right-click menu (it replaces the browser's: Aggiorna, Salva con nome, ...).

use crate::settings::SettingsStore;
use tauri::menu::{Menu, MenuItem, PredefinedMenuItem};
use tauri::{AppHandle, Emitter, Manager, Window};

const ID_DRINK: &str = "mascot-drink";
const ID_PAUSE: &str = "mascot-pause";
const ID_SETTINGS: &str = "mascot-settings";

/// Builds the menu fresh each time (so "Pausa"/"Riprendi" is current) and shows it at the cursor.
pub fn show(app: &AppHandle, window: &Window) -> tauri::Result<()> {
    let paused = app.state::<SettingsStore>().get().paused;
    let drink = MenuItem::with_id(app, ID_DRINK, "Ho bevuto", !paused, None::<&str>)?;
    let pause = MenuItem::with_id(app, ID_PAUSE, crate::tray::pause_label(paused), true, None::<&str>)?;
    let settings = MenuItem::with_id(app, ID_SETTINGS, "Impostazioni", true, None::<&str>)?;
    let separator = PredefinedMenuItem::separator(app)?;
    let menu = Menu::with_items(app, &[&drink, &pause, &separator, &settings])?;
    window.popup_menu(&menu)
}

/// Global menu handler: the tray's ids are handled by the tray itself, so only ours are matched here.
pub fn handle(app: &AppHandle, id: &str) {
    match id {
        // The page owns the "Ho bevuto" flow (log, reaction, progress bubble): ask it to run it.
        ID_DRINK => {
            let _ = app.emit_to("main", "mascot-drink", ());
        }
        ID_PAUSE => crate::tray::toggle_paused(app),
        ID_SETTINGS => crate::settings_window::open(app, false),
        _ => {}
    }
}
