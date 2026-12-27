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
  stage: (repo, paths) => rethrow(invoke("git_stage", { repo, paths })),
  unstage: (repo, paths) => rethrow(invoke("git_unstage", { repo, paths })),
  discard: (repo, path) => rethrow(invoke("git_discard", { repo, path })),
  commit: (repo, message) => rethrow(invoke("git_commit", { repo, message })),
  createBranch: (repo, name) => rethrow(invoke("git_branch_create", { repo, name })),
  history: (repo, limit) => rethrow(invoke("git_history", { repo, limit })),
  push: (repo, branch, allowDefault) => rethrow(invoke("git_push", { repo, branch, allowDefault })),
  createPullRequest: (repo, title, body, base) => rethrow(invoke("repo_pull_request_create", { repo, title, body, base: base ?? null })),
  async watch(repo, onChange) {
    const channel = new Channel<ChangeMessage>();
    channel.onmessage = () => onChange();
    const id = await rethrow(invoke<number>("git_watch", { repo, onChange: channel }));
    return () => rethrow(invoke<void>("git_unwatch", { id }));
  }
};
