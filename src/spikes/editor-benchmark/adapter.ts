// The thin interface ADR 0003 asks for, so the editor choice stays reversible. Both candidates
// implement it, and the benchmark drives them only through it.

export interface BenchFile {
  name: string;
  text: string;
}

export type LanguageId = "typescript" | "javascript" | "rust" | "css" | "markdown" | "plaintext";

export interface EditorAdapter {
  readonly name: "codemirror" | "monaco";
  /** Create the editor inside host. Nothing is shown until a file is opened. */
  mount(host: HTMLElement): void;
  /** Open a file in a tab and show it. Opening a name that is already open shows that tab. */
  open(file: BenchFile): void;
  /** Show an open tab. Throws if no tab has that name. */
  activate(name: string): void;
  /** Names of the open tabs, in the order they were opened. */
  tabs(): string[];
  /** Text of the tab being shown, including edits. */
  text(): string;
  /** Language the tab being shown is highlighted as. */
  language(): LanguageId;
  /** Insert text at the start of the tab being shown. */
  insert(text: string): void;
  /** Put the cursor at a character offset in the tab being shown. */
  moveCursor(offset: number): void;
  /** Character offset of the cursor in the tab being shown. */
  cursorOffset(): number;
  /** Take back the last edit in the tab being shown. */
  undo(): void;
  /** Remove everything this adapter added to the page. */
  dispose(): void;
}

export function languageFor(fileName: string): LanguageId {
  const dot = fileName.lastIndexOf(".");
  const extension = dot === -1 ? "" : fileName.slice(dot + 1).toLowerCase();
  switch (extension) {
    case "ts":
    case "tsx":
      return "typescript";
    case "js":
    case "jsx":
    case "mjs":
      return "javascript";
    case "rs":
      return "rust";
    case "css":
      return "css";
    case "md":
      return "markdown";
    default:
      return "plaintext";
  }
}
