import { FsError, type FsClient, type FsEntry, type FsFile, type FsFileMatches, type FsListing, type FsTextMatches, type FsWritten } from "./fsClient";

interface StoredFile {
  text: string;
  bom: boolean;
  /** Counts up with every change, so "changed since it was read" is exact, as the real size-and-time version is. */
  revision: number;
}

// A stand-in for the Rust file commands, used by the components' tests. It keeps files in memory, applies the same
// rules for what it lists (folders skipped by default) and for saving (a save names the version it read and is
// refused when the file has changed), records what was asked for, and lets a test hold a request open, make a file
// change behind the editor's back, or fail a call.
export class FakeFsClient implements FsClient {
  readonly listCalls: Array<{ root: string; dir: string; all: boolean }> = [];
  readonly readCalls: Array<{ root: string; path: string }> = [];
  readonly writeCalls: Array<{ root: string; path: string; text: string; bom: boolean; expectedVersion: string }> = [];
  private files = new Map<string, StoredFile>();
  private dirs = new Set<string>([""]);
  private failures = new Map<string, FsError>();
  private gates = new Map<string, Promise<void>>();
  /** Calls whose gate lets only the first caller wait; later callers go straight through. */
  private once = new Set<string>();
  /** Folders this fake skips unless asked for everything, as the real listing does. */
  private static SKIPPED = new Set([".git", "node_modules", "target"]);
  /** The cut the real listing makes; tests may lower it. */
  maxEntries = 5000;

  constructor(files: Record<string, string> = {}) {
    for (const [path, text] of Object.entries(files)) this.put(path, text);
  }

  put(path: string, text: string, bom = false): void {
    const parts = path.split("/");
    for (let i = 1; i < parts.length; i++) this.dirs.add(parts.slice(0, i).join("/"));
    const existing = this.files.get(path);
    this.files.set(path, { text, bom, revision: (existing?.revision ?? 0) + 1 });
  }

  mkdir(path: string): void {
    const parts = path.split("/");
    for (let i = 1; i <= parts.length; i++) this.dirs.add(parts.slice(0, i).join("/"));
  }

  /** Changes a file as another program would, without the editor having asked. */
  changeBehindBack(path: string, text: string): void {
    if (!this.files.has(path)) throw new Error(`no such file in the fake: ${path}`);
    this.put(path, text);
  }

  textOf(path: string): string {
    const file = this.files.get(path);
    if (!file) throw new Error(`no such file in the fake: ${path}`);
    return file.text;
  }

  bomOf(path: string): boolean {
    const file = this.files.get(path);
    if (!file) throw new Error(`no such file in the fake: ${path}`);
    return file.bom;
  }

  /** Makes the next call named `call` ("list:dir", "read:path" or "write:path") fail once with this error. */
  failNext(call: string, error: FsError): void {
    this.failures.set(call, error);
  }

  /** Makes every call named `call` wait until the returned function is called. */
  hold(call: string): () => void {
    let release: () => void = () => {};
    this.gates.set(call, new Promise<void>((resolve) => (release = resolve)));
    return () => {
      this.gates.delete(call);
      release();
    };
  }

  /** Like `hold`, but only the next call waits: calls made after it are answered at once. */
  holdNext(call: string): () => void {
    this.once.add(call);
    return this.hold(call);
  }

  private async enter(call: string): Promise<void> {
    const gate = this.gates.get(call);
    if (gate && this.once.delete(call)) this.gates.delete(call);
    if (gate) await gate;
    const failure = this.failures.get(call);
    if (failure) {
      this.failures.delete(call);
      throw failure;
    }
  }

  private version(file: StoredFile): string {
    return `${file.text.length}-${file.revision}`;
  }

  async list(root: string, dir: string, all: boolean): Promise<FsListing> {
    this.listCalls.push({ root, dir, all });
    await this.enter(`list:${dir}`);
    if (!this.dirs.has(dir)) throw new FsError(this.files.has(dir) ? "notADirectory" : "notFound", `"${dir}" is not a directory`);
    const prefix = dir === "" ? "" : `${dir}/`;
    const found = new Map<string, FsEntry>();
    for (const [path, file] of this.files) {
      if (!path.startsWith(prefix)) continue;
      const rest = path.slice(prefix.length);
      const slash = rest.indexOf("/");
      if (slash < 0) found.set(rest, { name: rest, kind: "file", size: file.text.length });
      else found.set(rest.slice(0, slash), { name: rest.slice(0, slash), kind: "directory", size: null });
    }
    for (const d of this.dirs) {
      if (d !== "" && d.startsWith(prefix) && !d.slice(prefix.length).includes("/")) {
        found.set(d.slice(prefix.length), { name: d.slice(prefix.length), kind: "directory", size: null });
      }
    }
    const hidden: string[] = [];
    let entries = [...found.values()].filter((entry) => {
      if (!all && entry.kind === "directory" && FakeFsClient.SKIPPED.has(entry.name)) {
        hidden.push(entry.name);
        return false;
      }
      return true;
    });
    entries.sort(
      (a, b) =>
        Number(b.kind === "directory") - Number(a.kind === "directory") ||
        a.name.toLowerCase().localeCompare(b.name.toLowerCase()) ||
        (a.name < b.name ? -1 : a.name > b.name ? 1 : 0)
    );
    const total = entries.length;
    entries = entries.slice(0, this.maxEntries);
    hidden.sort();
    const notices = hidden.length > 0 ? [`Left out: ${hidden.join(", ")} (folders skipped by default).`] : [];
    return { entries, truncated: total > this.maxEntries, total, hidden, notices };
  }

