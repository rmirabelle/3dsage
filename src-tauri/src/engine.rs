/**
 * The engine: a hidden ComfyUI that 3D Sage starts itself, with no browser
 * page. A job uploads one image, runs the Pixal3D workflow
 * (`workflows/pixal3d.json`, made by `tools/convert-workflow.py`), and moves
 * the finished GLB file to the output folder.
 *
 * ComfyUI reads the user's own models in place. Its input, output and temp
 * folders are in 3D Sage's cache folder, so nothing goes into the user's
 * ComfyUI folders.
 */
use std::{
    collections::VecDeque,
    path::{Path, PathBuf},
    process::{Child, Command, Stdio},
    sync::{
        atomic::{AtomicBool, Ordering},
        Arc, Mutex,
    },
    time::{Duration, Instant, SystemTime, UNIX_EPOCH},
};

use futures_util::StreamExt;
use serde::Serialize;
use serde_json::{json, Value};
use tauri::{AppHandle, Emitter, Manager, State};
use tokio_tungstenite::tungstenite::Message;

use crate::{files, settings};

const WORKFLOW: &str = include_str!("../workflows/pixal3d.json");
/// The error text of a job that the user stopped. The window shows no error for it.
const CANCELLED: &str = "cancelled";
/// ComfyUI loads PyTorch and its nodes before it answers; a cold start can take a minute or more.
const START_TIMEOUT: Duration = Duration::from_secs(300);
const LOG_LINES: usize = 60;

type Log = Arc<Mutex<VecDeque<String>>>;

struct Server {
    child: Child,
    port: u16,
    root: PathBuf,
    log: Log,
}

/// The hidden ComfyUI and the state of the job that uses it. One job runs at a time.
#[derive(Clone, Default)]
pub struct Engine {
    server: Arc<tokio::sync::Mutex<Option<Server>>>,
    busy: Arc<AtomicBool>,
    cancelled: Arc<AtomicBool>,
    /// The engine's port while a job runs, so Cancel can reach the engine without waiting for the job.
    port: Arc<Mutex<Option<u16>>>,
}

/// The engine's own folders, in 3D Sage's cache folder.
struct WorkDirs {
    input: PathBuf,
    output: PathBuf,
    temp: PathBuf,
}

impl WorkDirs {
    fn create(app: &AppHandle) -> Result<Self, String> {
        let base = app
            .path()
            .app_cache_dir()
            .map_err(|error| format!("Could not find the cache folder: {error}"))?
            .join("engine");
        let dirs = Self { input: base.join("input"), output: base.join("output"), temp: base.join("temp") };
        for dir in [&dirs.input, &dirs.output, &dirs.temp] {
            std::fs::create_dir_all(dir).map_err(|error| format!("Could not make {}: {error}", dir.display()))?;
        }
        Ok(dirs)
    }
}

