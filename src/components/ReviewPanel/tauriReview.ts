import { invoke } from "@tauri-apps/api/core";
import type { ReviewClient } from "./reviewClient";

// Rust errors arrive as strings; give callers an Error that carries the message.
async function rethrow<T>(call: Promise<T>): Promise<T> {
  try {
    return await call;
  } catch (error) {
    throw error instanceof Error ? error : new Error(String(error));
  }
}

export const tauriReviewClient: ReviewClient = {
  worktrees: (repo) => rethrow(invoke("git_worktrees", { repo })),
  changes: (repo, base) => rethrow(invoke("git_review_changes", { repo, base })),
  diff: (repo, base, head, path) => rethrow(invoke("git_review_diff", { repo, base, head, path }))
};
