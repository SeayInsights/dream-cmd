import { SessionCallError } from "../SessionsPanel/sessions";
import type { Handoff, HandoffsClient } from "./handoffs";

type Call = "list" | "read";

/** A stand-in for the Rust commands: the hand-offs it holds are the ones a test puts there, newest first. */
export class FakeHandoffsClient implements HandoffsClient {
  handoffs: Handoff[] = [];
  readonly calls: string[] = [];
  private failures = new Map<Call, SessionCallError>();
  private next = 1;

  /** Puts a hand-off in front of the others (a newer one). */
  seed(fields: Partial<Handoff> & { sender_id: string; target_id: string }, project = "C:\\work"): Handoff {
    const n = this.next++;
    const handoff: Handoff = { id: `h-${n}`, project, task: "do it", status: "sent", reply: null, failure: null, created_ms: 1_000 * n, updated_ms: 1_000 * n, ...fields };
    this.handoffs.unshift(handoff);
    return handoff;
  }

  failNext(call: Call, code: string, message: string) {
    this.failures.set(call, new SessionCallError(code, message));
  }

  private enter(call: Call, what: string) {
    this.calls.push(`${call} ${what}`);
    const failure = this.failures.get(call);
    if (failure) {
      this.failures.delete(call);
      throw failure;
    }
  }

  async list(project: string) {
    this.enter("list", project);
    return this.handoffs.filter((h) => h.project === project).map((h) => ({ ...h }));
  }

  async read(id: string) {
    this.enter("read", id);
    const found = this.handoffs.find((h) => h.id === id);
    if (!found) throw new SessionCallError("unknown_handoff", `there is no hand-off ${JSON.stringify(id)}`);
    return { ...found };
  }
}