/// What the window shows while a job runs.
#[derive(Clone, Serialize)]
struct Progress {
    /// The done part of the job, 0 to 1. `None` while the amount is not known (the engine starts).
    fraction: Option<f64>,
    stage: String,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct JobResult {
    model_path: String,
}

fn emit(app: &AppHandle, fraction: Option<f64>, stage: impl Into<String>) {
    let _ = app.emit("job-progress", Progress { fraction, stage: stage.into() });
}

fn millis_now() -> u128 {
    SystemTime::now().duration_since(UNIX_EPOCH).map(|time| time.as_millis()).unwrap_or(0)
}

fn free_port() -> Result<u16, String> {
    std::net::TcpListener::bind(("127.0.0.1", 0))
        .and_then(|listener| listener.local_addr())
        .map(|address| address.port())
        .map_err(|error| format!("Could not find a free port for the engine: {error}"))
}

/// Keeps the engine's last output lines; the pipes must be read, or the engine stops when they fill.
fn pump(stream: impl std::io::Read + Send + 'static, log: Log) {
    std::thread::spawn(move || {
        use std::io::BufRead;
        for line in std::io::BufReader::new(stream).lines().map_while(Result::ok) {
            let mut log = log.lock().unwrap_or_else(|error| error.into_inner());
            if log.len() == LOG_LINES {
                log.pop_front();
            }
            log.push_back(line);
        }
    });
}

fn log_tail(log: &Log) -> String {
    let log = log.lock().unwrap_or_else(|error| error.into_inner());
    let lines = log.iter().rev().take(12).rev().cloned().collect::<Vec<_>>();
    if lines.is_empty() {
        "The engine printed nothing.".into()
    } else {
        lines.join("\n")
    }
}

/// Puts the engine in a job object that Windows closes with 3D Sage, so the engine never outlives the app.
#[cfg(windows)]
fn stop_with_app(child: &Child) {
    use std::os::windows::io::AsRawHandle;
    use std::sync::OnceLock;
    use windows::Win32::{Foundation::HANDLE, System::JobObjects::*};

    static JOB: OnceLock<Option<usize>> = OnceLock::new();
    let job = JOB.get_or_init(|| unsafe {
        let job = CreateJobObjectW(None, windows::core::PCWSTR::null()).ok()?;
        let mut info = JOBOBJECT_EXTENDED_LIMIT_INFORMATION::default();
        info.BasicLimitInformation.LimitFlags = JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE;
        SetInformationJobObject(
            job,
            JobObjectExtendedLimitInformation,
            &info as *const _ as *const std::ffi::c_void,
            std::mem::size_of::<JOBOBJECT_EXTENDED_LIMIT_INFORMATION>() as u32,
        )
        .ok()?;
        Some(job.0 as usize)
    });
    if let Some(job) = job {
        unsafe {
            let _ = AssignProcessToJobObject(HANDLE(*job as *mut _), HANDLE(child.as_raw_handle()));
        }
    }
}

/**
 * Starts ComfyUI hidden: no console window and no browser page
 * (`--disable-auto-launch`). It listens only on this computer, on a free
 * port. Custom nodes are not loaded: the workflow uses only ComfyUI's own
 * nodes, and the start is faster without them.
 */
fn spawn_server(root: &Path, dirs: &WorkDirs) -> Result<Server, String> {
    let port = free_port()?;
    let mut command = Command::new(root.join("python_embeded").join("python.exe"));
    command
        .current_dir(root)
        .args(["-s", "ComfyUI\\main.py", "--disable-auto-launch", "--disable-all-custom-nodes"])
        .args(["--listen", "127.0.0.1", "--port", &port.to_string()])
        .arg("--input-directory")
        .arg(&dirs.input)
        .arg("--output-directory")
        .arg(&dirs.output)
        .arg("--temp-directory")
        .arg(&dirs.temp)
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        const CREATE_NO_WINDOW: u32 = 0x0800_0000;
        command.creation_flags(CREATE_NO_WINDOW);
    }
    let mut child = command.spawn().map_err(|error| format!("Could not start ComfyUI: {error}"))?;
    #[cfg(windows)]
    stop_with_app(&child);
    let log: Log = Arc::default();
    if let Some(stdout) = child.stdout.take() {
        pump(stdout, log.clone());
    }
    if let Some(stderr) = child.stderr.take() {
        pump(stderr, log.clone());
    }
    Ok(Server { child, port, root: root.to_path_buf(), log })
}

fn exited(server: &mut Server) -> bool {
    !matches!(server.child.try_wait(), Ok(None))
}

