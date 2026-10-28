import { basicSetup } from "codemirror";
import { EditorState, type Extension } from "@codemirror/state";
import { EditorView } from "@codemirror/view";
import { undo } from "@codemirror/commands";
import { language as languageFacet } from "@codemirror/language";
import { javascript } from "@codemirror/lang-javascript";
import { rust } from "@codemirror/lang-rust";
import { css } from "@codemirror/lang-css";
import { markdown } from "@codemirror/lang-markdown";
import { languageFor, type BenchFile, type EditorAdapter, type LanguageId } from "./adapter";

// The name CodeMirror gives the language it applied, for each language id.
const appliedName: Record<LanguageId, string | null> = {
  typescript: "typescript",
  javascript: "javascript",
  rust: "rust",
  css: "css",
  markdown: "markdown",
  plaintext: null
};

function extensionFor(id: LanguageId): Extension {
  switch (id) {
    case "typescript":
      return javascript({ typescript: true, jsx: true });
    case "javascript":
      return javascript({ jsx: true });
    case "rust":
      return rust();
    case "css":
      return css();
    case "markdown":
      return markdown();
    default:
      return [];
  }
}

// A typical IDE editor: the standard CodeMirror setup (line numbers, folding, history, bracket
// matching, search, autocompletion) plus a language. One EditorState per tab, swapped into one view.
export class CodeMirrorAdapter implements EditorAdapter {
  readonly name = "codemirror" as const;
  private view: EditorView | null = null;
  private states = new Map<string, EditorState>();
  private active: string | null = null;

  mount(host: HTMLElement): void {
    this.view = new EditorView({ parent: host });
  }

  open(file: BenchFile): void {
    if (!this.states.has(file.name)) {
      this.states.set(
        file.name,
        EditorState.create({ doc: file.text, extensions: [basicSetup, extensionFor(languageFor(file.name))] })
      );
    }
    this.activate(file.name);
  }

  activate(name: string): void {
    const view = this.requireView();
    if (!this.states.has(name)) throw new Error(`No open tab named ${name}`);
    // Save the tab being left first, so showing the tab that is already shown keeps its edits.
    if (this.active !== null) this.states.set(this.active, view.state);
    view.setState(this.states.get(name) as EditorState);
    this.active = name;
  }

  tabs(): string[] {
    return [...this.states.keys()];
  }

  text(): string {
    return this.requireView().state.doc.toString();
  }

  language(): LanguageId {
    const view = this.requireView();
    if (this.active === null) throw new Error("No tab is shown");
    const expected = languageFor(this.active);
    const applied = view.state.facet(languageFacet)?.name ?? null;
    if (applied !== appliedName[expected]) {
      throw new Error(`${this.active} should be highlighted as ${expected} but CodeMirror applied ${applied}`);
    }
    return expected;
  }

  insert(text: string): void {
    this.requireView().dispatch({ changes: { from: 0, insert: text } });
  }

  moveCursor(offset: number): void {
    this.requireView().dispatch({ selection: { anchor: offset } });
  }

  cursorOffset(): number {
    return this.requireView().state.selection.main.head;
  }

  undo(): void {
    undo(this.requireView());
  }

  dispose(): void {
    this.view?.destroy();
    this.view = null;
    this.states.clear();
    this.active = null;
  }

  private requireView(): EditorView {
    if (!this.view) throw new Error("Not mounted");
    return this.view;
  }
}
