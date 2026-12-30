import { useEffect, useState, type CSSProperties, type ReactNode } from "react";
import type { DreamCommandDashboardData } from "../api/types";
import { ResizeHandle } from "../ui";
import type { PanelId, Place } from "../components/TopBar";
import type { AvailableWorkspaceMode } from "./modes";
import { CommandBar, CommandSurface, RightRail } from "./CommandSurface";
import { ProjectSelector } from "./ProjectSelector";
import { PROJECT_RAIL_EXPANDED_KEY, SHELL_WIDTH_KEYS, readProjectRailExpanded, readShellWidth, saveShellWidth } from "./storage";

export function AppView({
  data,
  selectedId,
  customFolder = null,
  onSelect,
  onOpenPanel,
  onGo,
  liveSessions,
  onRetry,
  commandDraft = "",
  onCommandDraftChange,
  onCommandContinue,
  onOpenConversation,
  mode = "command",
  conversationActive = false,
  contextPanelOpen = false,
  analytics,
  board,
  topBar,
  panel,
  panelOpen = panel !== undefined
}: {
  data: DreamCommandDashboardData;
  selectedId: string;
  customFolder?: string | null;
  onSelect: (id: string) => void;
  onOpenPanel?: (panel: PanelId) => void;
  /** Opens one of the top bar's pages, for the Overview cards that lead there. */
  onGo?: (place: Place) => void;
  /** Sessions running now, shown on the Overview. */
  liveSessions?: number;
  /** Reads the dashboard again, offered where a source failed to load. */
  onRetry?: () => void;
  commandDraft?: string;
  onCommandDraftChange?: (draft: string) => void;
  onCommandContinue?: () => void;
  onOpenConversation?: () => void;
  mode?: AvailableWorkspaceMode;
  /** The shared conversation takes the main canvas in Command mode. */
  conversationActive?: boolean;
  /** Command keeps its conversation visible while a tool occupies the detail dock. */
  contextPanelOpen?: boolean;
  /** Built Analytics content remains mounted while another workspace is selected. */
  analytics?: ReactNode;
  /** Built Board content keeps its filters and selection across mode changes. */
  board?: ReactNode;
  /** A bar across the top of the screen. Without one there is none. */
  topBar?: ReactNode;
  /** What fills the right side while it is open, in place of the operational rail. Keep it the same element to keep its state. */
  panel?: ReactNode;
  /** Whether the panel is shown. A panel that is not shown is kept, hidden. */
  panelOpen?: boolean;
}) {
  const [viewportWidth, setViewportWidth] = useState(() => typeof window === "undefined" ? 1440 : window.innerWidth);
  const [projectWidth, setProjectWidth] = useState(() => readShellWidth(SHELL_WIDTH_KEYS.project, 240));
  const [projectRailExpanded, setProjectRailExpanded] = useState(readProjectRailExpanded);
  const [railWidth, setRailWidth] = useState(() => readShellWidth(SHELL_WIDTH_KEYS.rail, 344));
  const [panelWidth, setPanelWidth] = useState(() => readShellWidth(SHELL_WIDTH_KEYS.panel, Math.min(540, Math.round((typeof window === "undefined" ? 1440 : window.innerWidth) / 2))));
  useEffect(() => {
    const update = () => setViewportWidth(window.innerWidth);
    window.addEventListener("resize", update);
    return () => window.removeEventListener("resize", update);
  }, []);

  const selectedProject =
    data.projects.projects.find((project) => project.id === selectedId) ?? data.projects.projects[0] ?? null;

  const panelShown = panel !== undefined && panelOpen;
  const spaceForDetail = contextPanelOpen ? panelWidth : conversationActive ? 0 : panelShown ? panelWidth : mode === "command" ? railWidth : 0;
  const projectMax = Math.max(220, Math.min(420, viewportWidth - spaceForDetail - 360));
  const shownProjectWidth = Math.max(220, Math.min(projectWidth, projectMax));
  const visibleProjectWidth = projectRailExpanded ? shownProjectWidth : 56;
  const detailMin = panelShown ? 360 : 280;
  const detailMax = Math.max(detailMin, Math.min(panelShown ? 960 : 720, viewportWidth - visibleProjectWidth - 360));
  const shownDetailWidth = Math.max(detailMin, Math.min(panelShown ? panelWidth : railWidth, detailMax));
  const shellWidthStyle = {
    "--shell-project-width": `${visibleProjectWidth}px`,
    "--shell-detail-width": `${shownDetailWidth}px`
  } as CSSProperties;
  const resizeProject = (width: number) => { setProjectWidth(width); saveShellWidth(SHELL_WIDTH_KEYS.project, width); };
  const toggleProjectRail = () => setProjectRailExpanded((expanded) => {
    const next = !expanded;
    try { window.localStorage.setItem(PROJECT_RAIL_EXPANDED_KEY, String(next)); } catch { /* Keep the in-memory preference. */ }
    return next;
  });
  const resizeDetail = (width: number) => {
    if (panelShown) { setPanelWidth(width); saveShellWidth(SHELL_WIDTH_KEYS.panel, width); }
    else { setRailWidth(width); saveShellWidth(SHELL_WIDTH_KEYS.rail, width); }
  };
  const handles = topBar ? <>
    {projectRailExpanded ? <ResizeHandle className="shell-handle-project" label="Resize project rail" value={shownProjectWidth} min={220} max={projectMax} onChange={resizeProject} /> : null}
    {contextPanelOpen || ((panelShown || mode === "command") && !conversationActive) ? <ResizeHandle className="shell-handle-detail" label={panelShown ? "Resize detail panel" : "Resize right rail"} value={shownDetailWidth} min={detailMin} max={detailMax} onChange={resizeDetail} reverse /> : null}
  </> : null;
  const slot =
    panel !== undefined ? (
      <aside className="panel-slot" role={mode === "command" ? "main" : undefined} aria-label={mode === "command" ? "Workspace conversation and tools" : "Panel"} hidden={!panelOpen}>
        {panel}
      </aside>
    ) : null;

  if (!selectedProject) {
    const none = (
      <div className="boot-screen">
        <strong>No projects found in Dream Studio.</strong>
        {data.errors.map((routeError) => (
          <span key={routeError.route}>
            {routeError.route}: {routeError.message}
          </span>
        ))}
      </div>
    );
    // The workspace does not depend on a project, so with none the top bar and its panels are still there.
    if (!topBar && panel === undefined && !analytics && !board) return none;
    return (
      <div className={`app-shell mode-${mode} no-project${topBar ? " has-top-bar" : ""}${panelShown ? " has-panel" : ""}`}>
        {topBar}
        {mode === "analytics" && analytics ? null : mode === "board" && board ? null : <div className="empty-centre">{none}</div>}
        {analytics ? <div className="analytics-slot" hidden={mode !== "analytics"}>{analytics}</div> : null}
        {board ? <div className="board-slot" hidden={mode !== "board"}>{board}</div> : null}
        {slot}
      </div>
    );
  }

  return (
    <div className={`app-shell mode-${mode}${topBar ? " has-top-bar" : ""}${panelShown ? " has-panel" : ""}${conversationActive ? " has-conversation" : ""}${contextPanelOpen ? " has-context-panel" : ""}${!projectRailExpanded ? " project-rail-compact" : ""}`} style={shellWidthStyle}>
      {topBar}
      <ProjectSelector projects={data.projects.projects} selectedId={selectedProject.id} customFolder={customFolder} onSelect={onSelect} expanded={projectRailExpanded} onToggleExpanded={toggleProjectRail} />
      {mode === "analytics" || mode === "board" || conversationActive ? null : <CommandSurface data={data} selectedProject={selectedProject} onSelectProject={onSelect} onOpenPanel={onOpenPanel} onGo={onGo} liveSessions={liveSessions} onRetry={onRetry} />}
      {analytics ? <div className="analytics-slot" hidden={mode !== "analytics"}>{analytics}</div> : null}
      {board ? <div className="board-slot" hidden={mode !== "board"}>{board}</div> : null}
      {slot}
      {panelShown || mode !== "command" ? null : <RightRail data={data} selectedProject={selectedProject} />}
      {handles}
      {conversationActive || mode !== "command" ? null : <CommandBar data={data} draft={commandDraft} onDraftChange={onCommandDraftChange} onContinue={onCommandContinue} onOpenConversation={onOpenConversation} />}
    </div>
  );
}
