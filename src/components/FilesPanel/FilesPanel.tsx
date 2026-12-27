import { useEffect, useRef, useState, type FormEvent } from "react";
import { FolderInput, FolderSearch, PanelLeftClose, PanelLeftOpen, Search } from "lucide-react";
import "./FilesPanel.css";
import { Editor } from "../Editor";
import { FileTree } from "../FileTree";
import { QuickOpen } from "../QuickOpen";
import { ResizeHandle } from "../ResizeHandle/ResizeHandle";
import type { FsClient } from "../../fs/fsClient";
import { tauriFsClient } from "../../fs/tauriFs";
import { getConfiguredDataMode } from "../../api/client";
import { pickFolder as systemPickFolder } from "../../api/pickFolder";
import { readRecentFolders, rememberFolder } from "../../shell/recentFolders";

export interface FilesPanelProps {
  /** Defaults to the Rust commands. Tests pass a stand-in. */
  client?: FsClient;
  /** A folder to open at the start; without one the panel asks for a path. */
  initialRoot?: string;
  /** Told the folder that is open, each time it changes. A folder the panel is still asking about is not open. */
  onRootChange?: (root: string) => void;
  /** A project navigation request. The file panel decides whether its unsaved edits permit the switch. */
  requestedRoot?: { path: string; sequence: number } | null;
  onRootRequestResult?: (sequence: number, accepted: boolean, reason?: string) => void;
  /** Told whenever any open tab has unsaved changes. */
  onDirtyChange?: (dirty: boolean) => void;
  /** A file to open in the editor. The same path can be asked for again. */
  requestedFile?: { path: string; nonce: number } | null;
  /** Opens a folder dialog starting at the given path. Defaults to the system dialog in the desktop app; without one there is no Browse button. */
  pickFolder?: (start: string) => Promise<string | null>;
}

const FILE_NAVIGATION_KEY = "dream-command.ide.file-navigation";
interface FileNavigationLayout { width: number; collapsed: boolean }
function savedNavigation(): FileNavigationLayout {
  try {
    const saved = JSON.parse(window.localStorage.getItem(FILE_NAVIGATION_KEY) ?? "null") as Partial<FileNavigationLayout> | null;
    return {
      width: typeof saved?.width === "number" && Number.isFinite(saved.width) ? Math.min(420, Math.max(160, Math.round(saved.width))) : 260,
      collapsed: saved?.collapsed === true
    };
  } catch {
    return { width: 260, collapsed: false };
  }
}

/**
 * A folder's files: the tree on the left, the open files in tabs on the right. The folder is named by a path
 * typed in, which is all the app has until it has a window to choose one from.
 */
