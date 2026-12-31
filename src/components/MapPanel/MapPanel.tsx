import { useEffect, useState } from "react";
import { RefreshCw } from "lucide-react";
import { Button, IconButton, Tabs } from "../../ui";
import "./MapPanel.css";
import { ImportDiagram } from "./ImportDiagram";
import { COMMITS_READ, type MapBranches, type MapChanged, type MapClient, type MapFiles, type MapImports } from "./mapClient";
import { tauriMapClient } from "./tauriMap";

export interface MapPanelProps {
  /** The folder that is open. */
  repo: string;
  client?: MapClient;
  /** A path relative to the folder. */
  onOpenFile?: (path: string) => void;
  onOpenChanges?: () => void;
}

type Part<T> = { state: "loading" } | { state: "ready"; data: T } | { state: "failed"; message: string };

const message = (error: unknown) => (error instanceof Error ? error.message : String(error));
const SHOWN_BRANCHES = 12;
const SHOWN_AUTHORS = 8;
const SHOWN_FILES = 8;

/** The branch this folder is on first, then the ones checked out in a worktree, then the rest in the order given. */
export function orderBranches(data: MapBranches): string[] {
  const rank = (name: string) => (name === data.current ? 0 : data.inWorktree.includes(name) ? 1 : 2);
  return data.names.map((name, at) => ({ name, at })).sort((a, b) => rank(a.name) - rank(b.name) || a.at - b.at).map((item) => item.name);
}

/** The contributors: each author of the recent commits, with how many of them, most first. */
export function countAuthors(names: string[]): Array<{ name: string; commits: number }> {
  const counts = new Map<string, number>();
  for (const name of names) counts.set(name, (counts.get(name) ?? 0) + 1);
  return [...counts].map(([name, commits]) => ({ name, commits })).sort((a, b) => b.commits - a.commits || a.name.localeCompare(b.name));
}

function Section<T>({ title, part, children, note }: { title: string; part: Part<T>; children: (data: T) => React.ReactNode; note?: string }) {
  return (
    <section className="map-section" aria-label={title}>
      <h3>{title}{note ? <span className="map-note">{note}</span> : null}</h3>
      {part.state === "loading" ? <p role="status" className="map-quiet">Reading…</p> : null}
      {part.state === "failed" ? <p role="alert" className="map-problem">{part.message}</p> : null}
      {part.state === "ready" ? children(part.data) : null}
    </section>
  );
}

/**
 * What the open folder is made of, counted and read with no model call: its files by folder and type, its branches, the
 * people who committed to it recently, and what has changed now. Each part reads on its own, so one that fails does not
 * hide the others. The files that changed open in the editor; the Changes button opens the Changes tab.
 */
