import { isTauri } from "@tauri-apps/api/core";
import { listen } from "@tauri-apps/api/event";
import { getCurrentWebview } from "@tauri-apps/api/webview";
import { getCurrentWindow } from "@tauri-apps/api/window";
import { open } from "@tauri-apps/plugin-dialog";
import {
  ArrowClockwise,
  CheckCircle,
  Cube,
  DownloadSimple,
  FolderOpen,
  FolderSimple,
  ImageSquare,
  Info,
  SignOut,
  WarningCircle,
  X
} from "@phosphor-icons/react";
import { useCallback, useEffect, useMemo, useRef, useState } from "react";
import { AboutDialog } from "./components/AboutDialog";
import { MenuBar, type Menu } from "./components/MenuBar";
import { TitleBar } from "./components/TitleBar";
import {
  CANCELLED,
  IMAGE_EXTENSIONS,
  cancelJob,
  getSettings,
  imagePreview,
  isImagePath,
  openOutputFolder,
  revealFile,
  setComfyFolder,
  setOutputFolder,
  startJob,
  takePendingImage,
  type JobProgress,
  type Settings
} from "./lib/engine";
import { checkForUpdate, getAppVersion, type UpdateInfo } from "./lib/updater";

/** What the work area shows. */
type Job =
  | { kind: "idle" }
  | { kind: "working"; imagePath: string; cancelling: boolean }
  | { kind: "done"; imagePath: string; modelPath: string }
  | { kind: "failed"; imagePath: string; message: string };

const fileName = (path: string) => path.split(/[\\/]/).pop() ?? path;

