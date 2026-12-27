import { useEffect, useState, type CSSProperties, type ReactNode } from "react";
import type { DreamCommandDashboardData } from "../api/types";
import { ResizeHandle } from "../components/ResizeHandle/ResizeHandle";
import { ZenSurface } from "../components/Zen";
import type { PanelId } from "../components/TopBar";
import type { AvailableWorkspaceMode } from "../components/WorkspaceModes";
import { CommandBar, CommandSurface, RightRail } from "./CommandSurface";
import { IdeInspector } from "./IdeInspector";
import { ProjectSelector } from "./ProjectSelector";
import { PROJECT_RAIL_EXPANDED_KEY, SHELL_WIDTH_KEYS, readProjectRailExpanded, readShellWidth, saveShellWidth } from "./storage";

export function AppView({
  data,
  selectedId,
  customFolder = null,
  onSelect,
  onOpenPanel,
  onRetry,
  commandDraft = "",
  onCommandDraftChange,
  onCommandContinue,
  onOpenConversation,
  mode = "command",
  ideSidecar = false,
  conversationActive = false,
  contextPanelOpen = false,
  zenContextOpen = false,
  timeline,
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
  /** Reads the dashboard again, offered where a source failed to load. */
  onRetry?: () => void;
  commandDraft?: string;
  onCommandDraftChange?: (draft: string) => void;
  onCommandContinue?: () => void;
  onOpenConversation?: () => void;
  mode?: AvailableWorkspaceMode;
  /** In IDE mode, a secondary panel sits beside the persistent editor. */
  ideSidecar?: boolean;
  /** The shared conversation takes the main canvas in Command mode. */
  conversationActive?: boolean;
  /** Command keeps its conversation visible while a tool occupies the detail dock. */
  contextPanelOpen?: boolean;
  /** Zen keeps its shared conversation visible while a tool occupies the detail dock. */
  zenContextOpen?: boolean;
  /** Built Timeline content remains mounted while another workspace is selected. */
  timeline?: ReactNode;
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
  const [panelWidth, setPanelWidth] = useState(() => readShellWidth(SHELL_WIDTH_KEYS.panel, Math.round((typeof window === "undefined" ? 1440 : window.innerWidth) / 2)));
  useEffect(() => {
    const update = () => setViewportWidth(window.innerWidth);
    window.addEventListener("resize", update);
    return () => window.removeEventListener("resize", update);
  }, []);

  const selectedProject =
    data.projects.projects.find((project) => project.id === selectedId) ?? data.projects.projects[0] ?? null;

  const panelShown = panel !== undefined && panelOpen;
  const spaceForDetail = contextPanelOpen || zenContextOpen ? panelWidth : conversationActive ? 0 : panelShown ? panelWidth : mode === "command" ? railWidth : mode === "ide" ? 280 : 0;
  const projectMax = Math.max(220, Math.min(420, viewportWidth - spaceForDetail - 360));
  const shownProjectWidth = Math.max(220, Math.min(projectWidth, projectMax));
  const visibleProjectWidth = projectRailExpanded ? shownProjectWidth : 56;
  const detailMin = panelShown ? 360 : 280;
  const detailMax = Math.max(detailMin, Math.min(panelShown ? 960 : 720, viewportWidth - (mode === "zen" ? 300 : visibleProjectWidth) - 360));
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
    {mode !== "zen" && projectRailExpanded ? <ResizeHandle className="shell-handle-project" label="Resize project rail" value={shownProjectWidth} min={220} max={projectMax} onChange={resizeProject} /> : null}
    {contextPanelOpen || zenContextOpen || ideSidecar || (((panelShown && mode !== "ide" && mode !== "zen") || (mode === "command" && !panelShown)) && !conversationActive) ? <ResizeHandle className="shell-handle-detail" label={panelShown ? "Resize detail panel" : "Resize right rail"} value={shownDetailWidth} min={detailMin} max={detailMax} onChange={resizeDetail} reverse /> : null}
  </> : null;
  const slot =
    panel !== undefined ? (
      <aside className="panel-slot" role={mode === "ide" || mode === "command" || mode === "zen" ? "main" : undefined} aria-label={mode === "ide" ? "Development workspace" : mode === "command" ? "Workspace conversation and tools" : mode === "zen" ? "Focused workspace conversation and tools" : "Panel"} hidden={!panelOpen}>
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
    if (!topBar && panel === undefined && !timeline && !analytics && !board) return none;
    return (
      <div className={`app-shell mode-${mode} no-project${topBar ? " has-top-bar" : ""}${panelShown ? " has-panel" : ""}${ideSidecar ? " has-sidecar" : ""}`}>
        {topBar}
        {mode === "timeline" && timeline ? <div className="timeline-slot no-project-timeline">{timeline}</div> : mode === "analytics" && analytics ? null : mode === "board" && board ? null : <div className="empty-centre">{none}</div>}
        {analytics ? <div className="analytics-slot" hidden={mode !== "analytics"}>{analytics}</div> : null}
        {board ? <div className="board-slot" hidden={mode !== "board"}>{board}</div> : null}
        {slot}
      </div>
    );
  }

  return (
    <div className={`app-shell mode-${mode}${topBar ? " has-top-bar" : ""}${panelShown ? " has-panel" : ""}${ideSidecar ? " has-sidecar" : ""}${conversationActive ? " has-conversation" : ""}${contextPanelOpen ? " has-context-panel" : ""}${zenContextOpen ? " has-zen-context" : ""}${!projectRailExpanded ? " project-rail-compact" : ""}`} style={shellWidthStyle}>
      {topBar}
      <ProjectSelector projects={data.projects.projects} selectedId={selectedProject.id} customFolder={customFolder} onSelect={onSelect} expanded={projectRailExpanded} onToggleExpanded={toggleProjectRail} />
      {mode === "timeline" || mode === "analytics" || mode === "board" || conversationActive ? null : mode === "ide" ? customFolder ? null : <IdeInspector data={data} selectedProject={selectedProject} /> : mode === "zen" ? <ZenSurface project={selectedProject} customFolder={customFolder} projects={data.projects.projects} onSelectProject={onSelect} errors={data.errors} /> : <CommandSurface data={data} selectedProject={selectedProject} onSelectProject={onSelect} onOpenPanel={onOpenPanel} onRetry={onRetry} />}
      {timeline ? <div className="timeline-slot" hidden={mode !== "timeline"}>{timeline}</div> : null}
      {analytics ? <div className="analytics-slot" hidden={mode !== "analytics"}>{analytics}</div> : null}
      {board ? <div className="board-slot" hidden={mode !== "board"}>{board}</div> : null}
      {slot}
      {panelShown || mode === "timeline" || mode === "analytics" || mode === "board" || mode === "zen" ? null : <RightRail data={data} selectedProject={selectedProject} />}
      {handles}
      {conversationActive ? null : <CommandBar data={data} draft={commandDraft} onDraftChange={onCommandDraftChange} onContinue={onCommandContinue} onOpenConversation={onOpenConversation} />}
    </div>
  );
}