/// Makes sure the engine runs and answers, and returns its port.
async fn ensure_started(
    app: &AppHandle,
    engine: &Engine,
    slot: &mut Option<Server>,
    root: &Path,
    dirs: &WorkDirs,
    client: &reqwest::Client,
) -> Result<u16, String> {
    let usable = slot.as_mut().is_some_and(|server| server.root == root && !exited(server));
    if !usable {
        if let Some(mut old) = slot.take() {
            let _ = old.child.kill();
        }
        *slot = Some(spawn_server(root, dirs)?);
    }
    let server = slot.as_mut().expect("the engine was just started");
    let port = server.port;
    *engine.port.lock().unwrap_or_else(|error| error.into_inner()) = Some(port);
    let url = format!("http://127.0.0.1:{port}/system_stats");
    let started = Instant::now();
    loop {
        if engine.cancelled.load(Ordering::SeqCst) {
            return Err(CANCELLED.into());
        }
        if exited(server) {
            let tail = log_tail(&server.log);
            *slot = None;
            return Err(format!("ComfyUI stopped while it started.\n{tail}"));
        }
        let answer = client.get(&url).timeout(Duration::from_secs(2)).send().await;
        if answer.is_ok_and(|response| response.status().is_success()) {
            return Ok(port);
        }
        if started.elapsed() > START_TIMEOUT {
            return Err(format!("ComfyUI did not answer after {} seconds.\n{}", START_TIMEOUT.as_secs(), log_tail(&server.log)));
        }
        emit(app, None, "Starting the engine");
        tokio::time::sleep(Duration::from_millis(500)).await;
    }
}

/// What the window shows while a node of the workflow runs.
fn stage_label(class_type: &str) -> &'static str {
    match class_type {
        "LoadImage" | "ImageCropToMask" | "PreviewImage" | "MaskPreview" => "Preparing the image",
        "LoadBackgroundRemovalModel" | "RemoveBackground" => "Removing the background",
        "LoadMoGeModel" | "MoGeInference" | "MoGeGeometryToFOV" => "Estimating the camera",
        "UNETLoader" | "VAELoader" | "CLIPVisionLoader" => "Loading the model",
        "Pixal3DConditioning" | "Trellis2Conditioning" => "Reading the image",
        "KSampler" | "Trellis2ShapeStage" | "Trellis2UpsampleStage" | "Trellis2TextureStage" | "VaeDecodeStructureTrellis2"
        | "VaeDecodeShapeTrellis" | "VaeDecodeTextureTrellis" => "Generating the shape and colors",
        "GetMeshInfo" | "RemeshMesh" | "DecimateMesh" | "MeshSmoothNormals" | "UnwrapMesh" => "Building the mesh",
        "BakeTextureFromVoxel" | "BakeNormalMapFromMesh" | "BakeAmbientOcclusion" | "ApplyTextureToMesh" => "Baking the textures",
        "MeshToFile3D" | "Save3DAdvanced" => "Saving the model",
        _ => "Working",
    }
}

/// The reason ComfyUI gave when it did not accept the workflow (for example a model file that is missing).
fn refusal_text(body: &str) -> String {
    let Ok(value) = serde_json::from_str::<Value>(body) else {
        return body.chars().take(600).collect();
    };
    let mut lines = Vec::new();
    if let Some(message) = value["error"]["message"].as_str() {
        lines.push(message.to_string());
    }
    if let Some(nodes) = value["node_errors"].as_object() {
        for node in nodes.values() {
            let class_type = node["class_type"].as_str().unwrap_or("node");
            for error in node["errors"].as_array().into_iter().flatten() {
                let message = error["message"].as_str().unwrap_or("");
                let details = error["details"].as_str().unwrap_or("");
                lines.push(format!("{class_type}: {message} {details}").trim().to_string());
            }
        }
    }
    if lines.is_empty() {
        body.chars().take(600).collect()
    } else {
        lines.join("\n")
    }
}

/// The workflow for one job: it reads the uploaded image and saves under the job's own name.
fn job_prompt(image_name: &str, save_prefix: &str) -> Result<Value, String> {
    let mut prompt: Value = serde_json::from_str(WORKFLOW).map_err(|error| format!("The workflow is not valid: {error}"))?;
    let nodes = prompt.as_object_mut().ok_or("The workflow is not valid.")?;
    for node in nodes.values_mut() {
        match node["class_type"].as_str() {
            Some("LoadImage") => node["inputs"]["image"] = json!(image_name),
            Some("Save3DAdvanced") => node["inputs"]["filename_prefix"] = json!(save_prefix),
            _ => {}
        }
    }
    Ok(prompt)
}

