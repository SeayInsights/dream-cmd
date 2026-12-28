import { ChartNoAxesCombined, Clock3, Code2, Columns3, MessageSquare, Scan, type LucideIcon } from "lucide-react";
import "./WorkspaceModes.css";

export type WorkspaceMode = "command" | "ide" | "analytics" | "zen" | "timeline" | "board";
export type AvailableWorkspaceMode = WorkspaceMode;

/**
 * The one place the layouts are named. A layout is named for what the owner does in it, not for how it looks, so that the tab, the
 * mode button, the heading, the palette and the shortcut help all say the same words.
 */
export const modeLabel: Record<WorkspaceMode, string> = {
  command: "Command Center",
  ide: "Code & files",
  zen: "Focus chat",
  timeline: "Timeline",
  board: "Board",
  analytics: "Analytics"
};
export const modeOrder: WorkspaceMode[] = ["command", "ide", "zen", "timeline", "board", "analytics"];

const modes: { id: WorkspaceMode; label: string; icon: LucideIcon }[] = [
  { id: "command", label: modeLabel.command, icon: MessageSquare },
  { id: "ide", label: modeLabel.ide, icon: Code2 },
  { id: "zen", label: modeLabel.zen, icon: Scan },
  { id: "timeline", label: modeLabel.timeline, icon: Clock3 },
  { id: "board", label: modeLabel.board, icon: Columns3 },
  { id: "analytics", label: modeLabel.analytics, icon: ChartNoAxesCombined }
];

export function WorkspaceModes({ mode, onChange }: { mode: AvailableWorkspaceMode; onChange: (mode: AvailableWorkspaceMode) => void }) {
  const current = modes.find((item) => item.id === mode)!;
  return (
    <div className="workspace-modes">
      <div className="workspace-modes-heading">
        <div><span>Workspace</span><h1>{current.label}</h1></div>
      </div>
      <div className="workspace-mode-buttons" role="group" aria-label="Workspace modes" aria-describedby="workspace-mode-help">
        {modes.map(({ id, label, icon: Icon }, index) => (
          <button
            key={id}
            type="button"
            aria-label={`Open ${label} workspace`}
            aria-pressed={id === mode}
            title={`${label} (Ctrl+Alt+${index + 1})`}
            onClick={() => onChange(id)}
          >
            <Icon size={17} aria-hidden="true" />
            <span className="wm-label" aria-hidden="true">{label}</span>
          </button>
        ))}
      </div>
      <span id="workspace-mode-help" className="sr-only">
        {modeOrder.map((id, index) => `Control Alt ${index + 1} opens ${modeLabel[id]}.`).join(" ")}
      </span>
    </div>
  );
}