export function FilesPanel({ client = tauriFsClient, initialRoot = "", onRootChange, requestedRoot = null, onRootRequestResult, onDirtyChange, requestedFile = null, pickFolder = getConfiguredDataMode() === "tauri" ? systemPickFolder : undefined }: FilesPanelProps) {
  const [navigation, setNavigation] = useState(savedNavigation);
  const [layoutSaveError, setLayoutSaveError] = useState(false);
  const changeNavigation = (next: FileNavigationLayout) => {
    setNavigation(next);
    try {
      window.localStorage.setItem(FILE_NAVIGATION_KEY, JSON.stringify(next));
      setLayoutSaveError(false);
    } catch {
      setLayoutSaveError(true);
    }
  };
  const [root, setRoot] = useState(initialRoot.trim());
  const report = useRef(onRootChange);
  report.current = onRootChange;
  const reportRequest = useRef(onRootRequestResult);
  reportRequest.current = onRootRequestResult;
  const reportDirty = useRef(onDirtyChange);
  reportDirty.current = onDirtyChange;
  const [recent, setRecent] = useState(readRecentFolders);
  useEffect(() => {
    if (root !== "") {
      report.current?.(root);
      setRecent(rememberFolder(root));
    }
  }, [root]);
  const [typed, setTyped] = useState(initialRoot);
  const [openRequest, setOpenRequest] = useState<{ path: string; nonce: number } | null>(null);
  const [activePath, setActivePath] = useState<string | null>(null);
  const [dirty, setDirty] = useState(false);
  const [finder, setFinder] = useState<null | "files" | "text">(null);
  useEffect(() => {
    reportDirty.current?.(dirty);
  }, [dirty]);
  const [pending, setPending] = useState<{ path: string; sequence?: number } | null>(null);
  const nonce = useRef(0);
  const currentRoot = useRef(root);
  currentRoot.current = root;
  const currentDirty = useRef(dirty);
  currentDirty.current = dirty;

  useEffect(() => {
    // A confirmation belongs to one request. A newer selection, including one
    // rejected before a folder read, must make the older action unusable.
    setPending(null);
    setTyped(currentRoot.current);
  }, [requestedRoot?.path, requestedRoot?.sequence]);

  useEffect(() => {
    if (!requestedRoot) return;
    const { path, sequence } = requestedRoot;
    const next = path.trim();
    if (next === currentRoot.current) {
      reportRequest.current?.(sequence, true);
      return;
    }
    const previous = currentRoot.current;
    let active = true;
    void client.list(next, "", false).then(() => {
      if (!active) return;
      if (currentRoot.current !== previous) {
        reportRequest.current?.(sequence, false, "The open folder changed while this project was loading. Choose the project again.");
        return;
      }
      setTyped(next);
      if (currentDirty.current) setPending({ path: next, sequence });
      else {
        setRoot(next);
        reportRequest.current?.(sequence, true);
      }
    }).catch((error) => {
      if (active) reportRequest.current?.(sequence, false, `The registered folder could not be opened: ${error instanceof Error ? error.message : String(error)}`);
    });
    return () => { active = false; };
  }, [client, requestedRoot?.path, requestedRoot?.sequence]);

  useEffect(() => {
    if (!requestedFile) return;
    setOpenRequest({ path: requestedFile.path, nonce: requestedFile.nonce });
    setNavigation((current) => current.collapsed ? { ...current, collapsed: false } : current);
  }, [requestedFile?.path, requestedFile?.nonce]);

  const open = (path: string) => {
    const next = path.trim();
    if (next === "" || next === root) return;
    if (dirty) setPending({ path: next });
    else setRoot(next);
  };
  const submit = (event: FormEvent) => {
    event.preventDefault();
    open(typed);
  };
  const browse = () => {
    if (!pickFolder) return;
    void pickFolder(typed.trim() || root).then((chosen) => {
      if (chosen === null) return;
      setTyped(chosen);
      open(chosen);
    }, () => {});
  };

  return (
    <div
      className="files-panel"
      onKeyDown={(event) => {
        if (root === "" || !(event.ctrlKey || event.metaKey) || !client.find) return;
        const key = event.key.toLowerCase();
        if (key === "p" && !event.shiftKey) { event.preventDefault(); setFinder("files"); }
        else if (key === "f" && event.shiftKey) { event.preventDefault(); setFinder("text"); }
      }}
    >
      <form className="fp-folder" onSubmit={submit}>
        {root ? <button type="button" className="icon-button" aria-label={navigation.collapsed ? "Show files" : "Hide files"} title={navigation.collapsed ? "Show files" : "Hide files"} aria-controls="file-navigation" aria-expanded={!navigation.collapsed} onClick={() => changeNavigation({ ...navigation, collapsed: !navigation.collapsed })}>{navigation.collapsed ? <PanelLeftOpen size={15} aria-hidden="true" /> : <PanelLeftClose size={15} aria-hidden="true" />}</button> : null}
        <input
          type="text"
          aria-label="Folder"
          placeholder="Path of a folder"
          spellCheck={false}
          value={typed}
          onChange={(event) => setTyped(event.target.value)}
        />
        {root && client.find ? <button type="button" className="icon-button" aria-label="Find in folder" title="Go to file (Ctrl+P) or search text (Ctrl+Shift+F)" onClick={() => setFinder("files")}><Search size={15} aria-hidden="true" /></button> : null}
        {pickFolder ? <button type="button" className="icon-button" aria-label="Browse" title="Choose a folder" onClick={browse}><FolderSearch size={15} aria-hidden="true" /></button> : null}
        <button type="submit" className="icon-button" aria-label="Open" title="Open this folder"><FolderInput size={15} aria-hidden="true" /></button>
      </form>

      {layoutSaveError ? <p className="fp-layout-error" role="alert">This file layout could not be saved for next time.</p> : null}

      {pending !== null ? (
        <div role="alertdialog" aria-label="Unsaved changes" className="fp-confirm">
          <span>Some open files have unsaved changes. Open {pending.path} and lose them?</span>
          <button
            type="button"
            onClick={() => {
              setRoot(pending.path);
              if (pending.sequence !== undefined) reportRequest.current?.(pending.sequence, true);
              setPending(null);
            }}
          >
            Discard changes
          </button>
          <button
            type="button"
            onClick={() => {
              setPending(null);
              setTyped(root);
              if (pending.sequence !== undefined) reportRequest.current?.(pending.sequence, false);
            }}
          >
            Keep editing
          </button>
        </div>
      ) : null}

      {root === "" ? (
        <div className="fp-empty">
          <p>Enter the path of a folder to see its files{pickFolder ? ", or use Browse" : ""}.</p>
          {recent.length > 0 ? (
            <ul className="fp-recent" aria-label="Recent folders">
              {recent.map((path) => <li key={path}><button type="button" onClick={() => { setTyped(path); open(path); }}>{path}</button></li>)}
            </ul>
          ) : null}
        </div>
      ) : (
        <div className="fp-body">
          <div className="fp-tree" id="file-navigation" hidden={navigation.collapsed} style={{ width: navigation.width }}>
            <FileTree root={root} client={client} selectedPath={activePath} onOpen={(path) => setOpenRequest({ path, nonce: ++nonce.current })} />
          </div>
          {!navigation.collapsed ? <ResizeHandle label="Resize file navigation" value={navigation.width} min={160} max={420} onChange={(width) => changeNavigation({ ...navigation, width })} /> : null}
          <div className="fp-editor">
            <Editor root={root} client={client} openRequest={openRequest} onActiveChange={setActivePath} onDirtyChange={setDirty} />
          </div>
        </div>
      )}
      {finder !== null && root !== "" ? <QuickOpen root={root} client={client} initialMode={finder} onChoose={(path) => setOpenRequest({ path, nonce: ++nonce.current })} onClose={() => setFinder(null)} /> : null}
    </div>
  );
}