/// A file path in `folder` for `stem` that does not exist yet: "name.glb", then "name (2).glb", and so on.
fn free_path(folder: &Path, stem: &str, extension: &str) -> PathBuf {
    let first = folder.join(format!("{stem}.{extension}"));
    if !first.exists() {
        return first;
    }
    (2..)
        .map(|number| folder.join(format!("{stem} ({number}).{extension}")))
        .find(|path| !path.exists())
        .expect("a free file name")
}

/// Moves a file, also to another drive (where a rename does not work).
fn move_file(from: &Path, to: &Path) -> Result<(), String> {
    if std::fs::rename(from, to).is_ok() {
        return Ok(());
    }
    std::fs::copy(from, to).map_err(|error| format!("Could not save {}: {error}", to.display()))?;
    let _ = std::fs::remove_file(from);
    Ok(())
}

/**
 * The model file a finished job saved, from ComfyUI's record of the job.
 * ComfyUI writes that record a moment after it reports the job as done, so
 * the record is asked for again until it is there.
 */
async fn saved_model(client: &reqwest::Client, base: &str, prompt_id: &str, dirs: &WorkDirs) -> Result<PathBuf, String> {
    let mut history = Value::Null;
    for _ in 0..40 {
        history = client
            .get(format!("{base}/history/{prompt_id}"))
            .send()
            .await
            .map_err(|error| format!("Could not read the result: {error}"))?
            .json()
            .await
            .map_err(|error| format!("Could not read the result: {error}"))?;
        if history[prompt_id]["outputs"].is_object() {
            break;
        }
        tokio::time::sleep(Duration::from_millis(250)).await;
    }
    let outputs = history[prompt_id]["outputs"].as_object().ok_or("The engine saved no model.")?;
    let saved = outputs
        .values()
        .filter_map(|output| output["3d"].as_array())
        .flatten()
        .next()
        .ok_or("The engine saved no model.")?;
    let filename = saved["filename"].as_str().ok_or("The engine saved no model.")?;
    let subfolder = saved["subfolder"].as_str().unwrap_or("");
    Ok(dirs.output.join(subfolder).join(filename))
}

/// Watches the engine's messages until the job ends.
async fn follow_job(
    app: &AppHandle,
    engine: &Engine,
    server: &mut Server,
    socket: &mut (impl futures_util::Stream<Item = Result<Message, tokio_tungstenite::tungstenite::Error>> + Unpin),
    prompt: &Value,
    prompt_id: &str,
) -> Result<(), String> {
    let total = prompt.as_object().map(|nodes| nodes.len()).unwrap_or(1).max(1) as f64;
    // Nodes that started or that the engine did not need to run again.
    let mut started = 0_f64;
    let mut stage = "Working";
    loop {
        let message = match tokio::time::timeout(Duration::from_secs(1), socket.next()).await {
            Err(_) => {
                if exited(server) {
                    return Err(format!("ComfyUI stopped during the job.\n{}", log_tail(&server.log)));
                }
                continue;
            }
            Ok(None) | Ok(Some(Err(_))) => {
                if engine.cancelled.load(Ordering::SeqCst) {
                    return Err(CANCELLED.into());
                }
                return Err(format!("The connection to ComfyUI closed during the job.\n{}", log_tail(&server.log)));
            }
            Ok(Some(Ok(message))) => message,
        };
        let Message::Text(text) = message else { continue };
        let Ok(event) = serde_json::from_str::<Value>(text.as_str()) else { continue };
        let data = &event["data"];
        if data["prompt_id"].as_str().is_some_and(|id| id != prompt_id) {
            continue;
        }
        match event["type"].as_str().unwrap_or("") {
            "execution_cached" => {
                started += data["nodes"].as_array().map(|nodes| nodes.len()).unwrap_or(0) as f64;
            }
            "executing" => {
                let Some(node) = data["node"].as_str() else { return Ok(()) };
                stage = stage_label(prompt[node]["class_type"].as_str().unwrap_or(""));
                emit(app, Some((started / total).min(0.99)), stage);
                started += 1.0;
            }
            "progress" => {
                let value = data["value"].as_f64().unwrap_or(0.0);
                let max = data["max"].as_f64().unwrap_or(1.0).max(1.0);
                let fraction = ((started - 1.0).max(0.0) + value / max) / total;
                emit(app, Some(fraction.min(0.99)), format!("{stage} (step {value:.0} of {max:.0})"));
            }
            "execution_success" => return Ok(()),
            "execution_interrupted" => return Err(CANCELLED.into()),
            "execution_error" => {
                let node = data["node_type"].as_str().unwrap_or("A node");
                let message = data["exception_message"].as_str().unwrap_or("stopped with an error");
                return Err(format!("{node}: {}", message.trim()));
            }
            _ => {}
        }
    }
}

