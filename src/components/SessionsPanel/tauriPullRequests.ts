import { invoke } from "@tauri-apps/api/core";
import type { PullRequestClient } from "./pullRequests";

async function rethrow<T>(call: Promise<T>): Promise<T> {
  try {
    return await call;
  } catch (error) {
    throw error instanceof Error ? error : new Error(String(error));
  }
}

export const tauriPullRequestClient: PullRequestClient = {
  list: (repo) => rethrow(invoke("repo_pull_requests", { repo })),
  read: (repo, number) => rethrow(invoke("repo_pull_request", { repo, number }))
};
