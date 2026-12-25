#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod commands;
mod tool_server;

use tauri::Manager;

fn main() {
    // Claude Code starts this program again as its tool server.
    let mut args = std::env::args_os().skip(1);
    if args.next().is_some_and(|a| a == "--mcp") {
        if let Some(data_dir) = args.next() {
            let _ = tool_server::run(data_dir.into());
        }
        return;
    }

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
            commands::set_language,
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
            commands::assistant_ready,
            commands::assistant_send,
            commands::assistant_stop,
            commands::assistant_reset,
        ])
        .build(tauri::generate_context!())
        .expect("the app window could not be opened")
        .run(|app, event| {
            if let tauri::RunEvent::Exit = event {
                app.state::<commands::AppState>().stop_assistant();
            }
        });
}
