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
    const handoff: Handoff = { id: `h-${n}`, project, task: "do it", status: "sent", reply: null, failure: null, created_ms: 1_000 * n, updated_ms: 1_000 * n, thread_id: null, ...fields };
    this.handoffs.unshift(handoff);
    return handoff;
  }

  failNext(call: Call, code: string, message: string) {
    this.failures.set(call, new SessionCallError(code, message));
  }

  /** The next call of this kind answers with what the store holds when it arrives, and waits until the returned function is called. */
  holdNext(call: Call): () => void {
    let release = () => {};
    this.holds.set(call, new Promise<void>((resolve) => (release = resolve)));
    return release;
  }
  private holds = new Map<Call, Promise<void>>();

  private async enter(call: Call, what: string) {
    this.calls.push(`${call} ${what}`);
    const gate = this.holds.get(call);
    if (gate) {
      this.holds.delete(call);
      await gate;
    }
    const failure = this.failures.get(call);
    if (failure) {
      this.failures.delete(call);
      throw failure;
    }
  }

  async list(project: string) {
    // what the store holds when the call arrives: a held call answers with that, not with what changed while it waited
    const held = this.handoffs.filter((h) => h.project === project).map((h) => ({ ...h }));
    await this.enter("list", project);
    return held;
  }

  async read(id: string) {
    const found = this.handoffs.find((h) => h.id === id);
    const held = found ? { ...found } : undefined;
    await this.enter("read", id);
    if (!held) throw new SessionCallError("unknown_handoff", `there is no hand-off ${JSON.stringify(id)}`);
    return held;
  }
}
