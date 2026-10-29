import type { DiffArea, GitClient, GitDiff, GitStatus } from "./gitClient";

// A stand-in for the Rust git commands, used by the panel's tests. It hands back what a test gave it, records
// what the panel asked for, and lets a test hold a request open and announce a file change.
export class FakeGitClient implements GitClient {
  readonly statusCalls: string[] = [];
  readonly diffCalls: Array<{ repo: string; path: string; area: DiffArea }> = [];
  readonly watchCalls: string[] = [];
  /** Whether each status and each diff was asked for with the repository's filters trusted, in order. */
  readonly statusTrusts: boolean[] = [];
  readonly diffTrusts: boolean[] = [];
  stopped = 0;
  statusResult: GitStatus | Error;
  diffResult: GitDiff | Error = { text: "", truncated: false, binary: false, notices: [] };
  watchError: Error | null = null;
  private statusGate: Promise<void> | null = null;
  private diffGate: Promise<void> | null = null;
  private watchGate: Promise<void> | null = null;
  private listeners: Array<() => void> = [];

  constructor(initial: GitStatus | Error) {
    this.statusResult = initial;
  }

  /** Makes every status request wait until the returned function is called. */
  holdStatus(): () => void {
    let release: () => void = () => {};
    this.statusGate = new Promise<void>((resolve) => (release = resolve));
    return () => {
      this.statusGate = null;
      release();
    };
  }

  holdDiff(): () => void {
    let release: () => void = () => {};
    this.diffGate = new Promise<void>((resolve) => (release = resolve));
    return () => {
      this.diffGate = null;
      release();
    };
  }

  holdWatch(): () => void {
    let release: () => void = () => {};
    this.watchGate = new Promise<void>((resolve) => (release = resolve));
    return () => {
      this.watchGate = null;
      release();
    };
  }

  async status(repo: string, trustFilters = false): Promise<GitStatus> {
    this.statusCalls.push(repo);
    this.statusTrusts.push(trustFilters);
    const result = this.statusResult;
    if (this.statusGate) await this.statusGate;
    if (result instanceof Error) throw result;
    return result;
  }

  async diff(repo: string, path: string, area: DiffArea, trustFilters = false): Promise<GitDiff> {
    this.diffCalls.push({ repo, path, area });
    this.diffTrusts.push(trustFilters);
    const result = this.diffResult;
    if (this.diffGate) await this.diffGate;
    if (result instanceof Error) throw result;
    return result;
  }

  async watch(repo: string, onChange: () => void): Promise<() => Promise<void>> {
    this.watchCalls.push(repo);
    if (this.watchGate) await this.watchGate;
    if (this.watchError) throw this.watchError;
    this.listeners.push(onChange);
    return async () => {
      this.stopped += 1;
      this.listeners = this.listeners.filter((l) => l !== onChange);
    };
  }

  /** How many watchers are running now. */
  get watching(): number {
    return this.listeners.length;
  }

  /** The files changed: every running watcher is told. */
  change(): void {
    for (const listener of [...this.listeners]) listener();
  }
}
