import { useEffect, useRef, useState, type CSSProperties, type FormEvent } from "react";
import { createPortal } from "react-dom";
import { ChevronUp, History, PanelRight, Plus, Reply, Send, Square, Trash2, X } from "lucide-react";
import type { GitClient } from "../GitPanel/gitClient";
import { tauriGitClient } from "../GitPanel/tauriGit";
import { CONTEXT_WINDOW_TOKENS, changesChip, estimateTokens, threadChip, tokenWords, withContext, workOrderChip, type ContextChip } from "./messageContext";
import { FILE_DRAG_TYPE, type FsClient } from "../../fs/fsClient";
import { tauriFsClient } from "../../fs/tauriFs";
import { tauriWorkOrderGraphClient } from "../TasksPanel/tauriWorkOrders";
import { agentInitials } from "../AgentsPanel/agentImage";
import { AGENT_DRAFT_EVENT, type AgentDraftDetail } from "../AgentsPanel/choices";
import type { AgentsClient, Agent } from "../AgentsPanel/agents";
import type { HandoffsClient } from "../AgentsPanel/handoffs";
import { tauriAgentsClient } from "../AgentsPanel/tauriAgents";
import type { SessionsClient, SessionSummary } from "./sessions";
import { tauriSessionsClient } from "./tauriSessions";
import { tauriThreadsClient } from "./tauriThreads";
import type { ThreadEvent, ThreadMember, ThreadsClient, WorkspaceThread } from "./threads";
import { addressDraft, findMention, insertMention, mentionMatches, messageTarget } from "./address";
import { groupRows } from "./threadRows";
import { ThreadWorkInspector } from "./ThreadWorkInspector";
import { AgentsList, WorkPlaces, type WorktreeReader } from "./CommandSidebar";
import { Button, IconButton, Menu, ResizeHandle, useDismiss } from "../../ui";
import type { PullRequestClient } from "./pullRequests";
import type { WorkOrderGraphClient } from "../TasksPanel/workOrderGraph";
import "./ConversationsPanel.css";

import { errorWords, draftKey, timeOf, elapsedWords, relativeTime, OpenWork, ApprovalWhy } from "./ConversationParts";
import { Skeleton } from "../../shell/Skeleton";

export interface ConversationsPanelProps {
  folder: string;
  client?: ThreadsClient;
  sessionsClient?: SessionsClient;
  agentsClient?: AgentsClient;
  handoffsClient?: HandoffsClient;
  projects?: { id: string; name: string }[];
  selectedProjectId?: string;
  onSelectProject?: (id: string) => void;
  layout?: "command" | "workspace";
  /** Where the command layout puts its right-hand panes. Absent keeps them in the panel itself; null waits for the host to exist. */
  workHost?: HTMLElement | null;
  /** Which work panes to draw there. Both when absent. */
  workView?: "orders" | "handoffs";
  prompt?: string;
  /** Open pull requests for this folder. Tests pass a stand-in. */
  pullRequests?: PullRequestClient;
  /** Open work orders for the selected project. Tests pass a stand-in. */
  workOrders?: WorkOrderGraphClient;
  /** Reads the changed files for "Add context". Tests pass a stand-in. */
  git?: Pick<GitClient, "status">;
  /** Reads a file dragged in from Files. Tests pass a stand-in. */
  fs?: Pick<FsClient, "read" | "list">;
  /** The worktrees of the open repository. Absent: the left panel says they are read in the desktop app. */
  worktrees?: WorktreeReader;
  /** Opens the template library from the command context, outside the message window. */
  onBringIn?: () => void;
  /** A thread the owner picked from search. The same id can be asked for again. */
  requestedThread?: { id: string; nonce: number } | null;
  /** Advances when an agent is saved, so this panel reads the provider again. */
  agentsVersion?: number;
  /** Show a file an agent changed. Absent: the changed-files strip lists names only. */
  onOpenFile?: (path: string) => void;
}

/** The widths of the left and right panels in the command layout, kept for the next launch. */
const COLUMNS_KEY = "dream-command.command-columns";
const COLUMN_LIMITS = { left: { min: 180, max: 420, start: 260 }, right: { min: 220, max: 520, start: 300 } };
function readColumns(): { left: number; right: number } {
  try {
    const parsed = JSON.parse(window.localStorage.getItem(COLUMNS_KEY) ?? "{}") as { left?: unknown; right?: unknown };
    const pick = (value: unknown, side: "left" | "right") => typeof value === "number" && Number.isFinite(value) ? Math.min(COLUMN_LIMITS[side].max, Math.max(COLUMN_LIMITS[side].min, Math.round(value))) : COLUMN_LIMITS[side].start;
    return { left: pick(parsed.left, "left"), right: pick(parsed.right, "right") };
  } catch {
    return { left: COLUMN_LIMITS.left.start, right: COLUMN_LIMITS.right.start };
  }
}

const baseName = (path: string) => path.split(/[\\/]/).filter(Boolean).pop() ?? path;

/** A workspace thread is one view over several existing supervisor sessions. */
/** One key for every folder, so the folder paths are values and no key names a folder or a project. */
const TABS_KEY = "dream-command.thread-tabs";
type SavedTabs = Record<string, { tabs?: unknown; selected?: unknown }>;
const readSaved = (): SavedTabs => {
  try {
    const parsed = JSON.parse(window.localStorage.getItem(TABS_KEY) ?? "{}") as unknown;
    return parsed !== null && typeof parsed === "object" && !Array.isArray(parsed) ? parsed as SavedTabs : {};
  } catch {
    return {};
  }
};

/** The tabs that were open in this folder and still exist, and the one that was chosen if it is among them. */
function savedTabs(folder: string, threads: WorkspaceThread[]): { tabs: string[]; selected: string | null } {
  const saved = readSaved()[folder];
  const known = new Set(threads.map((item) => item.thread_id));
  const tabs = Array.isArray(saved?.tabs) ? [...new Set(saved.tabs.filter((id): id is string => typeof id === "string" && known.has(id)))] : [];
  return { tabs, selected: typeof saved?.selected === "string" && tabs.includes(saved.selected) ? saved.selected : null };
}

function keepTabs(folder: string, tabs: string[], selected: string | null) {
  try { window.localStorage.setItem(TABS_KEY, JSON.stringify({ ...readSaved(), [folder]: { tabs, selected } })); } catch { /* the tabs last for this window */ }
}

