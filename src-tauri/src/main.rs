#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod commands;

use tauri::Manager;

fn main() {
    tauri::Builder::default()
        .setup(|app| {
            let path = app.path().app_data_dir()?.join("settings.json");
            app.manage(commands::AppState::load(path)?);
            Ok(())
        })
        .invoke_handler(tauri::generate_handler![
            commands::get_settings,
            commands::save_connection,
            commands::set_theme,
            commands::set_in_use,
            commands::connect,
            commands::read_status,
            commands::read_apps,
            commands::read_app_memory,
            commands::run_action,
            commands::undo_action,
            commands::read_animation,
            commands::read_returned_apps,
            commands::read_history,
        ])
        .run(tauri::generate_context!())
        .expect("the app window could not be opened");
}
