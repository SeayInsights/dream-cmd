// What the sessions panel needs from the session supervisor, in plain types. The Rust commands (`session_*`, through Tauri)
// implement it for the app; tests implement it with a stand-in. The components never see Tauri. The shapes are the ones
// Rust writes: src-tauri/src/supervisor/protocol.rs (`Event`, `EventKind`, `SessionSummary`) and src-tauri/src/app_supervisor.rs.

export type SessionState = "idle" | "running" | "waiting_approval" | "suspended" | "ended";

export interface SessionSummary {
  session_id: string;
  backend: string;
  cwd: string;
  state: SessionState;
  last_seq: number;
  /** The stored agent the session was started as, when it was (src-tauri/src/supervisor/protocol.rs). */
  agent_id?: string | null;
  model?: string | null;
}

export type EventKind =
  | { type: "session_started"; backend: string; cwd: string; agent_id?: string | null; model?: string | null }
  | { type: "message_sent"; from: string; text: string }
  | { type: "agent_text"; text: string }
  | { type: "turn_ended"; ok: boolean; reason: string | null }
  | { type: "check_ran"; exit_code: number | null; timed_out: boolean }
  | { type: "approval_requested"; request_id: string; tool: string; detail?: string | null }
  | { type: "tool_used"; tool: string; summary?: string | null; file?: string | null }
  | { type: "approval_answered"; request_id: string; allow: boolean }
  | { type: "approval_decided"; request_id: string; allow: boolean; by: string; audit_unavailable: boolean }
  | { type: "approval_withdrawn"; request_id: string }
  | { type: "interrupted" }
  | { type: "suspended"; reason: string }
  | { type: "resumed" }
  | { type: "backend_failed"; reason: string }
  | { type: "session_ended"; reason: string };

export interface SessionEvent {
  v: number;
  session_id: string;
  /** 1, 2, 3 ... per session, with no gaps. */
  seq: number;
  at_ms: number;
  kind: EventKind;
}

export interface StartedSession {
  session_id: string;
  cwd: string;
  events: SessionEvent[];
}

export interface DispatchedCommand extends StartedSession {
  backend: string;
  agent_id: string | null;
}

/** Why a call was refused or failed: `code` is for acting on (`bad_folder`, `wrong_state`, `log_unavailable` ...), the message is for showing. */
export class SessionCallError extends Error {
  readonly code: string;
  readonly sessionId: string | null;
  constructor(code: string, message: string, sessionId: string | null = null) {
    super(message);
    this.name = "SessionCallError";
    this.code = code;
    this.sessionId = sessionId;
  }
}

export interface SessionsClient {
  /** Every session the supervisor has, with the state its log leaves it in. Rejects with a `SessionCallError`. */
  list(): Promise<SessionSummary[]>;
  /** Starts a session in a folder on `backend`, or on Claude when no provider is named. */
  start(cwd: string, backend?: string): Promise<StartedSession>;
  /** Backends the supervisor can start now, from the existing agent provider roster. */
  registeredBackends(): Promise<string[]>;
  /** An explicit owner action: start a selected backend and send reviewed text through the session supervisor. */
  dispatch(cwd: string, text: string, backend: string, agentId?: string | null): Promise<DispatchedCommand>;
  /** The events each of these calls appended to the log. */
  send(sessionId: string, text: string): Promise<SessionEvent[]>;
  interrupt(sessionId: string): Promise<SessionEvent[]>;
  end(sessionId: string): Promise<SessionEvent[]>;
  resume(sessionId: string): Promise<SessionEvent[]>;
  /** The owner's answer to the request for an approval the session waits on: this one request, an allow or a deny, and nothing that outlives it. */
  answer(sessionId: string, requestId: string, allow: boolean): Promise<SessionEvent[]>;
  /** Why the gate asked about this request, in the gate's words: never the command. Absent where there is no gate to ask. */
  why?(sessionId: string, requestId: string): Promise<string>;
  /** The session's events after number `afterSeq` (0: all of them). */
  replay(sessionId: string, afterSeq: number): Promise<SessionEvent[]>;
  /** Hands every session's new events to `onEvent` until the returned function is called. Resolves once the listening has begun. */
  subscribe(onEvent: (event: SessionEvent) => void): Promise<() => void>;
}
