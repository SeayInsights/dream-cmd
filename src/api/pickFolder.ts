import { invoke } from "@tauri-apps/api/core";

/** The system's folder dialog, opened by the app's Rust side. Resolves the chosen path, or null if the owner closed it. */
export function pickFolder(start: string): Promise<string | null> {
  return invoke<string | null>("pick_folder", { start: start.trim() === "" ? null : start });
}
