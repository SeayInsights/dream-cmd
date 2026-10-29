import { Channel, invoke } from "@tauri-apps/api/core";
import type { GitClient } from "./gitClient";

// Rust sends one JSON message, {"changed": true}, over a channel passed to git_watch whenever the files
// change. A channel needs no webview permission, unlike listening for events.
type ChangeMessage = { changed: boolean };

// Rust errors arrive as strings; give callers an Error that carries the message.
async function rethrow<T>(call: Promise<T>): Promise<T> {
  try {
    return await call;
  } catch (error) {
    throw error instanceof Error ? error : new Error(String(error));
  }
}

export const tauriGitClient: GitClient = {
  status: (repo, trustFilters) => rethrow(invoke("git_status", { repo, trustFilters })),
  diff: (repo, path, area, trustFilters) => rethrow(invoke("git_diff", { repo, path, area, trustFilters })),
  async watch(repo, onChange) {
    const channel = new Channel<ChangeMessage>();
    channel.onmessage = () => onChange();
    const id = await rethrow(invoke<number>("git_watch", { repo, onChange: channel }));
    return () => rethrow(invoke<void>("git_unwatch", { id }));
  }
};
