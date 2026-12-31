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
  /** The imports of the folder's source files, grouped into layers. */
  imports(root: string): Promise<MapImports>;
  /** Writes a text file inside the folder, replacing one of that name. The Map's own saved files. */
  save(root: string, path: string, text: string): Promise<void>;
  /** Asks the owner where to save a PNG (given as base64) and writes it there. The path chosen, or null when the owner cancelled. */
  savePng(base64: string): Promise<string | null>;
  /** One bounded request to an agent, and its reply. Absent where there is no agent to ask. */
  summarize?(root: string, prompt: string): Promise<string>;
}

/** How many of the most recent commits the contributors are counted from. */
export const COMMITS_READ = 200;

/** The imports of the folder's source files, grouped into layers (see `imports.rs`). Layers are folders; the ones nothing imports are in row 0. */
export interface ImportLayer {
  /** A folder; "" for the files directly in the folder. */
  name: string;
  files: number;
  rank: number;
}

export interface ImportExample {
  from: string;
  /** 1-based line of the import in `from`. */
  line: number;
  to: string;
}

export interface ImportLink {
  from: string;
  to: string;
  /** Pairs of files, one in each layer, where the first imports the second. */
  pairs: number;
  examples: ImportExample[];
}

export interface ImportFile {
  path: string;
  layer: string;
  imports: number;
  importedBy: number;
}

export interface MapImports {
  layers: ImportLayer[];
  links: ImportLink[];
  files: ImportFile[];
  parsed: number;
  skipped: number;
  truncated: boolean;
  notices: string[];
}
