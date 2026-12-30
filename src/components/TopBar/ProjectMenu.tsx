import { useRef, useState } from "react";
import type { HiddenProject } from "./hiddenProjects";
import { Button, Select, useDismiss } from "../../ui";

const ACTION_ADD = "__add";
const ACTION_REMOVE = "__remove";
const ACTION_HIDDEN = "__hidden";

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
  const [adding, setAdding] = useState(false);
  const [confirming, setConfirming] = useState(false);
  const [name, setName] = useState("");
  const [parent, setParent] = useState("");
  const [error, setError] = useState<string | null>(null);
  const [busy, setBusy] = useState(false);
  const [hiddenOpen, setHiddenOpen] = useState(false);
  const root = useRef<HTMLDivElement>(null);
  // the removal question and the hidden-projects list close when the owner leaves them; the new-project form keeps what was typed
  useDismiss(root, confirming || hiddenOpen, () => { setConfirming(false); setHiddenOpen(false); });
  const selected = projects.find((project) => project.id === selectedProjectId) ?? null;
  const hidden = hiddenProjects ?? [];
  const openAdd = () => {
    setConfirming(false);
    setHiddenOpen(false);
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
      {/* The projects, then the actions on them at the foot of the same list. */}
      <Select className="tb-project" aria-label="Project" value={selectedProjectId ?? ""} onChange={(event) => {
        const choice = event.target.value;
        if (choice === ACTION_ADD) openAdd();
        else if (choice === ACTION_REMOVE) { setAdding(false); setHiddenOpen(false); setError(null); setConfirming(true); }
        else if (choice === ACTION_HIDDEN) { setAdding(false); setConfirming(false); setHiddenOpen(true); }
        else onSelectProject(choice);
      }}>
        {projects.map((project) => <option key={project.id} value={project.id}>{project.name}</option>)}
        <optgroup label="Project actions">
          <option value={ACTION_ADD} disabled={!onAddProject || busy} title={addTitle}>Add a project folder…</option>
          <option value={ACTION_REMOVE} disabled={!onRemoveProject || !selected || projects.length < 2 || busy} title={removeTitle}>{selected ? `Remove ${selected.name} from this menu…` : "Remove from this menu…"}</option>
          {hidden.length > 0 && onRestoreProject ? <option value={ACTION_HIDDEN}>{`Hidden projects (${hidden.length})…`}</option> : null}
        </optgroup>
      </Select>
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
      {hiddenOpen && hidden.length > 0 && onRestoreProject ? (
        <div className="tb-project-hidden" role="group" aria-label="Hidden projects">
          <strong>Hidden projects</strong>
          <ul>
            {hidden.map((project) => <li key={project.id}><span>{project.name}</span><Button onClick={() => { onRestoreProject(project.id); setHiddenOpen(false); }}>Restore {project.name}</Button></li>)}
          </ul>
        </div>
      ) : null}
    </div>
  );
}
