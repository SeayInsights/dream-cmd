import { useEffect, useRef, useState } from "react";
import { Radar } from "lucide-react";
import { createDreamCommandClient, getConfiguredDataMode } from "./api/client";
import { tauriAnalyticsReader, type AnalyticsReader } from "./api/analytics";
import type { DreamCommandDashboardData } from "./api/types";
import { bootstrap } from "./api/bootstrap";
import { projectAdd } from "./api/projectWrite";
import { readHiddenProjects, writeHiddenProjects, type HiddenProject } from "./components/TopBar/hiddenProjects";
import { projectForFolder } from "./api/defaultProject";
import { AuditLogPanel } from "./components/AuditLogPanel";
import { GatePanel } from "./components/GatePanel";
import type { GateClient } from "./components/GatePanel/gate";
import type { AuditLogClient } from "./components/AuditLogPanel/auditLog";
import { AgentsPanel } from "./components/AgentsPanel";
import { TemplatesPanel } from "./components/TemplatesPanel/TemplatesPanel";
import type { AgentsClient } from "./components/AgentsPanel/agents";
import { ConnectionsPanel, type AgentToolTarget } from "./components/ConnectionsPanel";
import { AnalyticsWorkspace } from "./components/Analytics";
import { BoardWorkspace } from "./components/Board";
import type { ConnectionsClient } from "./components/ConnectionsPanel/connections";
import { SessionsPanel } from "./components/SessionsPanel";
import type { SessionsClient } from "./components/SessionsPanel/sessions";
import { TasksPanel } from "./components/TasksPanel";
import type { WorkOrderGraphClient } from "./components/TasksPanel/workOrderGraph";
import { OnboardingDialog, ONBOARDED_KEY } from "./components/OnboardingDialog";
import { StudioRunPanel } from "./components/StudioRunPanel";
import { WorkflowsPanel } from "./components/WorkflowsPanel";
import { TopBar, type PanelId, type Place } from "./components/TopBar";
import type { SearchHit } from "./components/TopBar/FolderSearch";
import { WorkspacePanel, type WorkspacePanelProps, type WorkspaceTabId } from "./components/WorkspacePanel";
import { modeLabel, modeOrder, type AvailableWorkspaceMode } from "./shell/modes";
import type { TimelineReader } from "./components/Timeline";
import { PlanWorkspace } from "./shell/PlanWorkspace";
import { InsightsPage, type InsightsView } from "./shell/InsightsPage";
import { RightTabs } from "./shell/RightTabs";

import { AppView } from "./shell/AppView";
import { ConnectStudio } from "./shell/ConnectStudio";
import { FirstRunNotice } from "./shell/FirstRunNotice";
import { StatusBar } from "./shell/StatusBar";
import { tauriGitClient } from "./components/GitPanel/tauriGit";
import type { WorktreeReader } from "./components/SessionsPanel/CommandSidebar";
import { ProjectSelector } from "./shell/ProjectSelector";
import { isWorkspaceTab } from "./shell/panelGroups";
import { DataSources } from "./shell/DataSources";
import { readDefaultMode, readPlace, readRoot, readTheme, writeRoot } from "./shell/storage";
import { CommandPalette, type PaletteAction } from "./components/CommandPalette/CommandPalette";
import { useSessionAttention, usePersistedPlace, useTextSize, useTheme, useUnsavedWorkGuard } from "./shell/effects";
import { Button } from "./ui";

const client = createDreamCommandClient();

/** The left panel lists the worktrees of the open repository. Folders git has lost track of are left out. */
const readWorktrees: WorktreeReader | undefined = getConfiguredDataMode() === "tauri" ? (repo) => (tauriGitClient.worktrees?.(repo) ?? Promise.resolve([])).then((rows) => rows.filter((row) => !row.prunable)) : undefined;


export { AppView, ProjectSelector };

