import { useCallback, useEffect, useLayoutEffect, useMemo, useRef, useState, type KeyboardEvent } from "react";
import { ChevronDown, ChevronRight, File as FileIcon, FilePlus, Folder, FolderOpen, FolderPlus, Link2, Pencil, RefreshCw, Trash2 } from "lucide-react";
import "./FileTree.css";
import type { FsClient, FsKind, FsListing } from "../../fs/fsClient";

/** Every row is this tall, which is what lets the tree draw only the rows in view. */
export const ROW_HEIGHT = 24;
/** Rows drawn beyond the edges of the view, so a quick scroll does not show blank space before the next draw. */
const OVERSCAN = 8;

interface DirState {
  listing: FsListing | null;
  error: string | null;
  loading: boolean;
}

type Row =
  | { type: "entry"; key: string; path: string; name: string; kind: FsKind; depth: number; expanded: boolean; posInSet: number; setSize: number }
  | { type: "loading" | "note"; key: string; depth: number; text: string }
  | { type: "error"; key: string; depth: number; dir: string; text: string };

const message = (error: unknown) => (error instanceof Error ? error.message : String(error));
const join = (dir: string, name: string) => (dir === "" ? name : `${dir}/${name}`);
const openable = (kind: FsKind) => kind === "file" || kind === "link";

// The rows to show, in order, from what has been read: each open directory's entries under it, and a row for what is
// loading, what failed, what was cut and what is empty. Only what has been read is here; nothing is invented.
function flatten(dirs: Record<string, DirState>, expanded: ReadonlySet<string>): Row[] {
  const rows: Row[] = [];
  const walk = (dir: string, depth: number) => {
    const state = dirs[dir];
    if (!state) return;
    if (state.error !== null) rows.push({ type: "error", key: `error:${dir}`, depth, dir, text: state.error });
    if (state.loading && state.listing === null) rows.push({ type: "loading", key: `loading:${dir}`, depth, text: "Loading…" });
    const listing = state.listing;
    if (!listing) return;
    if (listing.entries.length === 0 && state.error === null && !listing.truncated) {
      rows.push({ type: "note", key: `empty:${dir}`, depth, text: "Empty folder" });
    }
    listing.entries.forEach((entry, index) => {
      const path = join(dir, entry.name);
      const open = entry.kind === "directory" && expanded.has(path);
      rows.push({ type: "entry", key: path, path, name: entry.name, kind: entry.kind, depth, expanded: open, posInSet: index + 1, setSize: listing.entries.length });
      if (open) walk(path, depth + 1);
    });
    if (listing.truncated) {
      rows.push({ type: "note", key: `cut:${dir}`, depth, text: `Showing the first ${listing.entries.length} of ${listing.total}` });
    }
  };
  walk("", 0);
  return rows;
}

function Icon({ kind, open }: { kind: FsKind; open: boolean }) {
  if (kind === "directory") return open ? <FolderOpen size={14} aria-hidden="true" /> : <Folder size={14} aria-hidden="true" />;
  if (kind === "link") return <Link2 size={14} aria-hidden="true" />;
  return <FileIcon size={14} aria-hidden="true" />;
}

export interface FileTreeProps {
  /** The folder the tree shows. A new folder starts the tree again, with nothing open. */
  root: string;
  client: FsClient;
  /** Called with the file's path from the folder when a file is chosen. */
  onOpen: (path: string) => void;
  /** The file that is open elsewhere; marked in the tree when it is in view. */
  selectedPath?: string | null;
  /** The height to draw for when the real height cannot be measured. */
  viewportHeight?: number;
  /** Told when a file or folder was renamed or deleted from the tree, so open copies of it can be dealt with. */
  onChanged?: (change: { kind: "renamed"; from: string; to: string } | { kind: "deleted"; path: string }) => void;
}

type Operation = null | { kind: "file"; dir: string } | { kind: "directory"; dir: string } | { kind: "rename"; path: string } | { kind: "delete"; path: string };

