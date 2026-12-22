import "./WorkspaceModes.css";

export type WorkspaceMode = "command" | "ide" | "analytics" | "zen" | "timeline";
export type AvailableWorkspaceMode = Extract<WorkspaceMode, "command" | "ide" | "zen" | "timeline">;

const modes: { id: WorkspaceMode; label: string; available: boolean }[] = [
  { id: "command", label: "Command Center", available: true },
  { id: "ide", label: "Modern IDE", available: true },
  { id: "analytics", label: "Analytics", available: false },
  { id: "zen", label: "Minimalist Zen", available: true },
  { id: "timeline", label: "Timeline", available: true }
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
  return (
    <div className="workspace-modes">
      <label htmlFor="workspace-mode">Workspace</label>
      <select
        id="workspace-mode"
        value={mode}
        onChange={(event) => {
          const value = event.target.value;
          if (value === "command" || value === "ide" || value === "zen" || value === "timeline") onChange(value);
        }}
        aria-describedby="workspace-mode-help"
      >
        {modes.map((item) => (
          <option key={item.id} value={item.id} disabled={!item.available}>
            {item.label}{item.available ? "" : " · In development"}
          </option>
        ))}
      </select>
      <button
        type="button"
        className="workspace-modes-default"
        disabled={mode === defaultMode}
        onClick={() => onSetDefault(mode)}
        aria-label={mode === defaultMode ? "Current default workspace" : `Make ${modes.find((item) => item.id === mode)?.label} the default workspace`}
        title={mode === defaultMode ? "Opens in this workspace" : "Open in this workspace next time"}
      >
        {mode === defaultMode ? "Default" : "Set default"}
      </button>
      {saveError ? <span className="workspace-modes-error" role="alert">{saveError}</span> : null}
      <span id="workspace-mode-help" className="sr-only">
        Control Alt 1 opens Command Center. Control Alt 2 opens Modern IDE. Control Alt 4 opens Minimalist Zen. Control Alt 5 opens Timeline. Analytics is in development.
      </span>
    </div>
  );
}
