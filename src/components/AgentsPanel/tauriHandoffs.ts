import { invoke } from "@tauri-apps/api/core";
import { SessionCallError } from "../SessionsPanel/sessions";
import type { HandoffsClient } from "./handoffs";

// A refusal arrives as `{ code, message }`; anything else (a string, an Error) is kept as the words it carries.
async function rethrow<T>(call: Promise<T>): Promise<T> {
  try {
    return await call;
  } catch (error) {
    if (typeof error === "object" && error !== null && "code" in error && "message" in error) {
      const { code, message } = error as { code: unknown; message: unknown };
      throw new SessionCallError(String(code), String(message));
    }
    throw new SessionCallError("unexpected", error instanceof Error ? error.message : String(error));
  }
}

// Two reads, and the owner's two controls: a project or an id, and nothing else. No command here sends or answers a hand-off.
export function createTauriHandoffsClient(): HandoffsClient {
  return {
    list: (project) => rethrow(invoke("handoff_list", { project })),
    read: (id) => rethrow(invoke("handoff_read", { id })),
    cancel: (id) => rethrow(invoke("handoff_cancel", { id })),
    retry: (id) => rethrow(invoke("handoff_retry", { id }))
  };
}

export const tauriHandoffsClient: HandoffsClient = createTauriHandoffsClient();
