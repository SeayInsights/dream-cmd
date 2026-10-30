import { useEffect, useRef, useState, type FormEvent } from "react";
import "./FilesPanel.css";
import { Editor } from "../Editor";
import { FileTree } from "../FileTree";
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

/**
 * A folder's files: the tree on the left, the open files in tabs on the right. The folder is named by a path
 * typed in, which is all the app has until it has a window to choose one from.
 */
export function FilesPanel({ client = tauriFsClient, initialRoot = "", onRootChange }: FilesPanelProps) {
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
          <div className="fp-tree">
            <FileTree root={root} client={client} selectedPath={activePath} onOpen={(path) => setOpenRequest({ path, nonce: ++nonce.current })} />
          </div>
          <div className="fp-editor">
            <Editor root={root} client={client} openRequest={openRequest} onActiveChange={setActivePath} onDirtyChange={setDirty} />
          </div>
        </div>
      )}
    </div>
  );
}
