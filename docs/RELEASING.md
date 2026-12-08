# 3D Sage release playbook

This is the durable source of truth for building, testing, and publishing 3D Sage.
Do not publish directly from memory or bypass `publish.ps1`.

## Windows installer contract

3D Sage follows the shared XSage installer protocol used by DB Sage, Image Sage and
the other XSage desktop applications:

- Installation is **per-user** (`currentUser`), under the user's local application
  data. Do not change it to `perMachine` or Program Files without an explicit new
  product decision and a full installer migration plan.
- `src-tauri/installer.nsi` is the shared custom XSage NSIS template.
- `src-tauri/icons/icon.ico` must be both the bundle icon and a bundled resource.
- The installer copies the icon to
  `C:\Users\Public\${PRODUCTNAME}\icon.ico`, then assigns that explicit path and
  the AppUserModelId to Start Menu and optional desktop shortcuts. Explorer does
  not reliably expand an environment-variable icon path in shortcut metadata.
- Release builds use the Windows GUI PE subsystem. The release executable must
  never open a console window.
- The installer template is copied from Image Sage. That copy is IconSage's
  template (`D:/Code/IconSage/src-tauri/installer.nsi`) with one change, the
  same as DB Sage's: in passive mode (`/P`), `PageLeaveReinstall` takes the
  first choice (uninstall the old version, keep app data) without showing the
  page.
- In-app updates exit 3D Sage, then run setup with `/P /R`: no setup pages,
  and the app starts again when the install finishes. Passive mode still
  creates the Start Menu and desktop shortcuts with the explicit icon path.
- No key or token is embedded in the binary.

`publish.ps1` validates these rules before it creates a tag and validates the
generated executable and NSIS script again after the release build.

## Names

Cargo does not accept a package name that starts with a digit, so the crate is
`sage3d`. `mainBinaryName` in `tauri.conf.json` renames the release exe to
`3dsage.exe`. A dev build runs as `sage3d.exe`. The product name is `3DSage`,
so the installer is `3DSage_<version>_x64-setup.exe`.

## Icons

The icons come from `icon-pack.zip` in the project folder (not kept in Git):

- `windows/icon.ico` goes to `src-tauri/icons/icon.ico` (exe, installer,
  shortcuts) and to `public/icon.ico` (title bar).
- `android/play_store_512.png` goes to `public/app-icon.png` (About dialog,
  drop area, README).

## Release workflow

1. Stop the Tauri dev process (`.\kill-dev.ps1`). The single-instance plugin
   routes a second launch to whichever 3D Sage is already running.
2. Synchronize the intended semantic version:

   ```powershell
   .\set-version.ps1 0.2.0
   ```

3. Run the tests (`cargo test` in `src-tauri`).
4. Commit the source changes. Publishing requires a clean work tree and the
   public `rmirabelle/3dsage` origin.
5. Confirm GitHub CLI authentication, then publish:

   ```powershell
   gh auth status
   .\publish.ps1
   ```

   The script builds the installer and checks it automatically. It also pushes
   the commit and the version tag, so when the user says "publish", that
   includes the push.
6. Confirm the printed release URL.

If the user asks for a manual installer check, install the NSIS bundle from
`src-tauri\target\release\bundle\nsis` with a **GUI** install (not `/S`) and
check the window and the shortcuts' icon.

The script creates and verifies the new public release first, then deletes every
older release and its tag. If verification fails before cleanup, older releases
are intentionally preserved.

## The engine and the workflow

3D Sage ships no model and no engine. It starts the user's own ComfyUI
(portable build) hidden, and ComfyUI reads the user's own model files. The
workflow that it runs is `src-tauri/workflows/pixal3d.json`, which is compiled
into the exe.

To change the workflow, save it from ComfyUI and convert it:

```powershell
python tools/convert-workflow.py "<saved workflow.json>" src-tauri/workflows/pixal3d.json
```

A newer ComfyUI can add a required input to a node. The saved workflow then
lacks it, ComfyUI refuses that node, and 3D Sage shows the node and the input
by name. Add the input with ComfyUI's default value to `MISSING_DEFAULTS` in
`tools/convert-workflow.py` and convert again.

## Windows PowerShell 5.1 note

`set-version.ps1` and `publish.ps1` run under Windows PowerShell 5.1 with
`$ErrorActionPreference = "Stop"`. In 5.1, a native command's stderr output
becomes a `NativeCommandError` record whenever stderr is redirected or the host
is not a plain console (for example an agent tool, CI, or `*> $null`). Under
`Stop`, the first such line aborts the script even though the command succeeded:
`cargo` prints `Compiling ...` to stderr, and `gh release view` prints
`release not found` to stderr.

Both scripts therefore call every native command (`git`, `gh`, `npm`, `cargo`)
through the `Invoke-Native` helper, which temporarily sets the preference to
`Continue` and fails on the exit code instead. Keep that pattern when adding new
native calls; never call a native command directly in these scripts. Red
`NativeCommandError` text in a captured run is only echoed stderr, not a failure.
