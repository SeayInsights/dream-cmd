/**
 * Explicit read state (`bcf28346`): a failed read is its own state (`status: "error"`),
 * never collapsed into an empty or "not found" result.
 */
export type ReadState<T> =
  | { status: "idle" }
  | { status: "loading"; previous?: T }
  | { status: "ready"; data: T }
  | { status: "error"; error: string; previous?: T };

/**
 * Shared stale-result guard (`c5781ece`): tracks a monotonic token so responses that
 * resolve after a save, folder switch, or newer read are ignored.
 */
export class LatestRequest {
  private seq = 0;
  private disposed = false;

  /** Starts a new request and returns a predicate that is true only while it remains current. */
  begin(): () => boolean {
    const token = ++this.seq;
    return () => !this.disposed && this.seq === token;
  }

  /** Invalidates any in-flight request (e.g., on folder switch or save). */
  invalidate(): void {
    this.seq += 1;
  }

  /** Permanently invalidates all requests (e.g., on unmount). */
  dispose(): void {
    this.disposed = true;
    this.seq += 1;
  }
}