export interface AppProps {
  /** Where the workspace's files, git and shell come from. Each defaults to the Rust commands; tests pass stand-ins. */
  workspace?: Pick<WorkspacePanelProps, "fs" | "git" | "review" | "pty">;
  /** Where the task list's work orders come from. Defaults to the Rust command; tests pass a stand-in. */
  tasks?: WorkOrderGraphClient;
  /** Where the audit page's records come from. Defaults to the Rust command; tests pass a stand-in. */
  audit?: AuditLogClient;
  /** Where the gate page reads its rules. Defaults to the Rust commands; tests pass a stand-in. */
  gate?: GateClient;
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

export function App({ workspace, tasks, audit, gate, sessions, agents, connections, timeline, analytics }: AppProps = {}) {
  const [restored] = useState(readPlace);
  // The window opens on Overview, unless the owner chose another starting page.
  const startingMode = readDefaultMode();
  const [mode, setMode] = useState(startingMode);
  const changeModeRef = useRef<(next: AvailableWorkspaceMode) => void>(() => {});
  const [theme, setTheme] = useState(readTheme);
  const [data, setData] = useState<DreamCommandDashboardData | null>(null);
  const [selectedId, setSelectedId] = useState("");
  const [projectRequest, setProjectRequest] = useState<{ projectId: string; path: string; sequence: number; mode: AvailableWorkspaceMode; returnPanel: PanelId | null; afterPanel?: PanelId } | null>(null);
  const [projectSwitchError, setProjectSwitchError] = useState<string | null>(null);
  const [error, setError] = useState<string | null>(null);
  const [attempt, setAttempt] = useState(0);
  const [modePanels, setModePanels] = useState<Record<AvailableWorkspaceMode, PanelId | null>>(() => {
    const panels: Record<AvailableWorkspaceMode, PanelId | null> = { overview: null, command: "sessions", analytics: null, board: null };
    if (restored) panels[restored.mode] = restored.panel;
    return panels;
  });
  const panel = modePanels[mode];
  // The workspace shows one of its four tabs; when another tab of the side panel is open it keeps the last one.
  const workspaceTab = useRef<WorkspaceTabId>("files");
  if (isWorkspaceTab(panel)) workspaceTab.current = panel;
  // The workspace is built the first time it is opened and kept after, shown or not: closing the panel must not end
  // the shell session or drop a file's unsaved text. Until then it costs nothing: no folder is read, nothing runs.
  const [workspaceBuilt, setWorkspaceBuilt] = useState(isWorkspaceTab(restored?.panel ?? null));
  const [analyticsBuilt, setAnalyticsBuilt] = useState(startingMode === "analytics");
  const [boardBuilt, setBoardBuilt] = useState(startingMode === "board");
  const [initialRoot, setInitialRoot] = useState(readRoot);
  // The folder the workspace has open, for the sessions panel to start a session in. It is what the workspace last reported,
  // else the one remembered from the last launch.
  const [root, setRoot] = useState(initialRoot);
  const [hiddenProjects, setHiddenProjects] = useState<HiddenProject[]>(readHiddenProjects);
  // Built the first time it is opened and kept after, shown or not: the chat, its unsent text and the live feed stay.
  const [sessionsBuilt, setSessionsBuilt] = useState(startingMode === "command");
  // Built the first time it is opened and kept after: a form half filled in is not lost by closing the panel.
  const [agentsBuilt, setAgentsBuilt] = useState(restored?.panel === "agents");
  const [templatesBuilt, setTemplatesBuilt] = useState(restored?.panel === "templates");
  const [connectionsBuilt, setConnectionsBuilt] = useState(restored?.panel === "connections");
  const [agentsVersion, setAgentsVersion] = useState(0);
  const [workspaceDirty, setWorkspaceDirty] = useState(false);
  const [toolTarget, setToolTarget] = useState<AgentToolTarget | null>(null);
  // The session an agent's chat button started, for the sessions panel to select. `ask` counts, so asking for the same one again still selects it.
  const [showSession, setShowSession] = useState<{ sessionId: string; ask: number } | null>(null);
  const [insightsView, setInsightsView] = useState<InsightsView>("analytics");
  const [individualAsk, setIndividualAsk] = useState(0);
  // The one right-hand container: Work, Overview, Files, Gate and the other pages are its tabs. The conversation's own work panes are drawn into `workHost`.
  const [containerOpen, setContainerOpen] = useState(true);
  const [workHost, setWorkHost] = useState<HTMLDivElement | null>(null);
  const [commandDraft, setCommandDraft] = useState("");
  const [sessionPrefill, setSessionPrefill] = useState<{ text: string; ask: number } | null>(null);
  const [fileFocus, setFileFocus] = useState<{ path: string; nonce: number } | null>(null);
  const [threadFocus, setThreadFocus] = useState<{ id: string; nonce: number } | null>(null);
  const [workFocus, setWorkFocus] = useState<{ id: string; nonce: number } | null>(null);
  const [onboardingOpen, setOnboardingOpen] = useState(() => {
    if (getConfiguredDataMode() !== "tauri" || typeof window === "undefined" || !("__TAURI_INTERNALS__" in window)) return false;
    try {
      return window.localStorage?.getItem(ONBOARDED_KEY) !== "1";
    } catch {
      return false;
    }
  });
  const focusNonce = useRef(0);

  useUnsavedWorkGuard(workspaceDirty);
  usePersistedPlace(mode, modePanels);
  useTheme(theme);
  useTextSize();
  const [paletteOpen, setPaletteOpen] = useState(false);
  useEffect(() => {
    const onPalette = (event: KeyboardEvent) => {
      if (event.ctrlKey && !event.altKey && !event.shiftKey && !event.metaKey && event.key.toLowerCase() === "k" && !event.defaultPrevented) {
        event.preventDefault();
        setPaletteOpen((open) => !open);
      }
    };
    window.addEventListener("keydown", onPalette);
    return () => window.removeEventListener("keydown", onPalette);
  }, []);

  useEffect(() => {
    const onShortcut = (event: KeyboardEvent) => {
      if (!event.ctrlKey || !event.altKey || event.shiftKey || event.repeat || event.defaultPrevented) return;
      const target = event.target;
      if (target instanceof HTMLElement && (target.isContentEditable || target.closest("input, textarea, select, [role='textbox']"))) return;
      const next = event.key === "1" ? "overview" : event.key === "2" ? "command" : event.key === "3" ? "board" : event.key === "4" ? "analytics" : null;
      if (!next) return;
      event.preventDefault();
      if (next === "command") setSessionsBuilt(true);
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
  }, [attempt]);

  const attention = useSessionAttention(sessions);

  if (error) {
    return (
      <div className="boot-screen">
        <strong>Dream Command could not load.</strong>
        <span>Something went wrong while reading its data. Try again; if it keeps failing, the details below say why.</span>
        <Button onClick={() => { setError(null); setAttempt((count) => count + 1); }}>Try again</Button>
        <details className="boot-details"><summary>Details</summary><code>{error}</code></details>
      </div>
    );
  }

  if (!data) {
    return (
      <div className="boot-screen" role="status" aria-label="Loading Dream Command">
        <Radar size={28} aria-hidden="true" />
        <strong>Dream Command</strong>
        <span className="boot-skeleton" aria-hidden="true" />
      </div>
    );
  }

  const preparePanel = (next: PanelId) => {
    if (isWorkspaceTab(next)) setWorkspaceBuilt(true);
    if (next === "sessions" || next === "handoffs") setSessionsBuilt(true);
    if (next === "agents") setAgentsBuilt(true);
    if (next === "templates") setTemplatesBuilt(true);
    if (next === "connections") setConnectionsBuilt(true);
  };
  // The audit log and the verified runs are pages of Insights, not tabs of the side panel.
  const openInsights = (view: InsightsView) => {
    setInsightsView(view);
    changeMode("analytics");
  };
  const toggle = (next: PanelId) => {
    if (next === "audit" || next === "studio-runs") { openInsights(next); return; }
    preparePanel(next);
    setContainerOpen(true);
    setModePanels((current) => ({
      ...current,
      [mode]: current[mode] === next ? null : next
    }));
  };
  const openPanel = (next: PanelId) => {
    if (next === "audit" || next === "studio-runs") { openInsights(next); return; }
    preparePanel(next);
    setContainerOpen(true);
    setModePanels((current) => ({ ...current, [mode]: next }));
  };
  const WORKSPACE_NAMES: Array<[AvailableWorkspaceMode, string]> = modeOrder.map((id) => [id, modeLabel[id]]);
  const PANEL_NAMES: Array<[PanelId, string]> = [["files", "Files"], ["changes", "Changes"], ["review", "Review"], ["map", "Map"], ["terminal", "Terminal"], ["sessions", "Work orders"], ["handoffs", "Hand-offs"], ["agents", "Agents"], ["templates", "Skills"], ["connections", "Connections"], ["workflows", "Workflows"], ["studio-runs", "Verified runs"], ["tasks", "Tasks"], ["audit", "Audit log"], ["gate", "Approval gate"]];
  const paletteActions: PaletteAction[] = [
    ...WORKSPACE_NAMES.map(([id, label], index): PaletteAction => ({ id: `mode-${id}`, group: "Workspace", label, keys: `Ctrl+Alt+${index + 1}`, run: () => changeMode(id) })),
    { id: "chat", group: "Go to", label: "Chat with an agent", run: () => { changeMode("command"); openPanel("sessions"); } },
    { id: "individual", group: "Go to", label: "Individual sessions", run: () => { changeMode("command"); setSessionsBuilt(true); setModePanels((current) => ({ ...current, command: "sessions" })); setIndividualAsk((count) => count + 1); } },
    ...PANEL_NAMES.map(([id, label]): PaletteAction => ({ id: `panel-${id}`, group: "Open", label, run: () => { if (id === "audit" || id === "studio-runs") { openInsights(id); return; } preparePanel(id); setContainerOpen(true); changeMode("command"); setModePanels((current) => ({ ...current, command: id })); } })),
    { id: "theme", group: "Window", label: "Change theme (dark, light, system)", run: () => setTheme((current) => current === "dark" ? "light" : current === "light" ? "system" : "dark") },
    { id: "setup", group: "Window", label: "Show the setup guide", run: () => setOnboardingOpen(true) }
  ];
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
  const requestProject = (projectId: string, afterPanel?: PanelId, inMode: AvailableWorkspaceMode = mode) => {
    const project = data.projects.projects.find((candidate) => candidate.id === projectId);
    if (!project) return;
    // Browser fixtures and API projections have no local file-system bridge.
    if (getConfiguredDataMode() !== "tauri") {
      setSelectedId(projectId);
      if (afterPanel) setModePanels((current) => ({ ...current, [inMode]: afterPanel }));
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
    setModePanels((current) => ({ ...current, [inMode]: "files" }));
    setProjectRequest((current) => ({ projectId, path, sequence: (current?.sequence ?? 0) + 1, mode: inMode, returnPanel: modePanels[inMode], afterPanel }));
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
    if (next === "command") setSessionsBuilt(true);
    if (next === "analytics") setAnalyticsBuilt(true);
    if (next === "board") setBoardBuilt(true);
    setMode(next);
    if (next === "command") setModePanels((current) => ({ ...current, command: "sessions" }));
  };
  changeModeRef.current = changeMode;
  // The three pages of the top bar. Overview, Gate, Agents and the rest are tabs of the side panel on Messages; Plan and Insights choose their own views inside the page.
  const go = (next: Place) => changeMode(next === "overview" ? "overview" : next === "messages" ? "command" : next === "plan" ? "board" : "analytics");
  const place: Place = mode === "overview" ? "overview" : mode === "board" ? "plan" : mode === "analytics" ? "insights" : "messages";
  // The cards of the Overview open the page, or the side panel tab, they come from.
  const openFromOverview = (next: PanelId) => {
    if (next === "audit" || next === "studio-runs") { openInsights(next); return; }
    preparePanel(next);
    setContainerOpen(true);
    changeMode("command");
    setModePanels((current) => ({ ...current, command: next }));
  };
  const selectFromOverview = (projectId: string) => {
    changeMode("command");
    requestProject(projectId, "sessions", "command");
  };
  const openTimelineTasks = (projectId: string) => {
    requestProject(projectId, "tasks");
  };
  const openSearchHit = (hit: SearchHit) => {
    const nonce = ++focusNonce.current;
    if (hit.kind === "file") {
      // Files open beside the conversation, as a panel of the one screen.
      setWorkspaceBuilt(true);
      setContainerOpen(true);
      changeMode("command");
      setModePanels((current) => ({ ...current, command: "files" }));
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
      onRetry={() => setAttempt((count) => count + 1)}
      onSelect={mode === "overview" ? selectFromOverview : requestProject}
      onOpenPanel={mode === "overview" ? openFromOverview : toggle}
      onGo={go}
      liveSessions={attention?.running}
      commandDraft={commandDraft}
      onCommandDraftChange={setCommandDraft}
      onCommandContinue={continueCommand}
      onOpenConversation={() => openPanel("sessions")}
      mode={mode}
      conversationActive={mode === "command" && shownProject !== null}
      contextPanelOpen={mode === "command" && shownProject !== null && containerOpen}
      analytics={analyticsBuilt ? data.dreamStudio ? <ConnectStudio screen="Analytics" gives="charts the events, usage and cost Dream Studio records." detail={data.dreamStudio.detail} onCheck={() => setAttempt((count) => count + 1)} /> : <InsightsPage view={insightsView} shown={mode === "analytics"} onViewChange={setInsightsView} analytics={<AnalyticsWorkspace reader={analytics ?? (getConfiguredDataMode() === "tauri" ? tauriAnalyticsReader : null)} projectId={scopedProject?.id ?? null} projectName={scopedProject?.name} projects={visibleProjects} onSelectProject={requestProject} />} runs={<StudioRunPanel folder={root} />} audit={<AuditLogPanel client={audit} />} dataSources={<DataSources data={viewData} selectedProject={scopedProject} />} /> : undefined}
      board={boardBuilt ? data.dreamStudio ? <ConnectStudio screen="Plan" gives="shows the milestones, work orders and tasks Dream Studio records." detail={data.dreamStudio.detail} onCheck={() => setAttempt((count) => count + 1)} /> : <PlanWorkspace timeline={timeline ?? client} onOpenProject={requestProject} onOpenTasks={openTimelineTasks} projectId={scopedProject?.id ?? null} projectName={scopedProject?.name} projects={visibleProjects} onSelectProject={requestProject} client={tasks} folder={root} sessionsClient={sessions} agentsClient={agents} focusWork={workFocus} /> : undefined}
      topBar={<TopBar place={place} onGo={go} theme={theme} onThemeChange={() => setTheme((current) => current === "dark" ? "light" : current === "light" ? "system" : "dark")} projects={visibleProjects} selectedProjectId={scopedProject?.id} onSelectProject={requestProject} onAddProject={getConfiguredDataMode() === "tauri" ? addProject : undefined} onRemoveProject={removeProject} hiddenProjects={hiddenProjects} onRestoreProject={restoreProject} folder={root} projectId={scopedProject?.id ?? null} onOpenSearch={root ? openSearchHit : undefined} liveSessionCount={attention?.running} needsYou={attention?.needsYou} onOpenSession={openChat} onOpenSetup={() => setOnboardingOpen(true)} sideOpen={containerOpen} onToggleSide={mode === "command" ? () => setContainerOpen((open) => !open) : undefined} />}
      panel={
        workspaceBuilt || sessionsBuilt || agentsBuilt || templatesBuilt || connectionsBuilt || panel === "workflows" || panel === "tasks" || panel === "gate" ? (
          <>
            <div className="sessions-slot" hidden={mode !== "command" && panel !== "sessions"}>
              {sessionsBuilt ? <SessionsPanel client={sessions} agentsClient={agents} onOpenFile={(path) => openSearchHit({ kind: "file", path })} folder={root} show={showSession} prefill={sessionPrefill} projects={visibleProjects} selectedProjectId={scopedProject?.id} onSelectProject={requestProject} layout={mode === "command" ? "command" : "workspace"} workHost={mode === "command" ? workHost : undefined} workView={panel === "handoffs" ? "handoffs" : "orders"} prompt={mode === "command" ? "Message Command Center..." : "Message Dream Command..."} onBringIn={() => openPanel("templates")} individualAsk={individualAsk} requestedThread={threadFocus} agentsVersion={agentsVersion} worktrees={readWorktrees} /> : null}
            </div>
            <div className="right-container" role="complementary" aria-label="Side panel" hidden={!containerOpen}>
              <RightTabs panel={panel} onSelect={(next) => { preparePanel(next); setModePanels((current) => ({ ...current, command: next })); }} onHide={() => setContainerOpen(false)} />
              <div className="rc-body">
                <div className="rc-work wc-panel wc-layout-command" ref={setWorkHost} hidden={panel !== null && panel !== "sessions" && panel !== "handoffs"} />
            <div className="workspace-slot" hidden={!isWorkspaceTab(panel)}>
              {workspaceBuilt ? <WorkspacePanel {...workspace} initialRoot={initialRoot} shown={isWorkspaceTab(panel)} tab={workspaceTab.current} onTabChange={openPanel} onRootChange={changeRoot} onDirtyChange={setWorkspaceDirty} requestedRoot={projectRequest} onRootRequestResult={finishProjectRequest} requestedFile={fileFocus} /> : null}
            </div>
            <div className="agents-slot" hidden={panel !== "agents"}>
              {agentsBuilt ? <AgentsPanel client={agents} folder={root} onOpenChat={openChat} onOpenTools={openTools} reviewWaiting={data.dreamStudio ? null : data.workOrders.workOrders.filter((item) => item.projectId === scopedProject?.id && item.status === "in_review").length} shown={panel === "agents"} onAgentsChange={() => setAgentsVersion((v) => v + 1)} /> : null}
            </div>
            <div className="templates-slot" hidden={panel !== "templates"}>
              {templatesBuilt ? <TemplatesPanel folder={root} shown={panel === "templates"} /> : null}
            </div>
            <div className="connections-slot" hidden={panel !== "connections"}>
              {connectionsBuilt ? <ConnectionsPanel client={connections} agents={agents} folder={root} requestedAgent={toolTarget} onOpenAgents={() => openPanel("agents")} agentsVersion={agentsVersion} /> : null}
            </div>
            {panel === "workflows" ? <WorkflowsPanel folder={root} sessionsClient={sessions} agentsClient={agents} onOpenSession={openChat} /> : null}
            {panel === "tasks" ? data.dreamStudio ? <ConnectStudio screen="Tasks" gives="lists the work orders Dream Studio records." detail={data.dreamStudio.detail} onCheck={() => setAttempt((count) => count + 1)} /> : <TasksPanel projectId={scopedProject?.id ?? null} projectName={scopedProject?.name} client={tasks} /> : null}
            {panel === "gate" ? <GatePanel client={gate} onOpenAudit={() => openInsights("audit")} /> : null}
              </div>
            </div>
          </>
        ) : undefined
      }
      panelOpen={panel !== null || (mode === "command" && shownProject !== null)}
    />
    <StatusBar folder={root} />
    {data.dreamStudio ? <FirstRunNotice detail={data.dreamStudio.detail} /> : null}
    {projectSwitchError ? <div className="project-switch-error" role="alert">{projectSwitchError}<Button onClick={() => setProjectSwitchError(null)} aria-label="Dismiss project folder error">×</Button></div> : null}
    {paletteOpen ? <CommandPalette actions={paletteActions} onClose={() => setPaletteOpen(false)} /> : null}
    {onboardingOpen ? <OnboardingDialog folder={root} onOpenAgents={() => openPanel("agents")} onOpenFiles={() => openPanel("files")} onOpenChat={() => openPanel("sessions")} onDismiss={() => setOnboardingOpen(false)} /> : null}
    </>
  );
}
