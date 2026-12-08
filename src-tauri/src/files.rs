use std::path::Path;

use base64::{engine::general_purpose::STANDARD, Engine as _};
use tauri::AppHandle;

use crate::settings;

/// The image types that 3D Sage takes, and the type name the window needs to show each one.
pub const IMAGE_TYPES: [(&str, &str); 4] = [("png", "image/png"), ("jpg", "image/jpeg"), ("jpeg", "image/jpeg"), ("webp", "image/webp")];

/// The lower-case extension of an image file that 3D Sage takes.
pub fn image_extension(path: &Path) -> Option<&'static str> {
    let extension = path.extension()?.to_str()?.to_ascii_lowercase();
    IMAGE_TYPES.iter().find(|(known, _)| *known == extension).map(|(known, _)| *known)
}

/// Reads an image file as a data URL, so the window can show it.
#[tauri::command]
pub fn image_preview(path: String) -> Result<String, String> {
    let file = Path::new(&path);
    let extension = image_extension(file).ok_or_else(|| format!("{path} is not a PNG, JPEG or WebP image."))?;
    let mime = IMAGE_TYPES.iter().find(|(known, _)| *known == extension).map(|(_, mime)| *mime).unwrap_or("image/png");
    let bytes = std::fs::read(file).map_err(|error| format!("Could not read {path}: {error}"))?;
    Ok(format!("data:{mime};base64,{}", STANDARD.encode(bytes)))
}

/// Runs File Explorer with one raw argument, so a path with spaces stays one path.
fn run_explorer(argument: String) -> Result<(), String> {
    let mut command = std::process::Command::new("explorer");
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        command.raw_arg(argument);
    }
    #[cfg(not(windows))]
    command.arg(argument);
    command
        .spawn()
        .map(|_| ())
        .map_err(|error| format!("Could not open File Explorer: {error}"))
}

/// Opens the folder of an existing file in File Explorer, with the file selected.
#[tauri::command]
pub fn reveal_file(path: String) -> Result<(), String> {
    if !Path::new(&path).is_file() {
        return Err(format!("{path} no longer exists"));
    }
    run_explorer(format!("/select,\"{path}\""))
}

/// Opens the folder for finished models in File Explorer. It is made first if it is not there.
#[tauri::command]
pub fn open_output_folder(app: AppHandle) -> Result<(), String> {
    let folder = settings::output_folder(&app, &settings::load(&app))?;
    std::fs::create_dir_all(&folder).map_err(|error| format!("Could not make {}: {error}", folder.display()))?;
    run_explorer(format!("\"{}\"", folder.display()))
}

/// Writes an error from the webview to the app's error output, so crashes show in the dev log.
#[tauri::command]
pub fn log_frontend_error(message: String) {
    eprintln!("[3dsage] frontend error: {}", message.chars().take(4000).collect::<String>());
}

/// Returns the OS cursor position in physical pixels, for the window-control hover fix.
#[tauri::command]
pub fn cursor_position() -> (i32, i32) {
    #[cfg(windows)]
    {
        use windows::Win32::Foundation::POINT;
        use windows::Win32::UI::WindowsAndMessaging::GetCursorPos;
        let mut point = POINT { x: 0, y: 0 };
        unsafe {
            let _ = GetCursorPos(&mut point);
        }
        (point.x, point.y)
    }
    #[cfg(not(windows))]
    {
        (0, 0)
    }
}
