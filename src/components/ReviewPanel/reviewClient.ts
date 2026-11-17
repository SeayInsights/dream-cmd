import type { GitDiff } from "../GitPanel";

// What the review panel needs from git, in plain types: the worktrees of a repository, what a worktree's branch
// changed against a base, and one file's diff. The Rust commands (through Tauri) implement it for the app; tests
// implement it with a stand-in. The panel never sees Tauri.

export interface GitWorktree {
  /** The directory of the worktree, as git prints it. */
  path: string;
  /** The commit it is on; null for a bare repository entry. */
  head: string | null;
  /** The branch checked out, without `refs/heads/`; null when the head is detached. */
  branch: string | null;
  detached: boolean;
  bare: boolean;
  /** The repository's own working tree, not one added with `git worktree add`. */
  main: boolean;
  locked: boolean;
  /** Git says its directory is missing, so it could be pruned. */
  prunable: boolean;
}

export interface GitWorktrees {
  /** The main working tree first. */
  worktrees: GitWorktree[];
  /** The names a base can be chosen from: local branches, then remote-tracking ones (`origin/main`). */
  branches: string[];
  /** True when more branches or worktrees existed than were returned. */
  truncated: boolean;
  /** The branch work is usually compared with; null when nothing says. */
  defaultBase: string | null;
  notices: string[];
}

export interface ReviewFile {
  /** Relative to the root of the repository, with forward slashes. */
  path: string;
  /** Git's one-letter status: A, M, D or T. A rename is a D and an A. */
  status: string;
  /** Lines added and removed; null for a binary file and for a file whose name is not valid text. */
  added: number | null;
  removed: number | null;
  binary: boolean;
  /**
   * False when the file's name is not valid text: `path` is then an approximation (and may equal another row's), its
   * counts are not known, and its diff cannot be asked for.
   */
  textName: boolean;
}

export interface ReviewChanges {
  /** The base as chosen, and the full ref it was resolved to. */
  base: string;
  baseRef: string;
  /** The commit the branch left the base at, and the commit the worktree is on. */
  mergeBase: string;
  head: string;
  branch: string | null;
  /** Commits on the worktree's head that the base lacks, and commits on the base that the head lacks. */
  ahead: number;
  behind: number;
  /** At most a few thousand, in path order; see `truncated` and `total`. */
  files: ReviewFile[];
  truncated: boolean;
  total: number;
  /** Files changed in the worktree but not committed: not part of the review. Null when that could not be read. */
  uncommitted: number | null;
  notices: string[];
}

export interface ReviewClient {
  worktrees(repo: string): Promise<GitWorktrees>;
  /** `repo` is a worktree's directory. */
  changes(repo: string, base: string): Promise<ReviewChanges>;
  /** `head` is the commit the list was made at: a worktree that has moved on since refuses instead of answering. */
  diff(repo: string, base: string, head: string, path: string): Promise<GitDiff>;
}
