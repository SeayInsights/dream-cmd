import { ChartNoAxesCombined, Clock3, Code2, Columns3, MessageSquare, Scan, Star, type LucideIcon } from "lucide-react";
import "./WorkspaceModes.css";

export type WorkspaceMode = "command" | "ide" | "analytics" | "zen" | "timeline" | "board";
export type AvailableWorkspaceMode = WorkspaceMode;

const modes: { id: WorkspaceMode; label: string; icon: LucideIcon }[] = [
  { id: "command", label: "Command Center", icon: MessageSquare },
  { id: "ide", label: "Modern IDE", icon: Code2 },
  { id: "analytics", label: "Analytics", icon: ChartNoAxesCombined },
  { id: "zen", label: "Minimalist Zen", icon: Scan },
  { id: "timeline", label: "Timeline", icon: Clock3 },
  { id: "board", label: "Board", icon: Columns3 }
];

export function WorkspaceModes({
  mode,
  defaultMode,
  saveError,
  onChange,
  onSetDefault
}: {
  mode: AvailableWorkspaceMode;
  defaultMode: AvailableWorkspaceMode;
  saveError?: string | null;
  onChange: (mode: AvailableWorkspaceMode) => void;
  onSetDefault: (mode: AvailableWorkspaceMode) => void;
}) {
  const current = modes.find((item) => item.id === mode)!;
  return (
    <div className="workspace-modes">
      <div className="workspace-modes-heading">
        <div><span>Workspace</span><h1>{current.label}</h1></div>
        <button
          type="button"
          className="workspace-modes-default"
          disabled={mode === defaultMode}
          onClick={() => onSetDefault(mode)}
          aria-label={mode === defaultMode ? "Current default workspace" : `Make ${current.label} the default workspace`}
          title={mode === defaultMode ? "Opens in this workspace" : "Open in this workspace next time"}
        >
          <Star size={15} fill={mode === defaultMode ? "currentColor" : "none"} aria-hidden="true" />
        </button>
      </div>
      <div className="workspace-mode-buttons" role="group" aria-label="Workspace modes" aria-describedby="workspace-mode-help">
        {modes.map(({ id, label, icon: Icon }) => (
          <button
            key={id}
            type="button"
            aria-label={`Open ${label} workspace`}
            aria-pressed={id === mode}
            title={label}
            onClick={() => onChange(id)}
          >
            <Icon size={17} aria-hidden="true" />
          </button>
        ))}
      </div>
      {saveError ? <span className="workspace-modes-error" role="alert">{saveError}</span> : null}
      <span id="workspace-mode-help" className="sr-only">
        Control Alt 1 opens Command Center. Control Alt 2 opens Modern IDE. Control Alt 3 opens Analytics. Control Alt 4 opens Minimalist Zen. Control Alt 5 opens Timeline. Control Alt 6 opens Board.
      </span>
    </div>
  );
}
