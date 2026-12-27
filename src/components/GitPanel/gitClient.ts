// What the git panel needs from git, in plain types. The Rust commands (through Tauri) implement it for the
// app; tests implement it with a stand-in. The panel never sees Tauri.

export type FileKind = "ordinary" | "renamed" | "copied" | "unmerged" | "untracked";

export interface GitBranch {
  /** The branch name; null when the head is detached. */
  head: string | null;
  detached: boolean;
  /** The commit id; null in a repository with no commit yet. */
  oid: string | null;
  upstream: string | null;
  /** Commits here that the upstream lacks; null when there is no upstream to compare with. */
  ahead: number | null;
  behind: number | null;
}

export interface GitFile {
  /** Relative to the root of the repository, with forward slashes. */
  path: string;
  /** The old name, for a rename or a copy. */
  origPath: string | null;
  /** Git's one-letter status of the staged side (M, A, D, R, C, T, U); null when unchanged there. */
  index: string | null;
  /** The same for the working tree side. */
  worktree: string | null;
  kind: FileKind;
}

export interface GitStatus {
  branch: GitBranch;
  /** At most a few thousand; see `truncated` and `total`. */
  files: GitFile[];
  /** True when `files` is shorter than what git reported. */
  truncated: boolean;
  /** How many files git reported in all. */
  total: number;
  /** How this list was made, where that changes what it shows: filters that were not run, submodules not looked into. */
  notices: string[];
}

export type DiffArea = "staged" | "unstaged" | "untracked";

export interface GitDiff {
  /** A unified diff, as git printed it, cut at a size limit. */
  text: string;
  truncated: boolean;
  /** Git reported the file as binary and printed no lines. */
  binary: boolean;
  /** As on `GitStatus`: how this diff was made, where that changes what it shows. */
  notices: string[];
}

export interface CommitLine {
  hash: string;
  short: string;
  author: string;
  /** Seconds since the epoch. */
  at: number;
  subject: string;
}

/** One worktree of the repository and how many files have uncommitted changes in it. */
export interface WorktreeRow {
  path: string;
  branch: string | null;
  detached: boolean;
  main: boolean;
  locked: boolean;
  /** Git says its folder is missing. */
  prunable: boolean;
  changed: number;
  /** Its status could not be read. */
  unreadable: boolean;
}

/** What the panel can change. Absent on a client that cannot (the panel then shows no button for it). Each rejects with git's words. */
export interface GitWrites {
  stage(repo: string, paths: string[]): Promise<void>;
  unstage(repo: string, paths: string[]): Promise<void>;
  /** Throws one file's changes away for good: a tracked file goes back to the last commit, an untracked one is deleted. */
  discard(repo: string, path: string): Promise<void>;
  /** Commits what is staged. Resolves the short hash. */
  commit(repo: string, message: string): Promise<string>;
  createBranch(repo: string, name: string): Promise<void>;
  history(repo: string, limit: number): Promise<CommitLine[]>;
  /** Pushes the checked-out branch, which must be `branch`; the default branch only with `allowDefault`. Never forces. Resolves what git said. */
  push(repo: string, branch: string, allowDefault: boolean): Promise<string>;
  /** Opens a pull request for the checked-out branch with the GitHub CLI. Resolves its address. */
  createPullRequest(repo: string, title: string, body: string, base?: string): Promise<string>;
  /** The repository's worktrees with their changed-file counts. */
  worktrees(repo: string): Promise<WorktreeRow[]>;
  /** Makes a worktree beside the repository for `branch` (new, from `base` or the current commit, or an existing one). Resolves its path. */
  addWorktree(repo: string, branch: string, base?: string): Promise<string>;
  /** Removes a worktree; git refuses one with changes. */
  removeWorktree(repo: string, path: string): Promise<void>;
  /** Forgets worktrees whose folder is gone. Resolves how many. */
  pruneWorktrees(repo: string): Promise<number>;
}

export interface GitClient extends Partial<GitWrites> {
  /**
   * `trustFilters` is the owner's choice for this repository: true has git run the filter programs the repository's
   * configuration names (as the owner), false (the default) never does. Nothing else about how git is run changes.
   */
  status(repo: string, trustFilters: boolean): Promise<GitStatus>;
  diff(repo: string, path: string, area: DiffArea, trustFilters: boolean): Promise<GitDiff>;
  /**
   * Calls `onChange` whenever the repository's files change (a message carries no data: ask for the status
   * again). Resolves to a function that stops watching.
   */
  watch(repo: string, onChange: () => void): Promise<() => Promise<void>>;
}
