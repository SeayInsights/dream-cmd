import type { AuditLogClient, AuditLogView } from "./auditLog";

// A stand-in for the Rust command, used by the panel's tests. It hands back the view a test gave it for a search,
// records what the panel asked for, and lets a test hold a request open and release it later (to test what happens when
// an answer arrives after a newer one).
export class FakeAuditLogClient implements AuditLogClient {
  readonly calls: Array<string | null> = [];
  private views = new Map<string | null, AuditLogView | Error>();
  private fallback: AuditLogView | Error;
  private holds: Array<Promise<void>> = [];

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

  async read(query: string | null): Promise<AuditLogView> {
    this.calls.push(query);
    const gate = this.holds.shift();
    const found = this.views.get(query) ?? this.fallback;
    if (gate) await gate;
    if (found instanceof Error) throw found;
    return found;
  }
}
