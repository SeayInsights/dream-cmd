import { useEffect, useId, useRef, useState, type KeyboardEvent, type PointerEvent as ReactPointerEvent } from "react";
import { Files, GitCompare, Map as MapIcon, ScanSearch, Terminal as TerminalIcon, type LucideIcon } from "lucide-react";
import "./WorkspacePanel.css";
import { FilesPanel } from "../FilesPanel";
import { GitPanel } from "../GitPanel";
import { MapPanel } from "../MapPanel";
import type { MapClient } from "../MapPanel";
import { ReviewPanel } from "../ReviewPanel";
import type { ReviewClient } from "../ReviewPanel";
import { tauriReviewClient } from "../ReviewPanel";
import { TerminalTabs } from "../Terminal";
import type { FsClient } from "../../fs/fsClient";
import { tauriFsClient } from "../../fs/tauriFs";
import type { GitClient } from "../GitPanel";
import { tauriGitClient } from "../GitPanel";
import type { PtyClient } from "../Terminal";
import { tauriPtyClient } from "../Terminal/tauriPty";

export type TabId = "files" | "changes" | "review" | "map" | "terminal";

const TABS: Array<{ id: TabId; label: string; icon: LucideIcon }> = [
  { id: "files", label: "Files", icon: Files },
  { id: "changes", label: "Changes", icon: GitCompare },
  { id: "review", label: "Review", icon: ScanSearch },
  { id: "map", label: "Map", icon: MapIcon },
  { id: "terminal", label: "Terminal", icon: TerminalIcon }
];

export interface WorkspacePanelProps {
  /** Each defaults to the Rust commands. Tests pass stand-ins. */
  fs?: FsClient;
  git?: GitClient;
  review?: ReviewClient;
  /** Counts and reads for the Map tab; defaults to the Rust commands and git. */
  map?: MapClient;
  pty?: PtyClient;
  /** A folder to open at the start. */
  initialRoot?: string;
  /** Whether the panel is on screen. A panel that is not is kept, but holds nothing running that it can let go of. */
  shown?: boolean;
  /** Told the folder that is open, each time it changes, so the caller can remember it. */
  onRootChange?: (root: string) => void;
  requestedRoot?: { path: string; sequence: number } | null;
  onRootRequestResult?: (sequence: number, accepted: boolean, reason?: string) => void;
  /** Told whenever any open editor tab has unsaved changes. */
  onDirtyChange?: (dirty: boolean) => void;
  /** A file to show in the editor. The Files tab opens it. */
  requestedFile?: { path: string; nonce: number } | null;
  /** The tab to show, when the caller draws the tabs itself. The panel then has no tab strip of its own and asks for a change through onTabChange. */
  tab?: TabId;
  onTabChange?: (tab: TabId) => void;
}

/**
 * The files, the changed files and a terminal of one folder, one tab each. The Files tab owns the folder: the
 * other two follow it. What each tab costs while it is not showing is decided here:
 * - Files stays mounted, because the open files and their unsaved text live in it.
 * - Changes is dropped, because it holds a watcher on the repository; it reads again when shown. That holds when
 *   another tab is chosen and when the whole panel is hidden (`shown` false).
 * - Review is built when first shown and then kept hidden, because the files the owner has marked as read live in
 *   it and would be lost by dropping it. It holds nothing running (no watcher: it reads when shown and on its
 *   Refresh), so what it shows can be out of date until Refresh; a diff for a worktree that has moved on says so.
 * - Terminal is started when first shown and then kept, because dropping it would end the shell. It starts in
 *   the folder that is open at that moment and does not follow a later change: a changed folder would end the
 *   session, which is the shell's to keep, not this panel's to throw away.
 */
