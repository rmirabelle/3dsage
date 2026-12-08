import { isTauri } from "@tauri-apps/api/core";
import { getCurrentWindow } from "@tauri-apps/api/window";
import { WindowControls } from "./WindowControls";

/**
 * The window's title bar: the app icon, the app name, the DEV badge in a dev
 * build, and the window controls. Nothing else goes here; the menus sit in
 * the menu bar under it.
 */
export function TitleBar() {
  return (
    <header
      className="titlebar"
      data-tauri-drag-region
      onDoubleClick={() => isTauri() && getCurrentWindow().toggleMaximize()}
    >
      <div className="brand" data-tauri-drag-region>
        <img src="/icon.ico" alt="" />
        <span>3D Sage</span>
        {import.meta.env.DEV && <em className="dev-badge">DEV</em>}
      </div>
      <div className="titlebar-spacer" data-tauri-drag-region />
      <WindowControls />
    </header>
  );
}
