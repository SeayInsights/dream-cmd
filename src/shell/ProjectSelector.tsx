import { FolderOpen, PanelLeftClose, PanelLeftOpen } from "lucide-react";
import type { AttentionLevel, DreamProject, FreshnessState } from "../api/types";

export function postureClass(posture: AttentionLevel | FreshnessState): string {
  return `state state-${posture}`;
}

export function ProjectSelector({
  projects,
  selectedId,
  customFolder = null,
  onSelect,
  expanded = true,
  onToggleExpanded
}: {
  projects: DreamProject[];
  selectedId: string;
  customFolder?: string | null;
  onSelect: (id: string) => void;
  expanded?: boolean;
  onToggleExpanded?: () => void;
}) {
  return (
    <aside className="left-rail" aria-label="Projects">
      {onToggleExpanded ? <button className="project-rail-toggle" type="button" aria-expanded={expanded} aria-controls="project-rail-list" aria-label={expanded ? "Collapse projects" : "Expand projects"} title={expanded ? "Collapse projects" : "Expand projects"} onClick={onToggleExpanded}>
        {expanded ? <PanelLeftClose size={17} aria-hidden="true" /> : <PanelLeftOpen size={17} aria-hidden="true" />}
        <span>Projects</span>
      </button> : null}
      <div className="rail-section rooms" id="project-rail-list">
        <div className="section-label">Dream Rooms</div>
        <div className="room-list">
          {customFolder ? <div className="room-button room-custom is-active" role="status" aria-label={`Custom folder: ${customFolder}`} title={customFolder}>
            <span className="room-glyph"><FolderOpen size={17} aria-hidden="true" /></span>
            <span className="room-copy"><strong>Custom folder</strong><small>{customFolder}</small></span>
          </div> : null}
          {projects.map((project) => (
            <button
              className={`room-button ${!customFolder && project.id === selectedId ? "is-active" : ""}`}
              aria-current={!customFolder && project.id === selectedId ? "page" : undefined}
              aria-label={project.name}
              title={`${project.name} · ${project.posture}`}
              key={project.id}
              onClick={() => onSelect(project.id)}
              type="button"
            >
              <span className="room-glyph">
                {project.name.trim().split(/\s+/).slice(0, 2).map((part) => part[0]).join("").toLocaleUpperCase() || "•"}
              </span>
              <span className="room-copy">
                <strong>{project.name}</strong>
                <small>{project.room}</small>
              </span>
              <span className={postureClass(project.posture)} aria-label={project.posture} />
            </button>
          ))}
        </div>
      </div>

    </aside>
  );
}

