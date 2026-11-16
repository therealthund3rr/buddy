// Tray icon and its menu (labels are Italian: user-facing text).

use crate::settings::SettingsStore;
use tauri::menu::{Menu, MenuItem, PredefinedMenuItem};
use tauri::tray::TrayIconBuilder;
// `Emitter` and `Manager` are traits: their methods (`emit`, `state`) only become callable on a
// type once the trait is imported with `use`.
use tauri::{AppHandle, Emitter, Manager, Wry};

const ID_PAUSE: &str = "pause";
const ID_SETTINGS: &str = "settings";
const ID_QUIT: &str = "quit";
const ID_VISION_DEBUG: &str = "vision-debug";
const ID_TOUR: &str = "animation-tour";

/// The tray's "Pausa/Riprendi" item, kept so a pause toggled elsewhere (the mascot's menu) updates its label.
struct PauseItem(MenuItem<Wry>);

pub fn pause_label(paused: bool) -> &'static str {
    if paused { "Riprendi" } else { "Pausa" }
}

pub fn build(app: &AppHandle) -> tauri::Result<()> {
    let store = app.state::<SettingsStore>();
    let pause = MenuItem::with_id(app, ID_PAUSE, pause_label(store.get().paused), true, None::<&str>)?;
    let settings = MenuItem::with_id(app, ID_SETTINGS, "Impostazioni", true, None::<&str>)?;
    let quit = MenuItem::with_id(app, ID_QUIT, "Esci", true, None::<&str>)?;
    let separator = PredefinedMenuItem::separator(app)?;
    let menu = Menu::with_items(app, &[&pause, &settings, &separator, &quit])?;
    // Debug builds only: the live camera view with the MediaPipe points.
    if cfg!(debug_assertions) {
        let debug = MenuItem::with_id(app, ID_VISION_DEBUG, "Vista camera (debug)", true, None::<&str>)?;
        menu.insert(&debug, 2)?;
        // And a walk through every mascot animation, to review them in the real window.
        let tour = MenuItem::with_id(app, ID_TOUR, "Prova animazioni (debug)", true, None::<&str>)?;
        menu.insert(&tour, 3)?;
    }
    app.manage(PauseItem(pause));

    let mut builder = TrayIconBuilder::new().menu(&menu).tooltip("Buddy");
    if let Some(icon) = app.default_window_icon() {
        builder = builder.icon(icon.clone());
    }
    builder
        .on_menu_event(|app, event| match event.id().as_ref() {
            ID_PAUSE => toggle_paused(app),
            ID_SETTINGS => crate::settings_window::open(app, false),
            ID_QUIT => app.exit(0),
            ID_VISION_DEBUG => crate::vision_debug::open(app),
            ID_TOUR => {
                let _ = app.emit_to("main", "mascot-tour", ());
            }
            _ => {}
        })
        .build(app)?;
    Ok(())
}

/// Pauses or resumes Buddy (from the tray or the mascot's menu) and tells everyone who cares.
pub fn toggle_paused(app: &AppHandle) {
    let store = app.state::<SettingsStore>();
    let updated = match store.update(|s| s.paused = !s.paused) {
        Ok(updated) => updated,
        Err(e) => {
            eprintln!("tray: could not save the pause setting: {e}");
            return; // could not save: leave label and mascot as they were
        }
    };
    if let Some(item) = app.try_state::<PauseItem>() {
        let _ = item.0.set_text(pause_label(updated.paused));
    }
    // The UI listens for this event and plays `sleep` (paused) or goes back to idle.
    let _ = app.emit("paused-changed", updated.paused);
    // The backend withdraws any open reminder now (and emits `reminder-hide`); the page does not guess.
    crate::runtime::pause_changed(app, updated.paused);
}
