import { useCallback, useEffect, useLayoutEffect, useReducer, useRef, useState, type KeyboardEvent } from "react";
import { basicSetup } from "codemirror";
import { Compartment, EditorSelection, EditorState } from "@codemirror/state";
import { EditorView, keymap } from "@codemirror/view";
import { Eye, Pencil, Save, SaveAll, WrapText, X } from "lucide-react";
import "./Editor.css";
import { FsError, type FsClient } from "../../fs/fsClient";
import { editorHighlight, editorTheme } from "./editorTheme";
import { languageFor } from "./language";
import { fromEditorText } from "./lineEndings";
import { ImageView, OfficeView, PdfView, Preview, isImagePath, isOfficePath, isPdfPath, previewKindOf } from "./Preview";
import { initialTabs, tabsReducer, type Tab } from "./tabsModel";
import { StatusCue, useStatusCue } from "../../shell/StatusCue";
import { Button, IconButton } from "../../ui";

const themeMode = new Compartment();
const wrapMode = new Compartment();

const WRAP_KEY = "dream-command.editor.wrap";
const FONT_KEY = "dream-command.editor.font-size";
const FONT_MIN = 10;
const FONT_MAX = 24;
const FONT_DEFAULT = 13;
/** How often the files that are open are looked at again, in milliseconds: an agent or a build may have written them. */
export const WATCH_INTERVAL_MS = 3000;

function savedWrap(): boolean {
  try {
    return window.localStorage.getItem(WRAP_KEY) === "true";
  } catch {
    return false;
  }
}
function savedFont(): number {
  try {
    const n = Number(window.localStorage.getItem(FONT_KEY));
    return Number.isFinite(n) && n >= FONT_MIN && n <= FONT_MAX ? Math.round(n) : FONT_DEFAULT;
  } catch {
    return FONT_DEFAULT;
  }
}
const colorMode = () => EditorView.theme({}, { dark: document.documentElement.dataset.theme !== "light" });

export interface EditorProps {
  /** The folder the files are in. A new folder closes every tab. */
  root: string;
  client: FsClient;
  /** Asks for a file to be opened. A new object, even for the same path, is a new request (it shows the tab again). */
  openRequest: { path: string; nonce: number } | null;
  /** Called with the path of the tab that is shown, or null when none is. */
  onActiveChange?: (path: string | null) => void;
  /** Called when whether any tab has unsaved changes changes. */
  onDirtyChange?: (dirty: boolean) => void;
}

const message = (error: unknown) => (error instanceof Error ? error.message : String(error));

const ENDING_LABEL = { lf: "LF", crlf: "CRLF" } as const;

/** What is shown in the editor now, so that it can be put back into its tab when another tab is shown. */
interface Shown {
  path: string;
  generation: number;
  /** Set the moment the text changes, ahead of React's render of the tab's `dirty`, so a save pressed at once is not skipped. */
  edited: boolean;
}

