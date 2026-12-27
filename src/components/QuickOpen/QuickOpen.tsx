import { useEffect, useRef, useState } from "react";
import { useModal } from "../../shell/useModal";
import "./QuickOpen.css";
import type { FsClient, FsFileMatches, FsTextMatches } from "../../fs/fsClient";

const message = (error: unknown) => (error instanceof Error ? error.message : String(error));

type Mode = "files" | "text";

/**
 * Go to a file by name (as you type), or search the text of the files (when you press Enter). A choice opens the file in the editor.
 * Opened with Ctrl+P (or Ctrl+Shift+F for the text search); Escape closes it.
 */
export function QuickOpen({ root, client, initialMode = "files", onChoose, onClose }: { root: string; client: FsClient; initialMode?: Mode; onChoose: (path: string) => void; onClose: () => void }) {
  const [mode, setMode] = useState<Mode>(initialMode);
  const [query, setQuery] = useState("");
  const [names, setNames] = useState<FsFileMatches | null>(null);
  const [text, setText] = useState<FsTextMatches | null>(null);
  const [selected, setSelected] = useState(0);
  const [problem, setProblem] = useState<string | null>(null);
  const [busy, setBusy] = useState(false);
  const input = useRef<HTMLInputElement>(null);
  const box = useRef<HTMLDivElement>(null);
  const latest = useRef(0);
  const searchedFor = useRef("");

  useEffect(() => { input.current?.focus(); }, []);
  useModal(box, onClose);
  useEffect(() => { setSelected(0); setProblem(null); setNames(null); setText(null); }, [mode]);

  // names are looked up as the owner types, a moment after the last key
  useEffect(() => {
    if (mode !== "files" || !client.find) return;
    if (query.trim() === "") { setNames(null); return; }
    const mine = ++latest.current;
    const timer = window.setTimeout(() => {
      setBusy(true);
      client.find!(root, query).then(
        (found) => { if (mine === latest.current) { setNames(found); setSelected(0); setProblem(null); } },
        (error) => { if (mine === latest.current) setProblem(message(error)); }
      ).finally(() => { if (mine === latest.current) setBusy(false); });
    }, 120);
    return () => window.clearTimeout(timer);
  }, [mode, query, client, root]);

  const runSearch = () => {
    if (mode !== "text" || !client.search || query.trim() === "") return;
    const mine = ++latest.current;
    searchedFor.current = query;
    setBusy(true);
    setProblem(null);
    client.search(root, query).then(
      (found) => { if (mine === latest.current) { setText(found); setSelected(0); } },
      (error) => { if (mine === latest.current) setProblem(message(error)); }
    ).finally(() => { if (mine === latest.current) setBusy(false); });
  };

  const rows: Array<{ key: string; path: string; label: string; detail?: string }> =
    mode === "files"
      ? (names?.paths ?? []).map((path) => ({ key: path, path, label: path.slice(path.lastIndexOf("/") + 1), detail: path }))
      : (text?.hits ?? []).map((hit) => ({ key: `${hit.path}:${hit.line}`, path: hit.path, label: `${hit.path}:${hit.line}`, detail: hit.text }));

  const choose = (index: number) => {
    const row = rows[index];
    if (!row) return;
    onChoose(row.path);
    onClose();
  };

  return (
    <div className="qo-backdrop" onMouseDown={(event) => { if (event.target === event.currentTarget) onClose(); }}>
      <div ref={box} tabIndex={-1} role="dialog" aria-modal="true" aria-label={mode === "files" ? "Go to file" : "Search in files"} className="qo-dialog"
        onKeyDown={(event) => {
          if (event.key === "ArrowDown") { event.preventDefault(); setSelected((i) => Math.min(rows.length - 1, i + 1)); }
          else if (event.key === "ArrowUp") { event.preventDefault(); setSelected((i) => Math.max(0, i - 1)); }
        }}>
        <div className="qo-modes" role="group" aria-label="What to look for">
          <button type="button" aria-pressed={mode === "files"} onClick={() => setMode("files")}>File names</button>
          <button type="button" aria-pressed={mode === "text"} onClick={() => setMode("text")}>Text in files</button>
        </div>
        <input
          ref={input}
          className="qo-input"
          aria-label={mode === "files" ? "File name" : "Text to find"}
          placeholder={mode === "files" ? "Type part of a file name" : "Type text, then press Enter"}
          value={query}
          spellCheck={false}
          onChange={(event) => setQuery(event.target.value)}
          onKeyDown={(event) => {
            if (event.key === "Enter") {
              event.preventDefault();
              if (mode === "files") choose(selected);
              else if (text !== null && searchedFor.current === query && rows.length > 0) choose(selected);
              else runSearch();
            }
          }}
        />
        {problem ? <p role="alert" className="qo-note qo-error">{problem}</p> : null}
        {busy ? <p role="status" className="qo-note">Looking…</p> : null}
        <ul aria-label="Results" className="qo-results">
          {rows.map((row, index) => (
            <li key={row.key}>
              <button type="button" className={index === selected ? "qo-row qo-selected" : "qo-row"} aria-current={index === selected} onMouseEnter={() => setSelected(index)} onClick={() => choose(index)}>
                <span className="qo-label">{row.label}</span>
                {row.detail ? <span className="qo-detail">{row.detail}</span> : null}
              </button>
            </li>
          ))}
        </ul>
        {!busy && rows.length === 0 && !problem && (mode === "files" ? names !== null : text !== null) ? <p className="qo-note">Nothing found.</p> : null}
        {(names?.truncated || text?.truncated) ? <p className="qo-note">There is more than is shown: type more to narrow it.</p> : null}
        {[...(names?.notices ?? []), ...(text?.notices ?? [])].map((notice) => <p key={notice} className="qo-note">{notice}</p>)}
      </div>
    </div>
  );
}