  async read(root: string, path: string): Promise<FsFile> {
    this.readCalls.push({ root, path });
    // The file is read when the call is made and the answer is held back after that, as a slow disk does: a change
    // made while the answer is waiting is not in it.
    const file = this.files.get(path);
    const answer = file && !this.dirs.has(path) ? { text: file.text, bom: file.bom, size: file.text.length + (file.bom ? 3 : 0), version: this.version(file) } : null;
    await this.enter(`read:${path}`);
    if (this.dirs.has(path)) throw new FsError("isADirectory", `"${path}" is a directory`);
    if (!answer) throw new FsError("notFound", `"${path}" was not found`);
    return answer;
  }

  readonly opCalls: string[] = [];
  private taken(path: string): boolean {
    return this.files.has(path) || this.dirs.has(path);
  }
  private parentOf(path: string): string {
    return path.includes("/") ? path.slice(0, path.lastIndexOf("/")) : "";
  }

  async create(_root: string, path: string, kind: "file" | "directory"): Promise<void> {
    this.opCalls.push(`create ${kind} ${path}`);
    await this.enter(`create:${path}`);
    if (this.taken(path)) throw new FsError("conflict", `"${path}" already exists; nothing was changed`);
    if (!this.dirs.has(this.parentOf(path))) throw new FsError("notADirectory", "the folder to put it in does not exist");
    if (kind === "file") this.put(path, "");
    else this.mkdir(path);
  }

  async rename(_root: string, from: string, to: string): Promise<void> {
    this.opCalls.push(`rename ${from} ${to}`);
    await this.enter(`rename:${from}`);
    if (!this.taken(from)) throw new FsError("notFound", `"${from}" was not found`);
    if (this.taken(to)) throw new FsError("conflict", `"${to}" already exists; nothing was changed`);
    if (!this.dirs.has(this.parentOf(to))) throw new FsError("notADirectory", "the folder to put it in does not exist");
    const move = (key: string) => (key === from ? to : `${to}${key.slice(from.length)}`);
    for (const [key, file] of [...this.files]) {
      if (key === from || key.startsWith(`${from}/`)) {
        this.files.delete(key);
        this.files.set(move(key), file);
      }
    }
    for (const key of [...this.dirs]) {
      if (key === from || key.startsWith(`${from}/`)) {
        this.dirs.delete(key);
        this.dirs.add(move(key));
      }
    }
  }

  async delete(_root: string, path: string): Promise<void> {
    this.opCalls.push(`delete ${path}`);
    await this.enter(`delete:${path}`);
    if (!this.taken(path)) throw new FsError("notFound", `"${path}" was not found`);
    for (const key of [...this.files.keys()]) if (key === path || key.startsWith(`${path}/`)) this.files.delete(key);
    for (const key of [...this.dirs]) if (key === path || key.startsWith(`${path}/`)) this.dirs.delete(key);
  }

  async find(_root: string, query: string): Promise<FsFileMatches> {
    this.opCalls.push(`find ${query}`);
    const q = query.trim().toLowerCase();
    const paths = [...this.files.keys()].filter((p) => q !== "" && p.toLowerCase().includes(q) && !p.split("/").some((part) => FakeFsClient.SKIPPED.has(part))).sort((a, b) => a.length - b.length);
    return { paths, truncated: false, notices: [] };
  }

  async search(_root: string, text: string): Promise<FsTextMatches> {
    this.opCalls.push(`search ${text}`);
    const q = text.trim().toLowerCase();
    const hits = [...this.files].flatMap(([path, file]) => file.text.split("\n").flatMap((line, i) => (q !== "" && line.toLowerCase().includes(q) ? [{ path, line: i + 1, text: line.trim() }] : [])));
    return { hits, truncated: false, filesRead: this.files.size, notices: [] };
  }

  async write(root: string, path: string, text: string, bom: boolean, expectedVersion: string): Promise<FsWritten> {
    this.writeCalls.push({ root, path, text, bom, expectedVersion });
    await this.enter(`write:${path}`);
    const file = this.files.get(path);
    if (!file) throw new FsError("notFound", `"${path}" was not found`);
    if (this.version(file) !== expectedVersion) throw new FsError("conflict", `"${path}" changed on disk since it was opened; nothing was saved`);
    this.put(path, text, bom);
    return { version: this.version(this.files.get(path)!) };
  }
}
