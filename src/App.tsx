import { useEffect, useLayoutEffect, useRef, useState, type CSSProperties, type ReactNode } from "react";
import {
  Activity,
  Archive,
  Bot,
  CheckCircle2,
  CircleDashed,
  ClipboardCheck,
  FileSearch,
  FolderOpen,
  Gauge,
  GitBranch,
  Lock,
  PanelLeftClose,
  PanelLeftOpen,
  PanelRightClose,
  PanelRightOpen,
  Radar,
  Route,
  ShieldCheck,
  Sparkles,
  TerminalSquare
} from "lucide-react";
import { createDreamCommandClient, getConfiguredDataMode } from "./api/client";
import { tauriAnalyticsReader, type AnalyticsReader } from "./api/analytics";
import type {
  AttentionLevel,
  Capability,
  DreamCommandDashboardData,
  DreamProject,
  FreshnessState
} from "./api/types";
import { bootstrap } from "./api/bootstrap";
import { projectAdd } from "./api/projectWrite";
import { readHiddenProjects, writeHiddenProjects, type HiddenProject } from "./components/TopBar/hiddenProjects";
import { projectForFolder } from "./api/defaultProject";
import { latestOpenWork } from "./api/nextAction";
import { roomQueue } from "./api/roomQueue";
import { AuditLogPanel } from "./components/AuditLogPanel";
import type { AuditLogClient } from "./components/AuditLogPanel/auditLog";
import { AgentsPanel } from "./components/AgentsPanel";
import { TemplatesPanel } from "./components/TemplatesPanel/TemplatesPanel";
import type { AgentsClient } from "./components/AgentsPanel/agents";
import { ConnectionsPanel, type AgentToolTarget } from "./components/ConnectionsPanel";
import { CommandCenterOverview } from "./components/CommandCenterOverview/CommandCenterOverview";
import { CommandInput } from "./components/CommandInput";
import { AnalyticsWorkspace } from "./components/Analytics";
import { BoardWorkspace } from "./components/Board";
import type { ConnectionsClient } from "./components/ConnectionsPanel/connections";
import { SessionsPanel } from "./components/SessionsPanel";
import type { SessionsClient } from "./components/SessionsPanel/sessions";
import { tauriSessionsClient } from "./components/SessionsPanel/tauriSessions";
import { TasksPanel } from "./components/TasksPanel";
import type { WorkOrderGraphClient } from "./components/TasksPanel/workOrderGraph";
import { OnboardingDialog, ONBOARDED_KEY } from "./components/OnboardingDialog";
import { StudioRunPanel } from "./components/StudioRunPanel";
import { WorkflowsPanel } from "./components/WorkflowsPanel";
import { TopBar, type PanelId } from "./components/TopBar";
import type { SearchHit } from "./components/TopBar/FolderSearch";
import { WorkspacePanel, type WorkspacePanelProps } from "./components/WorkspacePanel";
import { ResizeHandle } from "./components/ResizeHandle/ResizeHandle";
import type { AvailableWorkspaceMode } from "./components/WorkspaceModes";
import { TimelineWorkspace, type TimelineReader } from "./components/Timeline";
import { ZenSurface } from "./components/Zen";

const client = createDreamCommandClient();

const SHELL_WIDTH_KEYS = {
  project: "dream-command.project-rail-width",
  rail: "dream-command.right-rail-width",
  panel: "dream-command.detail-panel-width"
} as const;
const PROJECT_RAIL_EXPANDED_KEY = "dream-command.project-rail-expanded";

function readProjectRailExpanded(): boolean {
  try {
    return window.localStorage.getItem(PROJECT_RAIL_EXPANDED_KEY) === "true";
  } catch {
    return false;
  }
}

function readShellWidth(key: string, fallback: number): number {
  try {
    const stored = Number(window.localStorage.getItem(key));
    return Number.isFinite(stored) && stored > 0 ? stored : fallback;
  } catch {
    return fallback;
  }
}

function saveShellWidth(key: string, value: number): void {
  try {
    window.localStorage.setItem(key, String(value));
  } catch {
    // The width still lasts for this window when storage is unavailable.
  }
}

function postureClass(posture: AttentionLevel | FreshnessState): string {
  return `state state-${posture}`;
}

function frameIcon(frame: Capability["frame"]) {
  if (frame === "Observe") return <Radar size={16} aria-hidden="true" />;
  if (frame === "Assist") return <Sparkles size={16} aria-hidden="true" />;
  return <Route size={16} aria-hidden="true" />;
}

export function ProjectSelector({
  projects,
  selectedId,
  customFolder = null,
  onSelect,
  expanded = true,
  onToggleExpanded
}: {
  projects: DreamProject[];
  selectedId: string;
  customFolder?: string | null;
  onSelect: (id: string) => void;
  expanded?: boolean;
  onToggleExpanded?: () => void;
}) {
  return (
    <aside className="left-rail" aria-label="Projects">
      {onToggleExpanded ? <button className="project-rail-toggle" type="button" aria-expanded={expanded} aria-controls="project-rail-list" aria-label={expanded ? "Collapse projects" : "Expand projects"} title={expanded ? "Collapse projects" : "Expand projects"} onClick={onToggleExpanded}>
        {expanded ? <PanelLeftClose size={17} aria-hidden="true" /> : <PanelLeftOpen size={17} aria-hidden="true" />}
        <span>Projects</span>
      </button> : null}
      <div className="rail-section rooms" id="project-rail-list">
        <div className="section-label">Dream Rooms</div>
        <div className="room-list">
          {customFolder ? <div className="room-button room-custom is-active" role="status" aria-label={`Custom folder: ${customFolder}`} title={customFolder}>
            <span className="room-glyph"><FolderOpen size={17} aria-hidden="true" /></span>
            <span className="room-copy"><strong>Custom folder</strong><small>{customFolder}</small></span>
          </div> : null}
          {projects.map((project) => (
            <button
              className={`room-button ${!customFolder && project.id === selectedId ? "is-active" : ""}`}
              aria-current={!customFolder && project.id === selectedId ? "page" : undefined}
              aria-label={project.name}
              title={`${project.name} · ${project.posture}`}
              key={project.id}
              onClick={() => onSelect(project.id)}
              type="button"
            >
              <span className="room-glyph">
                {project.name.trim().split(/\s+/).slice(0, 2).map((part) => part[0]).join("").toLocaleUpperCase() || "•"}
              </span>
              <span className="room-copy">
                <strong>{project.name}</strong>
                <small>{project.room}</small>
              </span>
              <span className={postureClass(project.posture)} aria-label={project.posture} />
            </button>
          ))}
        </div>
      </div>

    </aside>
  );
}

