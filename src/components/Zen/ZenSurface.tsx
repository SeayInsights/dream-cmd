import { useState } from "react";
import type { DashboardRouteError, DreamProject } from "../../api/types";
import "./ZenSurface.css";

export function ZenSurface({ project, projects, onSelectProject, errors }: {
  project: DreamProject;
  projects: DreamProject[];
  onSelectProject: (id: string) => void;
  errors: DashboardRouteError[];
}) {
  const [projectsOpen, setProjectsOpen] = useState(false);

  return (
    <header className="zen-surface" aria-label="Zen workspace context">
      <div className="zen-content">
        <span className="zen-eyebrow">Focus</span>
        <h2>{project.name}</h2>
        <p className="zen-summary">{project.summary}</p>
      </div>
      {projects.length > 1 ? <div className="zen-project-picker">
        <button type="button" aria-expanded={projectsOpen} aria-controls="zen-project-list" aria-label="Choose project" onClick={() => setProjectsOpen((open) => !open)}>
          Switch project
        </button>
        {projectsOpen ? <div id="zen-project-list" className="zen-project-list" role="group" aria-label="Projects">
          {projects.map((item) => <button type="button" key={item.id} aria-current={item.id === project.id ? "page" : undefined} onClick={() => { setProjectsOpen(false); onSelectProject(item.id); }}>{item.name}</button>)}
        </div> : null}
      </div> : null}
      {errors.length > 0 ? <p className="zen-warning" role="alert">Some Dream Studio information could not be loaded.</p> : null}
    </header>
  );
}