async fn run_job(app: &AppHandle, engine: &Engine, image: &Path) -> Result<JobResult, String> {
    let extension = files::image_extension(image).ok_or_else(|| format!("{} is not a PNG, JPEG or WebP image.", image.display()))?;
    let current = settings::load(app);
    let root = settings::comfy_root(&current).ok_or("3D Sage does not know where ComfyUI is. Use File > Set ComfyUI Folder.")?;
    let output_folder = settings::output_folder(app, &current)?;
    std::fs::create_dir_all(&output_folder).map_err(|error| format!("Could not make {}: {error}", output_folder.display()))?;
    let dirs = WorkDirs::create(app)?;
    let client = reqwest::Client::new();

    emit(app, None, "Starting the engine");
    let mut slot = engine.server.lock().await;
    let port = ensure_started(app, engine, &mut slot, &root, &dirs, &client).await?;
    let server = slot.as_mut().expect("the engine runs");
    let base = format!("http://127.0.0.1:{port}");
    let job = format!("job-{}", millis_now());

    emit(app, Some(0.0), "Preparing the image");
    let bytes = tokio::fs::read(image).await.map_err(|error| format!("Could not read {}: {error}", image.display()))?;
    let upload_name = format!("{job}.{extension}");
    let form = reqwest::multipart::Form::new()
        .part("image", reqwest::multipart::Part::bytes(bytes).file_name(upload_name.clone()))
        .text("overwrite", "true");
    let uploaded: Value = client
        .post(format!("{base}/upload/image"))
        .multipart(form)
        .send()
        .await
        .and_then(|response| response.error_for_status())
        .map_err(|error| format!("Could not send the image to the engine: {error}"))?
        .json()
        .await
        .map_err(|error| format!("Could not send the image to the engine: {error}"))?;
    let image_name = uploaded["name"].as_str().unwrap_or(&upload_name).to_string();
    let uploaded_file = dirs.input.join(&image_name);

    let prompt = job_prompt(&image_name, &job)?;
    let (mut socket, _) = tokio_tungstenite::connect_async(format!("ws://127.0.0.1:{port}/ws?clientId={job}"))
        .await
        .map_err(|error| format!("Could not connect to the engine: {error}"))?;
    let response = client
        .post(format!("{base}/prompt"))
        .json(&json!({ "prompt": prompt, "client_id": job }))
        .send()
        .await
        .map_err(|error| format!("Could not start the job: {error}"))?;
    let accepted = response.status().is_success();
    let body = response.text().await.unwrap_or_default();
    if !accepted {
        let _ = std::fs::remove_file(&uploaded_file);
        return Err(format!("ComfyUI did not accept the job.\n{}", refusal_text(&body)));
    }
    let answer = serde_json::from_str::<Value>(&body).unwrap_or(Value::Null);
    let prompt_id = answer["prompt_id"].as_str().map(str::to_string).ok_or("ComfyUI gave no job number.")?;
    // ComfyUI accepts a job when only a part of the workflow is valid; a refused node means no model, so the job stops.
    if answer["node_errors"].as_object().is_some_and(|errors| !errors.is_empty()) {
        let _ = client.post(format!("{base}/interrupt")).send().await;
        let _ = client.post(format!("{base}/queue")).json(&json!({ "delete": [prompt_id] })).send().await;
        let _ = std::fs::remove_file(&uploaded_file);
        return Err(format!("ComfyUI did not accept a part of the workflow.\n{}", refusal_text(&body)));
    }

    let outcome = follow_job(app, engine, server, &mut socket, &prompt, &prompt_id).await;
    let _ = std::fs::remove_file(&uploaded_file);
    // The models leave the GPU memory after each job, so other programs can use it; the next job loads them again.
    let _ = client
        .post(format!("{base}/free"))
        .json(&json!({ "unload_models": true, "free_memory": true }))
        .send()
        .await;
    outcome?;

    emit(app, Some(0.99), "Saving the model");
    let saved = saved_model(&client, &base, &prompt_id, &dirs).await?;
    let stem = image.file_stem().and_then(|stem| stem.to_str()).unwrap_or("model");
    let saved_extension = saved.extension().and_then(|extension| extension.to_str()).unwrap_or("glb").to_string();
    let target = free_path(&output_folder, stem, &saved_extension);
    move_file(&saved, &target)?;
    emit(app, Some(1.0), "Done");
    Ok(JobResult { model_path: target.to_string_lossy().into_owned() })
}