export function FileTree({ root, client, onOpen, selectedPath = null, viewportHeight = 480, onChanged }: FileTreeProps) {
  const [operation, setOperation] = useState<Operation>(null);
  const [name, setName] = useState("");
  const [working, setWorking] = useState(false);
  const [problem, setProblem] = useState<string | null>(null);
  const [dirs, setDirs] = useState<Record<string, DirState>>({});
  const [expanded, setExpanded] = useState<ReadonlySet<string>>(() => new Set());
  const [showAll, setShowAll] = useState(false);
  const [focusPath, setFocusPath] = useState<string | null>(selectedPath);
  const [scrollTop, setScrollTop] = useState(0);
  const [measured, setMeasured] = useState(0);
  const scroller = useRef<HTMLDivElement>(null);
  // An answer is used only if the folder and the setting it was asked for are still the ones shown.
  const generation = useRef(0);
  const expandedRef = useRef(expanded);
  const dirsRef = useRef(dirs);
  const showAllRef = useRef(showAll);
  useLayoutEffect(() => {
    expandedRef.current = expanded;
    dirsRef.current = dirs;
  });

  const load = useCallback(
    (dir: string, all: boolean) => {
      const mine = generation.current;
      setDirs((d) => ({ ...d, [dir]: { listing: d[dir]?.listing ?? null, error: null, loading: true } }));
      client.list(root, dir, all).then(
        (listing) => {
          if (mine === generation.current) setDirs((d) => ({ ...d, [dir]: { listing, error: null, loading: false } }));
        },
        (error: unknown) => {
          if (mine === generation.current) setDirs((d) => ({ ...d, [dir]: { listing: d[dir]?.listing ?? null, error: message(error), loading: false } }));
        }
      );
    },
    [client, root]
  );

  // A new folder, or a new way of reaching it: start again.
  useEffect(() => {
    generation.current += 1;
    setDirs({});
    setExpanded(new Set());
    setFocusPath(null);
    setScrollTop(0);
    if (scroller.current) scroller.current.scrollTop = 0;
    load("", showAllRef.current);
    return () => {
      generation.current += 1;
    };
  }, [load]);

  // What the open file is, elsewhere, is what the tree marks.
  useEffect(() => {
    if (selectedPath !== null) setFocusPath(selectedPath);
  }, [selectedPath]);

  // The real height of the tree, where the page can say; otherwise the height given.
  useLayoutEffect(() => {
    const el = scroller.current;
    if (!el) return;
    const measure = () => setMeasured(el.clientHeight);
    measure();
    if (typeof ResizeObserver === "undefined") return;
    const observer = new ResizeObserver(measure);
    observer.observe(el);
    return () => observer.disconnect();
  }, []);

  const refresh = (all: boolean) => {
    load("", all);
    for (const dir of expandedRef.current) load(dir, all);
  };

  const rows = useMemo(() => flatten(dirs, expanded), [dirs, expanded]);
  const entryIndexes = useMemo(() => rows.flatMap((row, index) => (row.type === "entry" ? [index] : [])), [rows]);

  const height = measured > 0 ? measured : viewportHeight;
  const first = Math.max(0, Math.floor(scrollTop / ROW_HEIGHT) - OVERSCAN);
  const last = Math.min(rows.length, Math.ceil((scrollTop + height) / ROW_HEIGHT) + OVERSCAN);
  const visible = rows.slice(first, last);

  const scrollToRow = (index: number) => {
    const el = scroller.current;
    if (!el) return;
    const top = index * ROW_HEIGHT;
    let next = scrollTop;
    if (top < scrollTop) next = top;
    else if (top + ROW_HEIGHT > scrollTop + height) next = top + ROW_HEIGHT - height;
    if (next !== scrollTop) {
      el.scrollTop = next;
      setScrollTop(next);
    }
  };

  const toggle = (path: string) => {
    if (expandedRef.current.has(path)) {
      setExpanded((set) => {
        const next = new Set(set);
        next.delete(path);
        return next;
      });
      // The row with focus may be inside what just closed.
      setFocusPath((current) => (current !== null && current.startsWith(`${path}/`) ? path : current));
      return;
    }
    setExpanded((set) => new Set(set).add(path));
    if (!dirsRef.current[path]) load(path, showAllRef.current);
  };

  const choose = (row: Extract<Row, { type: "entry" }>) => {
    setFocusPath(row.path);
    if (row.kind === "directory") toggle(row.path);
    else if (openable(row.kind)) onOpen(row.path);
  };

  const moveTo = (rowIndex: number) => {
    const row = rows[rowIndex];
    if (row?.type !== "entry") return;
    setFocusPath(row.path);
    scrollToRow(rowIndex);
  };

  const onKeyDown = (event: KeyboardEvent<HTMLDivElement>) => {
    if (entryIndexes.length === 0) return;
    const current = focusPath === null ? -1 : entryIndexes.findIndex((index) => (rows[index] as Extract<Row, { type: "entry" }>).path === focusPath);
    const at = current < 0 ? null : (rows[entryIndexes[current]] as Extract<Row, { type: "entry" }>);
    const handled = () => {
      event.preventDefault();
      event.stopPropagation();
    };
    switch (event.key) {
      case "ArrowDown":
        handled();
        moveTo(entryIndexes[Math.min(entryIndexes.length - 1, current + 1)]);
        break;
      case "ArrowUp":
        handled();
        moveTo(entryIndexes[Math.max(0, current < 0 ? 0 : current - 1)]);
        break;
      case "Home":
        handled();
        moveTo(entryIndexes[0]);
        break;
      case "End":
        handled();
        moveTo(entryIndexes[entryIndexes.length - 1]);
        break;
      case "ArrowRight":
        if (!at) break;
        handled();
        if (at.kind === "directory" && !at.expanded) toggle(at.path);
        else if (at.kind === "directory" && at.expanded && current + 1 < entryIndexes.length) {
          const next = rows[entryIndexes[current + 1]] as Extract<Row, { type: "entry" }>;
          if (next.depth > at.depth) moveTo(entryIndexes[current + 1]);
        }
        break;
      case "ArrowLeft":
        if (!at) break;
        handled();
        if (at.kind === "directory" && at.expanded) toggle(at.path);
        else if (at.depth > 0) {
          for (let i = current - 1; i >= 0; i--) {
            const candidate = rows[entryIndexes[i]] as Extract<Row, { type: "entry" }>;
            if (candidate.depth < at.depth) {
              moveTo(entryIndexes[i]);
              break;
            }
          }
        }
        break;
      case "Enter":
      case " ":
        if (!at) break;
        handled();
        choose(at);
        break;
    }
  };

  const activeId = (() => {
    if (focusPath === null) return undefined;
    const index = rows.findIndex((row) => row.type === "entry" && row.path === focusPath);
    return index >= first && index < last ? `ft-row-${index}` : undefined;
  })();

  // Notices of every listing in view: a folder that was left out says so where the reader can see it.
  const notices: string[] = [];
  const noticeDirs = ["", ...[...expanded].sort()];
  for (const dir of noticeDirs) {
    for (const text of dirs[dir]?.listing?.notices ?? []) notices.push(dir === "" ? text : `${dir}: ${text}`);
  }

  const focusedRow = rows.find((row): row is Extract<Row, { type: "entry" }> => row.type === "entry" && row.path === focusPath) ?? null;
  const parentOf = (path: string) => (path.includes("/") ? path.slice(0, path.lastIndexOf("/")) : "");
  const baseName = (path: string) => path.slice(path.lastIndexOf("/") + 1);
  const canChange = Boolean(client.create && client.rename && client.delete);
  const startOperation = (next: Exclude<Operation, null>) => {
    setProblem(null);
    setOperation(next);
    setName(next.kind === "rename" ? baseName(next.path) : "");
  };
  const newIn = focusedRow === null ? "" : focusedRow.kind === "directory" ? focusedRow.path : parentOf(focusedRow.path);
  const cancelOperation = () => { setOperation(null); setProblem(null); };
  const runOperation = async () => {
    if (operation === null) return;
    setWorking(true);
    setProblem(null);
    try {
      if (operation.kind === "file" || operation.kind === "directory") {
        const target = join(operation.dir, name.trim());
        await client.create!(root, target, operation.kind);
        if (operation.dir !== "" && !expandedRef.current.has(operation.dir)) toggle(operation.dir);
        setFocusPath(target);
      } else if (operation.kind === "rename") {
        const to = join(parentOf(operation.path), name.trim());
        await client.rename!(root, operation.path, to);
        setFocusPath(to);
        onChanged?.({ kind: "renamed", from: operation.path, to });
      } else {
        await client.delete!(root, operation.path);
        setFocusPath(null);
        onChanged?.({ kind: "deleted", path: operation.path });
      }
      setOperation(null);
      refresh(showAllRef.current);
    } catch (error) {
      setProblem(message(error));
    } finally {
      setWorking(false);
    }
  };

  const rootName = root.split(/[\\/]/).filter(Boolean).pop() ?? root;

  return (
    <div className="file-tree">
      <div className="ft-header">
        <span className="ft-title" title={root}>
          {rootName}
        </span>
        <button type="button" className="ft-icon-button" aria-label="Refresh" title="Read the folder again" onClick={() => refresh(showAll)}>
          <RefreshCw size={13} aria-hidden="true" />
        </button>
      </div>
      {canChange ? (
        <div className="ft-actions" role="toolbar" aria-label="Change files">
          <button type="button" className="ft-icon-button" aria-label="New file" title="New file" onClick={() => startOperation({ kind: "file", dir: newIn })}><FilePlus size={13} aria-hidden="true" /></button>
          <button type="button" className="ft-icon-button" aria-label="New folder" title="New folder" onClick={() => startOperation({ kind: "directory", dir: newIn })}><FolderPlus size={13} aria-hidden="true" /></button>
          <button type="button" className="ft-icon-button" aria-label="Rename" title="Rename" disabled={focusedRow === null} onClick={() => focusedRow && startOperation({ kind: "rename", path: focusedRow.path })}><Pencil size={13} aria-hidden="true" /></button>
          <button type="button" className="ft-icon-button" aria-label="Delete" title="Delete" disabled={focusedRow === null} onClick={() => focusedRow && startOperation({ kind: "delete", path: focusedRow.path })}><Trash2 size={13} aria-hidden="true" /></button>
        </div>
      ) : null}
      {operation !== null ? (
        operation.kind === "delete" ? (
          <div role="alertdialog" aria-label="Confirm delete" className="ft-ask">
            <span>Delete <strong>{operation.path}</strong>? This cannot be undone: there is no recycle bin behind it.</span>
            <button type="button" disabled={working} onClick={() => void runOperation()}>Delete</button>
            <button type="button" onClick={cancelOperation}>Keep</button>
            {problem ? <span role="alert" className="ft-error-text">{problem}</span> : null}
          </div>
        ) : (
          <form className="ft-ask" aria-label={operation.kind === "rename" ? "Rename" : operation.kind === "file" ? "New file name" : "New folder name"} onSubmit={(event) => { event.preventDefault(); void runOperation(); }}>
            <label htmlFor="ft-name">{"path" in operation ? `Rename ${operation.path} to` : `New ${operation.kind === "file" ? "file" : "folder"}${operation.dir ? ` in ${operation.dir}` : ""}`}</label>
            <input id="ft-name" value={name} onChange={(event) => setName(event.target.value)} spellCheck={false} autoFocus />
            <button type="submit" disabled={working || name.trim() === ""}>{"path" in operation ? "Rename" : "Create"}</button>
            <button type="button" onClick={cancelOperation}>Cancel</button>
            {problem ? <span role="alert" className="ft-error-text">{problem}</span> : null}
          </form>
        )
      ) : null}
      <div className="ft-footer">
        <label className="ft-toggle">
          <input
            type="checkbox"
            checked={showAll}
            onChange={(event) => {
              const next = event.target.checked;
              showAllRef.current = next;
              setShowAll(next);
              refresh(next);
            }}
          />
          Show skipped folders
        </label>
        {notices.map((text) => (
          <div key={text} className="ft-notice">
            {text}
          </div>
        ))}
      </div>
      <div
        className="ft-scroller"
        data-testid="file-tree-scroller"
        ref={scroller}
        onScroll={(event) => setScrollTop(event.currentTarget.scrollTop)}
      >
        <div
          className="ft-tree"
          role="tree"
          aria-label="Files"
          tabIndex={0}
          aria-activedescendant={activeId}
          onKeyDown={onKeyDown}
          data-testid="file-tree-spacer"
          style={{ height: `${rows.length * ROW_HEIGHT}px` }}
        >
          {visible.map((row, offset) => {
            const index = first + offset;
            const style = { top: `${index * ROW_HEIGHT}px`, height: `${ROW_HEIGHT}px`, paddingLeft: `${8 + row.depth * 14}px` };
            if (row.type === "entry") {
              const selected = row.path === focusPath;
              return (
                <div
                  key={row.key}
                  id={`ft-row-${index}`}
                  role="treeitem"
                  className={`ft-row${selected ? " ft-selected" : ""}`}
                  data-name={row.name}
                  data-path={row.path}
                  title={row.path}
                  aria-level={row.depth + 1}
                  aria-posinset={row.posInSet}
                  aria-setsize={row.setSize}
                  aria-selected={selected}
                  aria-expanded={row.kind === "directory" ? row.expanded : undefined}
                  style={style}
                  onClick={() => choose(row)}
                >
                  {row.kind === "directory" ? (
                    row.expanded ? <ChevronDown size={12} aria-hidden="true" /> : <ChevronRight size={12} aria-hidden="true" />
                  ) : (
                    <span className="ft-chevron-gap" aria-hidden="true" />
                  )}
                  <Icon kind={row.kind} open={row.expanded} />
                  <span className="ft-name">{row.name}</span>
                  {row.kind === "link" ? <span className="ft-badge">link</span> : null}
                </div>
              );
            }
            if (row.type === "error") {
              return (
                <div key={row.key} role="alert" className="ft-row ft-error" style={style}>
                  <span className="ft-name">{row.text}</span>
                  <button type="button" onClick={() => load(row.dir, showAll)}>
                    Retry
                  </button>
                </div>
              );
            }
            if (row.type === "loading") {
              return (
                <div key={row.key} role="status" className="ft-row ft-quiet" style={style}>
                  {row.text}
                </div>
              );
            }
            return (
              <div key={row.key} role="presentation" className="ft-row ft-quiet" style={style}>
                {row.text}
              </div>
            );
          })}
        </div>
      </div>
    </div>
  );
}
