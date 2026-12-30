import { useRef, useState } from "react";
import { Ellipsis } from "lucide-react";
import type { HiddenProject } from "./hiddenProjects";
import { Button, IconButton, Select, useDismiss } from "../../ui";

function parentOf(folder: string): string {
  const trimmed = folder.trim().replace(/[\\/]+$/, "");
  const cut = Math.max(trimmed.lastIndexOf("\\"), trimmed.lastIndexOf("/"));
  return cut > 0 ? trimmed.slice(0, cut) : "";
}

export function ProjectMenu({
  projects,
  selectedProjectId,
  onSelectProject,
  folder,
  onAddProject,
  onRemoveProject,
  hiddenProjects,
  onRestoreProject
}: {
  projects: { id: string; name: string }[];
  selectedProjectId?: string;
  onSelectProject: (id: string) => void;
  folder?: string;
  onAddProject?: (name: string, parent: string) => Promise<void>;
  onRemoveProject?: (id: string) => void;
  hiddenProjects?: HiddenProject[];
  onRestoreProject?: (id: string) => void;
}) {
  const [menuOpen, setMenuOpen] = useState(false);
  const [adding, setAdding] = useState(false);
  const [confirming, setConfirming] = useState(false);
  const [name, setName] = useState("");
  const [parent, setParent] = useState("");
  const [error, setError] = useState<string | null>(null);
  const [busy, setBusy] = useState(false);
  const [hiddenOpen, setHiddenOpen] = useState(false);
  const root = useRef<HTMLDivElement>(null);
  const hiddenList = useRef<HTMLDetailsElement>(null);
  // the action list, the removal question and the hidden-projects list close when the owner leaves them; the new-project form keeps what was typed
  useDismiss(root, menuOpen || confirming || hiddenOpen, () => { setMenuOpen(false); setConfirming(false); hiddenList.current?.removeAttribute("open"); setHiddenOpen(false); });
  const selected = projects.find((project) => project.id === selectedProjectId) ?? null;
  const hidden = hiddenProjects ?? [];
  const openAdd = () => {
    setMenuOpen(false);
    setConfirming(false);
    setError(null);
    setName("");
    setParent(parentOf(folder ?? ""));
    setAdding(true);
  };
  const addTitle = !onAddProject
    ? "Adding a project folder is available in the desktop app."
    : busy ? "The folder is being created." : "Create a project folder and add it to this menu";
  const removeTitle = !onRemoveProject
    ? "Removing a project from this menu is available in the desktop app."
    : !selected ? "Choose a project before removing one."
    : projects.length < 2 ? "Keep at least one project in the menu."
    : `Remove ${selected.name} from this menu. The folder stays on disk.`;
  const createTitle = !name.trim() ? "Enter a project name." : !parent.trim() ? "Enter the folder the new project should be created in." : busy ? "The folder is being created." : "Create the folder and register the project";
  return (
    <div className="tb-projects" ref={root}>
      <Select className="tb-project" aria-label="Project" value={selectedProjectId ?? ""} onChange={(event) => onSelectProject(event.target.value)}>
        {projects.map((project) => <option key={project.id} value={project.id}>{project.name}</option>)}
      </Select>
      <IconButton label="Project actions" hint="Add a project folder or remove this project from the menu" aria-haspopup="menu" aria-expanded={menuOpen} onClick={() => setMenuOpen((open) => !open)}><Ellipsis size={17} /></IconButton>
      {menuOpen ? (
        <div className="tb-project-actions-menu" role="menu" aria-label="Project actions" onKeyDown={(event) => { if (event.key === "Escape") setMenuOpen(false); }}>
          <button type="button" role="menuitem" onClick={openAdd} disabled={!onAddProject || busy} title={addTitle}>Add a project folder…</button>
          <button type="button" role="menuitem" onClick={() => { setMenuOpen(false); setAdding(false); setError(null); setConfirming(true); }} disabled={!onRemoveProject || !selected || projects.length < 2 || busy} title={removeTitle}>{selected ? `Remove ${selected.name} from this menu…` : "Remove from this menu…"}</button>
        </div>
      ) : null}
      {adding ? (
        <form className="tb-project-form" aria-label="New project" onSubmit={(event) => {
          event.preventDefault();
          if (!onAddProject || !name.trim() || !parent.trim() || busy) return;
          setBusy(true);
          setError(null);
          void onAddProject(name.trim(), parent.trim()).then(() => {
            setAdding(false);
            setName("");
          }).catch((reason: unknown) => {
            setError(reason instanceof Error ? reason.message : String(reason));
          }).finally(() => setBusy(false));
        }}>
          <label>Name<input value={name} onChange={(event) => setName(event.target.value)} autoFocus /></label>
          <label>Folder location<input value={parent} onChange={(event) => setParent(event.target.value)} /></label>
          <p>A new folder is created inside that location, using the project name. Dream Studio then registers it.</p>
          {error ? <p role="alert">{error}</p> : null}
          <div className="tb-project-actions">
            <Button type="submit" disabled={!name.trim() || !parent.trim() || busy} title={createTitle} variant="primary">{busy ? "Creating…" : "Create folder"}</Button>
            <Button onClick={() => setAdding(false)} disabled={busy} title={busy ? "The folder is being created." : "Close without creating a folder"}>Cancel</Button>
          </div>
        </form>
      ) : null}
      {confirming && selected ? (
        <div className="tb-project-form" role="dialog" aria-label={`Remove ${selected.name}`}>
          <p>Remove {selected.name} from this menu? The folder stays on disk, and the Dream Studio record stays. Restore it from Hidden projects.</p>
          <div className="tb-project-actions">
            <Button onClick={() => { onRemoveProject?.(selected.id); setConfirming(false); }}>Remove {selected.name}</Button>
            <Button onClick={() => setConfirming(false)}>Cancel</Button>
          </div>
        </div>
      ) : null}
      {hidden.length && onRestoreProject ? (
        <details className="tb-project-hidden" ref={hiddenList} onToggle={(event) => setHiddenOpen(event.currentTarget.open)}>
          <summary>Hidden projects</summary>
          <ul>
            {hidden.map((project) => <li key={project.id}><span>{project.name}</span><Button onClick={() => onRestoreProject(project.id)}>Restore {project.name}</Button></li>)}
          </ul>
        </details>
      ) : null}
    </div>
  );
}
