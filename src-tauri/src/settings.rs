use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};
use tauri::{AppHandle, Manager};

/// What 3D Sage keeps between runs, in `settings.json` in the app's config folder.
#[derive(Debug, Default, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct Settings {
    /// The ComfyUI portable folder: it holds `python_embeded` and `ComfyUI`.
    pub comfy_folder: Option<String>,
    /// Where finished models go. Empty: the "3D Sage" folder in Documents.
    pub output_folder: Option<String>,
}

/// The settings as the window shows them.
#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct SettingsView {
    comfy_folder: Option<String>,
    comfy_found: bool,
    output_folder: String,
}

fn settings_file(app: &AppHandle) -> Result<PathBuf, String> {
    app.path()
        .app_config_dir()
        .map(|dir| dir.join("settings.json"))
        .map_err(|error| format!("Could not find the settings folder: {error}"))
}

pub fn load(app: &AppHandle) -> Settings {
    settings_file(app)
        .ok()
        .and_then(|file| std::fs::read_to_string(file).ok())
        .and_then(|text| serde_json::from_str(&text).ok())
        .unwrap_or_default()
}

fn save(app: &AppHandle, settings: &Settings) -> Result<(), String> {
    let file = settings_file(app)?;
    if let Some(dir) = file.parent() {
        std::fs::create_dir_all(dir).map_err(|error| format!("Could not make {}: {error}", dir.display()))?;
    }
    let text = serde_json::to_string_pretty(settings).map_err(|error| error.to_string())?;
    std::fs::write(&file, text).map_err(|error| format!("Could not save {}: {error}", file.display()))
}

/// True for a ComfyUI portable folder: Python and ComfyUI's start script are both there.
fn is_comfy_root(folder: &Path) -> bool {
    folder.join("python_embeded").join("python.exe").is_file() && folder.join("ComfyUI").join("main.py").is_file()
}

/**
 * The ComfyUI portable folder for a folder the user chose. The user can
 * choose the portable folder itself or the `ComfyUI` folder inside it.
 */
fn find_comfy_root(folder: &Path) -> Option<PathBuf> {
    [Some(folder), folder.parent()]
        .into_iter()
        .flatten()
        .find(|candidate| is_comfy_root(candidate))
        .map(Path::to_path_buf)
}

/// The ComfyUI portable folder from the settings, if it is still there.
pub fn comfy_root(settings: &Settings) -> Option<PathBuf> {
    settings.comfy_folder.as_deref().and_then(|folder| find_comfy_root(Path::new(folder)))
}

/// The folder for finished models. It is not made here.
pub fn output_folder(app: &AppHandle, settings: &Settings) -> Result<PathBuf, String> {
    if let Some(folder) = settings.output_folder.as_deref().filter(|folder| !folder.trim().is_empty()) {
        return Ok(PathBuf::from(folder));
    }
    app.path()
        .document_dir()
        .map(|dir| dir.join("3D Sage"))
        .map_err(|error| format!("Could not find the Documents folder: {error}"))
}

fn view(app: &AppHandle, settings: &Settings) -> Result<SettingsView, String> {
    let root = comfy_root(settings);
    Ok(SettingsView {
        comfy_found: root.is_some(),
        comfy_folder: root.map(|root| root.to_string_lossy().into_owned()).or_else(|| settings.comfy_folder.clone()),
        output_folder: output_folder(app, settings)?.to_string_lossy().into_owned(),
    })
}

#[tauri::command]
pub fn settings_get(app: AppHandle) -> Result<SettingsView, String> {
    view(&app, &load(&app))
}

#[tauri::command]
pub fn settings_set_comfy_folder(app: AppHandle, folder: String) -> Result<SettingsView, String> {
    let root = find_comfy_root(Path::new(&folder)).ok_or_else(|| {
        format!("{folder} is not a ComfyUI portable folder. Choose the folder that contains \"python_embeded\" and \"ComfyUI\".")
    })?;
    let mut settings = load(&app);
    settings.comfy_folder = Some(root.to_string_lossy().into_owned());
    save(&app, &settings)?;
    view(&app, &settings)
}

#[tauri::command]
pub fn settings_set_output_folder(app: AppHandle, folder: String) -> Result<SettingsView, String> {
    if !Path::new(&folder).is_dir() {
        return Err(format!("{folder} is not a folder."));
    }
    let mut settings = load(&app);
    settings.output_folder = Some(folder);
    save(&app, &settings)?;
    view(&app, &settings)
}
