import { invoke } from "@tauri-apps/api/core";

/** Tells the Rust side whether a file has unsaved text, so closing the window can ask first. A failure is dropped. */
export function setUnsavedWork(unsaved: boolean): void {
  void invoke("set_unsaved_work", { unsaved }).catch(() => {});
}