function CommandSurface({
  data,
  selectedProject,
  onSelectProject,
  onOpenPanel,
  embedded = false
}: {
  data: DreamCommandDashboardData;
  selectedProject: DreamProject;
  onSelectProject: (id: string) => void;
  onOpenPanel?: (panel: PanelId) => void;
  embedded?: boolean;
}) {
  const queue = roomQueue(data.workOrders.workOrders, selectedProject.id);
  const projectEvidence = data.evidence.evidence.filter((item) => item.projectId === selectedProject.id);

  const Surface = embedded ? "section" : "main";
  return (
    <Surface className="command-surface" aria-label={embedded ? "Workspace overview" : undefined}>
      <CommandCenterOverview data={data} selectedProjectId={selectedProject.id} onSelectProject={onSelectProject} onOpenPanel={onOpenPanel} />
      {data.errors.length > 0 && (
        <section className="load-errors" role="alert">
          <strong>Some Dream Studio data could not be loaded</strong>
          <ul>
            {data.errors.map((routeError) => (
              <li key={routeError.route}>
                <code>{routeError.route}</code>: {routeError.message}
              </li>
            ))}
          </ul>
        </section>
      )}

      <section className="hero-strip">
        <div>
          <span className="eyebrow">{data.status.authority.mode}</span>
          <h2>{selectedProject.name}</h2>
          <p>{selectedProject.summary}</p>
        </div>
        <div className="authority-chip">
          <ShieldCheck size={18} aria-hidden="true" />
          <span>{data.status.authority.canonicalSource}</span>
        </div>
      </section>

      <section className="surface-grid">
        <div className="panel wide">
          <div className="panel-heading">
            <div>
              <span className="section-label">Command Surface</span>
              <h3>{selectedProject.phase}</h3>
            </div>
            <span className={postureClass(selectedProject.posture)}>{selectedProject.posture}</span>
          </div>
          <div className="signal-grid">
            {selectedProject.signals.map((signal) => (
              <div className="signal-tile" key={signal}>
                <CheckCircle2 size={17} aria-hidden="true" />
                <span>{signal}</span>
              </div>
            ))}
          </div>
        </div>

        <div className="panel">
          <div className="panel-heading">
            <span className="section-label">Telemetry</span>
            <Gauge size={18} aria-hidden="true" />
          </div>
          <div className="freshness-list">
            {data.freshness.freshness
              .filter((signal) => signal.projectId === "*" || signal.projectId === selectedProject.id)
              .map((signal) => (
              <div className="freshness-row" key={signal.id}>
                <div>
                  <strong>{signal.label}</strong>
                  <small>
                    {signal.source}
                    {signal.age ? ` · ${signal.age}` : ""}
                  </small>
                </div>
                <span className={postureClass(signal.state)}>{signal.state}</span>
              </div>
            ))}
          </div>
        </div>

        <ContractAtlas data={data} />

        <div className="panel">
          <div className="panel-heading">
            <span className="section-label">Room Queue</span>
            <ClipboardCheck size={18} aria-hidden="true" />
          </div>
          {queue.items.length > 0 ? (
            <div className="queue-list">
              {queue.items.map((workOrder) => (
                <div className="queue-row" key={workOrder.id}>
                  <strong>{workOrder.title}</strong>
                  <span>{workOrder.nextAction}</span>
                </div>
              ))}
              {queue.hidden > 0 && <div className="empty-state">+{queue.hidden} more open work orders not shown.</div>}
            </div>
          ) : (
            <div className="empty-state">No open work orders for this room.</div>
          )}
        </div>

        <div className="panel">
          <div className="panel-heading">
            <span className="section-label">Evidence</span>
            <Archive size={18} aria-hidden="true" />
          </div>
          {projectEvidence.length > 0 ? (
            <div className="evidence-list">
              {projectEvidence.map((item) => (
                <div className="evidence-row" key={item.id}>
                  <FileSearch size={18} aria-hidden="true" />
                  <div>
                    <strong>{item.title}</strong>
                    <small>{item.summary}</small>
                  </div>
                </div>
              ))}
            </div>
          ) : (
            <div className="empty-state">No handoffs recorded for this project.</div>
          )}
        </div>
      </section>
    </Surface>
  );
}

function ContractAtlas({ data }: { data: DreamCommandDashboardData }) {
  return (
    <div className="panel wide atlas-panel">
      <div className="panel-heading">
        <div>
          <span className="section-label">Contract Atlas</span>
          <h3>Authority projection map</h3>
        </div>
        <GitBranch size={18} aria-hidden="true" />
      </div>
      <div className="atlas-map">
        {data.contractAtlas.nodes.map((node) => (
          <div className={`atlas-node node-${node.state}`} key={node.id}>
            <CircleDashed size={15} aria-hidden="true" />
            <strong>{node.label}</strong>
            <small>{node.kind}</small>
          </div>
        ))}
      </div>
      <div className="edge-strip">
        {data.contractAtlas.edges.slice(0, 4).map((edge) => (
          <span key={`${edge.from}-${edge.to}-${edge.label}`}>{edge.label}</span>
        ))}
      </div>
    </div>
  );
}

