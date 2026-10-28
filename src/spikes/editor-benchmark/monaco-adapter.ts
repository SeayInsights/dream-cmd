import * as monaco from "monaco-editor";
import { languageFor, type BenchFile, type EditorAdapter, type LanguageId } from "./adapter";

// Monaco as it is normally embedded: the full editor with its bundled languages. The minimap is
// turned off because the CodeMirror setup has none; everything else is Monaco's default. One text
// model per tab, with its view state (scroll, cursor) saved when another tab is shown.
export class MonacoAdapter implements EditorAdapter {
  readonly name = "monaco" as const;
  private editor: monaco.editor.IStandaloneCodeEditor | null = null;
  private host: HTMLElement | null = null;
  private models = new Map<string, monaco.editor.ITextModel>();
  private viewStates = new Map<string, monaco.editor.ICodeEditorViewState | null>();
  private active: string | null = null;

  mount(host: HTMLElement): void {
    this.host = host;
    this.editor = monaco.editor.create(host, {
      minimap: { enabled: false },
      automaticLayout: false,
      scrollBeyondLastLine: false,
      fontSize: 13,
      theme: "vs-dark"
    });
  }

  open(file: BenchFile): void {
    if (!this.models.has(file.name)) {
      const uri = monaco.Uri.parse(`inmemory://bench/${file.name}`);
      this.models.set(file.name, monaco.editor.createModel(file.text, languageFor(file.name), uri));
    }
    this.activate(file.name);
  }

  activate(name: string): void {
    const editor = this.requireEditor();
    const next = this.models.get(name);
    if (!next) throw new Error(`No open tab named ${name}`);
    if (this.active !== null) this.viewStates.set(this.active, editor.saveViewState());
    editor.setModel(next);
    const saved = this.viewStates.get(name);
    if (saved) editor.restoreViewState(saved);
    this.active = name;
  }

  tabs(): string[] {
    return [...this.models.keys()];
  }

  text(): string {
    return this.requireModel().getValue();
  }

  language(): LanguageId {
    return this.requireModel().getLanguageId() as LanguageId;
  }

  insert(text: string): void {
    this.requireEditor().executeEdits("bench", [{ range: new monaco.Range(1, 1, 1, 1), text }]);
  }

  moveCursor(offset: number): void {
    this.requireEditor().setPosition(this.requireModel().getPositionAt(offset));
  }

  cursorOffset(): number {
    const position = this.requireEditor().getPosition();
    if (!position) throw new Error("No cursor");
    return this.requireModel().getOffsetAt(position);
  }

  undo(): void {
    this.requireEditor().trigger("bench", "undo", null);
  }

  dispose(): void {
    this.editor?.dispose();
    for (const model of this.models.values()) model.dispose();
    this.models.clear();
    this.viewStates.clear();
    this.editor = null;
    this.active = null;
    this.host?.replaceChildren();
    this.host = null;
  }

  private requireEditor(): monaco.editor.IStandaloneCodeEditor {
    if (!this.editor) throw new Error("Not mounted");
    return this.editor;
  }

  private requireModel(): monaco.editor.ITextModel {
    const model = this.requireEditor().getModel();
    if (!model) throw new Error("No tab is shown");
    return model;
  }
}
