import type { AuditLogClient, AuditLogView, RepairResult } from "./auditLog";

// A stand-in for the Rust command, used by the panel's tests. It hands back the view a test gave it for a search,
// records what the panel asked for, and lets a test hold a request open and release it later (to test what happens when
// an answer arrives after a newer one).
export class FakeAuditLogClient implements AuditLogClient {
  readonly calls: Array<string | null> = [];
  private views = new Map<string | null, AuditLogView | Error>();
  private fallback: AuditLogView | Error;
  private holds: Array<Promise<void>> = [];
  /** How many times the panel asked for a repair. */
  repairCalls = 0;
  private repairAnswer: RepairResult | Error | null = null;
  private repairHolds: Array<Promise<void>> = [];

  constructor(fallback: AuditLogView | Error) {
    this.fallback = fallback;
  }

  /** What to answer when the panel searches for `query` (null: no search). Other searches get the fallback. */
  set(query: string | null, view: AuditLogView | Error): void {
    this.views.set(query, view);
  }

  setFallback(view: AuditLogView | Error): void {
    this.fallback = view;
  }

  /** Makes the next request that has not been made yet wait until the returned function is called. */
  holdNext(): () => void {
    let release: () => void = () => {};
    this.holds.push(new Promise<void>((resolve) => (release = resolve)));
    return release;
  }

  /** What to answer when the panel asks for the repair, and the view to show from then on, if the repair changes what the log shows. */
  setRepair(answer: RepairResult | Error, afterwards?: AuditLogView): void {
    this.repairAnswer = answer;
    if (afterwards !== undefined && !(answer instanceof Error)) this.afterRepair = afterwards;
  }

  private afterRepair: AuditLogView | null = null;

  /** Makes the next repair that has not been asked for yet wait until the returned function is called. */
  holdNextRepair(): () => void {
    let release: () => void = () => {};
    this.repairHolds.push(new Promise<void>((resolve) => (release = resolve)));
    return release;
  }

  async repair(): Promise<RepairResult> {
    this.repairCalls += 1;
    const gate = this.repairHolds.shift();
    if (gate) await gate;
    const answer = this.repairAnswer;
    if (answer === null) throw new Error("no repair was set up for this test");
    if (answer instanceof Error) throw answer;
    if (this.afterRepair !== null) this.fallback = this.afterRepair;
    this.views.clear();
    return answer;
  }

  async read(query: string | null): Promise<AuditLogView> {
    this.calls.push(query);
    const gate = this.holds.shift();
    const found = this.views.get(query) ?? this.fallback;
    if (gate) await gate;
    if (found instanceof Error) throw found;
    return found;
  }
}