function RightRail({ data, selectedProject }: { data: DreamCommandDashboardData; selectedProject: DreamProject }) {
  const latest = latestOpenWork(data.workOrders.workOrders, selectedProject.id);
  const approvalsFailed = data.errors.some((routeError) => routeError.route === "approvals");
  return (
    <aside className="right-rail" aria-label="Operational rail">
      <section className="side-panel">
        <div className="panel-heading">
          <span className="section-label">Latest open work</span>
          <Activity size={18} aria-hidden="true" />
        </div>
        {latest ? (
          <>
            <strong>{latest.title}</strong>
            <p>
              {latest.status} · updated {latest.updatedAt}
            </p>
          </>
        ) : (
          <p>No open work orders for {selectedProject.name}.</p>
        )}
      </section>

      <section className="side-panel">
        <div className="panel-heading">
          <span className="section-label">Capabilities</span>
          <Bot size={18} aria-hidden="true" />
        </div>
        <div className="capability-list">
          {data.capabilities.capabilities.map((capability) => (
            <div className="capability-row" key={capability.id}>
              {frameIcon(capability.frame)}
              <div>
                <strong>{capability.name}</strong>
                <small>{capability.status}</small>
              </div>
            </div>
          ))}
        </div>
      </section>

      <section className="side-panel">
        <div className="panel-heading">
          <span className="section-label">Approvals</span>
          <Lock size={18} aria-hidden="true" />
        </div>
        <div className="approval-list">
          {approvalsFailed && <p className="status-empty">Could not load approvals.</p>}
          {!approvalsFailed && data.approvals.approvals.length === 0 && (
            <p className="status-empty">No approval requests recorded in Dream Studio.</p>
          )}
          {data.approvals.approvals.map((approval) => (
            <div className="approval-row" key={approval.id}>
              <strong>{approval.title}</strong>
              <span>{approval.state}</span>
            </div>
          ))}
        </div>
      </section>
    </aside>
  );
}

function CommandBar({ data, draft, onDraftChange, onContinue, onOpenConversation }: { data: DreamCommandDashboardData; draft?: string; onDraftChange?: (draft: string) => void; onContinue?: () => void; onOpenConversation?: () => void }) {
  return (
    <footer className="command-bar">
      <span className="command-meta">{data.status.operator.environmentName}</span>
      <span className="command-meta">mode: {data.status.operator.dataMode}</span>
      <span className="command-meta">generated: {new Date(data.status.generatedAt).toLocaleString()}</span>
      {onOpenConversation ? <button type="button" onClick={onOpenConversation}>Open agent conversation</button> : null}
      {onDraftChange && onContinue ? <CommandInput draft={draft ?? ""} onDraftChange={onDraftChange} onContinue={onContinue} /> : <button type="button" disabled>
        <TerminalSquare size={16} aria-hidden="true" />
        Command disabled
      </button>}
    </footer>
  );
}

const IDE_INSPECTOR_KEY = "dream-command.ide.project-inspector";
interface IdeInspectorLayout { width: number; collapsed: boolean }
function readIdeInspectorLayout(): IdeInspectorLayout {
  try {
    const saved = JSON.parse(window.localStorage.getItem(IDE_INSPECTOR_KEY) ?? "null") as Partial<IdeInspectorLayout> | null;
    return {
      width: typeof saved?.width === "number" && Number.isFinite(saved.width) ? Math.min(420, Math.max(220, Math.round(saved.width))) : 280,
      collapsed: saved?.collapsed === true
    };
  } catch {
    return { width: 280, collapsed: false };
  }
}

function IdeInspector({ data, selectedProject }: { data: DreamCommandDashboardData; selectedProject: DreamProject }) {
  const [layout, setLayout] = useState(readIdeInspectorLayout);
  const [saveError, setSaveError] = useState(false);
  const changeLayout = (next: IdeInspectorLayout) => {
    setLayout(next);
    try {
      window.localStorage.setItem(IDE_INSPECTOR_KEY, JSON.stringify(next));
      setSaveError(false);
    } catch {
      setSaveError(true);
    }
  };
  const queue = roomQueue(data.workOrders.workOrders, selectedProject.id);
  const latest = latestOpenWork(data.workOrders.workOrders, selectedProject.id);
  return (
    <aside className={`ide-inspector${layout.collapsed ? " is-collapsed" : ""}`} aria-label="Project inspector" style={{ width: layout.collapsed ? 48 : layout.width }}>
      {!layout.collapsed ? <ResizeHandle label="Resize project inspector" value={layout.width} min={220} max={420} reverse onChange={(width) => changeLayout({ ...layout, width })} /> : null}
      <button className="ide-inspector-toggle" type="button" aria-expanded={!layout.collapsed} aria-controls="ide-inspector-content" aria-label={layout.collapsed ? "Show project inspector" : "Hide project inspector"} title={layout.collapsed ? "Show project inspector" : "Hide project inspector"} onClick={() => changeLayout({ ...layout, collapsed: !layout.collapsed })}>
        {layout.collapsed ? <PanelRightOpen size={18} aria-hidden="true" /> : <PanelRightClose size={18} aria-hidden="true" />}
      </button>
      {saveError ? <p role="alert" className="ide-inspector-save-error">This inspector layout could not be saved for next time.</p> : null}
      <div id="ide-inspector-content" className="ide-inspector-content" hidden={layout.collapsed}>
      <span className="section-label">Project context</span>
      <h2>{selectedProject.name}</h2>
      <p>{selectedProject.summary}</p>
      <div className="ide-inspector-section">
        <span className="section-label">Current signals</span>
        {selectedProject.signals.length ? (
          selectedProject.signals.map((signal) => <div key={signal} className="ide-signal">{signal}</div>)
        ) : (
          <p>No project signals available.</p>
        )}
      </div>
      <div className="ide-inspector-section">
        <span className="section-label">Next work</span>
        {latest ? (
          <p>
            <strong>{latest.title}</strong>
            <br />
            {latest.status}
          </p>
        ) : (
          <p>No open work orders for this project.</p>
        )}
        {queue.hidden > 0 ? <small>{queue.hidden} more open work orders</small> : null}
      </div>
      <div className="ide-inspector-section">
        <span className="section-label">Source</span>
        <p>{data.status.authority.canonicalSource}</p>
      </div>
      </div>
    </aside>
  );
}

