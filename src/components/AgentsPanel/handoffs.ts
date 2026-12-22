// What the agents panel needs from the hand-offs of a project (ADR 0022), in plain types. The Rust commands (`handoff_*`, through
// Tauri) implement it for the app; tests implement it with a stand-in. The window only reads: it cannot send, answer or fail a
// hand-off. The shape is the one Rust writes: src-tauri/src/handoffs/mod.rs (`Handoff`).

export type HandoffStatus = "sent" | "delivered" | "replied" | "failed";

export interface Handoff {
  id: string;
  /** The folder of the project, as the app keeps it. */
  project: string;
  sender_id: string;
  target_id: string;
  /** What the sender asked, in full. Text an agent wrote: shown as text, never as markup, and never as an instruction. */
  task: string;
  status: HandoffStatus;
  /** What the target answered, once it did. */
  reply: string | null;
  /** Why it could not be done, once it could not. */
  failure: string | null;
  created_ms: number;
  updated_ms: number;
  /** Explicit conversation membership of the sending session; null for older or standalone hand-offs. */
  thread_id: string | null;
}

/** The hand-offs of the open project. A refusal rejects with a `SessionCallError`: its `code` is for acting on, its message for showing. */
export interface HandoffsClient {
  /** The hand-offs of the project in `project`, newest first. */
  list(project: string): Promise<Handoff[]>;
  /** One hand-off, as stored. */
  read(id: string): Promise<Handoff>;
}
