// Which system Choumai runs on (Phase 6). Windows runs games natively: no Wine/Proton
// settings, Locale Emulator for the Japanese locale, Windows file types in pickers.
import { invoke } from "@tauri-apps/api/core";
import type { AppInfo, AppPlatform } from "../types";

export const appPlatform = $state<{ os: AppPlatform }>({ os: "linux" });

/** Asks the backend once, before the app mounts (main.ts). Keeps "linux" if that fails. */
export async function loadPlatform(): Promise<void> {
  try {
    const info = await invoke<AppInfo>("app_info");
    appPlatform.os = info.platform === "windows" ? "windows" : "linux";
  } catch {
    // An unopened library makes app_info fail; the error dialog comes from the backend.
  }
}

export const isWindows = () => appPlatform.os === "windows";
