import { Channel, invoke } from "@tauri-apps/api/core";
import { SessionCallError, type SessionEvent, type SessionsClient } from "./sessions";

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

// The commands take a folder, a session id, a text or a number, and nothing else: no request text, no "allow always".
export const tauriSessionsClient: SessionsClient = {
  list: () => rethrow(invoke("session_list")),
  start: (cwd) => rethrow(invoke("session_start", { cwd })),
  send: (sessionId, text) => rethrow(invoke("session_send", { sessionId, text })),
  interrupt: (sessionId) => rethrow(invoke("session_interrupt", { sessionId })),
  end: (sessionId) => rethrow(invoke("session_end", { sessionId })),
  resume: (sessionId) => rethrow(invoke("session_resume", { sessionId })),
  replay: (sessionId, afterSeq) => rethrow(invoke("session_replay", { sessionId, afterSeq })),
  // The events come down a channel the window opens and hands to `session_watch`, as the terminal's output does: a Tauri event
  // would need a permission for the window to listen, and the window has none. The feed lives in Rust until the next watch
  // replaces it, so what stopping does here is to stop handing on what arrives.
  subscribe: async (onEvent) => {
    const channel = new Channel<SessionEvent>();
    let open = true;
    channel.onmessage = (event) => {
      if (open) onEvent(event);
    };
    await rethrow(invoke("session_watch", { onEvent: channel }));
    return () => {
      open = false;
    };
  }
};
