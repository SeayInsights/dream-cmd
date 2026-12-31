// What the Map tab needs, in plain types. The Rust commands and git implement it for the app; tests use a stand-in.
// Nothing here calls a model: the Map is counted and read, never summarised by one.

export interface MapCount {
  name: string;
  files: number;
}

export interface MapLayer {
  /** A top-level folder; "" for the files directly in the folder. */
  name: string;
  files: number;
  /** Its largest subfolders. */
  inside: MapCount[];
}

export interface MapFiles {
  total: number;
  layers: MapLayer[];
  types: MapCount[];
  truncated: boolean;
  notices: string[];
}

export interface MapBranches {
  names: string[];
  /** The branch the open folder is on; null when its head is detached. */
  current: string | null;
  /** Branches that are checked out in a worktree. */
  inWorktree: string[];
  truncated: boolean;
}

export interface MapChanged {
  files: string[];
  total: number;
}

export interface MapClient {
  files(root: string): Promise<MapFiles>;
  /** The authors of the most recent commits, newest first. */
  authors(repo: string): Promise<string[]>;
  branches(repo: string): Promise<MapBranches>;
  changed(repo: string): Promise<MapChanged>;
}

/** How many of the most recent commits the contributors are counted from. */
export const COMMITS_READ = 200;
