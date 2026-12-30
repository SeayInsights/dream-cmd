import { useEffect, useRef, useState } from "react";
import { CircleUser, Compass, Lock, MessageSquare, Monitor, Moon, PanelRight, Sun } from "lucide-react";
import { AccountDialog } from "../AccountDialog/AccountDialog";
import { OPEN_ACCOUNT_EVENT } from "../AccountDialog/openAccount";
import type { ProfilesClient } from "../AgentsPanel/tauriProfiles";
import type { ThemeSetting } from "../../shell/storage";
import { Button, IconButton, Menu, useDismiss } from "../../ui";
import { FolderSearch, type SearchHit } from "./FolderSearch";
import type { HiddenProject } from "./hiddenProjects";
import { ProjectMenu } from "./ProjectMenu";
import { PLACE_GROUPS, type Place } from "./places";
import "./TopBar.css";

export type PanelId = "overview" | "files" | "sessions" | "agents" | "templates" | "connections" | "workflows" | "studio-runs" | "tasks" | "audit" | "gate";

export interface TopBarProps {
  theme?: ThemeSetting;
  onThemeChange?: () => void;
  /** The page that is open. Its button, or its group's, is marked. */
  place?: Place;
  /** The owner chose a page from the bar. */
  onGo?: (place: Place) => void;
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
  /** Whether the right-hand container is showing, and the button that shows or hides it. Absent leaves the button out. */
  sideOpen?: boolean;
  onToggleSide?: () => void;
  /** Show the welcome checklist again. Absent leaves the button out. */
  onOpenSetup?: () => void;
}

/** Where the owner is: the project, then the pages. The window opens on Messages; the other pages open from here, one at a time. */
export function TopBar({ place, onGo, theme, onThemeChange, projects, selectedProjectId, onSelectProject, onAddProject, onRemoveProject, hiddenProjects, onRestoreProject, profiles, folder, projectId, onOpenSearch, liveSessionCount, needsYou, onOpenSession, onOpenSetup, sideOpen, onToggleSide }: TopBarProps) {
  const [accountOpen, setAccountOpen] = useState(false);
  const [accountPage, setAccountPage] = useState<"profile" | "signin">("profile");
  useEffect(() => {
    const open = (event: Event) => { setAccountPage((event as CustomEvent<"signin" | undefined>).detail ?? "profile"); setAccountOpen(true); };
    window.addEventListener(OPEN_ACCOUNT_EVENT, open);
    return () => window.removeEventListener(OPEN_ACCOUNT_EVENT, open);
  }, []);
  const needsYouList = useRef<HTMLDetailsElement>(null);
  useDismiss(needsYouList, true, () => needsYouList.current?.removeAttribute("open"));
  const go = (next: Place) => onGo?.(next);
  return (
    <header className="top-bar">
      {projects && projects.length > 0 && onSelectProject ? (
        <ProjectMenu projects={projects} selectedProjectId={selectedProjectId} onSelectProject={onSelectProject} folder={folder} onAddProject={onAddProject} onRemoveProject={onRemoveProject} hiddenProjects={hiddenProjects} onRestoreProject={onRestoreProject} />
      ) : null}
      <nav className="tb-pages" aria-label="Pages">
        <Button variant="quiet" className="tb-named" aria-pressed={place === "messages"} title="Messages: talk with your agents" onClick={() => go("messages")}>
          <MessageSquare size={16} aria-hidden="true" />
          <span>Messages</span>
        </Button>
        <Button variant="quiet" className="tb-named" aria-pressed={place === "overview"} title="Overview of the open project" onClick={() => go("overview")}>Overview</Button>
        {PLACE_GROUPS.map((group) => (
          <Menu
            key={group.id}
            label={group.label}
            text={group.label}
            current={group.items.some((item) => item.place === place)}
            items={group.items.map((item) => ({ id: item.place, label: item.label, current: item.place === place, onSelect: () => go(item.place) }))}
          />
        ))}
        <Button variant="quiet" className="tb-named" aria-pressed={place === "gate"} title="Approval gate: the rules that decide what agents may do" onClick={() => go("gate")}>
          <Lock size={15} aria-hidden="true" />
          <span>Gate</span>
        </Button>
      </nav>
      <div className="tb-end">
        {folder && onOpenSearch ? <FolderSearch folder={folder} projectId={projectId} onOpen={onOpenSearch} /> : null}
        {typeof liveSessionCount === "number" ? (
          <span className="tb-live-sessions" aria-label={`${liveSessionCount} live local sessions`} title="Live local sessions">
            {liveSessionCount} live
          </span>
        ) : null}
        {needsYou && needsYou.length > 0 ? (
          <details className="tb-needs-you" ref={needsYouList}>
            <summary aria-label={`${needsYou.length} waiting for you`} title="Sessions waiting for your answer">{needsYou.length} need{needsYou.length === 1 ? "s" : ""} you</summary>
            <ul aria-label="Sessions waiting for you">
              {needsYou.map((item) => (
                <li key={item.id}><button type="button" onClick={(event) => { event.currentTarget.closest("details")?.removeAttribute("open"); onOpenSession?.(item.id); }}>{item.label}</button></li>
              ))}
            </ul>
          </details>
        ) : null}
        {onToggleSide ? <IconButton label="Side panel" hint="Show or hide the side panel: work, overview, files and gate" aria-pressed={sideOpen} onClick={onToggleSide}><PanelRight size={17} aria-hidden="true" /></IconButton> : null}
        {onOpenSetup ? <IconButton label="Setup guide" hint="Setup guide: sign in, choose a folder, start" onClick={onOpenSetup}><Compass size={17} aria-hidden="true" /></IconButton> : null}
        <IconButton label="Account" hint="Account profile, sign-in, and vaults" aria-pressed={accountOpen} onClick={() => { setAccountPage("profile"); setAccountOpen((open) => !open); }}><CircleUser size={17} aria-hidden="true" /></IconButton>
        {onThemeChange ? (
          <IconButton className="tb-theme" onClick={onThemeChange} label={`Use ${theme === "light" ? "system" : theme === "system" ? "dark" : "light"} theme`} hint={`Theme: ${theme ?? "dark"}. Press for ${theme === "light" ? "system" : theme === "system" ? "dark" : "light"}. Ctrl+= and Ctrl+- change the text size, Ctrl+0 resets it.`}>
            {theme === "system" ? <Monitor size={17} aria-hidden="true" /> : (
              <span className={theme === "light" ? "tb-icon-swap is-moon" : "tb-icon-swap is-sun"}>
                <Sun size={17} aria-hidden="true" />
                <Moon size={17} aria-hidden="true" />
              </span>
            )}
          </IconButton>
        ) : null}
      </div>
      {accountOpen ? <AccountDialog profiles={profiles} initialPage={accountPage} onClose={() => setAccountOpen(false)} /> : null}
    </header>
  );
}
