// Rust: the app logic lives in a *library* crate (lib.rs) and main.rs only calls `run()`.
// Tauri does this so the same code can also be used as the mobile entry point.

// `mod` declares a module, i.e. a file in this crate (commands.rs, settings/mod.rs, ...).
mod activity;
mod camera;
mod click_through;
mod commands;
mod data_dir;
mod diary;
mod drag;
mod exercises;
mod hit_test;
mod mascot_menu;
mod overlay;
mod placement;
mod rules;
mod runtime;
mod scheduler;
mod settings;
mod settings_window;
mod storage;
mod tray;
mod vision_debug;

use placement::Area;
use settings::SettingsStore;
use tauri::path::BaseDirectory;
use tauri::webview::{PermissionKind, PermissionResponse};
use tauri::Manager;

// `Result<(), Box<dyn Error>>`: either success with no value, or any kind of error.
// The `?` operator returns early with the error if a call fails, instead of crashing.
fn place_window(app: &tauri::App) -> Result<(), Box<dyn std::error::Error>> {
    // `get_webview_window` returns an `Option`: Some(window) or None. `ok_or` turns None into an error.
    let window = app.get_webview_window("main").ok_or("main window not found")?;
    let size = window.outer_size()?;
    let settings = app.state::<SettingsStore>().get();
    // Physical pixels per CSS pixel on the window's display: turns the saved body into physical pixels.
    let scale = window.scale_factor()?;
    // `&` borrows the list instead of moving it; we only read the monitors.
    let monitors: Vec<Area> = window
        .available_monitors()?
        .iter()
        .map(|m| Area { x: m.position().x, y: m.position().y, width: m.size().width, height: m.size().height })
        .collect();

    // The saved position, corrected so the mascot's body (not the empty window around it) is on a screen.
    // `and_then` runs the check only when a position was saved; `None` falls through to the default corner.
    let restored = settings.window_position.and_then(|pos| {
        placement::restore(pos, (size.width, size.height), settings.window_body.map(|b| placement::body_in_physical(b, scale)), &monitors)
    });
    match restored {
        Some(pos) => {
            window.set_position(tauri::PhysicalPosition::new(pos.x, pos.y))?;
        }
        _ => {
            // `if let` runs the block only when the Option holds a value (a monitor may be missing).
            if let Some(monitor) = app.primary_monitor()? {
                // Work area = monitor minus the taskbar. Values are in physical pixels, as is `outer_size`.
                let work = monitor.work_area();
                let x = work.position.x + work.size.width as i32 - size.width as i32;
                let y = work.position.y + work.size.height as i32 - size.height as i32;
                window.set_position(tauri::PhysicalPosition::new(x, y))?;
            }
        }
    }
    // The window is created hidden (tauri.conf.json); showing it only now means it never flashes elsewhere.
    window.show()?;
    Ok(())
}

#[cfg_attr(mobile, tauri::mobile_entry_point)]
pub fn run() {
    // Builder pattern: each method consumes the builder and returns it, so calls chain.
    tauri::Builder::default()
        .invoke_handler(tauri::generate_handler![
            commands::get_paused,
            drag::drag_start,
            drag::drag_step,
            drag::drag_end,
            commands::respond_reminder,
            commands::drink_now,
            commands::get_progress,
            commands::get_ui_state,
            commands::get_exercises,
            commands::complete_stretch,
            commands::complete_eye_break,
            commands::guided_session_started,
            commands::guided_session_ended,
            commands::get_break,
            commands::break_exit_hold,
            commands::break_finished,
            commands::camera_status,
            commands::camera_set_mode,
            commands::camera_set_consent,
            commands::camera_report_available,
            commands::camera_confirm_open,
            commands::camera_stream_started,
            commands::camera_window_ended,
            commands::get_vision_config,
            commands::camera_report_metrics,
            commands::camera_report_drink,
            commands::vision_debug_watch_drink,
            commands::vision_debug_ready,
            commands::vision_debug_log,
            commands::camera_request_calibration,
            commands::camera_save_calibration,
            commands::get_panel,
            commands::change_setting,
            commands::finish_onboarding,
            commands::start_calibration_prompt,
            commands::start_camera_test,
            commands::open_rule_source,
            commands::show_mascot_menu,
            commands::camera_note,
            click_through::set_hit_regions
        ])
        // Every menu click lands here too; the mascot's menu picks its own ids (the tray handles its own).
        .on_menu_event(|app, event| mascot_menu::handle(app, event.id().as_ref()))
        // Answers the webview's permission requests. The camera is passed on to WebView2's own prompt
        // only inside an open, consented window; every other request, of any kind, is denied. Buddy never answers `Allow`.
        .on_permission_request(|webview, kind| match kind {
            // `try_state` gives `None` instead of panicking if the camera state is not registered yet.
            // Only the mascot window ("main") uses the camera (or, in a debug build, the debug window
            // while it is open); the settings window never asks for it.
            PermissionKind::Camera => match webview.try_state::<camera::Camera>() {
                Some(camera) if webview.label() == vision_debug::holder() && camera.permission_ok() => PermissionResponse::Default,
                _ => PermissionResponse::Deny,
            },
            // Microphone and every kind this app does not use (location, notifications, ...): refused.
            _ => PermissionResponse::Deny,
        })
        // `setup` runs once at startup. `|app|` is a closure (an inline anonymous function).
        .setup(|app| {
            let data_dir = data_dir::resolve(app)?;
            // `manage` stores a value that commands can later request as `State<...>`.
            app.manage(SettingsStore::open(data_dir.join("settings.json")));
            app.manage(click_through::HitRegions::default());
            app.manage(drag::DragState::default());
            app.manage(camera::Camera::new(&app.state::<SettingsStore>().get(), diary::Diary::new(data_dir.join("camera.log"))));
            // `BaseDirectory::Resource` is the folder next to the app where bundled files live.
            let guidelines = app.path().resolve("resources/guidelines.toml", BaseDirectory::Resource)?;
            let exercises = app.path().resolve("resources/exercises.toml", BaseDirectory::Resource)?;
            let overrides = app.state::<SettingsStore>().get().interval_overrides();
            app.manage(runtime::Runtime::open(&guidelines, &exercises, &data_dir.join("buddy.db"), overrides));
            place_window(app)?;
            click_through::start(app.handle());
            runtime::start(app.handle());
            camera::start(app.handle());
            tray::build(app.handle())?;
            // First start: the guide opens by itself, once. Finishing or skipping it saves `onboarding_done`.
            if !app.state::<SettingsStore>().get().onboarding_done {
                settings_window::open(app.handle(), true);
            }
            Ok(())
        })
        // `generate_context!` reads tauri.conf.json at compile time.
        .run(tauri::generate_context!())
        // `run` returns a `Result` (Ok or Err). `.expect` unwraps it or crashes with this message.
        // Fine at startup; elsewhere we'll propagate errors with `?` instead of crashing.
        .expect("error while running tauri application");
}
