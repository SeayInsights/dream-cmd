import type { DashboardRouteError, DreamProject } from "../../api/types";
import type { LatestOpenWork } from "../../api/nextAction";
import "./ZenSurface.css";

export function ZenSurface({ project, customFolder = null, projects, onSelectProject, recentWork, errors, onOpenPanel, draft = "", onDraftChange, onContinue }: {
  project: DreamProject;
  customFolder?: string | null;
  projects: DreamProject[];
  onSelectProject: (id: string) => void;
  recentWork: LatestOpenWork | null;
  errors: DashboardRouteError[];
  onOpenPanel?: (panel: "sessions" | "files" | "tasks") => void;
  draft?: string;
  onDraftChange?: (draft: string) => void;
  onContinue?: () => void;
}) {
  return (
    <main className="zen-surface" aria-label="Zen focus workspace">
      <div className="zen-content">
        <p className="zen-eyebrow">Focus workspace · {customFolder ? "Custom folder" : project.room}</p>
        <div className="zen-project-picker">
          <label htmlFor="zen-project">Project</label>
          <select id="zen-project" value={customFolder ? "" : project.id} onChange={(event) => onSelectProject(event.target.value)}>
            {customFolder ? <option value="" disabled>Custom folder</option> : null}
            {projects.map((item) => <option value={item.id} key={item.id}>{item.name}</option>)}
          </select>
        </div>
        <h2>{customFolder ? "Custom folder" : project.name}</h2>
        <p className="zen-summary">{customFolder ?? project.summary}</p>
        {errors.length > 0 ? <p className="zen-warning" role="alert">Some Dream Studio information could not be loaded.</p> : null}
        <form className="zen-prompt" onSubmit={(event) => { event.preventDefault(); if (draft.trim()) onContinue?.(); }}>
          <label htmlFor="zen-prompt-text">What would you like to work on?</label>
          <textarea id="zen-prompt-text" rows={4} value={draft} onChange={(event) => onDraftChange?.(event.target.value)} disabled={!onDraftChange} placeholder="Describe your next step…" autoFocus />
          <div className="zen-prompt-foot">
            <span>The draft opens in Sessions for review. It is not sent automatically.</span>
            <button type="submit" disabled={!onContinue || !draft.trim()}>Continue in Sessions</button>
          </div>
        </form>
        {onOpenPanel ? <div className="zen-actions" aria-label="Workspace actions">
          <button type="button" onClick={() => onOpenPanel("sessions")}>Open sessions</button>
          <button type="button" onClick={() => onOpenPanel("files")}>Open files</button>
          <button type="button" onClick={() => onOpenPanel("tasks")}>Open work orders</button>
        </div> : null}
        {!customFolder ? <section className="zen-work" aria-label="Recently updated work">
          <h3>Recently updated work</h3>
          {recentWork ? (
            <>
              <strong>{recentWork.title}</strong>
              <span>{recentWork.status.replaceAll("_", " ")}</span>
            </>
          ) : <p>No open work orders were returned for this project.</p>}
        </section> : null}
        {!customFolder ? <details className="zen-context">
          <summary>Project context</summary>
          <dl>
            <div><dt>Phase</dt><dd>{project.phase}</dd></div>
            <div><dt>Posture</dt><dd>{project.posture}</dd></div>
          </dl>
          {project.signals.length > 0 ? <ul>{project.signals.map((signal, index) => <li key={`${index}-${signal}`}>{signal}</li>)}</ul> : null}
        </details> : null}
      </div>
    </main>
  );
}
