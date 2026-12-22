import { useEffect, useRef, useState } from "react";
import { Bot, Cable, Ellipsis, Files, ListChecks, MessageSquare, Moon, Plug, ScrollText, Sun } from "lucide-react";
import { WorkspaceModes, type AvailableWorkspaceMode } from "../WorkspaceModes";
import "./TopBar.css";

export type PanelId = "files" | "sessions" | "agents" | "connections" | "tasks" | "audit" | "connectors";

export interface TopBarProps {
  /** The panel that is open on the right, if any. */
  panel: PanelId | null;
  /** The owner pressed the button of this panel. Whether that opens or closes it is the caller's to say. */
  onToggle: (panel: PanelId) => void;
  theme?: "dark" | "light";
  onThemeChange?: () => void;
  mode?: AvailableWorkspaceMode;
  defaultMode?: AvailableWorkspaceMode;
  onModeChange?: (mode: AvailableWorkspaceMode) => void;
  onSetDefaultMode?: (mode: AvailableWorkspaceMode) => void;
  defaultSaveError?: string | null;
  projectName?: string;
  /** Zen and an empty project list have no project rail for the mode buttons. */
  showModePicker?: boolean;
}

/** Where the owner is, and the panels that open beside it. */
export function TopBar({ panel, onToggle, theme, onThemeChange, mode, defaultMode, onModeChange, onSetDefaultMode, defaultSaveError, projectName, showModePicker = false }: TopBarProps) {
  const [moreOpen, setMoreOpen] = useState(false);
  const moreRef = useRef<HTMLDivElement>(null);
  useEffect(() => {
    if (!moreOpen) return;
    const closeOutside = (event: PointerEvent) => { if (!moreRef.current?.contains(event.target as Node)) setMoreOpen(false); };
    document.addEventListener("pointerdown", closeOutside);
    return () => document.removeEventListener("pointerdown", closeOutside);
  }, [moreOpen]);
  const openSecondary = (next: PanelId) => { setMoreOpen(false); onToggle(next); };
  return (
    <header className="top-bar">
      <nav aria-label="Breadcrumb">
        <h1 aria-current="page" title={projectName}>{projectName ?? "Main"}</h1>
      </nav>
      {showModePicker && mode && defaultMode && onModeChange && onSetDefaultMode ? (
        <WorkspaceModes mode={mode} defaultMode={defaultMode} saveError={defaultSaveError} onChange={onModeChange} onSetDefault={onSetDefaultMode} />
      ) : null}
      <nav className="tb-buttons" aria-label="Workspace tools">
        <button type="button" aria-label="Files" aria-pressed={panel === "files"} title="Files, editor, changes and terminal" onClick={() => onToggle("files")}>
          <Files size={17} aria-hidden="true" />
        </button>
        <button type="button" aria-label="Sessions" aria-pressed={panel === "sessions"} title="Workspace conversations and agent sessions" onClick={() => onToggle("sessions")}>
          <MessageSquare size={17} aria-hidden="true" />
        </button>
        <button type="button" aria-label="Agents" aria-pressed={panel === "agents"} title="Agents and provider setup" onClick={() => onToggle("agents")}>
          <Bot size={17} aria-hidden="true" />
        </button>
        <button type="button" aria-label="Connections" aria-pressed={panel === "connections"} title="Tool connections and agent access" onClick={() => onToggle("connections")}>
          <Cable size={17} aria-hidden="true" />
        </button>
        <button type="button" aria-label="Tasks" aria-pressed={panel === "tasks"} title="Work orders and tasks" onClick={() => onToggle("tasks")}>
          <ListChecks size={17} aria-hidden="true" />
        </button>
        <div className="tb-more" ref={moreRef} onKeyDown={(event) => {
          if (event.key === "Escape") { setMoreOpen(false); moreRef.current?.querySelector("button")?.focus(); }
        }}>
          <button type="button" aria-label="More sections" aria-expanded={moreOpen} aria-pressed={panel === "audit" || panel === "connectors"} title="More sections" onClick={() => setMoreOpen((open) => !open)}>
            <Ellipsis size={18} aria-hidden="true" />
          </button>
          {moreOpen ? <div className="tb-more-popover" role="group" aria-label="More sections">
            <button type="button" aria-pressed={panel === "audit"} title="Audit log" onClick={() => openSecondary("audit")}><ScrollText size={16} aria-hidden="true" />Audit log</button>
            <button type="button" aria-pressed={panel === "connectors"} title="Studio adapters" onClick={() => openSecondary("connectors")}><Plug size={16} aria-hidden="true" />Studio adapters</button>
          </div> : null}
        </div>
        {onThemeChange && (
          <button type="button" onClick={onThemeChange} aria-label={`Use ${theme === "light" ? "dark" : "light"} theme`} title={`Use ${theme === "light" ? "dark" : "light"} theme`}>
            {theme === "light" ? <Moon size={17} aria-hidden="true" /> : <Sun size={17} aria-hidden="true" />}
          </button>
        )}
      </nav>
    </header>
  );
}