// The folder the workspace opened last. On desktop boot it is reconciled against registered
// project paths so the selected project and conversation cannot point at different folders.
const ROOT_KEY = "dream-command.workspace-root";
const THEME_KEY = "dream-command.theme";
const DEFAULT_MODE_KEY = "dream-command.default-workspace-mode";
const PLACE_KEY = "dream-command.place";
const PLACE_MODES = ["command", "ide", "analytics", "zen", "timeline", "board"] as const;
const PLACE_PANELS = ["overview", "files", "sessions", "agents", "templates", "connections", "workflows", "studio-runs", "tasks", "audit"] as const;

function readPlace(): { mode: AvailableWorkspaceMode; tabs: AvailableWorkspaceMode[]; panel: PanelId | null } | null {
  try {
    const raw = JSON.parse(window.localStorage.getItem(PLACE_KEY) ?? "null") as { mode?: unknown; tabs?: unknown; panel?: unknown } | null;
    if (!raw || typeof raw.mode !== "string" || !PLACE_MODES.includes(raw.mode as AvailableWorkspaceMode)) return null;
    const mode = raw.mode as AvailableWorkspaceMode;
    const tabs = Array.isArray(raw.tabs) ? raw.tabs.filter((item): item is AvailableWorkspaceMode => typeof item === "string" && PLACE_MODES.includes(item as AvailableWorkspaceMode)) : [];
    const panel = raw.panel === null || raw.panel === undefined ? null : typeof raw.panel === "string" && PLACE_PANELS.includes(raw.panel as PanelId) ? raw.panel as PanelId : null;
    return { mode, tabs: tabs.includes(mode) ? tabs : [mode, ...tabs], panel };
  } catch {
    return null;
  }
}

function readDefaultMode(): AvailableWorkspaceMode {
  try {
    const saved = window.localStorage.getItem(DEFAULT_MODE_KEY);
    return saved === "ide" || saved === "analytics" || saved === "zen" || saved === "timeline" || saved === "board" ? saved : "command";
  } catch {
    return "command";
  }
}

function readTheme(): "dark" | "light" {
  try {
    return window.localStorage.getItem(THEME_KEY) === "light" ? "light" : "dark";
  } catch {
    return "dark";
  }
}

function readRoot(): string {
  try {
    return window.localStorage.getItem(ROOT_KEY) ?? "";
  } catch {
    return "";
  }
}

function writeRoot(root: string): void {
  try {
    window.localStorage.setItem(ROOT_KEY, root);
  } catch {
    // the folder is then remembered only until the window closes
  }
}

export interface AppProps {
  /** Where the workspace's files, git and shell come from. Each defaults to the Rust commands; tests pass stand-ins. */
  workspace?: Pick<WorkspacePanelProps, "fs" | "git" | "review" | "pty">;
  /** Where the task list's work orders come from. Defaults to the Rust command; tests pass a stand-in. */
  tasks?: WorkOrderGraphClient;
  /** Where the audit page's records come from. Defaults to the Rust command; tests pass a stand-in. */
  audit?: AuditLogClient;
  /** Where the sessions panel's sessions come from. Defaults to the Rust commands; tests pass a stand-in. */
  sessions?: SessionsClient;
  /** Where the agents panel's agents come from. Defaults to the Rust commands; tests pass a stand-in. */
  agents?: AgentsClient;
  /** Where the connections panel's connections come from. Defaults to the Rust commands; tests pass a stand-in. */
  connections?: ConnectionsClient;
  /** Timeline reads source records through the shared client; tests can pass a stand-in. */
  timeline?: TimelineReader;
  /** Analytics reads the measured contract; tests can pass a stand-in. */
  analytics?: AnalyticsReader;
}

