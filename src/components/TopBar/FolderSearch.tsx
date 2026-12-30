import { useEffect, useId, useRef, useState } from "react";
import { useDismiss } from "../../ui";
import type { FsClient } from "../../fs/fsClient";
import { tauriFsClient } from "../../fs/tauriFs";
import type { ThreadsClient } from "../SessionsPanel/threads";
import { tauriThreadsClient } from "../SessionsPanel/tauriThreads";
import type { WorkOrderGraphClient } from "../TasksPanel/workOrderGraph";
import { tauriWorkOrderGraphClient } from "../TasksPanel/tauriWorkOrders";

export type SearchHit =
  | { kind: "file"; path: string }
  | { kind: "thread"; id: string; title: string }
  | { kind: "work"; id: string; title: string };

const join = (dir: string, name: string) => (dir === "" ? name : `${dir}/${name}`);

async function findFiles(client: FsClient, root: string, needle: string, cancelled: () => boolean): Promise<SearchHit[]> {
  const hits: SearchHit[] = [];
  const queue = [""];
  let visits = 0;
  while (queue.length > 0 && hits.length < 8 && visits < 40 && !cancelled()) {
    const dir = queue.shift() ?? "";
    visits += 1;
    let listing;
    try {
      listing = await client.list(root, dir, false);
    } catch {
      continue;
    }
    for (const entry of listing.entries) {
      const path = join(dir, entry.name);
      if (entry.kind === "directory") {
        if (queue.length < 80) queue.push(path);
      } else if (entry.name.toLowerCase().includes(needle)) {
        hits.push({ kind: "file", path });
        if (hits.length >= 8) break;
      }
    }
  }
  return hits;
}

async function searchFolder(folder: string, projectId: string | null, needle: string, cancelled: () => boolean, fs: FsClient, threads: ThreadsClient, work: WorkOrderGraphClient): Promise<SearchHit[]> {
  const [files, listed, graph] = await Promise.all([
    findFiles(fs, folder, needle, cancelled),
    threads.list(folder).catch(() => []),
    projectId ? work.graph(projectId).catch(() => null) : Promise.resolve(null)
  ]);
  if (cancelled()) return [];
  const threadHits: SearchHit[] = listed
    .filter((item) => item.title.toLowerCase().includes(needle))
    .slice(0, 8)
    .map((item) => ({ kind: "thread", id: item.thread_id, title: item.title }));
  const workHits: SearchHit[] = (graph?.workOrders ?? [])
    .filter((item) => item.title.toLowerCase().includes(needle))
    .slice(0, 8)
    .map((item) => ({ kind: "work", id: item.id, title: item.title }));
  return [...files, ...workHits, ...threadHits];
}

function hitLabel(hit: SearchHit): string {
  if (hit.kind === "file") return hit.path;
  return hit.title;
}

function hitKind(hit: SearchHit): string {
  if (hit.kind === "file") return "File";
  if (hit.kind === "thread") return "Thread";
  return "Work order";
}

/** A folder-wide find for files, work orders, and threads that are already loadable. */
export function FolderSearch({
  folder,
  projectId = null,
  onOpen,
  fs = tauriFsClient,
  threads = tauriThreadsClient,
  workOrders = tauriWorkOrderGraphClient
}: {
  folder: string;
  projectId?: string | null;
  onOpen: (hit: SearchHit) => void;
  fs?: FsClient;
  threads?: ThreadsClient;
  workOrders?: WorkOrderGraphClient;
}) {
  const listId = useId();
  const [query, setQuery] = useState("");
  const [hits, setHits] = useState<SearchHit[]>([]);
  const [status, setStatus] = useState<"idle" | "searching" | "done" | "error">("idle");
  const [open, setOpen] = useState(false);
  const root = useRef<HTMLDivElement>(null);
  useDismiss(root, open, () => setOpen(false));

  useEffect(() => {
    const needle = query.trim().toLowerCase();
    if (needle.length < 2) {
      setHits([]);
      setStatus("idle");
      return;
    }
    let cancelled = false;
    setStatus("searching");
    const timer = window.setTimeout(() => {
      void searchFolder(folder, projectId, needle, () => cancelled, fs, threads, workOrders).then((found) => {
        if (cancelled) return;
        setHits(found);
        setStatus("done");
        setOpen(true);
      }).catch(() => {
        if (cancelled) return;
        setHits([]);
        setStatus("error");
        setOpen(true);
      });
    }, 200);
    return () => {
      cancelled = true;
      window.clearTimeout(timer);
    };
  }, [query, folder, projectId, fs, threads, workOrders]);

  const choose = (hit: SearchHit) => {
    setOpen(false);
    setQuery("");
    onOpen(hit);
  };

  return (
    <div className="tb-search" ref={root}>
      <input
        type="search"
        aria-label="Search files, work orders, and threads"
        aria-controls={listId}
        aria-expanded={open}
        placeholder="Search"
        value={query}
        onChange={(event) => { setQuery(event.target.value); setOpen(true); }}
        onFocus={() => { if (query.trim().length >= 2) setOpen(true); }}
        onKeyDown={(event) => { if (event.key === "Escape") setOpen(false); }}
      />
      {open && query.trim().length >= 2 ? (
        <div className="tb-search-results" id={listId} role="listbox" aria-label="Search results">
          {status === "searching" && hits.length === 0 ? <p role="status">Searching…</p> : null}
          {status === "error" ? <p role="alert">Search could not read this folder.</p> : null}
          {status === "done" && hits.length === 0 ? <p role="status">Nothing in this folder matches.</p> : null}
          {hits.map((hit) => (
            <button key={`${hit.kind}:${hit.kind === "file" ? hit.path : hit.id}`} type="button" role="option" onClick={() => choose(hit)}>
              <span>{hitKind(hit)}</span>
              <strong>{hitLabel(hit)}</strong>
            </button>
          ))}
        </div>
      ) : null}
    </div>
  );
}
