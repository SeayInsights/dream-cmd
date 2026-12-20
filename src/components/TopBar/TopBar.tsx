import { Bot, Cable, Files, ListChecks, MessageSquare, Plug, ScrollText } from "lucide-react";
import "./TopBar.css";

export type PanelId = "files" | "sessions" | "agents" | "connections" | "tasks" | "audit" | "connectors";

export interface TopBarProps {
  /** The panel that is open on the right, if any. */
  panel: PanelId | null;
  /** The owner pressed the button of this panel. Whether that opens or closes it is the caller's to say. */
  onToggle: (panel: PanelId) => void;
}

/** Where the owner is, and the panels that open beside it. */
export function TopBar({ panel, onToggle }: TopBarProps) {
  return (
    <header className="top-bar">
      <nav aria-label="Breadcrumb">
        <span aria-current="page">Main</span>
      </nav>
      <div className="tb-buttons">
        <button type="button" aria-pressed={panel === "files"} onClick={() => onToggle("files")}>
          <Files size={15} aria-hidden="true" />
          Files
        </button>
        <button type="button" aria-pressed={panel === "sessions"} onClick={() => onToggle("sessions")}>
          <MessageSquare size={15} aria-hidden="true" />
          Sessions
        </button>
        <button type="button" aria-pressed={panel === "agents"} onClick={() => onToggle("agents")}>
          <Bot size={15} aria-hidden="true" />
          Agents
        </button>
        <button type="button" aria-pressed={panel === "connections"} onClick={() => onToggle("connections")}>
          <Cable size={15} aria-hidden="true" />
          Connections
        </button>
        <button type="button" aria-pressed={panel === "tasks"} onClick={() => onToggle("tasks")}>
          <ListChecks size={15} aria-hidden="true" />
          Tasks
        </button>
        <button type="button" aria-pressed={panel === "audit"} onClick={() => onToggle("audit")}>
          <ScrollText size={15} aria-hidden="true" />
          Audit
        </button>
        <button type="button" aria-pressed={panel === "connectors"} onClick={() => onToggle("connectors")}>
          <Plug size={15} aria-hidden="true" />
          Connectors
        </button>
      </div>
    </header>
  );
}