export function ConversationsPanel({ folder, client = tauriThreadsClient, sessionsClient = tauriSessionsClient, agentsClient = tauriAgentsClient, handoffsClient, selectedProjectId, layout = "workspace", prompt = "Message Dream Command...", workHost, workView, pullRequests, workOrders, git = tauriGitClient, fs = tauriFsClient, worktrees, onBringIn, requestedThread = null, agentsVersion = 0, onOpenFile }: ConversationsPanelProps) {
  const [threads, setThreads] = useState<WorkspaceThread[] | null>(null);
  const [loadedFolder, setLoadedFolder] = useState("");
  const [selected, setSelected] = useState<string | null>(null);
  const [creating, setCreating] = useState(false);
  useEffect(() => {
    if (!requestedThread) return;
    setSelected(requestedThread.id);
    setCreating(false);
  }, [requestedThread?.id, requestedThread?.nonce]);
  const [agents, setAgents] = useState<Agent[]>([]);
  const [draftView, setDraftView] = useState<AgentDraftDetail | null>(null);
  const [sessions, setSessions] = useState<SessionSummary[]>([]);
  const [backends, setBackends] = useState<string[]>([]);
  const [members, setMembers] = useState<ThreadMember[]>([]);
  const [rows, setRows] = useState<ThreadEvent[]>([]);
  const [queue, setQueue] = useState<Record<string, Array<{ agentId: string; text: string }>>>({});
  const [find, setFind] = useState("");
  // The search box opens from the conversation menu, so the header stays a title and one button.
  const [findOpen, setFindOpen] = useState(false);
  const fileInput = useRef<HTMLInputElement>(null);
  const [attachNote, setAttachNote] = useState<string | null>(null);
  // Context chips wait above the box per conversation; the picker lists work orders or other conversations to add.
  const [context, setContext] = useState<Record<string, ContextChip[]>>({});
  const [picker, setPicker] = useState<{ kind: "order" | "thread"; items: ContextChip[] | null } | null>(null);
  const [, setTick] = useState(0);
  const [title, setTitle] = useState("");
  const [drafts, setDrafts] = useState<Record<string, string>>({});
  const [busy, setBusy] = useState<"create" | "send" | "interrupt" | "older" | "newer" | "delete" | null>(null);
  const [menuThread, setMenuThread] = useState<string | null>(null);
  const [openTabs, setOpenTabs] = useState<string[]>([]);
  const [historyOpen, setHistoryOpen] = useState(false);
  const tabbar = useRef<HTMLDivElement>(null);
  // the history list and a thread's action menu close when the owner clicks or tabs away from them
  useDismiss(tabbar, historyOpen || menuThread !== null, () => { setHistoryOpen(false); setMenuThread(null); });
  const [columns, setColumns] = useState(readColumns);
  const sizeColumn = (side: "left" | "right") => (value: number) => setColumns((current) => {
    const next = { ...current, [side]: value };
    try { window.localStorage.setItem(COLUMNS_KEY, JSON.stringify(next)); } catch { /* the width lasts for this window */ }
    return next;
  });
  const [interruptRequestedId, setInterruptRequestedId] = useState<string | null>(null);
  const [error, setError] = useState<string | null>(null);
  const [hasOlder, setHasOlder] = useState(false);
  const [historical, setHistorical] = useState(false);
  const [newerAvailable, setNewerAvailable] = useState(false);
  const [inspectorOpen, setInspectorOpen] = useState(true);
  const lastId = useRef(0);
  const historicalRef = useRef(false);
  historicalRef.current = historical;
  const folderRef = useRef(folder);
  folderRef.current = folder;
  const selectedRef = useRef(selected);
  selectedRef.current = selected;
  const scopeRef = useRef(0);
  // The open tabs and the chosen one are kept per folder, and written only once this folder's conversations have been read, so a restart brings them back and an empty first render never overwrites them.
  useEffect(() => { if (folder && loadedFolder === folder) keepTabs(folder, openTabs, selected); }, [folder, loadedFolder, openTabs, selected]);
  useEffect(() => { if (selected) setOpenTabs((held) => (held.includes(selected) ? held : [...held, selected])); }, [selected]);
  const composerRef = useRef<HTMLTextAreaElement>(null);

  const visibleThreads = loadedFolder === folder ? threads : null;
  const listedAgents = agents.map((agent) => (draftView && draftView.id === agent.id ? { ...agent, backend: draftView.backend, model: draftView.model === "" ? null : draftView.model } : agent));
  const thread = visibleThreads?.find((item) => item.thread_id === selected) ?? null;
  const key = thread ? draftKey(folder, thread.thread_id) : "";
  const draft = drafts[key] ?? "";
  const memberIds = new Set(members.map((member) => member.session_id));
  const sessionById = new Map(sessions.map((session) => [session.session_id, session]));
  const agentById = new Map(listedAgents.map((agent) => [agent.id, agent]));
  const agentForSession = (sessionId: string) => {
    if (!memberIds.has(sessionId)) return null;
    const id = sessionById.get(sessionId)?.agent_id;
    return id ? agentById.get(id) ?? null : null;
  };
  const agentOfSession = (sessionId: string) => {
    const id = sessionById.get(sessionId)?.agent_id;
    return (id ? agentById.get(id)?.name : null) ?? sessionById.get(sessionId)?.backend ?? "Agent";
  };
  const mention = findMention(draft, listedAgents);
  const target = messageTarget(draft, listedAgents);
  const recipientAgent = target.agent;
  const recipientSession = recipientAgent ? [...sessions].reverse().find((session) => session.agent_id === recipientAgent.id && memberIds.has(session.session_id) && session.state !== "ended") ?? null : null;
  const sendBlock = target.block
    ?? (recipientSession?.state === "waiting_approval" ? "This agent is waiting for your answer to an approval request. Allow or deny it in the thread first."
        : recipientAgent && !backends.includes(recipientAgent.backend) ? `${recipientAgent.backend} is unavailable on this machine.` : null);
  const mentionChoices = mention?.kind === "pick" ? mentionMatches(listedAgents, mention.query) : [];
  const rowText = (row: ThreadEvent): string | null => {
    const kind = row.event.kind;
    const agent = agentOfSession(row.event.session_id);
    return kind.type === "message_sent" ? kind.text : kind.type === "agent_text" ? kind.text
      : kind.type === "approval_requested" ? `${agent} asks to use ${kind.tool}.${kind.detail ? ` ${kind.detail}` : ""}`
        : kind.type === "backend_failed" ? `${agent} stopped: ${kind.reason}`
          : kind.type === "turn_ended" && !kind.ok ? `${agent}'s turn failed${kind.reason ? `: ${kind.reason}` : "."}`
            : kind.type === "check_ran" ? `${agent} ran a check: ${kind.timed_out ? "it timed out" : kind.exit_code === 0 ? "it passed" : `it failed (exit ${kind.exit_code ?? "unknown"})`}.`
              : kind.type === "suspended" ? `${agent}'s session was suspended: ${kind.reason}`
                : kind.type === "interrupted" ? `${agent} was interrupted.`
                  : kind.type === "tool_used" ? `${agent} used ${kind.tool}${kind.summary ? `: ${kind.summary}` : ""}${kind.file ? ` (${kind.file})` : ""}`
                    : kind.type === "session_ended" ? `${agent}'s session ended: ${kind.reason}` : null;
  };
  const whoOf = (row: ThreadEvent) => {
    const kind = row.event.kind;
    const agent = agentOfSession(row.event.session_id);
    return kind.type === "message_sent" ? (kind.from === "owner" ? `You → ${agent}` : `${kind.from} → ${agent}`) : agent;
  };
  const changedFiles = [...new Set(rows.flatMap((row) => (row.event.kind.type === "tool_used" && row.event.kind.file ? [row.event.kind.file] : [])))];
  const shownRows = find.trim() === "" ? rows : rows.filter((row) => `${whoOf(row)} ${rowText(row) ?? ""}`.toLowerCase().includes(find.trim().toLowerCase()));
  const attachFile = (file: File) => {
    if (file.size > 100_000) { setError("That file is too large to attach to the message."); return; }
    void file.text().then((body) => {
      if (body.includes("\u0000")) { setError("That file is not text."); return; }
      addAttachment(file.name, body);
    });
  };
  const addAttachment = (name: string, body: string, label = "file") => {
    const block = `\n\n[${label}: ${name}]\n${body.slice(0, 2_000)}`;
    setDrafts((held) => ({ ...held, [key]: `${held[key] ?? ""}${block}` }));
    setError(null);
    setAttachNote(body.length > 2_000 ? `Only the first 2,000 of ${body.length.toLocaleString()} characters of ${name} were attached.` : null);
  };
  // A row dragged from Files: a file's text, or a folder's listing, goes into the draft like an attached file.
  const dropFromFiles = (raw: string) => {
    let dragged: { root: string; path: string; kind: string };
    try { dragged = JSON.parse(raw); } catch { return; }
    if (dragged.root !== folder) { setError("That file is from another folder."); return; }
    if (dragged.kind === "directory") {
      fs.list(folder, dragged.path, false).then((listing) => addAttachment(dragged.path, listing.entries.map((entry) => `${entry.name}${entry.kind === "directory" ? "/" : ""}`).join("\n"), "folder"), (reason) => setError(`That folder could not be read: ${errorWords(reason)}`));
    } else {
      fs.read(folder, dragged.path).then((file) => { if (file.text.includes("\u0000")) setError("That file is not text."); else addAttachment(dragged.path, file.text); }, (reason) => setError(`That file could not be read: ${errorWords(reason)}`));
    }
  };
  const addChip = (chip: ContextChip) => { setContext((held) => ({ ...held, [key]: [...(held[key] ?? []).filter((item) => item.id !== chip.id), chip] })); setPicker(null); };
  const addChanges = () => {
    const cwd = folder;
    git.status(cwd, false).then(
      (status) => { const chip = changesChip(status); if (folderRef.current !== cwd) return; if (chip) { addChip(chip); setAttachNote(null); } else setAttachNote("There are no changes to add."); },
      (reason) => { if (folderRef.current === cwd) setError(`The changes could not be read: ${errorWords(reason)}`); }
    );
  };
  const openPicker = (kind: "order" | "thread") => {
    const cwd = folder;
    setPicker({ kind, items: null });
    const done = (items: ContextChip[]) => { if (folderRef.current === cwd) setPicker((held) => (held && held.kind === kind ? { kind, items } : held)); };
    const failed = (reason: unknown) => { if (folderRef.current === cwd) { setPicker(null); setError(`That could not be read: ${errorWords(reason)}`); } };
    if (kind === "order") {
      if (!selectedProjectId) { done([]); return; }
      (workOrders ?? tauriWorkOrderGraphClient).graph(selectedProjectId).then((graph) => done(graph.workOrders.map(workOrderChip)), failed);
    } else {
      Promise.all((threads ?? []).filter((item) => item.thread_id !== thread?.thread_id).slice(0, 8).map((item) => client.events(item.thread_id, cwd, 0, null).then((events) => threadChip(item.thread_id, item.title, events)))).then((chips) => done(chips.flatMap((chip) => (chip ? [chip] : []))), failed);
    }
  };
  const exportThread = () => {
    if (!thread) return;
    const lines = rows.flatMap((row) => {
      const text = rowText(row);
      if (text === null) return [];
      const time = timeOf(row.event.at_ms);
      return [`[${time ? time.toLocaleString() : ""}] ${whoOf(row)}: ${text}`];
    });
    const url = URL.createObjectURL(new Blob([`# ${thread.title}\n\n${lines.join("\n\n")}\n`], { type: "text/markdown" }));
    const link = document.createElement("a");
    link.href = url;
    link.download = `${thread.title.replace(/[^\w.-]+/g, "-").slice(0, 60) || "conversation"}.md`;
    link.click();
    URL.revokeObjectURL(url);
  };

  const putMention = (name: string) => {
    if (!key) return;
    setDrafts((held) => {
      const current = held[key] ?? "";
      const open = findMention(current, listedAgents);
      const next = open
        ? insertMention(current, name, open.at, open.kind === "agent" ? open.agent.name.length : open.query.length)
        : addressDraft(current, name, listedAgents);
      return { ...held, [key]: next };
    });
    composerRef.current?.focus();
  };

  const chooseAgent = (agentId: string) => {
    const agent = agentById.get(agentId);
    if (busy || !agent) return;
    putMention(agent.name);
  };

  useEffect(() => { if (recipientSession?.state !== "running") setInterruptRequestedId(null); }, [recipientSession?.state, recipientSession?.session_id]);

  useEffect(() => {
    ++scopeRef.current;
    setBusy(null);
    setThreads(null);
    setLoadedFolder("");
    setSelected(null);
    setOpenTabs([]);
    setHistoryOpen(false);
    setCreating(false);
    setTitle("");
    setRows([]);
    setMembers([]);
    setInterruptRequestedId(null);
    setError(null);
    if (!folder) return;
    let active = true;
    Promise.all([client.list(folder), agentsClient.list(folder), sessionsClient.list(), sessionsClient.registeredBackends()]).then(
      ([threadList, agentList, sessionList, backendList]) => {
        if (!active) return;
        setThreads(threadList);
        setLoadedFolder(folder);
        const saved = savedTabs(folder, threadList);
        setOpenTabs(saved.tabs);
        setSelected(saved.selected ?? threadList[0]?.thread_id ?? null);
        setAgents(agentList);
        setSessions(sessionList);
        setBackends(backendList);
      },
      (reason) => { if (active) { setError(`The workspace conversation could not be opened: ${errorWords(reason)}`); setThreads([]); setLoadedFolder(folder); } }
    );
    return () => { active = false; };
  }, [folder, client, agentsClient, sessionsClient]);

  useEffect(() => {
    const onDraft = (event: Event) => {
      const detail = (event as CustomEvent<AgentDraftDetail | null>).detail;
      setDraftView(detail && typeof detail.id === "string" ? detail : null);
    };
    window.addEventListener(AGENT_DRAFT_EVENT, onDraft);
    return () => window.removeEventListener(AGENT_DRAFT_EVENT, onDraft);
  }, []);

  useEffect(() => {
    if (!folder || agentsVersion === 0) return;
    let active = true;
    agentsClient.list(folder).then(
      (agentList) => { if (active) setAgents(agentList); },
      () => { /* the folder load already reported a failure */ }
    );
    return () => { active = false; };
  }, [agentsVersion, folder, agentsClient]);

  useEffect(() => {
    if (!thread || !folder) return;
    ++scopeRef.current;
    setBusy(null);
    const id = thread.thread_id;
    let active = true;
    let stop: (() => void) | null = null;
    let sessionRefreshTimer: ReturnType<typeof setTimeout> | null = null;
    lastId.current = 0;
    setRows([]);
    setMembers([]);
    setHistorical(false);
    setHasOlder(false);
    setNewerAvailable(false);
    setInterruptRequestedId(null);
    const refreshMembers = async () => {
      const all: ThreadMember[] = [];
      let after: string | null = null;
      do {
        const page = await client.members(id, folder, after);
        all.push(...page);
        after = page.length === 200 ? page[page.length - 1].session_id : null;
      } while (after !== null && active);
      if (active) setMembers(all);
    };
    const catchUp = async () => {
      if (historicalRef.current) { if (active) setNewerAvailable(true); return; }
      const page = await client.events(id, folder, lastId.current);
      if (!active || page.length === 0) return;
      setRows((held) => {
        const byId = new Map([...held, ...page].map((item) => [item.id, item]));
        const next = [...byId.values()].sort((a, b) => a.id - b.id).slice(-200);
        lastId.current = next.at(-1)?.id ?? 0;
        return next;
      });
    };
    sessionsClient.subscribe(() => {
      if (!active) return;
      void catchUp().catch((reason) => { if (active) setError(errorWords(reason)); });
      if (sessionRefreshTimer === null) sessionRefreshTimer = setTimeout(() => {
        sessionRefreshTimer = null;
        void sessionsClient.list().then((latest) => { if (active) setSessions(latest); }, (reason) => { if (active) setError(errorWords(reason)); });
      }, 150);
    }).then(
      (unsubscribe) => { if (active) stop = unsubscribe; else unsubscribe(); },
      (reason) => { if (active) setError(`Live replies are unavailable: ${errorWords(reason)}`); }
    );
    Promise.all([client.events(id, folder, 0), refreshMembers()]).then(
      ([page]) => {
        if (!active) return;
        setRows(page);
        lastId.current = page.at(-1)?.id ?? 0;
        setHasOlder(page.length === 200);
        void catchUp().catch((reason) => { if (active) setError(errorWords(reason)); });
      },
      (reason) => { if (active) setError(`The conversation could not be read: ${errorWords(reason)}`); }
    );
    return () => { active = false; if (sessionRefreshTimer !== null) clearTimeout(sessionRefreshTimer); stop?.(); };
  }, [thread?.thread_id, folder, client, sessionsClient]);

  const refreshAfterAction = async (threadId: string, cwd: string, scope: number) => {
    const [page, memberPage, sessionList] = await Promise.all([client.events(threadId, cwd, 0), client.members(threadId, cwd), sessionsClient.list()]);
    if (scopeRef.current !== scope || folderRef.current !== cwd || selectedRef.current !== threadId) return;
    setRows(page);
    lastId.current = page.at(-1)?.id ?? 0;
    setHasOlder(page.length === 200);
    setHistorical(false);
    setNewerAvailable(false);
    setMembers(memberPage);
    setSessions(sessionList);
  };

  const create = async (event: FormEvent) => {
    event.preventDefault();
    if (!folder || !title.trim() || busy) return;
    const cwd = folder;
    const scope = scopeRef.current;
    setBusy("create");
    setError(null);
    try {
      const text = title.trim();
      const made = await client.create(cwd, text);
      if (scopeRef.current !== scope || folderRef.current !== cwd) return;
      setThreads((held) => [made, ...(held ?? [])]);
      setSelected(made.thread_id);
      setCreating(false);
      setTitle("");
      // What was typed in the start box is the first message, as well as the name of the conversation: it goes to whoever it
      // is addressed to (the orchestrator when there is no @). When nobody can take it, it waits in the message box.
      const first = messageTarget(text, listedAgents).agent;
      if (first && backends.includes(first.backend)) await client.send(made.thread_id, cwd, first.id, text);
      else setDrafts((held) => ({ ...held, [draftKey(cwd, made.thread_id)]: text }));
    } catch (reason) { if (scopeRef.current === scope && folderRef.current === cwd) setError(errorWords(reason)); }
    finally { if (scopeRef.current === scope && folderRef.current === cwd) setBusy(null); }
  };

  const send = async (event: FormEvent) => {
    event.preventDefault();
    if (!thread || !recipientAgent || !draft.trim() || busy || sendBlock) return;
    const id = thread.thread_id;
    const cwd = folder;
    const scope = scopeRef.current;
    const text = draft.trim();
    const chips = context[key] ?? [];
    const full = withContext(text, chips);
    const spent = () => setContext((held) => (held[draftKey(cwd, id)] === chips ? { ...held, [draftKey(cwd, id)]: [] } : held));
    if (recipientSession?.state === "running") {
      // the agent is mid-turn: keep the message and send it when the turn ends, in the order it was written
      setQueue((held) => ({ ...held, [draftKey(cwd, id)]: [...(held[draftKey(cwd, id)] ?? []), { agentId: recipientAgent.id, text: full }] }));
      setDrafts((held) => ({ ...held, [draftKey(cwd, id)]: "" }));
      spent();
      return;
    }
    setBusy("send");
    setError(null);
    try {
      await client.send(id, cwd, recipientAgent.id, full);
      if (scopeRef.current === scope) spent();
      if (scopeRef.current === scope) setDrafts((held) => held[draftKey(cwd, id)]?.trim() === text ? { ...held, [draftKey(cwd, id)]: "" } : held);
      await refreshAfterAction(id, cwd, scope);
    } catch (reason) { if (scopeRef.current === scope && folderRef.current === cwd) setError(errorWords(reason)); }
    finally { if (scopeRef.current === scope && folderRef.current === cwd) setBusy(null); }
  };

  const interruptForReply = async (stopOnly = false) => {
    if (!thread || !recipientSession || (recipientSession.state !== "running" && !(stopOnly && recipientSession.state === "waiting_approval")) || (!stopOnly && !draft.trim()) || busy) return;
    const cwd = folder;
    const threadId = thread.thread_id;
    const sessionId = recipientSession.session_id;
    const scope = scopeRef.current;
    setBusy("interrupt");
    setError(null);
    try {
      await sessionsClient.interrupt(sessionId);
      if (scopeRef.current === scope && folderRef.current === cwd && selectedRef.current === threadId) setInterruptRequestedId(sessionId);
    } catch (reason) {
      if (scopeRef.current === scope && folderRef.current === cwd && selectedRef.current === threadId) setError(`The interrupt was not confirmed: ${errorWords(reason)}`);
    } finally {
      try {
        const latest = await sessionsClient.list();
        if (scopeRef.current === scope && folderRef.current === cwd && selectedRef.current === threadId) setSessions(latest);
      } catch (reason) {
        if (scopeRef.current === scope && folderRef.current === cwd && selectedRef.current === threadId) setError(`Session status could not be refreshed: ${errorWords(reason)}`);
      }
      if (scopeRef.current === scope && folderRef.current === cwd && selectedRef.current === threadId) setBusy(null);
    }
  };

  useEffect(() => {
    if (recipientSession?.state !== "running") return;
    const timer = window.setInterval(() => setTick((n) => n + 1), 1000);
    return () => window.clearInterval(timer);
  }, [recipientSession?.state, recipientSession?.session_id]);
  const workingSince = recipientSession?.state === "running" ? [...rows].reverse().find((row) => row.event.session_id === recipientSession.session_id && row.event.kind.type === "message_sent")?.event.at_ms : undefined;
  // How much of the window this conversation would fill: what is said so far, the draft and the chips. An estimate from text length.
  const usedTokens = estimateTokens(rows.map((row) => (row.event.kind.type === "message_sent" || row.event.kind.type === "agent_text" ? row.event.kind.text : "")).join("")) + estimateTokens(draft) + (context[key] ?? []).reduce((sum, chip) => sum + estimateTokens(chip.body), 0);
  const usedShare = Math.min(100, Math.round((usedTokens / CONTEXT_WINDOW_TOKENS) * 100));
  const queuedHere = queue[key] ?? [];
  const nextQueued = queuedHere[0];
  const queuedSession = nextQueued ? [...sessions].reverse().find((session) => session.agent_id === nextQueued.agentId && memberIds.has(session.session_id) && session.state !== "ended") : undefined;
  const queueReady = !!thread && !!nextQueued && busy === null && queuedSession?.state !== "running" && queuedSession?.state !== "waiting_approval";
  useEffect(() => {
    if (!queueReady || !thread || !nextQueued) return;
    const id = thread.thread_id;
    const cwd = folder;
    const scope = scopeRef.current;
    setQueue((held) => ({ ...held, [draftKey(cwd, id)]: (held[draftKey(cwd, id)] ?? []).slice(1) }));
    setBusy("send");
    void client.send(id, cwd, nextQueued.agentId, nextQueued.text)
      .then(() => refreshAfterAction(id, cwd, scope))
      .catch((reason) => { if (scopeRef.current === scope && folderRef.current === cwd) setError(`A queued message was not sent: ${errorWords(reason)}`); })
      .finally(() => { if (scopeRef.current === scope && folderRef.current === cwd) setBusy(null); });
  }, [queueReady, queuedHere.length, sessions]);

  const removeThread = async (item: WorkspaceThread) => {
    if (busy) return;
    const scope = scopeRef.current;
    setBusy("delete");
    setError(null);
    try {
      await client.remove(item.thread_id, folder);
      if (scopeRef.current !== scope) return;
      setMenuThread(null);
      setOpenTabs((held) => held.filter((id) => id !== item.thread_id));
      if (selectedRef.current === item.thread_id) {
        setSelected(null);
        setRows([]);
        setMembers([]);
      }
      const next = await client.list(folder);
      if (scopeRef.current !== scope) return;
      setThreads(next);
      setLoadedFolder(folder);
    } catch (reason) {
      if (scopeRef.current === scope) setError(errorWords(reason));
    } finally {
      if (scopeRef.current === scope) setBusy(null);
    }
  };

  const older = async () => {
    if (!thread || rows.length === 0 || busy) return;
    const scope = scopeRef.current;
    setBusy("older");
    try {
      const page = await client.events(thread.thread_id, folder, 0, rows[0].id);
      if (scopeRef.current !== scope) return;
      if (page.length) { setRows(page); setHasOlder(page.length === 200); setHistorical(true); }
      else setHasOlder(false);
    } catch (reason) { if (scopeRef.current === scope) setError(errorWords(reason)); }
    finally { if (scopeRef.current === scope) setBusy(null); }
  };

  const newer = async () => {
    if (!thread || busy) return;
    const scope = scopeRef.current;
    setBusy("newer");
    try {
      const page = await client.events(thread.thread_id, folder, rows.at(-1)?.id ?? 0);
      if (scopeRef.current !== scope) return;
      if (page.length === 0 || page.length < 200) {
        const latest = await client.events(thread.thread_id, folder, 0);
        if (scopeRef.current !== scope) return;
        setRows(latest);
        lastId.current = latest.at(-1)?.id ?? 0;
        setHistorical(false);
        setNewerAvailable(false);
        setHasOlder(latest.length === 200);
      } else { setRows(page); setHasOlder(true); }
    } catch (reason) { if (scopeRef.current === scope) setError(errorWords(reason)); }
    finally { if (scopeRef.current === scope) setBusy(null); }
  };

  const showStart = visibleThreads !== null && (creating || !thread);
  // The tabs are the conversations you have open; the history lists every one. Closing a tab never deletes anything.
  const openThreads = openTabs.map((id) => visibleThreads?.find((item) => item.thread_id === id)).filter((item): item is WorkspaceThread => item !== undefined);
  const closeTab = (id: string) => {
    const at = openTabs.indexOf(id);
    const rest = openTabs.filter((item) => item !== id);
    setOpenTabs(rest);
    if (selected === id) { setSelected(rest[Math.min(at, rest.length - 1)] ?? null); setCreating(false); }
  };

  const threadsBar = (
  <div className="wc-tabbar" ref={tabbar}>
    <span className="wc-tabbar-title">Threads</span>
    {visibleThreads === null ? <Skeleton label="Loading conversations…" /> : <>
      <div className="wc-tabs" role="tablist" aria-label="Open conversations">
        {openThreads.map((item) => <span key={item.thread_id} className="wc-tab" data-active={!creating && item.thread_id === thread?.thread_id ? "true" : undefined}>
          <button type="button" role="tab" aria-selected={!creating && item.thread_id === thread?.thread_id} title={item.title} onClick={() => { setSelected(item.thread_id); setCreating(false); setHistoryOpen(false); }}>{item.title}</button>
          <button type="button" className="wc-tab-close" aria-label={`Close ${item.title}`} title="Close this tab. The conversation stays in the history." onClick={() => closeTab(item.thread_id)}><X size={12} aria-hidden="true" /></button>
        </span>)}
      </div>
      <IconButton className="wc-tabbar-action" onClick={() => { setCreating(true); setHistoryOpen(false); }} label="New conversation"><Plus size={15} aria-hidden="true" /></IconButton>
      <IconButton className="wc-tabbar-action" label="Conversation history" hint="All conversations" aria-haspopup="menu" aria-expanded={historyOpen} onClick={() => { setHistoryOpen((open) => !open); setMenuThread(null); }}><History size={15} aria-hidden="true" /></IconButton>
      {historyOpen ? <div className="wc-history" role="menu" aria-label="All conversations" onKeyDown={(event) => { if (event.key === "Escape") { setHistoryOpen(false); setMenuThread(null); } }}>
        {visibleThreads.length === 0 ? <p className="wc-history-empty">No conversations yet.</p> : <ul className="wc-thread-list">{visibleThreads.map((item) => <li key={item.thread_id} className="wc-thread-row">
          <button type="button" role="menuitem" aria-current={!creating && item.thread_id === thread?.thread_id ? "page" : undefined} onClick={() => { setSelected(item.thread_id); setCreating(false); setMenuThread(null); setHistoryOpen(false); }}>{item.title}</button>
          <time className="wc-thread-time" dateTime={new Date(item.created_ms).toISOString()}>{relativeTime(item.created_ms)}</time>
          <button type="button" className="wc-thread-menu" aria-label={`Actions for ${item.title}`} aria-haspopup="menu" aria-expanded={menuThread === item.thread_id} onClick={() => setMenuThread((current) => current === item.thread_id ? null : item.thread_id)}>…</button>
          {menuThread === item.thread_id ? <div className="wc-thread-menu-list" role="menu" aria-label={`Actions for ${item.title}`} onKeyDown={(event) => { if (event.key === "Escape") setMenuThread(null); }}>
            <button type="button" role="menuitem" className="wc-thread-delete" aria-label={`Delete ${item.title}`} disabled={busy !== null} onClick={() => { setMenuThread(null); void removeThread(item); }}><Trash2 size={14} aria-hidden="true" /><span>{busy === "delete" ? "Deleting…" : "Delete thread"}</span></button>
          </div> : null}
        </li>)}</ul>}
      </div> : null}
    </>}
  </div>
  );

  // The command layout's right-hand panes: the open work orders, and the conversation's hand-offs. Which of them are drawn depends on the side panel tab that is open.
  const workOrdersPane = <OpenWork folder={folder} projectId={selectedProjectId} agents={listedAgents} sessions={sessions} client={workOrders} />;
  const handoffsPane = thread && !creating ? <ThreadWorkInspector key={`${folder}\u0000${thread.thread_id}`} folder={folder} threadId={thread.thread_id} members={members} agents={listedAgents} sessions={sessions} showParticipants={false} client={handoffsClient} /> : null;
  const workPanes = workView === "orders" ? workOrdersPane : workView === "handoffs" ? (handoffsPane ?? <p className="wc-empty">Open a conversation to see its hand-offs.</p>) : <>{workOrdersPane}{handoffsPane}</>;
  return <section className={`wc-panel${layout === "command" ? " wc-layout-command" : ""}${layout === "command" && workHost !== undefined ? " wc-hosted" : ""}`} aria-label="Workspace conversations">
    {!folder ? <div className="wc-nofolder" role="status"><p>Open a project folder to start a conversation.</p>{onBringIn ? <Button variant="primary" onClick={onBringIn}>Bring in a folder</Button> : null}</div> : null}
    {error ? <p className="wc-error" role="alert">{error}</p> : null}
    {folder ? <div className="wc-layout" style={layout === "command" ? { "--wc-left": `${columns.left}px`, "--wc-right": `${columns.right}px` } as CSSProperties : undefined}>
      {layout === "command" ? <>
        <aside className="wc-sidebar" aria-label="Threads, agents, worktrees and pull requests">
          <section className="wc-side-section wc-threads" aria-label="Threads">{threadsBar}</section>
          <AgentsList agents={listedAgents} sessions={sessions} selectedId={recipientAgent?.id ?? null} onChoose={thread && !creating && busy === null ? chooseAgent : undefined} onBringIn={onBringIn} />
          <WorkPlaces folder={folder} sessions={sessions} pullRequests={pullRequests} worktrees={worktrees} />
        </aside>
        <ResizeHandle className="wc-handle" label="Resize the left panel" value={columns.left} min={COLUMN_LIMITS.left.min} max={COLUMN_LIMITS.left.max} onChange={sizeColumn("left")} />
      </> : null}
      <div className={`wc-main${showStart ? " is-start" : ""}`}>
        {layout === "command" ? null : threadsBar}
        {thread && !creating ? <>
          <div className="wc-thread-head"><h3>{thread.title}</h3><span>{members.length} {members.length === 1 ? "session" : "sessions"}</span>{findOpen ? <input type="search" className="wc-find" aria-label="Search this conversation" placeholder="Search" autoFocus value={find} onChange={(event) => setFind(event.target.value)} onKeyDown={(event) => { if (event.key === "Escape") { setFind(""); setFindOpen(false); } }} /> : null}<Menu className="wc-thread-menu" label="Conversation options" items={[
            { id: "find", label: findOpen ? "Close search" : "Search this conversation", onSelect: () => { if (findOpen) setFind(""); setFindOpen(!findOpen); } },
            { id: "export", label: "Export as Markdown", disabled: rows.length === 0, onSelect: exportThread }
          ]} />{layout === "command" ? null : <IconButton label="Work & agents" aria-expanded={inspectorOpen} onClick={() => setInspectorOpen((open) => !open)}><PanelRight size={15} aria-hidden="true" /></IconButton>}</div>
          <div className={`wc-thread-content${layout !== "command" && inspectorOpen ? " has-inspector" : ""}`}><div className="wc-thread-primary">
          {hasOlder || historical ? <div className="wc-pager">
            <IconButton label="Earlier messages" onClick={older} disabled={!hasOlder || busy !== null}><ChevronUp size={15} aria-hidden="true" /></IconButton>
            {historical ? <Button onClick={newer} disabled={busy !== null}>{newerAvailable ? "New messages · Next" : "Newer messages"}</Button> : null}
          </div> : null}
          <div className="wc-log" role="log" aria-label="Workspace conversation" aria-live={historical ? "off" : "polite"} tabIndex={0}>
            {rows.length === 0 ? <p className="wc-empty">No messages in this conversation yet.</p> : shownRows.length === 0 ? <p className="wc-empty" role="status">Nothing here matches that search.</p> : null}
            {changedFiles.length > 0 ? <div className="wc-changed" role="group" aria-label="Files changed in this conversation"><span>Files changed:</span>{changedFiles.map((path) => onOpenFile ? <button type="button" key={path} title={path} onClick={() => onOpenFile(path)}>{baseName(path)}</button> : <code key={path} title={path}>{baseName(path)}</code>)}</div> : null}
            {groupRows(shownRows).map((group) => {
              if (group.type === "tools") {
                const first = group.rows[0];
                const who = agentOfSession(first.event.session_id);
                const used = group.rows.map((row) => row.event.kind).filter((kind) => kind.type === "tool_used");
                const names = [...new Set(used.map((kind) => kind.tool))];
                return <article key={first.id} className="wc-message wc-tool"><details><summary>{who} used {used.length === 1 ? `${used[0].tool}${used[0].file ? ` — ${baseName(used[0].file)}` : ""}` : `${used.length} tools: ${names.slice(0, 3).join(", ")}${names.length > 3 ? "…" : ""}`}</summary>
                  <ul className="wc-tool-list">{used.map((kind, index) => <li key={index}><strong>{kind.tool}</strong>{kind.file ? <> <code>{kind.file}</code></> : null}{kind.summary ? <span> {kind.summary}</span> : null}</li>)}</ul></details></article>;
              }
              const row = group.row;
              const kind = row.event.kind;
              const replyAgent = kind.type === "agent_text" ? agentForSession(row.event.session_id) : null;
              const answered = kind.type === "approval_requested" && rows.some((other) => (other.event.kind.type === "approval_answered" || other.event.kind.type === "approval_decided") && other.event.kind.request_id === kind.request_id);
              const text = rowText(row);
              if (text === null) return null;
              const who = whoOf(row);
              const time = timeOf(row.event.at_ms);
              const owner = kind.type === "message_sent" && kind.from === "owner";
              return <article key={row.id} className={`wc-message ${owner ? "wc-message-owner" : ""}`}>
                <span className="wc-avatar" aria-hidden="true">{agentInitials(who.split(" → ")[0] ?? who)}</span>
                <div className="wc-message-body">
                  <div className="wc-message-meta"><strong>{who}</strong>{time ? <time dateTime={time.toISOString()}>{time.toLocaleTimeString()}</time> : null}</div>
                  <p>{text}</p>
                  {kind.type === "approval_requested" && !answered ? <ApprovalWhy client={sessionsClient} sessionId={row.event.session_id} requestId={kind.request_id} tool={kind.tool} /> : null}
                  {kind.type === "approval_requested" && !answered ? <span className="wc-approval">
                    <Button disabled={busy !== null} onClick={() => { void sessionsClient.answer(row.event.session_id, kind.request_id, true).catch((reason) => setError(errorWords(reason))); }}>Allow</Button>
                    <Button disabled={busy !== null} onClick={() => { void sessionsClient.answer(row.event.session_id, kind.request_id, false).catch((reason) => setError(errorWords(reason))); }}>Deny</Button>
                  </span> : null}
                </div>
                <span className="wc-message-actions">
                  {replyAgent && backends.includes(replyAgent.backend) ? <IconButton disabled={busy !== null} label={`Reply to ${replyAgent.name}`} onClick={() => chooseAgent(replyAgent.id)}><Reply size={15} aria-hidden="true" /></IconButton> : null}
                </span>
              </article>;
            })}
          </div>
          <form className="wc-compose" onSubmit={send} onDragOver={(event) => event.preventDefault()} onDrop={(event) => { event.preventDefault(); const dragged = event.dataTransfer.getData(FILE_DRAG_TYPE); if (dragged) { dropFromFiles(dragged); return; } const file = event.dataTransfer.files?.[0]; if (file) attachFile(file); }}>
            <label htmlFor="wc-message">Message</label>
            <textarea id="wc-message" ref={composerRef} value={draft} rows={2} onPaste={(event) => { if ([...event.clipboardData.items].some((item) => item.type.startsWith("image/"))) { event.preventDefault(); setAttachNote("A pasted picture cannot be attached yet: the agents here read text. Save it in the folder and drag it from Files to add its name."); } }} placeholder={`${prompt.replace(/\.{3}$/, "")} (@ picks an agent)`} onChange={(event) => setDrafts((held) => ({ ...held, [key]: event.target.value }))} onKeyDown={(event) => {
              if (event.key !== "Enter" || event.shiftKey) return;
              event.preventDefault();
              if (mention?.kind === "pick" && mentionChoices.length === 1) { putMention(mentionChoices[0].name); return; }
              event.currentTarget.form?.requestSubmit();
            }} />
            {mentionChoices.length > 0 ? <ul className="wc-mentions" role="listbox" aria-label="Agents in this workspace">{mentionChoices.map((agent) => <li key={agent.id} role="presentation"><button type="button" role="option" disabled={busy !== null || !backends.includes(agent.backend)} onClick={() => putMention(agent.name)}>{agent.name}</button></li>)}</ul> : null}
            <input ref={fileInput} type="file" hidden aria-label="Attach a file to the message" onChange={(event) => {
              const file = event.target.files?.[0];
              event.target.value = "";
              if (file) attachFile(file);
            }} />
            {attachNote ? <p className="wc-attach-note" role="status">{attachNote}</p> : null}
            <div className="wc-context">{(context[key] ?? []).length > 0 ? <ul className="wc-chips" aria-label="Context added to the message">{(context[key] ?? []).map((chip) => <li key={chip.id} title={chip.body}><span>{chip.label}</span><button type="button" aria-label={`Remove ${chip.label}`} onClick={() => setContext((held) => ({ ...held, [key]: (held[key] ?? []).filter((item) => item.id !== chip.id) }))}><X size={12} aria-hidden="true" /></button></li>)}</ul> : null}
            {picker ? <div className="wc-picker" role="group" aria-label={picker.kind === "order" ? "Add a work order" : "Add a conversation"}>
              {picker.items === null ? <p>Reading…</p> : picker.items.length === 0 ? <p>{picker.kind === "order" ? "No open work orders to add." : "No other conversations with messages yet."}</p> : <ul>{picker.items.map((item) => <li key={item.id}><button type="button" onClick={() => addChip(item)}>{item.label}</button></li>)}</ul>}
              <Button onClick={() => setPicker(null)}>Close</Button>
            </div> : null}</div>
            {queuedHere.length > 0 ? <ul className="wc-queued" aria-label="Queued messages">{queuedHere.map((item, index) => <li key={`${index}-${item.text}`}><span>Queued: {item.text.length > 80 ? `${item.text.slice(0, 80)}…` : item.text}</span><Button onClick={() => setQueue((held) => ({ ...held, [key]: (held[key] ?? []).filter((_, at) => at !== index) }))}>Remove</Button></li>)}</ul> : null}
            <div className="wc-compose-foot"><Menu className="wc-add" above fromStart label="Add to message" icon={<Plus size={16} aria-hidden="true" />} items={[
                { id: "attach", label: "Attach a file…", onSelect: () => fileInput.current?.click() },
                { id: "changes", label: "Add current changes", onSelect: addChanges },
                { id: "order", label: "Add a work order…", onSelect: () => openPicker("order") },
                { id: "thread", label: "Add a conversation…", onSelect: () => openPicker("thread") },
                { id: "mention", label: "Mention an agent", onSelect: () => { setDrafts((held) => { const text = held[key] ?? ""; return { ...held, [key]: `${text}${text && !/\s$/.test(text) ? " " : ""}@` }; }); composerRef.current?.focus(); } }
              ]} /><span className="wc-meter" role="meter" aria-label="Context used" aria-valuemin={0} aria-valuemax={100} aria-valuenow={usedShare} title={`About ${usedTokens.toLocaleString()} of ${CONTEXT_WINDOW_TOKENS.toLocaleString()} tokens, estimated from text length (about four characters a token). The real window depends on the model.`}><i style={{ width: `${usedShare}%` }} />≈ {tokenWords(usedTokens)} tokens · {usedShare}%</span><span>{recipientSession?.state === "running" && interruptRequestedId === recipientSession.session_id
              ? "Interrupt requested. Your reply is still a draft; send it when this turn ends."
              : (draft.trim() ? sendBlock : null) ?? (recipientSession?.state === "running" ? `Working${workingSince ? ` for ${elapsedWords(Date.now() - workingSince)}` : ""}${recipientSession.model ? ` on ${recipientSession.model}` : ""}. A message you send now is queued until it finishes.` : "")}</span>
              {recipientSession?.state === "running" && interruptRequestedId !== recipientSession.session_id ? <IconButton label="Interrupt to reply" hint={busy === "interrupt" ? "Interrupting…" : "Stops this agent's current turn. The reply remains a draft."} disabled={!draft.trim() || busy !== null} onClick={() => void interruptForReply()}><Square size={14} aria-hidden="true" /></IconButton> : null}
              {recipientSession && (recipientSession.state === "running" || recipientSession.state === "waiting_approval") ? <Button aria-label="Stop this agent's turn" title="Stops this agent's current turn" disabled={busy !== null} onClick={() => void interruptForReply(true)}>Stop</Button> : null}
              <button type="submit" disabled={!draft.trim() || !recipientAgent || busy !== null || !!sendBlock}><span className="wc-send-label">{busy === "send" ? "Sending…" : recipientSession?.state === "running" ? "Queue" : "Send"}</span><Send size={16} aria-hidden="true" /></button></div>
          </form>
          </div>{layout !== "command" && inspectorOpen ? <ThreadWorkInspector key={`${folder}\u0000${thread.thread_id}`} folder={folder} threadId={thread.thread_id} members={members} agents={listedAgents} sessions={sessions} availableBackends={backends} onChooseAgent={chooseAgent} agentSelectionDisabled={busy !== null} client={handoffsClient} /> : null}</div>
        </> : showStart ? <div className="wc-start">
          <p className="wc-empty">No messages in this folder yet.</p>
          <h3 className="sr-only">What would you like to work on?</h3>
          <form onSubmit={create} className="wc-create">
            <label htmlFor="wc-title">New conversation</label>
            <div className="wc-create-row"><textarea id="wc-title" value={title} maxLength={200} rows={1} onChange={(event) => setTitle(event.target.value)} onKeyDown={(event) => { if (event.key === "Enter" && !event.shiftKey) { event.preventDefault(); event.currentTarget.form?.requestSubmit(); } }} placeholder={prompt} autoFocus={creating} />
              <button type="submit" disabled={!title.trim() || busy !== null}><span className="wc-send-label">{busy === "create" ? "Creating…" : "Create"}</span><Send size={16} aria-hidden="true" /></button></div>
          </form>
          {creating && thread ? <Button variant="quiet" className="wc-start-cancel" onClick={() => setCreating(false)}>Back to conversation</Button> : null}
        </div> : <p className="wc-empty" role="status">Opening conversations…</p>}
      </div>
      {layout === "command" ? (workHost === undefined ? <>
        <ResizeHandle className="wc-handle" label="Resize the right panel" value={columns.right} min={COLUMN_LIMITS.right.min} max={COLUMN_LIMITS.right.max} onChange={sizeColumn("right")} reverse />
        <div className="wc-right">{workPanes}</div>
      </> : workHost ? createPortal(<div className="wc-right">{workPanes}</div>, workHost) : null) : null}
    </div> : null}
  </section>;
}
