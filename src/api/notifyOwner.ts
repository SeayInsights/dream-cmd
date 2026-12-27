import { invoke } from "@tauri-apps/api/core";

/** Asks the Rust side for an operating system notification. It shows one only while the window is not in front. A failure is dropped: a missed toast must not break the app. */
export function notifyOwner(title: string, body: string): void {
  void invoke("notify_owner", { title, body }).catch(() => {});
}
