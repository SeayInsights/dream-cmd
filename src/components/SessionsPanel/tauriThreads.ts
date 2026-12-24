import { invoke } from "@tauri-apps/api/core";
import { rethrow } from "./tauriSessions";
import type { ThreadsClient } from "./threads";

export const tauriThreadsClient: ThreadsClient = {
  list: (cwd) => rethrow(invoke("thread_list", { cwd })),
  create: (cwd, title) => rethrow(invoke("thread_create", { cwd, title })),
  remove: (threadId, cwd) => rethrow(invoke("thread_delete", { threadId, cwd })),
  members: (threadId, cwd, afterSessionId = null) => rethrow(invoke("thread_members", { threadId, cwd, afterSessionId })),
  events: (threadId, cwd, afterId, beforeId = null) => rethrow(invoke("thread_events", { threadId, cwd, afterId, beforeId })),
  attach: (threadId, cwd, sessionId) => rethrow(invoke("thread_attach", { threadId, cwd, sessionId })),
  send: (threadId, cwd, agentId, text) => rethrow(invoke("thread_send", { threadId, cwd, agentId, text }))
};
