import { Channel, invoke } from "@tauri-apps/api/core";
import { SessionCallError, type SessionEvent, type SessionsClient } from "./sessions";

// A refusal arrives as `{ code, message }`; anything else (a string, an Error) is kept as the words it carries.
export async function rethrow<T>(call: Promise<T>): Promise<T> {
  try {
    return await call;
  } catch (error) {
    if (typeof error === "object" && error !== null && "code" in error && "message" in error) {
      const { code, message, session_id } = error as { code: unknown; message: unknown; session_id?: unknown };
      throw new SessionCallError(String(code), String(message), typeof session_id === "string" ? session_id : null);
    }
    throw new SessionCallError("unexpected", error instanceof Error ? error.message : String(error));
  }
}

// The commands take typed folder, session, provider and message fields: no supervisor request text, no "allow always".
//
// The events come down a channel the window opens and hands to `session_watch`, as the terminal's output does: a Tauri event
// would need a permission for the window to listen, and the window has none. Rust keeps one feed, and a second `session_watch`
// replaces the first; commands are not answered in the order they are sent, so two calls at once (a development page mounts
// its effects twice) could leave the stopped one as the feed. So this client calls `session_watch` once, shares the channel
// among everyone who subscribes, and asks again only after a call was refused.
export function createTauriSessionsClient(): SessionsClient {
  const listeners = new Set<(event: SessionEvent) => void>();
  let watch: Promise<void> | null = null;

  function watching(): Promise<void> {
    if (watch === null) {
      const channel = new Channel<SessionEvent>();
      channel.onmessage = (event) => {
        for (const listener of [...listeners]) listener(event);
      };
      const asked = rethrow(invoke<void>("session_watch", { onEvent: channel }));
      watch = asked;
      // a refused watch is asked for again by the next subscriber
      asked.catch(() => {
        if (watch === asked) watch = null;
      });
    }
    return watch;
  }

  return {
    list: () => rethrow(invoke("session_list")),
    start: (cwd, backend) => rethrow(invoke("session_start", backend ? { cwd, backend } : { cwd })),
    registeredBackends: () => rethrow(invoke("agent_backends")),
    dispatch: (cwd, text, backend, agentId = null) => rethrow(invoke("session_dispatch", { cwd, text, backend, agentId })),
    send: (sessionId, text) => rethrow(invoke("session_send", { sessionId, text })),
    interrupt: (sessionId) => rethrow(invoke("session_interrupt", { sessionId })),
    end: (sessionId) => rethrow(invoke("session_end", { sessionId })),
    resume: (sessionId) => rethrow(invoke("session_resume", { sessionId })),
    answer: (sessionId, requestId, allow) => rethrow(invoke("session_answer", { sessionId, requestId, allow })),
    why: (sessionId, requestId) => rethrow(invoke("approval_why", { sessionId, requestId })),
    replay: (sessionId, afterSeq) => rethrow(invoke("session_replay", { sessionId, afterSeq })),
    subscribe: async (onEvent) => {
      // listening before the watch is answered keeps what comes down the channel in the meantime
      let open = true;
      const listener = (event: SessionEvent) => {
        if (open) onEvent(event);
      };
      listeners.add(listener);
      try {
        await watching();
      } catch (error) {
        listeners.delete(listener);
        throw error;
      }
      return () => {
        open = false;
        listeners.delete(listener);
      };
    }
  };
}

export const tauriSessionsClient: SessionsClient = createTauriSessionsClient();
