import type { CommitLine, DiffArea, GitClient, GitDiff, GitStatus, GitWrites, WorktreeRow } from "./gitClient";

// A stand-in for the Rust git commands, used by the panel's tests. It hands back what a test gave it, records
// what the panel asked for, and lets a test hold a request open and announce a file change.
export class FakeGitClient implements GitClient {
  stage?: GitWrites["stage"];
  unstage?: GitWrites["unstage"];
  discard?: GitWrites["discard"];
  commit?: GitWrites["commit"];
  createBranch?: GitWrites["createBranch"];
  history?: GitWrites["history"];
  push?: GitWrites["push"];
  createPullRequest?: GitWrites["createPullRequest"];
  worktrees?: GitWrites["worktrees"];
  addWorktree?: GitWrites["addWorktree"];
  removeWorktree?: GitWrites["removeWorktree"];
  pruneWorktrees?: GitWrites["pruneWorktrees"];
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

  /** What the write methods were asked, in order, as short strings a test can compare. Only a client made with `withWrites` has the methods. */
  readonly writes: string[] = [];
  commits: CommitLine[] = [];
  worktreeRows: WorktreeRow[] = [];
  writeError: Error | null = null;
  withWrites(): this {
    const record = async (what: string) => {
      this.writes.push(what);
      if (this.writeError) throw this.writeError;
    };
    this.stage = async (_repo, paths) => record(`stage ${paths.join(",")}`);
    this.unstage = async (_repo, paths) => record(`unstage ${paths.join(",")}`);
    this.discard = async (_repo, path) => record(`discard ${path}`);
    this.commit = async (_repo, message) => { await record(`commit ${message}`); return "abc1234"; };
    this.createBranch = async (_repo, name) => record(`branch ${name}`);
    this.history = async () => this.commits;
    this.push = async (_repo, branch, allowDefault) => { await record(`push ${branch} ${allowDefault}`); return `pushed ${branch}`; };
    this.createPullRequest = async (_repo, title) => { await record(`pr ${title}`); return "https://github.com/o/r/pull/1"; };
    this.worktrees = async () => this.worktreeRows;
    this.addWorktree = async (_repo, branch, base) => { await record(`worktree-add ${branch} ${base ?? ""}`.trim()); return `C:/work.worktrees/${branch}`; };
    this.removeWorktree = async (_repo, path) => { await record(`worktree-remove ${path}`); this.worktreeRows = this.worktreeRows.filter((row) => row.path !== path); };
    this.pruneWorktrees = async () => { await record("worktree-prune"); const n = this.worktreeRows.filter((row) => row.prunable).length; this.worktreeRows = this.worktreeRows.filter((row) => !row.prunable); return n; };
    return this;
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
