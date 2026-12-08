mod engine;
mod files;
mod settings;
mod updater;

use std::{path::Path, sync::Mutex};
use tauri::{Emitter, Manager, State};

/// An image that 3D Sage was started with (for example dropped on its shortcut); the window takes it once.
struct PendingImage(Mutex<Option<String>>);

/// The first argument that names an image file 3D Sage can take.
fn image_from_args(args: &[String], cwd: &str) -> Option<String> {
    args.iter().skip(1).find_map(|argument| {
        let path = Path::new(argument);
        files::image_extension(path)?;
        let resolved = if path.is_absolute() { path.to_path_buf() } else { Path::new(cwd).join(path) };
        Some(resolved.to_string_lossy().into_owned())
    })
}

#[tauri::command]
fn take_pending_image(state: State<'_, PendingImage>) -> Option<String> {
    state.0.lock().unwrap_or_else(|error| error.into_inner()).take()
}

fn restore_main_window(app: &tauri::AppHandle) {
    if let Some(main) = app.get_webview_window("main") {
        let _ = main.show();
        let _ = main.unminimize();
        let _ = main.set_focus();
    }
}

#[cfg_attr(mobile, tauri::mobile_entry_point)]
pub fn run() {
    let window_state_flags = tauri_plugin_window_state::StateFlags::SIZE
        | tauri_plugin_window_state::StateFlags::POSITION
        | tauri_plugin_window_state::StateFlags::MAXIMIZED
        | tauri_plugin_window_state::StateFlags::FULLSCREEN;

    let initial_args = std::env::args_os()
        .map(|argument| argument.to_string_lossy().into_owned())
        .collect::<Vec<_>>();
    let initial_cwd = std::env::current_dir().unwrap_or_default().to_string_lossy().into_owned();
    let initial_image = image_from_args(&initial_args, &initial_cwd);

    tauri::Builder::default()
        .plugin(tauri_plugin_single_instance::init(|app, args, cwd| {
            if let Some(path) = image_from_args(&args, &cwd) {
                let _ = app.emit("image-requested", path);
            }
            restore_main_window(app);
        }))
        .plugin(tauri_plugin_dialog::init())
        .plugin(
            tauri_plugin_window_state::Builder::default()
                .with_state_flags(window_state_flags)
                .build(),
        )
        .manage(PendingImage(Mutex::new(initial_image)))
        .manage(engine::Engine::default())
        .setup(|app| {
            restore_main_window(app.handle());
            Ok(())
        })
        .invoke_handler(tauri::generate_handler![
            engine::job_start,
            engine::job_cancel,
            files::image_preview,
            files::reveal_file,
            files::open_output_folder,
            files::cursor_position,
            files::log_frontend_error,
            settings::settings_get,
            settings::settings_set_comfy_folder,
            settings::settings_set_output_folder,
            take_pending_image,
            updater::check_for_update,
            updater::download_and_run_installer,
            updater::get_app_version
        ])
        .run(tauri::generate_context!())
        .expect("error while running 3D Sage");
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn finds_image_arguments_case_insensitively() {
        let args = vec!["3dsage.exe".into(), "Chair.PNG".into()];
        assert_eq!(image_from_args(&args, r"C:\Images"), Some(r"C:\Images\Chair.PNG".into()));
        let args = vec!["3dsage.exe".into(), r"D:\photo.jpg".into()];
        assert_eq!(image_from_args(&args, r"C:\Images"), Some(r"D:\photo.jpg".into()));
    }

    #[test]
    fn ignores_arguments_that_are_not_images() {
        let args = vec!["3dsage.exe".into(), "notes.txt".into()];
        assert_eq!(image_from_args(&args, r"C:\Images"), None);
    }
}
