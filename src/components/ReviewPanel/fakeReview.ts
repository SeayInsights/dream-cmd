import type { GitDiff } from "../GitPanel";
import type { GitWorktrees, ReviewChanges, ReviewClient } from "./reviewClient";

// A stand-in for the Rust commands, used by the panel's tests. It answers from what a test gave it, records every
// request, and lets a test hold the next request of a kind open and release it later (to test what happens when
// the answer for something the owner has since left arrives).
type Kind = "worktrees" | "changes" | "diff";

export interface FakeReviewOptions {
  worktrees?: GitWorktrees | Error;
  /** Changes by `worktree|base`. */
  changes?: Record<string, ReviewChanges | Error>;
  /** Diffs by `worktree|base|head|path`; a path with no entry is an error. */
  diffs?: Record<string, GitDiff | Error>;
}

export class FakeReviewClient implements ReviewClient {
  readonly worktreeCalls: string[] = [];
  readonly changeCalls: Array<{ repo: string; base: string }> = [];
  readonly diffCalls: Array<{ repo: string; base: string; head: string; path: string }> = [];
  worktreesResult: GitWorktrees | Error;
  readonly changesResults: Record<string, ReviewChanges | Error>;
  readonly diffResults: Record<string, GitDiff | Error>;
  private holds: Record<Kind, Array<Promise<void>>> = { worktrees: [], changes: [], diff: [] };

  constructor(options: FakeReviewOptions = {}) {
    this.worktreesResult = options.worktrees ?? new Error("no worktrees were given to the fake");
    this.changesResults = options.changes ?? {};
    this.diffResults = options.diffs ?? {};
  }

  /** Makes the next request of that kind that has not been made yet wait until the returned function is called. */
  holdNext(kind: Kind): () => void {
    let release: () => void = () => {};
    this.holds[kind].push(new Promise<void>((resolve) => (release = resolve)));
    return release;
  }

  async worktrees(repo: string): Promise<GitWorktrees> {
    this.worktreeCalls.push(repo);
    const result = this.worktreesResult;
    const gate = this.holds.worktrees.shift();
    if (gate) await gate;
    if (result instanceof Error) throw result;
    return result;
  }

  async changes(repo: string, base: string): Promise<ReviewChanges> {
    this.changeCalls.push({ repo, base });
    const result = this.changesResults[`${repo}|${base}`];
    const gate = this.holds.changes.shift();
    if (gate) await gate;
    if (result === undefined) throw new Error(`no changes were given for ${repo} against ${base}`);
    if (result instanceof Error) throw result;
    return result;
  }

  async diff(repo: string, base: string, head: string, path: string): Promise<GitDiff> {
    this.diffCalls.push({ repo, base, head, path });
    const result = this.diffResults[`${repo}|${base}|${head}|${path}`];
    const gate = this.holds.diff.shift();
    if (gate) await gate;
    if (result === undefined) throw new Error(`no diff was given for ${path}`);
    if (result instanceof Error) throw result;
    return result;
  }
}
