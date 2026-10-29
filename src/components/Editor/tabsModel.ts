import type { FsFile } from "../../fs/fsClient";
import { detectLineEnding, toEditorText, type LineEnding } from "./lineEndings";

// The open tabs, as plain data. Only the tab that is shown has an editor behind it (see Editor.tsx); every other
// tab is what is in this file: its text, where the cursor was, and what is needed to save it. That is the memory
// rule for the editor: a tab costs its text, not a live editor. Everything here is a plain object, so a test can
// say it holds nothing else.

export interface Selection {
  anchor: number;
  head: number;
}

export interface Problem {
  /** "conflict": the file changed on disk since it was opened. "error": anything else that stopped a save. */
  kind: "conflict" | "error";
  message: string;
}

export interface Tab {
  /** The file's path from the folder, with forward slashes: what the tab is. */
  path: string;
  name: string;
  status: "loading" | "ready" | "failed";
  /** Why the file could not be read, when `status` is "failed". */
  error: string | null;
  /**
   * The text, with LF line breaks. For the tab that is shown this is the text as it was when the tab was last
   * shown or read; the live text is in the editor. Taken from the editor again when the tab is left.
   */
  text: string;
  selection: Selection;
  bom: boolean;
  /** The file's own line ending, put back on save. */
  ending: Exclude<LineEnding, "mixed">;
  /** Set for a file the editor must not change, with the reason. */
  readOnlyReason: string | null;
  /** What the file was when it was read, which a save must name. */
  version: string;
  /** Edited since it was read or last saved. Set by the first change; an undo back to the saved text does not clear it. */
  dirty: boolean;
  saving: boolean;
  problem: Problem | null;
  /** Goes up whenever the text is replaced from disk, which is how the editor knows to show the new text. */
  generation: number;
}

export interface TabsState {
  tabs: Tab[];
  active: string | null;
}

export const initialTabs: TabsState = { tabs: [], active: null };

export type TabsAction =
  | { type: "open"; path: string }
  | { type: "loaded"; path: string; file: FsFile }
  | { type: "failed"; path: string; message: string }
  | { type: "activate"; path: string }
  | { type: "close"; path: string }
  | { type: "snapshot"; path: string; text: string; selection: Selection }
  | { type: "edited"; path: string }
  | { type: "saving"; path: string }
  | { type: "saved"; path: string; version: string; stillDirty: boolean }
  | { type: "saveFailed"; path: string; kind: Problem["kind"]; message: string }
  | { type: "dismissProblem"; path: string }
  | { type: "retry"; path: string }
  | { type: "reset" };

const nameOf = (path: string) => path.slice(path.lastIndexOf("/") + 1);

function newTab(path: string): Tab {
  return {
    path,
    name: nameOf(path),
    status: "loading",
    error: null,
    text: "",
    selection: { anchor: 0, head: 0 },
    bom: false,
    ending: "lf",
    readOnlyReason: null,
    version: "",
    dirty: false,
    saving: false,
    problem: null,
    generation: 0
  };
}

function update(state: TabsState, path: string, change: (tab: Tab) => Tab): TabsState {
  const index = state.tabs.findIndex((t) => t.path === path);
  if (index < 0) return state;
  const tabs = state.tabs.slice();
  tabs[index] = change(state.tabs[index]);
  return { ...state, tabs };
}

export function tabsReducer(state: TabsState, action: TabsAction): TabsState {
  switch (action.type) {
    case "open":
      if (state.tabs.some((t) => t.path === action.path)) return { ...state, active: action.path };
      return { tabs: [...state.tabs, newTab(action.path)], active: action.path };

    case "loaded":
      return update(state, action.path, (tab) => {
        const ending = detectLineEnding(action.file.text);
        const mixed = ending === "mixed";
        return {
          ...tab,
          status: "ready",
          error: null,
          // A file with mixed line endings is shown as it is and not changed: normalising it would be a silent edit.
          text: mixed ? action.file.text : toEditorText(action.file.text, ending),
          selection: { anchor: 0, head: 0 },
          bom: action.file.bom,
          ending: mixed ? "lf" : ending,
          readOnlyReason: mixed ? "This file mixes line endings (LF with CRLF, or a lone CR), so it is read-only: saving would change them." : null,
          version: action.file.version,
          dirty: false,
          saving: false,
          problem: null,
          generation: tab.generation + 1
        };
      });

    case "failed":
      return update(state, action.path, (tab) => ({ ...tab, status: "failed", error: action.message }));

    case "retry":
      return update(state, action.path, (tab) => ({ ...tab, status: "loading", error: null }));

    case "activate":
      return state.tabs.some((t) => t.path === action.path) ? { ...state, active: action.path } : state;

    case "close": {
      const index = state.tabs.findIndex((t) => t.path === action.path);
      if (index < 0) return state;
      const tabs = state.tabs.filter((t) => t.path !== action.path);
      if (state.active !== action.path) return { ...state, tabs };
      // The neighbour on the right takes its place; at the end of the row, the one on the left.
      const next = tabs[index] ?? tabs[index - 1] ?? null;
      return { tabs, active: next ? next.path : null };
    }

    case "snapshot":
      return update(state, action.path, (tab) => ({ ...tab, text: action.text, selection: action.selection }));

    case "edited":
      return update(state, action.path, (tab) => (tab.dirty ? tab : { ...tab, dirty: true }));

    case "saving":
      return update(state, action.path, (tab) => ({ ...tab, saving: true, problem: null }));

    case "saved":
      return update(state, action.path, (tab) => ({ ...tab, saving: false, dirty: action.stillDirty, version: action.version, problem: null }));

    case "saveFailed":
      return update(state, action.path, (tab) => ({ ...tab, saving: false, problem: { kind: action.kind, message: action.message } }));

    case "dismissProblem":
      return update(state, action.path, (tab) => ({ ...tab, problem: null }));

    case "reset":
      return initialTabs;
  }
}
