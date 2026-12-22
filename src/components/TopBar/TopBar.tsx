import { Bot, Cable, Files, ListChecks, MessageSquare, Moon, Plug, ScrollText, Sun } from "lucide-react";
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
}

/** Where the owner is, and the panels that open beside it. */
export function TopBar({ panel, onToggle, theme, onThemeChange, mode, defaultMode, onModeChange, onSetDefaultMode, defaultSaveError, projectName }: TopBarProps) {
  return (
    <header className="top-bar">
      <nav aria-label="Breadcrumb">
        <span aria-current="page" title={projectName}>{projectName ?? "Main"}</span>
      </nav>
      {mode && defaultMode && onModeChange && onSetDefaultMode ? (
        <WorkspaceModes mode={mode} defaultMode={defaultMode} saveError={defaultSaveError} onChange={onModeChange} onSetDefault={onSetDefaultMode} />
      ) : null}
      <div className="tb-buttons">
        <button type="button" aria-pressed={panel === "files"} title="Open file tree, editor, git changes, review, and terminal" onClick={() => onToggle("files")}>
          <Files size={15} aria-hidden="true" />
          Files
        </button>
        <button type="button" aria-pressed={panel === "sessions"} title="Chat with live agent sessions and answer approvals" onClick={() => onToggle("sessions")}>
          <MessageSquare size={15} aria-hidden="true" />
          Sessions
        </button>
        <button type="button" aria-pressed={panel === "agents"} title="Configure project agents and view hand-offs" onClick={() => onToggle("agents")}>
          <Bot size={15} aria-hidden="true" />
          Agents
        </button>
        <button type="button" aria-pressed={panel === "connections"} title="Manage MCP tool servers and per-agent tool permissions" onClick={() => onToggle("connections")}>
          <Cable size={15} aria-hidden="true" />
          Connections
        </button>
        <button type="button" aria-pressed={panel === "tasks"} title="View open Dream Studio work orders in dependency order" onClick={() => onToggle("tasks")}>
          <ListChecks size={15} aria-hidden="true" />
          Tasks
        </button>
        <button type="button" aria-pressed={panel === "audit"} title="Inspect Dream Command's hash-chained audit log" onClick={() => onToggle("audit")}>
          <ScrollText size={15} aria-hidden="true" />
          Audit
        </button>
        <button type="button" aria-pressed={panel === "connectors"} title="View Dream Studio adapter authority profiles" onClick={() => onToggle("connectors")}>
          <Plug size={15} aria-hidden="true" />
          Connectors
        </button>
        {onThemeChange && (
          <button type="button" onClick={onThemeChange} aria-label={`Use ${theme === "light" ? "dark" : "light"} theme`}>
            {theme === "light" ? <Moon size={15} aria-hidden="true" /> : <Sun size={15} aria-hidden="true" />}
          </button>
        )}
      </div>
    </header>
  );
}
