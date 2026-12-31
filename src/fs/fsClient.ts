// What the file tree and the editor need from the file system, in plain types. The Rust commands (through Tauri)
// implement it for the app; tests implement it with a stand-in. The components never see Tauri.

export type FsKind = "directory" | "file" | "link" | "other";

export interface FsEntry {
  name: string;
  kind: FsKind;
  /** Bytes, for a file; null for anything else or when the system would not say. */
  size: number | null;
}

export interface FsListing {
  /** Directories first, then the rest, each by name ignoring case; at most a few thousand (see `truncated`). */
  entries: FsEntry[];
  /** True when `entries` is shorter than what was found. */
  truncated: boolean;
  /** How many entries were found in all (not counting the folders left out by default). */
  total: number;
  /** Folders left out because they are skipped by default (`.git`, `node_modules`, `target`). */
  hidden: string[];
  /** How this listing was made, where that changes what it shows. */
  notices: string[];
}

/** What a dragged Files row carries, for a drop target (the message box) to read: JSON of { root, path, kind }. */
export const FILE_DRAG_TYPE = "application/x-dream-command-file";

export interface FsFile {
  /** The text exactly as on disk, without a byte order mark. Line endings are as they are on disk. */
  text: string;
  /** The file began with a UTF-8 byte order mark, which a save must write back. */
  bom: boolean;
  size: number;
  /** An opaque token for the file as it was read; a save must name it. */
  version: string;
}

/** A picture as the window can show it. */
export interface FsImage {
  mime: string;
  /** A `data:` URL; nothing is fetched. */
  dataUrl: string;
  size: number;
}

/** A PDF as the window can show it: its bytes in base64, made into a local blob. */
export interface FsPdf {
  base64: string;
  size: number;
}

/** An Excel or Word file as plain data (see `office.rs`): cells per sheet, or blocks of text. Never markup. */
export interface OfficeSheet {
  name: string;
  /** The first row is the header; cut at 1,001 rows. */
  rows: string[][];
  /** Rows the sheet has, header included. */
  totalRows: number;
}

export type OfficeBlock =
  | { kind: "paragraph"; text: string }
  | { kind: "heading"; level: number; text: string }
  | { kind: "listItem"; text: string }
  | { kind: "table"; rows: string[][] };

export type FsOffice = { kind: "sheets"; sheets: OfficeSheet[] } | { kind: "document"; blocks: OfficeBlock[]; truncated: boolean };

export interface FsWritten {
  /** The version of the file as it is on disk after the save. */
  version: string;
}

/** Why a file system call failed, as Rust names it; the message is for people, the kind is for code. */
export type FsErrorKind = "notADirectory" | "notFound" | "isADirectory" | "pathRefused" | "tooLarge" | "notText" | "conflict" | "readOnly" | "io";

export class FsError extends Error {
  readonly kind: FsErrorKind;

  constructor(kind: FsErrorKind, message: string) {
    super(message);
    this.name = "FsError";
    this.kind = kind;
  }
}

export interface FsFileMatches {
  /** Paths from the folder, best match first. */
  paths: string[];
  truncated: boolean;
  notices: string[];
}

export interface FsTextHit {
  path: string;
  /** 1-based. */
  line: number;
  text: string;
}

export interface FsTextMatches {
  hits: FsTextHit[];
  truncated: boolean;
  filesRead: number;
  notices: string[];
}

export interface FsClient {
  /** One directory of the folder `root`; `dir` is relative to it, "" for the folder itself. */
  list(root: string, dir: string, all: boolean): Promise<FsListing>;
  read(root: string, path: string): Promise<FsFile>;
  /** A PNG, JPEG, GIF, WebP, BMP or ICO file for viewing, up to 5 MiB. Absent on a client that cannot (the editor then says so). */
  readImage?(root: string, path: string): Promise<FsImage>;
  /** A PDF for viewing, up to 20 MiB. Absent on a client that cannot (the editor then says so). */
  readPdf?(root: string, path: string): Promise<FsPdf>;
  /** An Excel (.xlsx) or Word (.docx) file as cells or blocks of text. */
  readOffice?(root: string, path: string): Promise<FsOffice>;
  /** Replaces the file's text; refused with kind "conflict" when the file is no longer at `expectedVersion`. */
  write(root: string, path: string, text: string, bom: boolean, expectedVersion: string): Promise<FsWritten>;
  /** Makes an empty file or a folder; refused when the name is taken. Absent on a client that cannot (the tree then offers no button). */
  create?(root: string, path: string, kind: "file" | "directory"): Promise<void>;
  /** Renames or moves; refused when the new name is taken. */
  rename?(root: string, from: string, to: string): Promise<void>;
  /** Deletes for good: a folder with everything in it. Never the folder itself or a .git folder. */
  delete?(root: string, path: string): Promise<void>;
  /** Files whose names match, best first; leaves out skipped folders and what the folder's .gitignore names. */
  find?(root: string, query: string): Promise<FsFileMatches>;
  /** Lines of text files that contain `text` (plain, any case). */
  search?(root: string, text: string): Promise<FsTextMatches>;
}
