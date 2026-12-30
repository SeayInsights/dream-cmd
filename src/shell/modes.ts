export type WorkspaceMode = "overview" | "command" | "analytics" | "board";
export type AvailableWorkspaceMode = WorkspaceMode;

/**
 * The one place the layouts are named, so that the palette and the shortcut help say the same words.
 */
export const modeLabel: Record<WorkspaceMode, string> = {
  overview: "Overview",
  command: "Messages",
  board: "Plan",
  analytics: "Analytics"
};
export const modeOrder: WorkspaceMode[] = ["overview", "command", "board", "analytics"];