export function App({ workspace, tasks, audit, sessions, agents, connections, timeline, analytics }: AppProps = {}) {
  const [restored] = useState(readPlace);
  const startingMode = restored?.mode ?? readDefaultMode();
  const [defaultMode, setDefaultMode] = useState(readDefaultMode);
  const [defaultSaveError, setDefaultSaveError] = useState<string | null>(null);
  const [mode, setMode] = useState(startingMode);
  const [openTabs, setOpenTabs] = useState<AvailableWorkspaceMode[]>(() => restored && restored.tabs.length > 0 ? restored.tabs : [startingMode]);
  const changeModeRef = useRef<(next: AvailableWorkspaceMode) => void>(() => {});
  const [theme, setTheme] = useState(readTheme);
  const [data, setData] = useState<DreamCommandDashboardData | null>(null);
  const [selectedId, setSelectedId] = useState("");
  const [projectRequest, setProjectRequest] = useState<{ projectId: string; path: string; sequence: number; mode: AvailableWorkspaceMode; returnPanel: PanelId | null; afterPanel?: PanelId } | null>(null);
  const [projectSwitchError, setProjectSwitchError] = useState<string | null>(null);
  const [error, setError] = useState<string | null>(null);
  const [modePanels, setModePanels] = useState<Record<AvailableWorkspaceMode, PanelId | null>>(() => {
    const panels: Record<AvailableWorkspaceMode, PanelId | null> = { command: "sessions", ide: "files", analytics: null, zen: "sessions", timeline: null, board: null };
    if (restored) panels[restored.mode] = restored.panel;
    return panels;
  });
  const panel = modePanels[mode];
  // The workspace is built the first time it is opened and kept after, shown or not: closing the panel must not end
  // the shell session or drop a file's unsaved text. Until then it costs nothing: no folder is read, nothing runs.
  const [workspaceBuilt, setWorkspaceBuilt] = useState(startingMode === "ide");
  // Build on first use, then keep Timeline's scope and range while another mode is open.
  const [timelineBuilt, setTimelineBuilt] = useState(startingMode === "timeline");
  const [analyticsBuilt, setAnalyticsBuilt] = useState(startingMode === "analytics");
  const [boardBuilt, setBoardBuilt] = useState(startingMode === "board");
  const [initialRoot, setInitialRoot] = useState(readRoot);
  // The folder the workspace has open, for the sessions panel to start a session in. It is what the workspace last reported,
  // else the one remembered from the last launch.
  const [root, setRoot] = useState(initialRoot);
  const [hiddenProjects, setHiddenProjects] = useState<HiddenProject[]>(readHiddenProjects);
  // Built the first time it is opened and kept after, shown or not: the chat, its unsent text and the live feed stay.
  const [sessionsBuilt, setSessionsBuilt] = useState(startingMode === "command" || startingMode === "zen" || startingMode === "ide");
  // Built the first time it is opened and kept after: a form half filled in is not lost by closing the panel.
  const [agentsBuilt, setAgentsBuilt] = useState(restored?.panel === "agents");
  const [templatesBuilt, setTemplatesBuilt] = useState(restored?.panel === "templates");
  const [connectionsBuilt, setConnectionsBuilt] = useState(restored?.panel === "connections");
  const [agentsVersion, setAgentsVersion] = useState(0);
  const [workspaceDirty, setWorkspaceDirty] = useState(false);
  const [toolTarget, setToolTarget] = useState<AgentToolTarget | null>(null);
  // The session an agent's chat button started, for the sessions panel to select. `ask` counts, so asking for the same one again still selects it.
  const [showSession, setShowSession] = useState<{ sessionId: string; ask: number } | null>(null);
  const [commandDraft, setCommandDraft] = useState("");
  const [sessionPrefill, setSessionPrefill] = useState<{ text: string; ask: number } | null>(null);
  const [fileFocus, setFileFocus] = useState<{ path: string; nonce: number } | null>(null);
  const [threadFocus, setThreadFocus] = useState<{ id: string; nonce: number } | null>(null);
  const [workFocus, setWorkFocus] = useState<{ id: string; nonce: number } | null>(null);
  const [liveSessionCount, setLiveSessionCount] = useState<number | undefined>(undefined);
  const [onboardingOpen, setOnboardingOpen] = useState(() => {
    if (getConfiguredDataMode() !== "tauri" || typeof window === "undefined" || !("__TAURI_INTERNALS__" in window)) return false;
    try {
      return window.localStorage?.getItem(ONBOARDED_KEY) !== "1";
    } catch {
      return false;
    }
  });
  const focusNonce = useRef(0);

  useEffect(() => {
    if (!workspaceDirty) return;
    const onBeforeUnload = (event: BeforeUnloadEvent) => {
      event.preventDefault();
      event.returnValue = "";
    };
    window.addEventListener("beforeunload", onBeforeUnload);
    return () => window.removeEventListener("beforeunload", onBeforeUnload);
  }, [workspaceDirty]);

  useEffect(() => {
    try {
      window.localStorage.setItem(PLACE_KEY, JSON.stringify({ mode, tabs: openTabs, panel: modePanels[mode] }));
    } catch {
      // the open screen lasts for this window when storage is unavailable
    }
  }, [mode, openTabs, modePanels]);

  useLayoutEffect(() => {
    document.documentElement.dataset.theme = theme;
    try {
      window.localStorage.setItem(THEME_KEY, theme);
    } catch {
      // the choice lasts for this window when storage is unavailable
    }
  }, [theme]);

  useEffect(() => {
    const onShortcut = (event: KeyboardEvent) => {
      if (!event.ctrlKey || !event.altKey || event.shiftKey || event.repeat || event.defaultPrevented) return;
      const target = event.target;
      if (target instanceof HTMLElement && (target.isContentEditable || target.closest("input, textarea, select, [role='textbox']"))) return;
      const next = event.key === "1" ? "command" : event.key === "2" ? "ide" : event.key === "3" ? "zen" : event.key === "4" ? "timeline" : event.key === "5" ? "board" : event.key === "6" ? "analytics" : null;
      if (!next) return;
      event.preventDefault();
      if (next === "ide") setWorkspaceBuilt(true);
      if (next === "command" || next === "zen") setSessionsBuilt(true);
      if (next === "timeline") setTimelineBuilt(true);
      if (next === "analytics") setAnalyticsBuilt(true);
      if (next === "board") setBoardBuilt(true);
      changeModeRef.current(next);
    };
    window.addEventListener("keydown", onShortcut);
    return () => window.removeEventListener("keydown", onShortcut);
  }, []);

  useEffect(() => {
    let active = true;

    bootstrap(client).then((result) => {
      if (!active) return;
      if ("error" in result) {
        setError(result.error);
        return;
      }
      if (getConfiguredDataMode() === "tauri") {
        const projects = result.data.projects.projects;
        const remembered = readRoot().trim();
        const matched = projectForFolder(projects, remembered);
        const selectedProject = matched ?? projects.find((project) => project.id === result.selectedId);
        const nextRoot = selectedProject?.path?.trim() ?? (projects.length ? "" : remembered);
        setSelectedId(selectedProject?.id ?? result.selectedId);
        setInitialRoot(nextRoot);
        setRoot(nextRoot);
        if (remembered && !matched && projects.length) {
          setProjectSwitchError(`The previously opened folder is not registered to a project. Opened ${selectedProject?.name ?? "the default project"} instead.`);
        } else if (selectedProject && !nextRoot) {
          setProjectSwitchError(`${selectedProject.name} has no registered folder path in Dream Studio. Choose another project before starting an agent.`);
        }
        if (remembered !== nextRoot) writeRoot(nextRoot);
      } else {
        setSelectedId(result.selectedId);
      }
      setData(result.data);
    });

    return () => {
      active = false;
    };
  }, []);

  useEffect(() => {
    if (getConfiguredDataMode() !== "tauri") return;
    const sessionsClient = sessions ?? tauriSessionsClient;
    let alive = true;
    const refresh = () => {
      sessionsClient.list().then(
        (list) => {
          if (!alive) return;
          const count = list.filter((item) => item.state !== "ended" && item.state !== "suspended").length;
          setLiveSessionCount(count);
        },
        () => {}
      );
    };
    refresh();
    const timer = window.setInterval(refresh, 5000);
    return () => {
      alive = false;
      window.clearInterval(timer);
    };
  }, [sessions]);

  if (error) {
    return (
      <div className="boot-screen">
        <strong>Dream Command could not load.</strong>
        <span>{error}</span>
      </div>
    );
  }

  if (!data) {
    return (
      <div className="boot-screen">
        <Radar size={28} aria-hidden="true" />
        <strong>Dream Command</strong>
      </div>
    );
  }

  const preparePanel = (next: PanelId) => {
    if (next === "files") setWorkspaceBuilt(true);
    if (next === "sessions") setSessionsBuilt(true);
    if (next === "agents") setAgentsBuilt(true);
    if (next === "templates") setTemplatesBuilt(true);
    if (next === "connections") setConnectionsBuilt(true);
  };
  const toggle = (next: PanelId) => {
    preparePanel(next);
    setModePanels((current) => ({
      ...current,
      [mode]: current[mode] === next ? (mode === "ide" ? "files" : mode === "zen" ? "sessions" : null) : next
    }));
  };
  const openPanel = (next: PanelId) => {
    preparePanel(next);
    setModePanels((current) => ({ ...current, [mode]: next }));
  };
  const continueDraft = (draft: string, clearDraft: () => void) => {
    const text = draft.trim();
    if (!text) return;
    setSessionPrefill((current) => ({ text, ask: (current?.ask ?? 0) + 1 }));
    clearDraft();
    openPanel("sessions");
  };
  const continueCommand = () => continueDraft(commandDraft, () => setCommandDraft(""));
  const openChat = (sessionId: string) => {
    setSessionsBuilt(true);
    setShowSession((held) => ({ sessionId, ask: (held?.ask ?? 0) + 1 }));
    setModePanels((current) => ({ ...current, [mode]: "sessions" }));
  };
  const openTools = (agentId: string) => {
    setToolTarget((held) => ({ id: agentId, folder: root, sequence: (held?.sequence ?? 0) + 1 }));
    openPanel("connections");
  };
  const changeRoot = (next: string) => {
    writeRoot(next);
    setRoot(next);
    setToolTarget(null);
    const registered = projectForFolder(data.projects.projects, next);
    if (registered) {
      setHiddenProjects((current) => {
        const nextHidden = current.filter((item) => item.id !== registered.id);
        if (nextHidden.length !== current.length) {
          try { writeHiddenProjects(nextHidden); } catch { /* the menu lasts for this window */ }
        }
        return nextHidden;
      });
      setSelectedId(registered.id);
      setProjectSwitchError(null);
    } else if (next.trim()) {
      setProjectSwitchError(`This folder is not registered to a Dream Studio project. Files and conversations use ${next}; project views still show the last selected project.`);
    }
  };
  const hiddenIds = new Set(hiddenProjects.map((item) => item.id));
  const visibleProjects = data.projects.projects.filter((project) => !hiddenIds.has(project.id));
  const viewData = { ...data, projects: { ...data.projects, projects: visibleProjects } };
  // the project the screen is showing, as AppView picks it: the selected one, else the first
  const shownProject = visibleProjects.find((project) => project.id === selectedId) ?? visibleProjects[0] ?? null;
  const customFolder = getConfiguredDataMode() === "tauri" && root.trim() && !projectForFolder(data.projects.projects, root) ? root.trim() : null;
  // An unregistered folder has a conversation but no Dream Studio project scope.
  const scopedProject = customFolder ? null : shownProject;
  const requestProject = (projectId: string, afterPanel?: PanelId) => {
    const project = data.projects.projects.find((candidate) => candidate.id === projectId);
    if (!project) return;
    // Browser fixtures and API projections have no local file-system bridge.
    if (getConfiguredDataMode() !== "tauri") {
      setSelectedId(projectId);
      if (afterPanel) setModePanels((current) => ({ ...current, [mode]: afterPanel }));
      return;
    }
    const path = project.path?.trim();
    if (!path) {
      setProjectRequest(null);
      setProjectSwitchError(`${project.name} has no registered folder path in Dream Studio.`);
      return;
    }
    setProjectSwitchError(null);
    setWorkspaceBuilt(true);
    setModePanels((current) => ({ ...current, [mode]: "files" }));
    setProjectRequest((current) => ({ projectId, path, sequence: (current?.sequence ?? 0) + 1, mode, returnPanel: panel, afterPanel }));
  };
  const finishProjectRequest = (sequence: number, accepted: boolean, reason?: string) => {
    if (!projectRequest || projectRequest.sequence !== sequence) return;
    if (accepted) {
      setSelectedId(projectRequest.projectId);
      changeRoot(projectRequest.path);
      // Selecting a project from Overview should reveal the newly opened folder.
      // A tool-specific request may still return to its explicit destination.
      const returnPanel = projectRequest.afterPanel ?? (projectRequest.returnPanel === "overview" ? null : projectRequest.returnPanel);
      setModePanels((current) => ({ ...current, [projectRequest.mode]: returnPanel }));
      setProjectSwitchError(null);
    } else if (reason) setProjectSwitchError(reason);
    setProjectRequest(null);
  };
  const rememberHidden = (next: HiddenProject[]) => {
    setHiddenProjects(next);
    try { writeHiddenProjects(next); } catch { /* the menu lasts for this window */ }
  };
  const removeProject = (id: string) => {
    const project = data.projects.projects.find((item) => item.id === id);
    if (!project || visibleProjects.length < 2) return;
    rememberHidden(hiddenProjects.some((item) => item.id === id) ? hiddenProjects : [...hiddenProjects, { id: project.id, name: project.name }]);
    if (selectedId === id) {
      const next = visibleProjects.find((item) => item.id !== id);
      if (next) requestProject(next.id);
    }
  };
  const restoreProject = (id: string) => {
    rememberHidden(hiddenProjects.filter((item) => item.id !== id));
    requestProject(id);
  };
  const addProject = async (name: string, parent: string) => {
    const added = await projectAdd(name, parent);
    const result = await bootstrap(client);
    if ("error" in result) throw new Error(`${result.error} The folder is at ${added.path}. Open the project menu again once Dream Studio can be read.`);
    if (!result.data.projects.projects.some((project) => project.id === added.id)) {
      throw new Error(`The folder was created at ${added.path}, but the project list does not include it yet. Choose that folder from the menu once the list refreshes.`);
    }
    setData(result.data);
    rememberHidden(hiddenProjects.filter((item) => item.id !== added.id));
    setSelectedId(added.id);
    writeRoot(added.path);
    setRoot(added.path);
    setToolTarget(null);
    setProjectSwitchError(null);
    setWorkspaceBuilt(true);
  };
  const changeMode = (next: AvailableWorkspaceMode) => {
    if (next === "command" || next === "zen" || next === "ide") setSessionsBuilt(true);
    if (next === "ide") setWorkspaceBuilt(true);
    if (next === "timeline") setTimelineBuilt(true);
    if (next === "analytics") setAnalyticsBuilt(true);
    if (next === "board") setBoardBuilt(true);
    setMode(next);
    setOpenTabs((tabs) => tabs.includes(next) ? tabs : [...tabs, next]);
    if (next === "command" || next === "zen") setModePanels((current) => ({ ...current, [next]: "sessions" }));
    if (next === "ide") setModePanels((current) => ({ ...current, ide: "files" }));
  };
  changeModeRef.current = changeMode;
  const closeTab = (id: AvailableWorkspaceMode) => {
    if (!openTabs.includes(id) || openTabs.length < 2) return;
    const remaining = openTabs.filter((tab) => tab !== id);
    setOpenTabs(remaining);
    if (id !== mode) return;
    const next = remaining[Math.max(0, openTabs.indexOf(id) - 1)];
    if (next === "command" || next === "zen") setSessionsBuilt(true);
    if (next === "ide") setWorkspaceBuilt(true);
    if (next === "timeline") setTimelineBuilt(true);
    if (next === "analytics") setAnalyticsBuilt(true);
    if (next === "board") setBoardBuilt(true);
    setMode(next);
  };
  const setDefaultWorkspace = (next: AvailableWorkspaceMode) => {
    try {
      window.localStorage.setItem(DEFAULT_MODE_KEY, next);
      setDefaultMode(next);
      setDefaultSaveError(null);
    } catch {
      setDefaultSaveError("Could not save the default workspace. Try again.");
    }
  };
  const openTimelineTasks = (projectId: string) => {
    requestProject(projectId, "tasks");
  };
  const openSearchHit = (hit: SearchHit) => {
    const nonce = ++focusNonce.current;
    if (hit.kind === "file") {
      changeMode("ide");
      setFileFocus({ path: hit.path, nonce });
    } else if (hit.kind === "thread") {
      changeMode("command");
      setThreadFocus({ id: hit.id, nonce });
    } else {
      changeMode("board");
      setWorkFocus({ id: hit.id, nonce });
    }
  };

  return (
    <>
    <AppView
      data={viewData}
      selectedId={selectedId}
      customFolder={customFolder}
      onSelect={requestProject}
      onOpenPanel={toggle}
      commandDraft={commandDraft}
      onCommandDraftChange={setCommandDraft}
      onCommandContinue={continueCommand}
      onOpenConversation={() => openPanel("sessions")}
      mode={mode}
      ideSidecar={mode === "ide" && panel !== null && panel !== "files"}
      conversationActive={mode === "command" && shownProject !== null}
      contextPanelOpen={mode === "command" && panel !== null && panel !== "sessions"}
      zenContextOpen={mode === "zen" && panel !== "sessions"}
      timeline={timelineBuilt ? (
        <TimelineWorkspace
          client={timeline ?? client}
          projectId={scopedProject?.id ?? null}
          projectName={scopedProject?.name}
          projects={visibleProjects}
          onOpenProject={requestProject}
          onOpenTasks={openTimelineTasks}
        />
      ) : undefined}
      analytics={analyticsBuilt ? <AnalyticsWorkspace reader={analytics ?? (getConfiguredDataMode() === "tauri" ? tauriAnalyticsReader : null)} projectId={scopedProject?.id ?? null} projectName={scopedProject?.name} projects={visibleProjects} onSelectProject={requestProject} /> : undefined}
      board={boardBuilt ? <BoardWorkspace projectId={scopedProject?.id ?? null} projectName={scopedProject?.name} projects={visibleProjects} onSelectProject={requestProject} client={tasks} folder={root} sessionsClient={sessions} agentsClient={agents} onOpenChat={() => openPanel("sessions")} focusWork={workFocus} /> : undefined}
      topBar={<TopBar panel={panel} onToggle={toggle} theme={theme} onThemeChange={() => setTheme((current) => current === "dark" ? "light" : "dark")} mode={mode} defaultMode={defaultMode} onModeChange={changeMode} onSetDefaultMode={setDefaultWorkspace} defaultSaveError={defaultSaveError} openTabs={openTabs} onCloseTab={closeTab} projects={visibleProjects} selectedProjectId={scopedProject?.id} onSelectProject={requestProject} onAddProject={getConfiguredDataMode() === "tauri" ? addProject : undefined} onRemoveProject={removeProject} hiddenProjects={hiddenProjects} onRestoreProject={restoreProject} folder={root} projectId={scopedProject?.id ?? null} onOpenSearch={root ? openSearchHit : undefined} liveSessionCount={liveSessionCount} />}
      panel={
        workspaceBuilt || sessionsBuilt || agentsBuilt || templatesBuilt || connectionsBuilt || panel === "workflows" || panel === "studio-runs" || panel === "tasks" || panel === "audit" ? (
          <>
            <div className="workspace-slot" hidden={panel !== "files" && mode !== "ide"}>
              {workspaceBuilt ? <WorkspacePanel {...workspace} initialRoot={initialRoot} shown={panel === "files" || mode === "ide"} onRootChange={changeRoot} onDirtyChange={setWorkspaceDirty} requestedRoot={projectRequest} onRootRequestResult={finishProjectRequest} requestedFile={fileFocus} /> : null}
            </div>
            <div className="sessions-slot" hidden={mode !== "command" && mode !== "zen" && mode !== "ide" && panel !== "sessions"}>
              {sessionsBuilt ? <SessionsPanel client={sessions} agentsClient={agents} folder={root} show={showSession} prefill={sessionPrefill} projects={visibleProjects} selectedProjectId={scopedProject?.id} onSelectProject={requestProject} layout={mode === "zen" ? "zen" : mode === "command" ? "command" : "workspace"} prompt={mode === "command" ? "Message Command Center..." : "Message Dream Command..."} onOverview={mode === "command" ? () => setModePanels((current) => ({ ...current, command: "overview" })) : undefined} onBringIn={() => openPanel("templates")} requestedThread={threadFocus} agentsVersion={agentsVersion} /> : null}
            </div>
            {mode === "command" && panel === "overview" ? <div className="overview-slot">{scopedProject ? <CommandSurface data={viewData} selectedProject={scopedProject} onSelectProject={requestProject} onOpenPanel={openPanel} embedded /> : <p className="tp-quiet">Select a registered project to see its overview.</p>}</div> : null}
            <div className="agents-slot" hidden={panel !== "agents"}>
              {agentsBuilt ? <AgentsPanel client={agents} folder={root} onOpenChat={openChat} onOpenTools={openTools} shown={panel === "agents"} onAgentsChange={() => setAgentsVersion((v) => v + 1)} /> : null}
            </div>
            <div className="templates-slot" hidden={panel !== "templates"}>
              {templatesBuilt ? <TemplatesPanel folder={root} shown={panel === "templates"} /> : null}
            </div>
            <div className="connections-slot" hidden={panel !== "connections"}>
              {connectionsBuilt ? <ConnectionsPanel client={connections} agents={agents} folder={root} requestedAgent={toolTarget} onOpenAgents={() => openPanel("agents")} agentsVersion={agentsVersion} /> : null}
            </div>
            {panel === "workflows" ? <WorkflowsPanel folder={root} sessionsClient={sessions} agentsClient={agents} onOpenSession={openChat} /> : null}
            {panel === "studio-runs" ? <StudioRunPanel folder={root} /> : null}
            {panel === "tasks" ? <TasksPanel projectId={scopedProject?.id ?? null} projectName={scopedProject?.name} client={tasks} /> : null}
            {panel === "audit" ? <AuditLogPanel client={audit} /> : null}
          </>
        ) : undefined
      }
      panelOpen={panel !== null || (mode === "command" && shownProject !== null)}
    />
    {projectSwitchError ? <div className="project-switch-error" role="alert">{projectSwitchError}<button type="button" onClick={() => setProjectSwitchError(null)} aria-label="Dismiss project folder error">×</button></div> : null}
    {onboardingOpen ? <OnboardingDialog onOpenAgents={() => openPanel("agents")} onDismiss={() => setOnboardingOpen(false)} /> : null}
    </>
  );
}

export function AppView({
  data,
  selectedId,
  customFolder = null,
  onSelect,
  onOpenPanel,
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
      {mode === "timeline" || mode === "analytics" || mode === "board" || conversationActive ? null : mode === "ide" ? customFolder ? null : <IdeInspector data={data} selectedProject={selectedProject} /> : mode === "zen" ? <ZenSurface project={selectedProject} customFolder={customFolder} projects={data.projects.projects} onSelectProject={onSelect} errors={data.errors} /> : <CommandSurface data={data} selectedProject={selectedProject} onSelectProject={onSelect} onOpenPanel={onOpenPanel} />}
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
