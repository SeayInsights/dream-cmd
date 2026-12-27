// What the agents panel needs from the hand-offs of a project (ADR 0022), in plain types. The Rust commands (`handoff_*`, through
// Tauri) implement it for the app; tests implement it with a stand-in. The owner can cancel an open hand-off and retry a failed one;
// the window cannot send or answer one. The shape is the one Rust writes: src-tauri/src/handoffs/mod.rs (`Handoff`).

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
  /** Stops an open hand-off. It fails with the reason `CANCELLED_REASON`. Refused for one that has ended. */
  cancel(id: string): Promise<Handoff>;
  /** Puts a failed hand-off to its agent again. Refused for any other, so a second press does nothing. */
  retry(id: string): Promise<Handoff>;
}

/** The reason Rust keeps on a hand-off the owner cancelled (`CANCELLED` in src-tauri/src/handoffs/mod.rs). */
export const CANCELLED_REASON = "cancelled by the owner";
