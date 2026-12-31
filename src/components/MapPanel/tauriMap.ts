import { invoke } from "@tauri-apps/api/core";
import { tauriGitClient } from "../GitPanel";
import { tauriReviewClient } from "../ReviewPanel";
import { COMMITS_READ, type MapClient } from "./mapClient";

async function rethrow<T>(call: Promise<T>): Promise<T> {
  try {
    return await call;
  } catch (error) {
    throw error instanceof Error ? error : new Error(typeof error === "object" && error !== null && "message" in error ? String((error as { message: unknown }).message) : String(error));
  }
}

export const tauriMapClient: MapClient = {
  files: (root) => rethrow(invoke("map_files", { root })),
  imports: (root) => rethrow(invoke("map_imports", { root })),
  async authors(repo) {
    const commits = (await tauriGitClient.history?.(repo, COMMITS_READ)) ?? [];
    return commits.map((commit) => commit.author);
  },
  async branches(repo) {
    const listed = await tauriReviewClient.worktrees(repo);
    const main = listed.worktrees.find((tree) => tree.main) ?? listed.worktrees[0];
    return { names: listed.branches, current: main?.branch ?? null, inWorktree: listed.worktrees.flatMap((tree) => (tree.branch ? [tree.branch] : [])), truncated: listed.truncated };
  },
  async changed(repo) {
    const status = await tauriGitClient.status(repo, false);
    return { files: status.files.map((file) => file.path), total: status.total };
  }
};
