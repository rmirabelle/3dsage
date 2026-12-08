# 3D Sage repository instructions

## Release memory

- Read `docs/RELEASING.md` before changing installer configuration, preparing a
  release, or publishing.
- Preserve the shared XSage per-user installer contract. Do not switch to
  `perMachine` or Program Files unless the user explicitly reopens that product
  decision.
- Keep `src-tauri/installer.nsi`, the bundled `icons/icon.ico` resource, and the
  Windows GUI-subsystem attribute intact.
- `publish.ps1` builds and checks the installer; no manual installer check is
  needed. A local build is not authorization to publish. "Publish" from the
  user includes committing and pushing (the script pushes).
- Use `set-version.ps1` and `publish.ps1`; do not manually create release tags or
  GitHub releases.
- Inside those scripts, call `git`, `gh`, `npm`, and `cargo` only through the
  `Invoke-Native` helper (see `docs/RELEASING.md`).

## Development process

- Stop the dev app with `.\kill-dev.ps1` (tree-kills the app and the ComfyUI
  it started, and frees Vite port 14710).
- `tauri dev` builds and starts the app again after each Rust or workflow
  edit in `src-tauri`. That stops a model job that runs. Tell the user before
  such an edit while the dev app is open.
- The engine is the user's own ComfyUI, started hidden with no browser page
  (`src-tauri/src/engine.rs`). The user never opens the ComfyUI web page; do
  not ask for that. ComfyUI's input, output and temp folders are in the app's
  cache folder.
- The workflow is `src-tauri/workflows/pixal3d.json`, made by
  `tools/convert-workflow.py` from a workflow saved by ComfyUI. Do not edit the
  JSON by hand; see `docs/RELEASING.md`.
- The title bar holds only the icon, the name, the DEV badge and the window
  controls. All functions are in the menu bar (`src/components/MenuBar.tsx`).