export function MapPanel({ repo, client = tauriMapClient, onOpenFile, onOpenChanges }: MapPanelProps) {
  const [version, setVersion] = useState(0);
  const [view, setView] = useState<"overview" | "imports">("overview");
  const [imports, setImports] = useState<Part<MapImports>>({ state: "loading" });
  const [files, setFiles] = useState<Part<MapFiles>>({ state: "loading" });
  const [authors, setAuthors] = useState<Part<string[]>>({ state: "loading" });
  const [branches, setBranches] = useState<Part<MapBranches>>({ state: "loading" });
  const [changed, setChanged] = useState<Part<MapChanged>>({ state: "loading" });

  useEffect(() => {
    let live = true;
    setFiles({ state: "loading" });
    setAuthors({ state: "loading" });
    setBranches({ state: "loading" });
    setChanged({ state: "loading" });
    const read = <T,>(call: Promise<T>, set: (part: Part<T>) => void) =>
      call.then((data) => { if (live) set({ state: "ready", data }); }, (error: unknown) => { if (live) set({ state: "failed", message: message(error) }); });
    void read(client.files(repo), setFiles);
    void read(client.authors(repo), setAuthors);
    void read(client.branches(repo), setBranches);
    void read(client.changed(repo), setChanged);
    return () => { live = false; };
  }, [repo, client, version]);

  // The imports are read when the diagram is first asked for, and again for another folder or on Refresh: reading every source file is the costliest part.
  useEffect(() => {
    if (view !== "imports") return;
    let live = true;
    setImports({ state: "loading" });
    client.imports(repo).then((data) => { if (live) setImports({ state: "ready", data }); }, (error: unknown) => { if (live) setImports({ state: "failed", message: message(error) }); });
    return () => { live = false; };
  }, [repo, client, version, view]);

  const name = repo.split(/[\\/]/).filter(Boolean).pop() ?? repo;
  return (
    <div className="map-panel">
      <header className="map-header">
        <h2>Map of {name}</h2>
        <IconButton label="Refresh" onClick={() => setVersion((v) => v + 1)}><RefreshCw size={15} aria-hidden="true" /></IconButton>
      </header>
      <Tabs label="Map view" items={[{ id: "overview", label: "Overview" }, { id: "imports", label: "Imports" }]} value={view} onChange={(id) => setView(id as "overview" | "imports")} className="map-views" />
      {view === "imports" ? (
        <div className="map-body">
          <Section title="Imports" part={imports}>{(data) => <ImportDiagram data={data} onOpenFile={onOpenFile} />}</Section>
        </div>
      ) : (
      <div className="map-body">
        <Section title="Files" part={files} note={files.state === "ready" ? `${files.data.total.toLocaleString()} files` : undefined}>
          {(data) => {
            const most = Math.max(1, ...data.layers.map((layer) => layer.files));
            return (
              <>
                {data.notices.map((notice) => <p key={notice} className="map-quiet" role="note">{notice}</p>)}
                <ul className="map-layers" aria-label="Folders">
                  {data.layers.map((layer) => (
                    <li key={layer.name}>
                      <div className="map-row"><span className="map-name">{layer.name === "" ? "top level" : layer.name}</span><span className="map-count">{layer.files.toLocaleString()}</span></div>
                      <div className="map-bar" aria-hidden="true"><span style={{ width: `${Math.max(2, Math.round((layer.files / most) * 100))}%` }} /></div>
                      {layer.inside.length > 0 ? <div className="map-inside">{layer.inside.map((sub) => `${sub.name} ${sub.files.toLocaleString()}`).join(" · ")}</div> : null}
                    </li>
                  ))}
                </ul>
                <ul className="map-types" aria-label="File types">
                  {data.types.map((type) => <li key={type.name}><span>{type.name}</span> {type.files.toLocaleString()}</li>)}
                </ul>
              </>
            );
          }}
        </Section>

        <Section title="Branches" part={branches}>
          {(data) => data.names.length === 0 ? <p className="map-quiet">No branches yet.</p> : (
            <>
              <ul className="map-list" aria-label="Branches">
                {orderBranches(data).slice(0, SHOWN_BRANCHES).map((branch) => (
                  <li key={branch}>
                    <span className="map-name">{branch}</span>
                    {branch === data.current ? <span className="map-tag">this folder</span> : data.inWorktree.includes(branch) ? <span className="map-tag">worktree</span> : null}
                  </li>
                ))}
              </ul>
              {data.names.length > SHOWN_BRANCHES || data.truncated ? <p className="map-quiet">Showing {SHOWN_BRANCHES} of {data.names.length.toLocaleString()}{data.truncated ? " or more" : ""} branches.</p> : null}
            </>
          )}
        </Section>

        <Section title="Contributors" part={authors} note={authors.state === "ready" ? `last ${Math.min(authors.data.length, COMMITS_READ)} commits` : undefined}>
          {(data) => data.length === 0 ? <p className="map-quiet">No commits yet.</p> : (
            <ul className="map-list" aria-label="Contributors">
              {countAuthors(data).slice(0, SHOWN_AUTHORS).map((author) => <li key={author.name}><span className="map-name">{author.name}</span><span className="map-count">{author.commits}</span></li>)}
            </ul>
          )}
        </Section>

        <Section title="Changed now" part={changed} note={changed.state === "ready" ? `${changed.data.total.toLocaleString()} files` : undefined}>
          {(data) => data.total === 0 ? <p className="map-quiet">Nothing has changed.</p> : (
            <>
              <ul className="map-list" aria-label="Changed files">
                {data.files.slice(0, SHOWN_FILES).map((path) => <li key={path}><button type="button" className="map-file" onClick={() => onOpenFile?.(path)}>{path}</button></li>)}
              </ul>
              {onOpenChanges ? <Button onClick={onOpenChanges}>Open Changes{data.total > SHOWN_FILES ? ` (${data.total.toLocaleString()})` : ""}</Button> : null}
            </>
          )}
        </Section>
      </div>
      )}
    </div>
  );
}
