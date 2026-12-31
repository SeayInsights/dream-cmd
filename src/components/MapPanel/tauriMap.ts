import { invoke } from "@tauri-apps/api/core";
import { FsError } from "../../fs/fsClient";
import { tauriFsClient } from "../../fs/tauriFs";
import { tauriGitClient } from "../GitPanel";
import { tauriReviewClient } from "../ReviewPanel";
import { tauriSessionsClient } from "../SessionsPanel/tauriSessions";
import { COMMITS_READ, type MapClient } from "./mapClient";
import { answerFrom } from "./summarize";

const create = (root: string, path: string, kind: "file" | "directory") => tauriFsClient.create?.(root, path, kind) ?? Promise.reject(new Error("This build cannot create files."));
const sleep = (ms: number) => new Promise<void>((resolve) => setTimeout(resolve, ms));
const ASK_FOR_UP_TO_MS = 10 * 60_000;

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
  savePng: (base64) => rethrow(invoke("map_save_png", { pngBase64: base64 })),
  async save(root, path, text) {
    // the file is made if it is not there, and then written with the version it was read at, as the editor does
    const directory = path.slice(0, path.lastIndexOf("/"));
    if (directory) {
      try { await create(root, directory, "directory"); } catch (error) { if (!(error instanceof FsError && error.kind === "conflict")) throw error; }
    }
    let version: string;
    try {
      version = (await tauriFsClient.read(root, path)).version;
    } catch (error) {
      if (!(error instanceof FsError && error.kind === "notFound")) throw error;
      await create(root, path, "file");
      version = (await tauriFsClient.read(root, path)).version;
    }
    await tauriFsClient.write(root, path, text, false, version);
  },
  async summarize(root, prompt) {
    // Claude when it can be started, else the first one the app can start
    const backends = await tauriSessionsClient.registeredBackends();
    const backend = backends.includes("claude") ? "claude" : backends[0];
    if (!backend) throw new Error("No agent is set up to ask. Add one in Agents, then try again.");
    const started = await tauriSessionsClient.dispatch(root, prompt, backend);
    const events = [...started.events];
    const deadline = Date.now() + ASK_FOR_UP_TO_MS;
    try {
      for (;;) {
        const answer = answerFrom(events);
        if (answer.state === "done") return answer.text;
        if (answer.state === "failed") throw new Error(answer.reason);
        if (Date.now() > deadline) throw new Error("The agent did not answer in ten minutes.");
        await sleep(1500);
        events.push(...(await tauriSessionsClient.replay(started.session_id, events.reduce((last, event) => Math.max(last, event.seq), 0))));
      }
    } finally {
      await tauriSessionsClient.end(started.session_id).catch(() => undefined);
    }
  },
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
