import { Bot, Cable, Files, ListChecks, MessageSquare, Moon, ScrollText, Sun } from "lucide-react";
import { WorkspaceModes, type AvailableWorkspaceMode } from "../WorkspaceModes";
import "./TopBar.css";

export type PanelId = "overview" | "files" | "sessions" | "agents" | "connections" | "tasks" | "audit";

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
}

const modeLabel: Record<AvailableWorkspaceMode, string> = {
  command: "Command Center",
  ide: "Modern IDE",
  analytics: "Analytics",
  zen: "Minimalist Zen",
  timeline: "Timeline",
  board: "Board"
};

/** Where the owner is. Files, conversations, and work orders are the workspace modes, not a second toolbar. */
export function TopBar({ panel, onToggle, theme, onThemeChange, mode, defaultMode, onModeChange, onSetDefaultMode, defaultSaveError }: TopBarProps) {
  return (
    <header className="top-bar">
      <p className="tb-title"><span>Dream Command</span>{mode ? <span>{modeLabel[mode]}</span> : null}</p>
      {mode && defaultMode && onModeChange && onSetDefaultMode ? (
        <WorkspaceModes mode={mode} defaultMode={defaultMode} saveError={defaultSaveError} onChange={onModeChange} onSetDefault={onSetDefaultMode} />
      ) : null}
      <nav className="tb-buttons" aria-label="Workspace tools">
        <div className="tb-mode-owned">
          <button type="button" aria-label="Files" aria-pressed={panel === "files"} title="Files, editor, changes and terminal" onClick={() => onToggle("files")}>
            <Files size={17} aria-hidden="true" />
          </button>
          <button type="button" aria-label="Sessions" aria-pressed={panel === "sessions"} title="Workspace conversations and agent sessions" onClick={() => onToggle("sessions")}>
            <MessageSquare size={17} aria-hidden="true" />
          </button>
          <button type="button" aria-label="Tasks" aria-pressed={panel === "tasks"} title="Work orders and tasks" onClick={() => onToggle("tasks")}>
            <ListChecks size={17} aria-hidden="true" />
          </button>
        </div>
        <button type="button" aria-label="Agents" aria-pressed={panel === "agents"} title="Agents and provider setup" onClick={() => onToggle("agents")}>
          <Bot size={17} aria-hidden="true" />
        </button>
        <button type="button" aria-label="Connections" aria-pressed={panel === "connections"} title="Tool connections and agent access" onClick={() => onToggle("connections")}>
          <Cable size={17} aria-hidden="true" />
        </button>
        <button type="button" aria-label="Audit log" aria-pressed={panel === "audit"} title="Audit log" onClick={() => onToggle("audit")}>
          <ScrollText size={17} aria-hidden="true" />
        </button>
        {onThemeChange && (
          <button type="button" onClick={onThemeChange} aria-label={`Use ${theme === "light" ? "dark" : "light"} theme`} title={`Use ${theme === "light" ? "dark" : "light"} theme`}>
            {theme === "light" ? <Moon size={17} aria-hidden="true" /> : <Sun size={17} aria-hidden="true" />}
          </button>
        )}
      </nav>
    </header>
  );
}