export default function App() {
  const [settings, setSettings] = useState<Settings | null>(null);
  const [job, setJob] = useState<Job>({ kind: "idle" });
  const [progress, setProgress] = useState<JobProgress>({ fraction: null, stage: "" });
  const [preview, setPreview] = useState<string | null>(null);
  const [dropTarget, setDropTarget] = useState(false);
  const [notice, setNotice] = useState<string | null>(null);
  const [version, setVersion] = useState("");
  const [updateInfo, setUpdateInfo] = useState<UpdateInfo | null>(null);
  const [about, setAbout] = useState<"closed" | "open" | "check">("closed");
  /** The job state for callbacks that must not go stale (drop events, shortcuts). */
  const jobRef = useRef(job);
  jobRef.current = job;

  useEffect(() => {
    if (!isTauri()) return;
    void getSettings().then(setSettings).catch((error) => setNotice(String(error)));
    void getAppVersion().then(setVersion).catch(() => { /* The About dialog shows a dash. */ });
    // A failed check at the start stays quiet; Help > Check for Updates shows the reason.
    void checkForUpdate().then(setUpdateInfo).catch(() => { /* Offline. */ });
    const unlisten = listen<JobProgress>("job-progress", (event) => setProgress(event.payload));
    return () => { void unlisten.then((stop) => stop()); };
  }, []);

  /** Asks for the ComfyUI folder; returns the new settings, or null if the user did not choose one. */
  const chooseComfyFolder = useCallback(async (): Promise<Settings | null> => {
    const folder = await open({ directory: true, title: "Choose the ComfyUI folder (it contains python_embeded and ComfyUI)" });
    if (typeof folder !== "string") return null;
    try {
      const next = await setComfyFolder(folder);
      setSettings(next);
      setNotice(null);
      return next;
    } catch (error) {
      setNotice(String(error));
      return null;
    }
  }, []);

  const chooseOutputFolder = useCallback(async () => {
    const folder = await open({ directory: true, title: "Choose the folder for finished models" });
    if (typeof folder !== "string") return;
    try {
      setSettings(await setOutputFolder(folder));
      setNotice(null);
    } catch (error) {
      setNotice(String(error));
    }
  }, []);

  /** Makes a model from an image file. While a model is in work, a new image is not taken. */
  const createModel = useCallback(async (imagePath: string) => {
    if (jobRef.current.kind === "working") {
      setNotice("3D Sage makes one model at a time. Wait until this one is done, or cancel it.");
      return;
    }
    if (!isImagePath(imagePath)) {
      setNotice(`${fileName(imagePath)} is not a PNG, JPEG or WebP image.`);
      return;
    }
    setNotice(null);
    let current = await getSettings();
    setSettings(current);
    if (!current.comfyFound) {
      const chosen = await chooseComfyFolder();
      if (!chosen?.comfyFound) return;
      current = chosen;
    }
    setPreview(null);
    setProgress({ fraction: null, stage: "Starting the engine" });
    setJob({ kind: "working", imagePath, cancelling: false });
    void imagePreview(imagePath).then(setPreview).catch(() => { /* The job reports an unreadable file. */ });
    try {
      const modelPath = await startJob(imagePath);
      setJob({ kind: "done", imagePath, modelPath });
    } catch (error) {
      const message = String(error);
      setJob(message === CANCELLED ? { kind: "idle" } : { kind: "failed", imagePath, message });
    }
  }, [chooseComfyFolder]);

  const addImage = useCallback(async () => {
    const path = await open({ multiple: false, title: "Add an image", filters: [{ name: "Images", extensions: IMAGE_EXTENSIONS }] });
    if (typeof path === "string") void createModel(path);
  }, [createModel]);

  const cancel = useCallback(() => {
    setJob((current) => current.kind === "working" ? { ...current, cancelling: true } : current);
    void cancelJob();
  }, []);

  /** Images dropped on the window, and an image the app was started with. */
  useEffect(() => {
    if (!isTauri()) return;
    const stopDrop = getCurrentWebview().onDragDropEvent((event) => {
      if (event.payload.type === "enter" || event.payload.type === "over") {
        setDropTarget(true);
      } else if (event.payload.type === "leave") {
        setDropTarget(false);
      } else {
        setDropTarget(false);
        const image = event.payload.paths.find(isImagePath);
        if (image) void createModel(image);
        else if (event.payload.paths.length) setNotice("Drop a PNG, JPEG or WebP image.");
      }
    });
    const stopRequest = listen<string>("image-requested", (event) => void createModel(event.payload));
    void takePendingImage().then((path) => { if (path) void createModel(path); });
    return () => {
      void stopDrop.then((stop) => stop());
      void stopRequest.then((stop) => stop());
    };
  }, [createModel]);

  useEffect(() => {
    const onKeyDown = (event: KeyboardEvent) => {
      if (!event.ctrlKey || event.altKey || event.shiftKey) return;
      const key = event.key.toLowerCase();
      if (key === "o") {
        event.preventDefault();
        void addImage();
      } else if (key === "e") {
        event.preventDefault();
        void openOutputFolder().catch((error) => setNotice(String(error)));
      }
    };
    window.addEventListener("keydown", onKeyDown);
    return () => window.removeEventListener("keydown", onKeyDown);
  }, [addImage]);

  const working = job.kind === "working";
  const menus = useMemo<Menu[]>(() => [
    {
      id: "file",
      label: "File",
      items: [
        { label: "Add Image…", icon: <ImageSquare size={15} />, shortcut: "Ctrl+O", disabled: working, run: () => void addImage() },
        { label: "Open Output Folder", icon: <FolderOpen size={15} />, shortcut: "Ctrl+E", run: () => void openOutputFolder().catch((error) => setNotice(String(error))) },
        "separator",
        { label: "Set Output Folder…", icon: <FolderSimple size={15} />, run: () => void chooseOutputFolder() },
        { label: "Set ComfyUI Folder…", icon: <Cube size={15} />, disabled: working, run: () => void chooseComfyFolder() },
        "separator",
        { label: "Exit", icon: <SignOut size={15} />, shortcut: "Alt+F4", run: () => void getCurrentWindow().close() }
      ]
    },
    {
      id: "help",
      label: "Help",
      items: [
        { label: "Check for Updates…", icon: <ArrowClockwise size={15} />, run: () => setAbout("check") },
        { label: "About 3D Sage", icon: <Info size={15} />, run: () => setAbout("open") }
      ]
    }
  ], [working, addImage, chooseOutputFolder, chooseComfyFolder]);

  const percent = progress.fraction === null ? null : Math.round(progress.fraction * 100);

  return (
    <div className="app-shell">
      <TitleBar />
      <MenuBar
        menus={menus}
        end={updateInfo && (
          <button className="update-notice" onClick={() => setAbout("open")}>
            <DownloadSimple size={13} weight="bold" /> Version {updateInfo.latestVersion} is available
          </button>
        )}
      />
      <main className="work-area">
        {notice && (
          <div className="notice" role="alert">
            <WarningCircle size={16} weight="fill" />
            <span>{notice}</span>
            <button aria-label="Close this message" onClick={() => setNotice(null)}><X size={14} /></button>
          </div>
        )}

        {job.kind === "idle" && (
          <button className={`drop-zone ${dropTarget ? "target" : ""}`} onClick={() => void addImage()}>
            <img src="/app-icon.png" alt="" />
            <strong>Drop an image here</strong>
            <span>or click to add one. 3D Sage makes a 3D model with textures, ready for Blender.</span>
            <small>PNG, JPEG or WebP. One object on a plain background gives the best result.</small>
          </button>
        )}

        {job.kind !== "idle" && (
          <section className={`job ${dropTarget && !working ? "target" : ""}`}>
            <div className="job-image">
              {preview ? <img src={preview} alt="" /> : <ImageSquare size={48} weight="duotone" />}
            </div>
            <div className="job-name">{fileName(job.imagePath)}</div>

            {job.kind === "working" && (
              <div className="job-status">
                <div className={`progress ${percent === null ? "unknown" : ""}`}>
                  <i style={{ width: `${percent ?? 30}%` }} />
                </div>
                <div className="progress-text">
                  <span>{job.cancelling ? "Stopping" : progress.stage}</span>
                  {percent !== null && !job.cancelling && <b>{percent}%</b>}
                </div>
                <button className="button secondary" disabled={job.cancelling} onClick={cancel}>Cancel</button>
              </div>
            )}

            {job.kind === "done" && (
              <div className="job-status">
                <div className="job-result success"><CheckCircle size={18} weight="fill" /> The model is ready.</div>
                <div className="job-path">{job.modelPath}</div>
                <div className="job-actions">
                  <button className="button primary" onClick={() => void revealFile(job.modelPath).catch((error) => setNotice(String(error)))}>
                    <FolderOpen size={16} weight="bold" /> Show in Folder
                  </button>
                  <button className="button secondary" onClick={() => void addImage()}>
                    <ImageSquare size={16} /> Add Another Image
                  </button>
                </div>
                <small>In Blender: File &gt; Import &gt; glTF 2.0 (.glb). You can also drop a new image here.</small>
              </div>
            )}

            {job.kind === "failed" && (
              <div className="job-status">
                <div className="job-result error"><WarningCircle size={18} weight="fill" /> 3D Sage could not make the model.</div>
                <pre className="job-error">{job.message}</pre>
                <div className="job-actions">
                  <button className="button primary" onClick={() => void createModel(job.imagePath)}>
                    <ArrowClockwise size={16} weight="bold" /> Try Again
                  </button>
                  <button className="button secondary" onClick={() => void addImage()}>
                    <ImageSquare size={16} /> Add Another Image
                  </button>
                </div>
              </div>
            )}
          </section>
        )}
      </main>
      <footer className="status-bar">
        <span>Models go to</span>
        <button onClick={() => void openOutputFolder().catch((error) => setNotice(String(error)))}>{settings?.outputFolder ?? "…"}</button>
      </footer>
      {about !== "closed" && (
        <AboutDialog
          version={version}
          initialUpdateInfo={updateInfo}
          checkOnOpen={about === "check"}
          onClose={() => setAbout("closed")}
        />
      )}
    </div>
  );
}