/// Makes a 3D model from one image. It returns when the model is saved; `job-progress` events tell the progress.
#[tauri::command]
pub async fn job_start(app: AppHandle, engine: State<'_, Engine>, path: String) -> Result<JobResult, String> {
    let engine = engine.inner().clone();
    if engine.busy.swap(true, Ordering::SeqCst) {
        return Err("3D Sage already makes a model. Wait until it is done, or cancel it.".into());
    }
    engine.cancelled.store(false, Ordering::SeqCst);
    let result = run_job(&app, &engine, Path::new(&path)).await;
    *engine.port.lock().unwrap_or_else(|error| error.into_inner()) = None;
    engine.busy.store(false, Ordering::SeqCst);
    result
}

/// Stops the job that runs. `job_start` then returns the error "cancelled".
#[tauri::command]
pub async fn job_cancel(engine: State<'_, Engine>) -> Result<(), String> {
    let engine = engine.inner().clone();
    if !engine.busy.load(Ordering::SeqCst) {
        return Ok(());
    }
    engine.cancelled.store(true, Ordering::SeqCst);
    let port = *engine.port.lock().unwrap_or_else(|error| error.into_inner());
    if let Some(port) = port {
        let _ = reqwest::Client::new()
            .post(format!("http://127.0.0.1:{port}/interrupt"))
            .timeout(Duration::from_secs(5))
            .send()
            .await;
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_workflow_has_one_image_input_and_one_model_output() {
        let prompt = job_prompt("job-1.png", "job-1").expect("a valid workflow");
        let nodes = prompt.as_object().expect("nodes");
        let images = nodes.values().filter(|node| node["class_type"] == "LoadImage").collect::<Vec<_>>();
        let saves = nodes.values().filter(|node| node["class_type"] == "Save3DAdvanced").collect::<Vec<_>>();
        assert_eq!(images.len(), 1);
        assert_eq!(saves.len(), 1);
        assert_eq!(images[0]["inputs"]["image"], "job-1.png");
        assert_eq!(saves[0]["inputs"]["filename_prefix"], "job-1");
    }

    #[test]
    fn reads_the_reason_of_a_refused_job() {
        let body = r#"{"error":{"message":"Prompt outputs failed validation"},"node_errors":{"319":{"class_type":"UNETLoader","errors":[{"message":"Value not in list","details":"unet_name: 'pixal3d.safetensors'"}]}}}"#;
        let text = refusal_text(body);
        assert!(text.contains("Prompt outputs failed validation"));
        assert!(text.contains("UNETLoader: Value not in list unet_name: 'pixal3d.safetensors'"));
    }
}