export function Editor({ root, client, openRequest, onActiveChange, onDirtyChange }: EditorProps) {
  const [state, dispatch] = useReducer(tabsReducer, initialTabs);
  const [closing, setClosing] = useState<string | null>(null);
  const [cursor, setCursor] = useState({ line: 1, column: 1 });
  const [wrap, setWrap] = useState(savedWrap);
  const [fontSize, setFontSize] = useState(savedFont);
  const [notes, setNotes] = useState<Record<string, string>>({});
  // Files shown as a preview (Markdown, HTML, SVG) hold the text they were opened with while the editor is hidden.
  const [previews, setPreviews] = useState<Record<string, string>>({});
  const wrapRef = useRef(wrap);
  wrapRef.current = wrap;
  const host = useRef<HTMLDivElement>(null);
  // The one editor. Every tab is shown in it in turn; see the effect that shows the active tab.
  const view = useRef<EditorView | null>(null);
  const shown = useRef<Shown | null>(null);
  const stateRef = useRef(state);
  const rootGeneration = useRef(0);
  const handled = useRef<EditorProps["openRequest"]>(null);
  const saving = useRef(new Set<string>());
  const saveRef = useRef<() => void>(() => {});
  const [cue, say] = useStatusCue();
  const tabElements = useRef(new Map<string, HTMLElement>());
  const focusTab = useRef(false);
  const callbacks = useRef({ onActiveChange, onDirtyChange });
  useLayoutEffect(() => {
    stateRef.current = state;
    callbacks.current = { onActiveChange, onDirtyChange };
  });

  const active = state.tabs.find((t) => t.path === state.active) ?? null;
  const ready = active?.status === "ready";

  // A new folder: every tab, and every answer still on its way, belongs to the old one.
  useEffect(() => {
    rootGeneration.current += 1;
    dispatch({ type: "reset" });
    setClosing(null);
    saving.current.clear();
    return () => {
      rootGeneration.current += 1;
    };
  }, [root, client]);

  const load = (path: string) => {
    const mine = rootGeneration.current;
    // A picture, a PDF, an Excel or a Word file is shown by its own viewer; it is not read as text (it may even read as text, and then be edited).
    if ((isPdfPath(path) && client.readPdf) || (isImagePath(path) && client.readImage) || (isOfficePath(path) && client.readOffice)) {
      dispatch({ type: "failed", path, message: "Shown as a file, not as text." });
      return;
    }
    client.read(root, path).then(
      (file) => {
        if (mine === rootGeneration.current) dispatch({ type: "loaded", path, file });
      },
      (error: unknown) => {
        if (mine === rootGeneration.current) dispatch({ type: "failed", path, message: message(error) });
      }
    );
  };

  useEffect(() => {
    if (!openRequest || handled.current === openRequest) return;
    handled.current = openRequest;
    const existing = stateRef.current.tabs.find((t) => t.path === openRequest.path);
    dispatch({ type: "open", path: openRequest.path });
    if (!existing) load(openRequest.path);
    else if (existing.status === "failed") {
      dispatch({ type: "retry", path: openRequest.path });
      load(openRequest.path);
    }
    // eslint-disable-next-line react-hooks/exhaustive-deps -- a request is acted on once, whatever else changes
  }, [openRequest]);

  // The single editor is made once and lives as long as the component.
  useEffect(() => {
    if (!host.current) return;
    const editor = new EditorView({ parent: host.current });
    view.current = editor;
    const themeObserver = new MutationObserver(() => {
      if (shown.current) editor.dispatch({ effects: themeMode.reconfigure(colorMode()) });
    });
    themeObserver.observe(document.documentElement, { attributes: true, attributeFilter: ["data-theme"] });
    return () => {
      themeObserver.disconnect();
      editor.destroy();
      view.current = null;
      shown.current = null;
    };
  }, []);

  const makeState = (tab: Tab): EditorState => {
    const length = tab.text.length;
    const selection = EditorSelection.single(Math.min(tab.selection.anchor, length), Math.min(tab.selection.head, length));
    return EditorState.create({
      doc: tab.text,
      selection,
      extensions: [
        basicSetup,
        editorTheme,
        themeMode.of(colorMode()),
        wrapMode.of(wrapRef.current ? EditorView.lineWrapping : []),
        editorHighlight,
        languageFor(tab.path).extension,
        EditorState.readOnly.of(tab.readOnlyReason !== null),
        keymap.of([
          {
            key: "Mod-s",
            preventDefault: true,
            run: () => {
              saveRef.current();
              return true;
            }
          }
        ]),
        EditorView.updateListener.of((update) => {
          const at = shown.current;
          if (update.docChanged && at) {
            at.edited = true;
            const tab = stateRef.current.tabs.find((t) => t.path === at.path);
            if (tab && !tab.dirty) dispatch({ type: "edited", path: at.path });
          }
          if (update.docChanged || update.selectionSet) {
            const head = update.state.selection.main.head;
            const line = update.state.doc.lineAt(head);
            setCursor({ line: line.number, column: head - line.from + 1 });
          }
        })
      ]
    });
  };

  // Show the active tab in the editor. The tab that was shown is first put back into its tab as plain text and a
  // cursor, so only the tab in front holds a live editor. A tab that is not ready, or none, shows an empty one.
  useEffect(() => {
    const editor = view.current;
    if (!editor) return;
    const was = shown.current;
    const same = was !== null && active !== null && ready && was.path === active.path && was.generation === active.generation;
    if (same) return;
    if (was) {
      const leaving = stateRef.current.tabs.find((t) => t.path === was.path);
      // A tab whose text was just replaced from disk, or that was closed, has nothing to put back.
      if (leaving && leaving.generation === was.generation) {
        const main = editor.state.selection.main;
        dispatch({ type: "snapshot", path: was.path, text: editor.state.doc.toString(), selection: { anchor: main.anchor, head: main.head } });
      }
    }
    if (active && ready) {
      editor.setState(makeState(active));
      shown.current = { path: active.path, generation: active.generation, edited: false };
      const head = editor.state.selection.main.head;
      const line = editor.state.doc.lineAt(head);
      setCursor({ line: line.number, column: head - line.from + 1 });
    } else if (was) {
      editor.setState(EditorState.create({ doc: "" }));
      shown.current = null;
    }
    // eslint-disable-next-line react-hooks/exhaustive-deps -- shown when the tab, its text or its readiness changes
  }, [active?.path, active?.generation, ready]);

  useEffect(() => {
    view.current?.dispatch({ effects: wrapMode.reconfigure(wrap ? EditorView.lineWrapping : []) });
  }, [wrap]);
  // Remembered only when the owner changes them, so opening the editor writes nothing.
  const remember = (key: string, value: string) => {
    try {
      window.localStorage.setItem(key, value);
    } catch {
      // the choice lasts for this window when storage is unavailable
    }
  };
  const togglePreview = (path: string) => setPreviews((held) => {
    if (path in held) { const { [path]: _gone, ...rest } = held; return rest; }
    return { ...held, [path]: view.current?.state.doc.toString() ?? "" };
  });
  const chooseWrap = () => {
    setWrap(!wrap);
    remember(WRAP_KEY, String(!wrap));
  };
  const chooseFont = (size: number) => {
    const next = Math.min(FONT_MAX, Math.max(FONT_MIN, size));
    setFontSize(next);
    remember(FONT_KEY, String(next));
  };

  // Files change under the editor: an agent writes them, a build rewrites them. Every few seconds, and when the window comes
  // back to the front, each open file is read again. A file with no edits is replaced by the new text and says so; a file with
  // edits is never replaced: it is marked as changed, and the owner chooses (reload, or overwrite on purpose).
  useEffect(() => {
    if (root === "") return;
    let alive = true;
    let busy = false;
    const mine = rootGeneration.current;
    const check = async () => {
      if (busy || document.hidden) return;
      busy = true;
      try {
        for (const tab of stateRef.current.tabs) {
          if (tab.status !== "ready" || saving.current.has(tab.path)) continue;
          try {
            const file = await client.read(root, tab.path);
            if (!alive || mine !== rootGeneration.current) return;
            const now = stateRef.current.tabs.find((t) => t.path === tab.path);
            if (!now || now.status !== "ready" || now.version === file.version || saving.current.has(now.path)) continue;
            if (now.dirty || (shown.current?.path === now.path && shown.current.edited)) {
              if (now.problem?.kind !== "conflict") dispatch({ type: "saveFailed", path: now.path, kind: "conflict", message: `${now.name} changed on disk while it has unsaved edits here.` });
            } else {
              dispatch({ type: "loaded", path: now.path, file });
              setNotes((n) => ({ ...n, [now.path]: `${now.name} changed on disk and was reloaded.` }));
            }
          } catch (error) {
            if (!alive || mine !== rootGeneration.current) return;
            const now = stateRef.current.tabs.find((t) => t.path === tab.path);
            if (error instanceof FsError && error.kind === "notFound" && now && !now.problem) {
              dispatch({ type: "saveFailed", path: tab.path, kind: "error", message: `${tab.name} is no longer on disk: it was deleted or renamed. Saving would make it again.` });
            }
          }
        }
      } finally {
        busy = false;
      }
    };
    const timer = window.setInterval(() => void check(), WATCH_INTERVAL_MS);
    const onFocus = () => void check();
    window.addEventListener("focus", onFocus);
    return () => {
      alive = false;
      window.clearInterval(timer);
      window.removeEventListener("focus", onFocus);
    };
  }, [root, client]);

  useEffect(() => {
    callbacks.current.onActiveChange?.(state.active);
  }, [state.active]);

  const anyDirty = state.tabs.some((t) => t.dirty);
  useEffect(() => {
    callbacks.current.onDirtyChange?.(anyDirty);
  }, [anyDirty]);

  useEffect(() => {
    if (state.active === null) return;
    const element = tabElements.current.get(state.active);
    // With more tabs than fit, a tab that was just opened or chosen can be out of view in the strip. The whole tab is
    // scrolled to, its close button included: scrolling only the button leaves the close button behind the edge.
    (element?.parentElement ?? element)?.scrollIntoView?.({ block: "nearest", inline: "nearest" });
    if (!focusTab.current) return;
    focusTab.current = false;
    element?.focus();
  }, [state.active]);

  // Save the shown tab. `overwrite` first reads the file as it is now and saves over that version: what the owner
  // chooses after a conflict, knowing the disk's text is lost.
  const save = useCallback(
    async (overwrite: boolean) => {
      const editor = view.current;
      const at = shown.current;
      const tab = at ? stateRef.current.tabs.find((t) => t.path === at.path) : undefined;
      if (!editor || !at || !tab || tab.status !== "ready" || tab.readOnlyReason !== null || saving.current.has(tab.path)) return;
      if (!tab.dirty && !at.edited && !overwrite) return;
      const mine = rootGeneration.current;
      const doc = editor.state.doc;
      const text = fromEditorText(doc.toString(), tab.ending);
      saving.current.add(tab.path);
      dispatch({ type: "saving", path: tab.path });
      try {
        let version = tab.version;
        let bom = tab.bom;
        if (overwrite) {
          const onDisk = await client.read(root, tab.path);
          version = onDisk.version;
          bom = onDisk.bom;
        }
        const written = await client.write(root, tab.path, text, bom, version);
        if (mine !== rootGeneration.current) return;
        // Edits made while the save was under way are not in what was written: the tab is still unsaved.
        const now = shown.current?.path === tab.path ? view.current : null;
        const current = stateRef.current.tabs.find((t) => t.path === tab.path);
        const stillDirty = now ? now.state.doc !== doc : (current?.text ?? "") !== doc.toString();
        if (shown.current?.path === tab.path) shown.current.edited = stillDirty;
        dispatch({ type: "saved", path: tab.path, version: written.version, stillDirty });
        say(`Saved ${tab.name}`);
      } catch (error) {
        if (mine !== rootGeneration.current) return;
        const conflict = error instanceof FsError && error.kind === "conflict";
        dispatch({ type: "saveFailed", path: tab.path, kind: conflict ? "conflict" : "error", message: message(error) });
      } finally {
        saving.current.delete(tab.path);
      }
    },
    [client, root, say]
  );
  saveRef.current = () => void save(false);

  // Saves every tab with unsaved text. The shown tab is saved from the editor; the others from the text kept in their tabs.
  const saveAll = async () => {
    for (const tab of stateRef.current.tabs) {
      if (!tab.dirty || tab.status !== "ready" || tab.readOnlyReason !== null || saving.current.has(tab.path)) continue;
      if (shown.current?.path === tab.path) {
        await save(false);
        continue;
      }
      const mine = rootGeneration.current;
      saving.current.add(tab.path);
      dispatch({ type: "saving", path: tab.path });
      try {
        const written = await client.write(root, tab.path, fromEditorText(tab.text, tab.ending), tab.bom, tab.version);
        if (mine === rootGeneration.current) {
          dispatch({ type: "saved", path: tab.path, version: written.version, stillDirty: false });
          say(`Saved ${tab.name}`);
        }
      } catch (error) {
        if (mine === rootGeneration.current) dispatch({ type: "saveFailed", path: tab.path, kind: error instanceof FsError && error.kind === "conflict" ? "conflict" : "error", message: message(error) });
      } finally {
        saving.current.delete(tab.path);
      }
    }
  };

  const reload = async (path: string) => {
    const mine = rootGeneration.current;
    try {
      const file = await client.read(root, path);
      if (mine === rootGeneration.current) dispatch({ type: "loaded", path, file });
    } catch (error) {
      if (mine === rootGeneration.current) dispatch({ type: "saveFailed", path, kind: "error", message: message(error) });
    }
  };

  const requestClose = (tab: Tab) => {
    if (tab.dirty) setClosing(tab.path);
    else dispatch({ type: "close", path: tab.path });
  };

  const onTabKeyDown = (event: KeyboardEvent<HTMLDivElement>) => {
    if (state.tabs.length === 0) return;
    const index = Math.max(0, state.tabs.findIndex((t) => t.path === state.active));
    const last = state.tabs.length - 1;
    const target = { ArrowRight: index === last ? 0 : index + 1, ArrowLeft: index === 0 ? last : index - 1, Home: 0, End: last }[event.key as string];
    if (target === undefined) return;
    event.preventDefault();
    focusTab.current = true;
    dispatch({ type: "activate", path: state.tabs[target].path });
  };

  // A picture is not text, so it fails to open as text; it is shown as a picture instead.
  const asPicture = !!active && active.status === "failed" && isImagePath(active.path) && !!client.readImage;
  const asPdf = !!active && active.status === "failed" && isPdfPath(active.path) && !!client.readPdf;
  const asOffice = !!active && active.status === "failed" && isOfficePath(active.path) && !!client.readOffice;
  const previewing = active && ready && active.path in previews ? previewKindOf(active.path) : null;
  const closingTab = closing === null ? null : (state.tabs.find((t) => t.path === closing) ?? null);

  return (
    <div className="editor">
      {state.tabs.length > 0 ? (
        <div className="ed-tabbar">
          <div className="ed-tabs" role="tablist" aria-label="Open files" onKeyDown={onTabKeyDown}>
            {state.tabs.map((tab) => (
              <div key={tab.path} className={`ed-tab${tab.path === state.active ? " ed-tab-active" : ""}`} role="presentation">
                <button
                  type="button"
                  role="tab"
                  title={tab.path}
                  aria-selected={tab.path === state.active}
                  tabIndex={tab.path === state.active ? 0 : -1}
                  ref={(el) => {
                    if (el) tabElements.current.set(tab.path, el);
                    else tabElements.current.delete(tab.path);
                  }}
                  onClick={() => dispatch({ type: "activate", path: tab.path })}
                  onAuxClick={(event) => {
                    if (event.button === 1) {
                      event.preventDefault();
                      requestClose(tab);
                    }
                  }}
                >
                  {tab.name}
                  {tab.dirty ? <span className="ed-dot" role="img" aria-label="Unsaved changes" /> : null}
                </button>
                <button type="button" className="ed-close" aria-label={`Close ${tab.name}`} onClick={() => requestClose(tab)}>
                  <X size={12} aria-hidden="true" />
                </button>
              </div>
            ))}
          </div>
          <IconButton
            className="ed-save"
            label={active?.saving ? "Saving…" : "Save"}
            disabled={!active || !ready || !active.dirty || active.saving || active.readOnlyReason !== null}
            onClick={() => void save(false)}
          >
            <Save size={15} aria-hidden="true" />
          </IconButton>
          <IconButton className="ed-tool" label="Save all" disabled={!anyDirty} onClick={() => void saveAll()}>
            <SaveAll size={15} aria-hidden="true" />
          </IconButton>
          {active && ready && previewKindOf(active.path) ? (
            <IconButton className="ed-tool" label={active.path in previews ? "Edit" : "Preview"} hint={active.path in previews ? "Back to the text" : "Show this file as it will look; nothing in it runs"} aria-pressed={active.path in previews} onClick={() => togglePreview(active.path)}>
              {active.path in previews ? <Pencil size={15} aria-hidden="true" /> : <Eye size={15} aria-hidden="true" />}
            </IconButton>
          ) : null}
          <StatusCue text={cue} label="Editor activity" />
          <IconButton className="ed-tool" label="Wrap long lines" aria-pressed={wrap} onClick={chooseWrap}>
            <WrapText size={15} aria-hidden="true" />
          </IconButton>
          <IconButton className="ed-tool ed-font" label="Smaller text" disabled={fontSize <= FONT_MIN} onClick={() => chooseFont(fontSize - 1)}>A−</IconButton>
          <IconButton className="ed-tool ed-font" label="Larger text" disabled={fontSize >= FONT_MAX} onClick={() => chooseFont(fontSize + 1)}>A+</IconButton>
        </div>
      ) : null}

      {closingTab ? (
        <div role="alertdialog" aria-label="Unsaved changes" className="ed-banner ed-confirm">
          <span>Close {closingTab.name} and lose its unsaved changes?</span>
          <Button onClick={() => {
              dispatch({ type: "close", path: closingTab.path });
              setClosing(null);
            }}>
            Discard changes
          </Button>
          <Button onClick={() => setClosing(null)}>
            Keep editing
          </Button>
        </div>
      ) : null}

      {active?.status === "failed" && !asPicture && !asPdf && !asOffice ? (
        <div role="alert" className="ed-banner ed-problem">
          <span>{active.error}</span>
          <Button onClick={() => {
              dispatch({ type: "retry", path: active.path });
              load(active.path);
            }}>
            Try again
          </Button>
        </div>
      ) : null}

      {active && ready && active.problem ? (
        <div role="alert" className="ed-banner ed-problem">
          <span>{active.problem.message}</span>
          {active.problem.kind === "conflict" ? (
            <>
              <Button onClick={() => void reload(active.path)}>
                Reload from disk
              </Button>
              <Button onClick={() => void save(true)}>
                Overwrite file
              </Button>
            </>
          ) : null}
          <Button onClick={() => dispatch({ type: "dismissProblem", path: active.path })}>
            Dismiss
          </Button>
        </div>
      ) : null}

      {active && ready && notes[active.path] ? (
        <div role="status" className="ed-banner ed-note">
          <span>{notes[active.path]}</span>
          <Button onClick={() => setNotes((n) => { const { [active.path]: _gone, ...rest } = n; return rest; })}>Dismiss</Button>
        </div>
      ) : null}

      {active && ready && active.readOnlyReason ? (
        <div role="note" className="ed-banner ed-note">
          {active.readOnlyReason}
        </div>
      ) : null}

      {active?.status === "loading" ? (
        <div role="status" className="ed-message">
          Loading…
        </div>
      ) : null}
      {state.tabs.length === 0 ? <div className="ed-message">Open a file from the tree.</div> : null}

      {asPicture && active ? <ImageView root={root} path={active.path} client={client} /> : null}
      {asPdf && active ? <PdfView root={root} path={active.path} client={client} /> : null}
      {asOffice && active ? <OfficeView root={root} path={active.path} client={client} /> : null}
      {previewing && active ? <Preview kind={previewing} text={previews[active.path]} path={active.path} /> : null}
      <div className={`ed-host${ready && !previewing ? "" : " ed-hidden"}`} ref={host} role="tabpanel" aria-label={active ? active.path : "Editor"} style={{ "--ed-font-size": `${fontSize}px` } as React.CSSProperties} />

      {active && ready ? (
        <div className="ed-status">
          <span>
            Ln {cursor.line}, Col {cursor.column}
          </span>
          <span>{languageFor(active.path).name}</span>
          <span>{active.readOnlyReason ? "Mixed" : ENDING_LABEL[active.ending]}</span>
          <span>{active.bom ? "UTF-8 (BOM)" : "UTF-8"}</span>
          {active.readOnlyReason ? <span>Read-only</span> : null}
        </div>
      ) : null}
    </div>
  );
}
