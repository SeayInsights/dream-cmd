import { useEffect, useRef, useState } from "react";
import { Bot, Cable, ChartNoAxesCombined, CircleUser, Clock3, Code2, Columns3, Compass, Ellipsis, Files, Library, ListChecks, Lock, MessageSquare, Monitor, Moon, Scan, ScrollText, ShieldCheck, Sun, Workflow, type LucideIcon } from "lucide-react";
import { AccountDialog } from "../AccountDialog/AccountDialog";
import { OPEN_ACCOUNT_EVENT } from "../AccountDialog/openAccount";
import type { ProfilesClient } from "../AgentsPanel/tauriProfiles";
import type { ThemeSetting } from "../../shell/storage";
import { WorkspaceModes, modeLabel, type AvailableWorkspaceMode } from "../WorkspaceModes";
import { FolderSearch, type SearchHit } from "./FolderSearch";
import type { HiddenProject } from "./hiddenProjects";
import { ProjectMenu } from "./ProjectMenu";
import "./TopBar.css";

export type PanelId = "overview" | "files" | "sessions" | "agents" | "templates" | "connections" | "workflows" | "studio-runs" | "tasks" | "audit" | "gate";

export interface TopBarProps {
  /** The panel that is open on the right, if any. */
  panel: PanelId | null;
  /** The owner pressed the button of this panel. Whether that opens or closes it is the caller's to say. */
  onToggle: (panel: PanelId) => void;
  theme?: ThemeSetting;
  onThemeChange?: () => void;
  mode?: AvailableWorkspaceMode;
  onModeChange?: (mode: AvailableWorkspaceMode) => void;
  /** Workspaces the owner has opened. Absent keeps the single title, for callers that do not host tabs. */
  openTabs?: AvailableWorkspaceMode[];
  onCloseTab?: (mode: AvailableWorkspaceMode) => void;
  /** Registered projects. Absent leaves the header without a project menu. */
  projects?: { id: string; name: string }[];
  selectedProjectId?: string;
  onSelectProject?: (id: string) => void;
  /** Create a project folder and register it. Absent disables Add. */
  onAddProject?: (name: string, parent: string) => Promise<void>;
  /** Take a project off this menu. The folder stays. Absent disables Remove. */
  onRemoveProject?: (id: string) => void;
  hiddenProjects?: HiddenProject[];
  onRestoreProject?: (id: string) => void;
  /** Account profiles. Tests pass a stand-in. The desktop app is used when this is omitted. */
  profiles?: ProfilesClient;
  /** The open folder. With onOpenSearch, the bar can find files, work orders, and threads in it. */
  folder?: string;
  projectId?: string | null;
  onOpenSearch?: (hit: SearchHit) => void;
  /** Number of live local agent sessions (running, idle, or waiting_approval). */
  liveSessionCount?: number;
  /** Sessions waiting for the owner's answer, which `liveSessionCount` leaves out. */
  needsYou?: Array<{ id: string; label: string }>;
  /** Show one of those sessions. */
  onOpenSession?: (sessionId: string) => void;
  /** Show the welcome checklist again. Absent leaves the button out. */
  onOpenSetup?: () => void;
}

const tabModes: AvailableWorkspaceMode[] = ["command", "ide", "zen", "timeline", "board", "analytics"];
const tabIcon: Record<AvailableWorkspaceMode, LucideIcon> = {
  command: MessageSquare,
  ide: Code2,
  zen: Scan,
  timeline: Clock3,
  board: Columns3,
  analytics: ChartNoAxesCombined
};

/** The window is narrower than `px`: below it the bar's tools no longer fit beside their names, and they go into the three-dots menu. */
/** Which panels the three-dots menu holds, so its button shows when one of them is the open panel. */
function moreHolds(panel: PanelId | null, narrow: boolean): boolean {
  return panel === "templates" || panel === "audit" || (narrow && (panel === "agents" || panel === "connections" || panel === "gate"));
}

const TOOLS_COLLAPSE_BELOW = 1000;

