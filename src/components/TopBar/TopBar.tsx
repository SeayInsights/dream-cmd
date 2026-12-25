import { useState } from "react";
import { Bot, Cable, CircleUser, Files, Library, ListChecks, MessageSquare, Moon, ScrollText, Sun } from "lucide-react";
import { AccountDialog } from "../AccountDialog/AccountDialog";
import type { ProfilesClient } from "../AgentsPanel/tauriProfiles";
import { WorkspaceModes, type AvailableWorkspaceMode } from "../WorkspaceModes";
import "./TopBar.css";

export type PanelId = "overview" | "files" | "sessions" | "agents" | "templates" | "connections" | "tasks" | "audit";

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
  /** Workspaces the owner has opened. Absent keeps the single title, for callers that do not host tabs. */
  openTabs?: AvailableWorkspaceMode[];
  onCloseTab?: (mode: AvailableWorkspaceMode) => void;
  /** Registered projects. Absent leaves the header without a project menu. */
  projects?: { id: string; name: string }[];
  selectedProjectId?: string;
  onSelectProject?: (id: string) => void;
  /** Account profiles. Tests pass a stand-in. The desktop app is used when this is omitted. */
  profiles?: ProfilesClient;
}

const modeLabel: Record<AvailableWorkspaceMode, string> = {
  command: "Command Center",
  ide: "Modern IDE",
  analytics: "Analytics",
  zen: "Minimalist Zen",
  timeline: "Timeline",
  board: "Board"
};

const tabModes: AvailableWorkspaceMode[] = ["command", "ide", "analytics", "zen", "timeline", "board"];

/** Where the owner is. Files, conversations, and work orders are the workspace modes, not a second toolbar. */
export function TopBar({ panel, onToggle, theme, onThemeChange, mode, defaultMode, onModeChange, onSetDefaultMode, defaultSaveError, openTabs, onCloseTab, projects, selectedProjectId, onSelectProject, profiles }: TopBarProps) {
  const tabs = openTabs && openTabs.length > 0 ? openTabs : mode ? [mode] : [];
  const [addOpen, setAddOpen] = useState(false);
  const [accountOpen, setAccountOpen] = useState(false);
  return (
    <header className="top-bar">
      {mode && !openTabs ? <p className="tb-title"><span>{modeLabel[mode]}</span></p> : null}
      {projects && projects.length > 0 && onSelectProject ? (
        <select className="tb-project" aria-label="Project" value={selectedProjectId ?? ""} onChange={(event) => onSelectProject(event.target.value)}>
          {projects.map((project) => <option key={project.id} value={project.id}>{project.name}</option>)}
        </select>
      ) : null}
      {openTabs && mode ? (
        <div className="tb-tabs" role="tablist" aria-label="Open tabs">
          {tabs.map((id) => (
            <div className={id === mode ? "tb-tab is-active" : "tb-tab"} key={id}>
              <button type="button" role="tab" aria-selected={id === mode} onClick={() => onModeChange?.(id)}>{modeLabel[id]}</button>
              <button type="button" aria-label={`Close ${modeLabel[id]} tab`} disabled={tabs.length < 2} onClick={() => onCloseTab?.(id)}>×</button>
            </div>
          ))}
          <div className="tb-add">
            <button type="button" aria-label="Add tab" aria-expanded={addOpen} onClick={() => setAddOpen((open) => !open)}>+</button>
            {addOpen ? (
              <div role="menu" aria-label="Tabs to open">
                {tabModes.map((id) => (
                  <button key={id} type="button" role="menuitem" onClick={() => { setAddOpen(false); onModeChange?.(id); }}>{modeLabel[id]}</button>
                ))}
              </div>
            ) : null}
          </div>
        </div>
      ) : null}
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
        <button type="button" aria-label="Agents" aria-pressed={panel === "agents"} title="Agents, provider setup, and sign-in" onClick={() => onToggle("agents")}>
          <Bot size={17} aria-hidden="true" />
        </button>
        <button type="button" aria-label="Templates" aria-pressed={panel === "templates"} title="Agent templates, skill templates, and bringing files in" onClick={() => onToggle("templates")}>
          <Library size={17} aria-hidden="true" />
        </button>
        <button type="button" aria-label="Connections" aria-pressed={panel === "connections"} title="Tool connections and agent access" onClick={() => onToggle("connections")}>
          <Cable size={17} aria-hidden="true" />
        </button>
        <button type="button" aria-label="Audit log" aria-pressed={panel === "audit"} title="Audit log" onClick={() => onToggle("audit")}>
          <ScrollText size={17} aria-hidden="true" />
        </button>
        <button type="button" aria-label="Account" aria-pressed={accountOpen} title="Account profile, sign-in, and vaults" onClick={() => setAccountOpen((open) => !open)}>
          <CircleUser size={17} aria-hidden="true" />
        </button>
      </nav>
      {accountOpen ? <AccountDialog profiles={profiles} onClose={() => setAccountOpen(false)} /> : null}
      {onThemeChange ? (
        <button type="button" className="tb-theme" onClick={onThemeChange} aria-label={`Use ${theme === "light" ? "dark" : "light"} theme`} title={`Use ${theme === "light" ? "dark" : "light"} theme`}>
          <span className={theme === "light" ? "tb-icon-swap is-moon" : "tb-icon-swap is-sun"}>
            <Sun size={17} aria-hidden="true" />
            <Moon size={17} aria-hidden="true" />
          </span>
        </button>
      ) : null}
    </header>
  );
}
