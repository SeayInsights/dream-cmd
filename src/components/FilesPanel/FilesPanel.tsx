import { useEffect, useRef, useState, type FormEvent } from "react";
import "./FilesPanel.css";
import { Editor } from "../Editor";
import { FileTree } from "../FileTree";
import { ResizeHandle } from "../ResizeHandle/ResizeHandle";
import type { FsClient } from "../../fs/fsClient";
import { tauriFsClient } from "../../fs/tauriFs";

export interface FilesPanelProps {
  /** Defaults to the Rust commands. Tests pass a stand-in. */
  client?: FsClient;
  /** A folder to open at the start; without one the panel asks for a path. */
  initialRoot?: string;
  /** Told the folder that is open, each time it changes. A folder the panel is still asking about is not open. */
  onRootChange?: (root: string) => void;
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
export function FilesPanel({ client = tauriFsClient, initialRoot = "", onRootChange }: FilesPanelProps) {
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
  useEffect(() => {
    if (root !== "") report.current?.(root);
  }, [root]);
  const [typed, setTyped] = useState(initialRoot);
  const [openRequest, setOpenRequest] = useState<{ path: string; nonce: number } | null>(null);
  const [activePath, setActivePath] = useState<string | null>(null);
  const [dirty, setDirty] = useState(false);
  const [pending, setPending] = useState<string | null>(null);
  const nonce = useRef(0);

  const submit = (event: FormEvent) => {
    event.preventDefault();
    const next = typed.trim();
    if (next === "" || next === root) return;
    if (dirty) setPending(next);
    else setRoot(next);
  };

  return (
    <div className="files-panel">
      <form className="fp-folder" onSubmit={submit}>
        {root ? <button type="button" aria-controls="file-navigation" aria-expanded={!navigation.collapsed} onClick={() => changeNavigation({ ...navigation, collapsed: !navigation.collapsed })}>{navigation.collapsed ? "Show files" : "Hide files"}</button> : null}
        <input
          type="text"
          aria-label="Folder"
          placeholder="Path of a folder"
          spellCheck={false}
          value={typed}
          onChange={(event) => setTyped(event.target.value)}
        />
        <button type="submit">Open</button>
      </form>

      {layoutSaveError ? <p className="fp-layout-error" role="alert">This file layout could not be saved for next time.</p> : null}

      {pending !== null ? (
        <div role="alertdialog" aria-label="Unsaved changes" className="fp-confirm">
          <span>Some open files have unsaved changes. Open {pending} and lose them?</span>
          <button
            type="button"
            onClick={() => {
              setRoot(pending);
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
            }}
          >
            Keep editing
          </button>
        </div>
      ) : null}

      {root === "" ? (
        <div className="fp-empty">Enter the path of a folder to see its files.</div>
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
    </div>
  );
}