function useNarrow(px: number): boolean {
  const query = `(max-width: ${px - 1}px)`;
  const [narrow, setNarrow] = useState(() => (typeof window !== "undefined" && window.matchMedia ? window.matchMedia(query).matches : false));
  useEffect(() => {
    const list = typeof window !== "undefined" && window.matchMedia ? window.matchMedia(query) : null;
    if (!list) return;
    const sync = () => setNarrow(list.matches);
    sync();
    list.addEventListener("change", sync);
    return () => list.removeEventListener("change", sync);
  }, [query]);
  return narrow;
}

/** Where the owner is. Files, conversations, and work orders are the workspace modes, not a second toolbar. */
export function TopBar({ panel, onToggle, theme, onThemeChange, mode, onModeChange, openTabs, onCloseTab, projects, selectedProjectId, onSelectProject, onAddProject, onRemoveProject, hiddenProjects, onRestoreProject, profiles, folder, projectId, onOpenSearch, liveSessionCount, needsYou, onOpenSession, onOpenSetup }: TopBarProps) {
  const tabs = (openTabs && openTabs.length > 0 ? openTabs : mode ? [mode] : []).slice().sort((a, b) => tabModes.indexOf(a) - tabModes.indexOf(b));
  const [addOpen, setAddOpen] = useState(false);
  // where the Add tab menu goes: the bar clips what hangs below it, so the menu is placed from its button, as the More menu is
  const [addAt, setAddAt] = useState<{ top: number; left: number } | null>(null);
  const addButton = useRef<HTMLButtonElement>(null);
  const [accountOpen, setAccountOpen] = useState(false);
  const [accountPage, setAccountPage] = useState<"profile" | "signin">("profile");
  useEffect(() => {
    const open = (event: Event) => { setAccountPage((event as CustomEvent<"signin" | undefined>).detail ?? "profile"); setAccountOpen(true); };
    window.addEventListener(OPEN_ACCOUNT_EVENT, open);
    return () => window.removeEventListener(OPEN_ACCOUNT_EVENT, open);
  }, []);
  const [moreOpen, setMoreOpen] = useState(false);
  // below this width the three daily tools collapse into the three-dots menu rather than being squeezed until they overlap (seen at 900px)
  const narrow = useNarrow(TOOLS_COLLAPSE_BELOW);
  const moreRef = useRef<HTMLDivElement>(null);
  const moreButton = useRef<HTMLButtonElement>(null);
  const tabStrip = useRef<HTMLDivElement>(null);
  // the strip has no scrollbar of its own, so the tab for the layout that is open is always brought into view
  useEffect(() => {
    tabStrip.current?.querySelector('[aria-selected="true"]')?.scrollIntoView?.({ inline: "nearest", block: "nearest" });
  }, [mode, tabs.length]);
  // the bar clips what spills out of it, so the list is placed against the window, under the button that opened it
  const [moreAt, setMoreAt] = useState<{ top: number; right: number } | null>(null);
  // the tools that are not on the bar sit in More; it closes when the owner clicks elsewhere or presses Escape (which also gives the focus back)
  useEffect(() => {
    if (!moreOpen) return;
    const away = (event: MouseEvent) => {
      if (moreRef.current && !moreRef.current.contains(event.target as Node)) setMoreOpen(false);
    };
    document.addEventListener("mousedown", away);
    return () => document.removeEventListener("mousedown", away);
  }, [moreOpen]);
  const moreEntries: Partial<Record<PanelId, { label: string; shown: string; title: string; Icon: typeof Bot }>> = {
    agents: { label: "Agents", shown: "Agents", title: "Agents, provider setup, and sign-in", Icon: Bot },
    connections: { label: "Connections", shown: "Connections", title: "Tool connections and agent access", Icon: Cable },
    gate: { label: "Approval gate", shown: "Approval gate", title: "Approval gate: the rules that decide what agents may do", Icon: Lock },
    templates: { label: "Templates", shown: "Templates", title: "Agent templates, skill templates, and bringing files in", Icon: Library },
    audit: { label: "Audit log", shown: "Audit log", title: "Audit log", Icon: ScrollText },
  };
  const inMore = (id: PanelId) => {
    const entry = moreEntries[id]!;
    return (
      <button type="button" aria-label={entry.label} aria-pressed={panel === id} title={entry.title} onClick={() => { setMoreOpen(false); onToggle(id); }}>
        <entry.Icon size={17} aria-hidden="true" />
        <span>{entry.shown}</span>
      </button>
    );
  };
  return (
    <header className="top-bar">
      {mode && !openTabs ? <p className="tb-title"><span>{modeLabel[mode]}</span></p> : null}
      {projects && projects.length > 0 && onSelectProject ? (
        <ProjectMenu projects={projects} selectedProjectId={selectedProjectId} onSelectProject={onSelectProject} folder={folder} onAddProject={onAddProject} onRemoveProject={onRemoveProject} hiddenProjects={hiddenProjects} onRestoreProject={onRestoreProject} />
      ) : null}
      {openTabs && mode ? (
        <div className="tb-tabset">
          <div className="tb-tabs" role="tablist" aria-label="Open tabs" ref={tabStrip}>
            {tabs.map((id) => {
              const Icon = tabIcon[id];
              return (
                <div className={id === mode ? "tb-tab is-active" : "tb-tab"} key={id} role="presentation">
                  <button type="button" className="icon-button" role="tab" aria-label={modeLabel[id]} title={modeLabel[id]} aria-selected={id === mode} onClick={() => onModeChange?.(id)}><Icon size={15} aria-hidden="true" /></button>
                  <button type="button" aria-label={`Close ${modeLabel[id]} tab`} disabled={tabs.length < 2} onClick={() => onCloseTab?.(id)}>×</button>
                </div>
              );
            })}
          </div>
          <div className="tb-add">
            <button type="button" ref={addButton} aria-label="Add tab" aria-expanded={addOpen} onClick={() => {
              const box = addButton.current?.getBoundingClientRect();
              setAddAt(box ? { top: box.bottom + 4, left: box.left } : null);
              setAddOpen((open) => !open);
            }}>+</button>
            {addOpen ? (
              <div role="menu" aria-label="Tabs to open" style={addAt ? { top: addAt.top, left: addAt.left } : undefined}>
                {tabModes.map((id) => (
                  <button key={id} type="button" role="menuitem" onClick={() => { setAddOpen(false); onModeChange?.(id); }}>{modeLabel[id]}</button>
                ))}
              </div>
            ) : null}
          </div>
        </div>
      ) : null}
      {mode && onModeChange ? (
        <WorkspaceModes mode={mode} onChange={onModeChange} />
      ) : null}
      {folder && onOpenSearch ? <FolderSearch folder={folder} projectId={projectId} onOpen={onOpenSearch} /> : null}
      {typeof liveSessionCount === "number" ? (
        <span className="tb-live-sessions" aria-label={`${liveSessionCount} live local sessions`} title="Live local sessions">
          {liveSessionCount} live
        </span>
      ) : null}
      {needsYou && needsYou.length > 0 ? (
        <details className="tb-needs-you">
          <summary aria-label={`${needsYou.length} waiting for you`} title="Sessions waiting for your answer">{needsYou.length} need{needsYou.length === 1 ? "s" : ""} you</summary>
          <ul aria-label="Sessions waiting for you">
            {needsYou.map((item) => (
              <li key={item.id}><button type="button" onClick={(event) => { event.currentTarget.closest("details")?.removeAttribute("open"); onOpenSession?.(item.id); }}>{item.label}</button></li>
            ))}
          </ul>
        </details>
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
          <button type="button" aria-label="Workflows" aria-pressed={panel === "workflows"} title="Multi-step agent workflows" onClick={() => onToggle("workflows")}>
            <Workflow size={17} aria-hidden="true" />
          </button>
          <button type="button" aria-label="Verified runs" aria-pressed={panel === "studio-runs"} title="Dream Studio verified runs" onClick={() => onToggle("studio-runs")}>
            <ShieldCheck size={17} aria-hidden="true" />
          </button>
        </div>
        <div className="tb-group" role="group" aria-label="Daily tools">
          <span className="tb-group-label">Daily tools</span>
          {narrow ? null : (<>
          <button type="button" className="tb-named" aria-label="Agents" aria-pressed={panel === "agents"} title="Agents, provider setup, and sign-in" onClick={() => onToggle("agents")}>
            <Bot size={17} aria-hidden="true" />
            <span aria-hidden="true">Agents</span>
          </button>
          <button type="button" className="tb-named" aria-label="Connections" aria-pressed={panel === "connections"} title="Tool connections and agent access" onClick={() => onToggle("connections")}>
            <Cable size={17} aria-hidden="true" />
            <span aria-hidden="true">Connections</span>
          </button>
          <button type="button" className="tb-named" aria-label="Approval gate" aria-pressed={panel === "gate"} title="Approval gate: the rules that decide what agents may do" onClick={() => onToggle("gate")}>
            <Lock size={17} aria-hidden="true" />
            <span aria-hidden="true">Gate</span>
          </button>
          </>)}
          <div className="tb-more" ref={moreRef} onKeyDown={(event) => { if (event.key === "Escape" && moreOpen) { event.stopPropagation(); setMoreOpen(false); moreButton.current?.focus(); } }}>
            <button type="button" ref={moreButton} className={moreHolds(panel, narrow) ? "tb-named is-active" : "tb-named"} aria-label="More tools" aria-expanded={moreOpen} onClick={() => {
              const box = moreButton.current?.getBoundingClientRect();
              setMoreAt(box ? { top: box.bottom + 4, right: Math.max(0, window.innerWidth - box.right) } : null);
              setMoreOpen((open) => !open);
            }}>
              <Ellipsis size={17} aria-hidden="true" />
              {narrow ? null : <span aria-hidden="true">More</span>}
            </button>
            {moreOpen ? (
              <div role="group" aria-label="More tools" style={moreAt ? { top: moreAt.top, right: moreAt.right } : undefined}>
                {narrow ? (<>{inMore("agents")}{inMore("connections")}{inMore("gate")}</>) : null}
                {inMore("templates")}
                {inMore("audit")}
                {onOpenSetup ? (
                  <button type="button" aria-label="Setup guide" title="Setup guide: sign in, choose a folder, start" onClick={() => { setMoreOpen(false); onOpenSetup(); }}>
                    <Compass size={17} aria-hidden="true" />
                    <span>Setup guide</span>
                  </button>
                ) : null}
              </div>
            ) : null}
          </div>
        </div>
        <div className="tb-group" role="group" aria-label="Account">
          <span className="tb-group-label">Account</span>
          <button type="button" aria-label="Account" aria-pressed={accountOpen} title="Account profile, sign-in, and vaults" onClick={() => { setAccountPage("profile"); setAccountOpen((open) => !open); }}>
            <CircleUser size={17} aria-hidden="true" />
          </button>
        </div>
      </nav>
      {accountOpen ? <AccountDialog profiles={profiles} initialPage={accountPage} onClose={() => setAccountOpen(false)} /> : null}
      {onThemeChange ? (
        <button type="button" className="tb-theme" onClick={onThemeChange} aria-label={`Use ${theme === "light" ? "system" : theme === "system" ? "dark" : "light"} theme`} title={`Theme: ${theme ?? "dark"}. Press for ${theme === "light" ? "system" : theme === "system" ? "dark" : "light"}. Ctrl+= and Ctrl+- change the text size, Ctrl+0 resets it.`}>
          {theme === "system" ? <Monitor size={17} aria-hidden="true" /> : (
            <span className={theme === "light" ? "tb-icon-swap is-moon" : "tb-icon-swap is-sun"}>
              <Sun size={17} aria-hidden="true" />
              <Moon size={17} aria-hidden="true" />
            </span>
          )}
        </button>
      ) : null}
    </header>
  );
}