export function WorkspacePanel({ fs = tauriFsClient, git = tauriGitClient, review = tauriReviewClient, map, pty = tauriPtyClient, initialRoot = "", shown = true, onRootChange, requestedRoot = null, onRootRequestResult, onDirtyChange, requestedFile = null, tab, onTabChange }: WorkspacePanelProps) {
  const [localActive, setLocalActive] = useState<TabId>("files");
  const active = tab ?? localActive;
  const setActive = (next: TabId | ((current: TabId) => TabId)) => {
    const value = typeof next === "function" ? next(active) : next;
    setLocalActive(value);
    if (value !== active) onTabChange?.(value);
  };
  const [root, setRoot] = useState(initialRoot.trim());
  // A worktree the owner chose to open as the project folder. It goes to the Files panel as a folder request, like a project switch, so unsaved edits are respected; its numbers start high so they never meet the shell's.
  const [worktreeRequest, setWorktreeRequest] = useState<{ path: string; sequence: number } | null>(null);
  const [worktreeNote, setWorktreeNote] = useState<string | null>(null);
  // set the first time the Terminal tab is shown: the folder it starts in, or none for the shell's default
  // set the first time the Review tab is shown
  const [reviewOpened, setReviewOpened] = useState(false);
  const [terminalStart, setTerminalStart] = useState<{ cwd: string | undefined } | null>(null);
  const [dockHeight, setDockHeight] = useState(300);
  const bodyRef = useRef<HTMLDivElement>(null);
  const ids = useId();
  const tabs = useRef<Record<TabId, HTMLButtonElement | null>>({ files: null, changes: null, review: null, map: null, terminal: null });

  useEffect(() => {
    if (requestedRoot) {
      setActive("files");
      setWorktreeRequest(null);
    }
  }, [requestedRoot?.sequence]);

  const openWorktree = (path: string) => {
    setWorktreeNote(null);
    setWorktreeRequest((current) => ({ path, sequence: (current?.sequence ?? 1_000_000_000) + 1 }));
    setActive("files");
  };

  useEffect(() => {
    if (requestedFile) setActive("files");
    setPreferLocal(false);
  }, [requestedFile?.nonce]);

  // A file the Changes tab asks to open: its path is relative to the repository, so it is joined to the open folder. The one asked for last wins.
  const [localFile, setLocalFile] = useState<{ path: string; nonce: number } | null>(null);
  const [preferLocal, setPreferLocal] = useState(false);
  const localNonce = useRef(0);
  const openInEditor = (path: string) => {
    localNonce.current += 1;
    setLocalFile({ path: `${root.replace(/[\\/]+$/, "")}/${path}`, nonce: -localNonce.current });
    setPreferLocal(true);
    setActive("files");
  };
  const fileToShow = preferLocal && localFile ? localFile : requestedFile;

  const show = (id: TabId) => {
    setActive(id);
    if (id === "review") setReviewOpened(true);
    if (id === "terminal") setTerminalStart((started) => started ?? { cwd: root === "" ? undefined : root });
  };

  // With the tabs drawn by the caller, what choosing a tab starts happens when the tab prop arrives.
  useEffect(() => {
    if (tab === "review") setReviewOpened(true);
    if (tab === "terminal") setTerminalStart((started) => started ?? { cwd: root === "" ? undefined : root });
  }, [tab]);

  const onKeyDown = (event: KeyboardEvent, index: number) => {
    const last = TABS.length - 1;
    const target =
      event.key === "ArrowRight" ? (index === last ? 0 : index + 1)
      : event.key === "ArrowLeft" ? (index === 0 ? last : index - 1)
      : event.key === "Home" ? 0
      : event.key === "End" ? last
      : null;
    if (target === null) return;
    event.preventDefault();
    show(TABS[target].id);
    tabs.current[TABS[target].id]?.focus();
  };

  const tabId = (id: TabId) => `${ids}-tab-${id}`;
  const panelId = (id: TabId) => `${ids}-panel-${id}`;
  // With the tabs drawn by the caller, Terminal is a tab of its own and fills the panel; with the built-in tabs it is a dock under Files.
  const terminalAlone = tab !== undefined && active === "terminal";
  const filesWithTerminal = active === "files" || (active === "terminal" && !terminalAlone);

  const resizeTerminal = (event: ReactPointerEvent<HTMLDivElement>) => {
    event.preventDefault();
    event.currentTarget.setPointerCapture(event.pointerId);
    const startY = event.clientY;
    const startHeight = dockHeight;
    const move = (ev: PointerEvent) => {
      const room = bodyRef.current?.getBoundingClientRect().height ?? 480;
      const next = startHeight - (ev.clientY - startY);
      setDockHeight(Math.min(Math.max(140, next), Math.max(140, room - 120)));
    };
    const stop = () => {
      window.removeEventListener("pointermove", move);
      window.removeEventListener("pointerup", stop);
    };
    window.addEventListener("pointermove", move);
    window.addEventListener("pointerup", stop);
  };

  return (
    <div className={terminalAlone ? "workspace-panel wp-terminal-alone" : "workspace-panel"} ref={bodyRef} style={active === "terminal" ? { ["--dock-height" as string]: `${dockHeight}px` } : undefined}>
      {tab !== undefined ? null : <div className="wp-tabs" role="tablist" aria-label="Workspace">
        {TABS.map((tab, index) => (
          <button
            key={tab.id}
            ref={(el) => {
              tabs.current[tab.id] = el;
            }}
            id={tabId(tab.id)}
            type="button"
            role="tab"
            aria-selected={active === tab.id}
            aria-controls={panelId(tab.id)}
            tabIndex={active === tab.id ? 0 : -1}
            className={active === tab.id ? "wp-tab wp-active" : "wp-tab"}
            title={tab.label}
            aria-label={tab.label}
            onClick={() => show(tab.id)}
            onKeyDown={(event) => onKeyDown(event, index)}
          >
            <tab.icon size={15} aria-hidden="true" />
          </button>
        ))}
      </div>}
      <div className="wp-stage">
        {worktreeNote !== null ? <p className="wp-empty" role="alert">{worktreeNote}</p> : null}
        <div id={panelId("files")} role="tabpanel" aria-labelledby={tabId("files")} className="wp-panel" hidden={!filesWithTerminal}>
          <FilesPanel
            client={fs}
            initialRoot={initialRoot}
            requestedRoot={worktreeRequest ?? requestedRoot}
            requestedFile={fileToShow}
            onRootRequestResult={(...result) => {
              const [sequence, accepted, reason] = result;
              if (worktreeRequest && sequence === worktreeRequest.sequence) setWorktreeNote(accepted ? null : reason ?? "That folder could not be opened.");
              else onRootRequestResult?.(...result);
            }}
            onDirtyChange={onDirtyChange}
            onRootChange={(next) => {
              setRoot(next);
              onRootChange?.(next);
            }}
          />
        </div>

        <div id={panelId("changes")} role="tabpanel" aria-labelledby={tabId("changes")} className="wp-panel" hidden={active !== "changes"}>
          {active !== "changes" || !shown ? null : root === "" ? (
            <div className="wp-empty">Open a folder in Files first.</div>
          ) : (
            <GitPanel repo={root} client={git} onOpenFile={openInEditor} onOpenFolder={openWorktree} />
          )}
        </div>

        <div id={panelId("review")} role="tabpanel" aria-labelledby={tabId("review")} className="wp-panel" hidden={active !== "review"}>
          {!reviewOpened ? null : root === "" ? (
            <div className="wp-empty">Open a folder in Files first.</div>
          ) : (
            <ReviewPanel repo={root} client={review} />
          )}
        </div>

        <div id={panelId("map")} role="tabpanel" aria-labelledby={tabId("map")} className="wp-panel" hidden={active !== "map"}>
          {active !== "map" || !shown ? null : root === "" ? (
            <div className="wp-empty">Open a folder in Files first.</div>
          ) : (
            <MapPanel repo={root} client={map} onOpenFile={openInEditor} onOpenChanges={() => show("changes")} />
          )}
        </div>
      </div>

      {active === "terminal" && !terminalAlone ? (
        <div
          className="wp-resize"
          role="separator"
          aria-orientation="horizontal"
          aria-label="Resize terminal"
          aria-valuemin={140}
          aria-valuenow={Math.round(dockHeight)}
          tabIndex={0}
          onPointerDown={resizeTerminal}
          onKeyDown={(event) => {
            if (event.key === "ArrowUp") {
              const room = bodyRef.current?.getBoundingClientRect().height ?? 480;
              setDockHeight((height) => Math.min(height + 24, Math.max(140, room - 120)));
            }
            if (event.key === "ArrowDown") setDockHeight((height) => Math.max(140, height - 24));
          }}
        />
      ) : null}

      <div id={panelId("terminal")} role="tabpanel" aria-labelledby={tabId("terminal")} className="wp-dock" hidden={active !== "terminal"}>
        {terminalStart === null ? null : <TerminalTabs client={pty} cwd={terminalStart.cwd} onEmpty={() => { setTerminalStart(null); setActive((current) => (current === "terminal" ? "files" : current)); }} />}
      </div>
    </div>
  );
}
