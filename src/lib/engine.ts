import { invoke } from "@tauri-apps/api/core";

/** The image types that 3D Sage takes (see `IMAGE_TYPES` in src-tauri/src/files.rs). */
export const IMAGE_EXTENSIONS = ["png", "jpg", "jpeg", "webp"];

/** The error text of a job that the user stopped (see `CANCELLED` in src-tauri/src/engine.rs). */
export const CANCELLED = "cancelled";

export type Settings = {
  /** The ComfyUI portable folder, or null when none is set. */
  comfyFolder: string | null;
  /** True when the folder still contains ComfyUI. */
  comfyFound: boolean;
  /** The folder for finished models. */
  outputFolder: string;
};

export type JobProgress = {
  /** The done part of the job, 0 to 1; null while the engine starts. */
  fraction: number | null;
  stage: string;
};

export const isImagePath = (path: string) => IMAGE_EXTENSIONS.includes(path.split(".").pop()?.toLowerCase() ?? "");

export const getSettings = () => invoke<Settings>("settings_get");
export const setComfyFolder = (folder: string) => invoke<Settings>("settings_set_comfy_folder", { folder });
export const setOutputFolder = (folder: string) => invoke<Settings>("settings_set_output_folder", { folder });
export const openOutputFolder = () => invoke<void>("open_output_folder");
export const revealFile = (path: string) => invoke<void>("reveal_file", { path });
export const imagePreview = (path: string) => invoke<string>("image_preview", { path });
export const takePendingImage = () => invoke<string | null>("take_pending_image");

/** Makes a model from an image; resolves with the path of the saved model file. */
export const startJob = (path: string) => invoke<{ modelPath: string }>("job_start", { path }).then((result) => result.modelPath);
export const cancelJob = () => invoke<void>("job_cancel");
