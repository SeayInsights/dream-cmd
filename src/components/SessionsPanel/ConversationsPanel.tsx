import { useEffect, useRef, useState, type FormEvent } from "react";
import { ChevronUp, PanelRight, Send, Square, Trash2 } from "lucide-react";
import { AGENT_IMAGE_EVENT, agentImageOf, agentInitials, readAgentImageFile, saveAgentImage } from "../AgentsPanel/agentImage";
import { AGENT_DRAFT_EVENT, type AgentDraftDetail } from "../AgentsPanel/choices";
import type { AgentsClient, Agent } from "../AgentsPanel/agents";
import type { HandoffsClient } from "../AgentsPanel/handoffs";
import { tauriAgentsClient } from "../AgentsPanel/tauriAgents";
import type { SessionsClient, SessionSummary } from "./sessions";
import { SessionCallError } from "./sessions";
import { tauriSessionsClient } from "./tauriSessions";
import { tauriThreadsClient } from "./tauriThreads";
import type { ThreadEvent, ThreadMember, ThreadsClient, WorkspaceThread } from "./threads";
import { addressDraft, findMention, insertMention, mentionMatches, messageTarget } from "./address";
import { ThreadWorkInspector } from "./ThreadWorkInspector";
import type { PullRequestClient, PullRequestDetail } from "./pullRequests";
import { tauriPullRequestClient } from "./tauriPullRequests";
import { tauriWorkOrderGraphClient } from "../TasksPanel/tauriWorkOrders";
import { agentLine, agentsOnFolder, workIsComplete } from "../TasksPanel/workProgress";
import type { GraphWorkOrder, WorkOrderGraph, WorkOrderGraphClient } from "../TasksPanel/workOrderGraph";
import "./ConversationsPanel.css";

const sameFolder = (cwd: string, folder: string) => {
  const left = cwd.replace(/\\/g, "/").replace(/\/+$/, "").toLowerCase();
  const right = folder.replace(/\\/g, "/").replace(/\/+$/, "").toLowerCase();
  return right !== "" && (left === right || left.startsWith(`${right}/`));
};

const errorWords = (error: unknown) => error instanceof SessionCallError ? `${error.message} (${error.code})` : error instanceof Error ? error.message : String(error);
const draftKey = (folder: string, threadId: string) => `${folder}\u0000${threadId}`;
const timeOf = (at: number) => {
  const date = new Date(at);
  return Number.isNaN(date.valueOf()) ? null : date;
};
const relativeTime = (at: number) => {
  const date = timeOf(at);
  if (!date) return "";
  const minutes = Math.round((Date.now() - date.getTime()) / 60000);
  if (minutes < 1) return "just now";
  if (minutes < 60) return `${minutes}m ago`;
  const hours = Math.round(minutes / 60);
  if (hours < 24) return `${hours}h ago`;
  const days = Math.round(hours / 24);
  if (days < 7) return `${days}d ago`;
  return date.toLocaleDateString();
};

export interface ConversationsPanelProps {
  folder: string;
  client?: ThreadsClient;
  sessionsClient?: SessionsClient;
  agentsClient?: AgentsClient;
  handoffsClient?: HandoffsClient;
  projects?: { id: string; name: string }[];
  selectedProjectId?: string;
  onSelectProject?: (id: string) => void;
  layout?: "command" | "zen" | "workspace";
  prompt?: string;
  /** Open pull requests for this folder. Tests pass a stand-in. */
  pullRequests?: PullRequestClient;
  /** Open work orders for the selected project. Tests pass a stand-in. */
  workOrders?: WorkOrderGraphClient;
  /** Opens the template library from the command context, outside the message window. */
  onBringIn?: () => void;
  /** A thread the owner picked from search. The same id can be asked for again. */
  requestedThread?: { id: string; nonce: number } | null;
  /** Advances when an agent is saved, so this panel reads the provider again. */
  agentsVersion?: number;
}

/** Open GitHub pull requests for the folder that is open, and the one the operator chooses to read. */
function PullRequests({ folder, client }: { folder: string; client?: PullRequestClient }) {
  const desktop = typeof window !== "undefined" && "__TAURI_INTERNALS__" in window;
  const reader = client ?? (desktop ? tauriPullRequestClient : null);
  const [loaded, setLoaded] = useState<{ folder: string; rows: Awaited<ReturnType<PullRequestClient["list"]>>; error: string | null } | null>(null);
  const [selected, setSelected] = useState<number | null>(null);
  const [detail, setDetail] = useState<{ folder: string; number: number; item: PullRequestDetail | null; error: string | null } | null>(null);
  useEffect(() => {
    if (!reader) return;
    let active = true;
    setLoaded(null);
    setSelected(null);
    setDetail(null);
    reader.list(folder).then(
      (rows) => { if (active) setLoaded({ folder, rows, error: null }); },
      (error) => { if (active) setLoaded({ folder, rows: [], error: error instanceof Error ? error.message : String(error) }); }
    );
    return () => { active = false; };
  }, [reader, folder]);
  useEffect(() => {
    if (!reader || selected === null) return;
    let active = true;
    const number = selected;
    setDetail(null);
    reader.read(folder, number).then(
      (item) => { if (active) setDetail({ folder, number, item, error: null }); },
      (error) => { if (active) setDetail({ folder, number, item: null, error: error instanceof Error ? error.message : String(error) }); }
    );
    return () => { active = false; };
  }, [reader, folder, selected]);
  const current = loaded?.folder === folder ? loaded : null;
  const shown = detail?.folder === folder && detail.number === selected ? detail : null;
  return <section className="wc-pr-pane" aria-label="Pull requests">
    <div className="wc-sidebar-head"><span>Pull requests</span></div>
    {!reader ? <p className="wc-empty">Pull requests are read from the folder in the desktop app.</p>
      : current === null ? <p role="status">Loading pull requests…</p>
        : current.error ? <p className="wc-error" role="alert">{current.error}</p>
          : current.rows.length === 0 ? <p className="wc-empty">No open pull requests for this folder.</p>
            : <ul className="wc-pr-list">{current.rows.map((row) => <li key={row.number}>
              <button type="button" aria-pressed={selected === row.number} aria-label={`View pull request ${row.number}: ${row.title}`} onClick={() => setSelected((current) => current === row.number ? null : row.number)}>
                <strong>#{row.number} {row.title}</strong>
                <span>{row.head} → {row.base}</span>
              </button>
            </li>)}</ul>}
    {selected !== null ? <article className="wc-pr-detail" aria-label={`Pull request ${selected}`}>
      {shown === null ? <p role="status">Loading pull request…</p>
        : shown.error ? <p className="wc-error" role="alert">{shown.error}</p>
          : shown.item ? <>
            <h3>#{shown.item.number} {shown.item.title}</h3>
            <p>{shown.item.head} → {shown.item.base} · +{shown.item.additions} −{shown.item.deletions}</p>
            {shown.item.body ? <p className="wc-pr-body">{shown.item.body}</p> : null}
            {shown.item.files.length ? <ul>{shown.item.files.map((file) => <li key={file.path}>{file.path} <span>+{file.additions} −{file.deletions}</span></li>)}</ul> : <p className="wc-empty">No files listed.</p>}
            {shown.item.url ? <p className="wc-pr-url">{shown.item.url}</p> : null}
          </> : null}
    </article> : null}
  </section>;
}

function AgentFace({ agent }: { agent: Agent }) {
  const [image, setImage] = useState<string | null>(() => agentImageOf(agent.id));
  const [note, setNote] = useState<string | null>(null);
  const input = useRef<HTMLInputElement>(null);
  const initials = agentInitials(agent.name);
  useEffect(() => {
    const sync = () => setImage(agentImageOf(agent.id));
    sync();
    window.addEventListener(AGENT_IMAGE_EVENT, sync);
    return () => window.removeEventListener(AGENT_IMAGE_EVENT, sync);
  }, [agent.id]);
  const choose = (file: File | null) => {
    if (!file) return;
    void readAgentImageFile(file).then((value) => {
      try { saveAgentImage(agent.id, value); } catch { setNote("This image could not be saved on this computer."); return; }
      setImage(value);
      setNote(null);
    }).catch((error) => setNote(error instanceof Error ? error.message : "Use an image under 80 KB."));
  };
  return <div className="wc-agent-card">
    {image ? <img src={image} alt="" /> : <span className="wc-agent-initials" aria-hidden="true">{initials}</span>}
    <span className="wc-agent-copy"><strong>{agent.name}</strong><span>{agent.backend}{agent.model ? ` · ${agent.model}` : ""}</span></span>
    <span className="wc-agent-actions">
      <button type="button" onClick={() => input.current?.click()}>{image ? "Change image" : "Add image"}</button>
      {image ? <button type="button" onClick={() => { try { saveAgentImage(agent.id, null); } catch { setNote("This image could not be saved on this computer."); return; } setImage(null); }}>Remove image</button> : null}
    </span>
    {note ? <p className="wc-empty">{note}</p> : null}
    <input ref={input} type="file" hidden accept="image/*" aria-label={`Image for ${agent.name}`} onChange={(event) => { choose(event.target.files?.[0] ?? null); event.target.value = ""; }} />
  </div>;
}

/** Open work orders for the selected project, and the sessions editing this folder. A session is not stored on a work order. */
function OpenWork({ folder, projectId, agents, sessions, client }: { folder: string; projectId?: string; agents: Agent[]; sessions: SessionSummary[]; client?: WorkOrderGraphClient }) {
  const desktop = typeof window !== "undefined" && "__TAURI_INTERNALS__" in window;
  const reader = client ?? (desktop ? tauriWorkOrderGraphClient : null);
  const [loaded, setLoaded] = useState<{ projectId: string; graph: WorkOrderGraph | null; error: string | null } | null>(null);
  const [selected, setSelected] = useState<string | null>(null);
  const [sessionId, setSessionId] = useState<string | null>(null);
  const [pulsed, setPulsed] = useState<string | null>(null);
  const [showAll, setShowAll] = useState(false);
  useEffect(() => {
    if (!reader || !projectId) return;
    let active = true;
    setLoaded(null);
    setSelected(null);
    reader.graph(projectId).then(
      (graph) => {
        if (!active) return;
        setLoaded({ projectId, graph, error: null });
        let saved: string | null = null;
        try { saved = window.localStorage.getItem(`dream-command.open-work:${projectId}`); } catch { saved = null; }
        if (saved && graph.workOrders.some((item) => item.id === saved)) setSelected(saved);
      },
      (error) => { if (active) setLoaded({ projectId, graph: null, error: error instanceof Error ? error.message : String(error) }); }
    );
    return () => { active = false; };
  }, [reader, projectId]);
  const live = sessions.filter((session) => session.state !== "ended" && sameFolder(session.cwd, folder));
  const orders = loaded?.projectId === projectId ? loaded : null;
  const graph = orders?.graph ?? null;
  const order = graph?.workOrders.find((item) => item.id === selected) ?? null;
  const session = live.find((item) => item.session_id === sessionId) ?? null;
  const titleOf = (id: string) => graph?.workOrders.find((item) => item.id === id)?.title
    ?? graph?.closedWorkOrders?.find((item) => item.id === id)?.title
    ?? graph?.referenced.find((item) => item.id === id)?.title
    ?? id;
  const listed = graph?.workOrders.slice(0, 40) ?? [];
  const shownOrders = showAll || listed.length <= 6 ? listed : listed.slice(0, 6).concat(listed.slice(6).filter((item) => item.id === selected));
  const working = agentsOnFolder(live, agents, folder);
  const progressCount = listed.filter((item) => item.status === "in_progress").length;
  return <section className="wc-pr-pane" aria-label="Open work">
    <div className="wc-sidebar-head"><span>Open work</span></div>
    {!projectId ? <p className="wc-empty">Choose a Dream Studio project to see its open work orders.</p>
      : !reader ? <p className="wc-empty">Work orders are read in the desktop app.</p>
        : orders === null ? <p role="status">Loading work orders…</p>
          : orders.error ? <p className="wc-error" role="alert">{orders.error}</p>
            : !graph || listed.length === 0 ? <p className="wc-empty">No open work orders for this project.</p>
              : <ul className="wc-pr-list">{shownOrders.map((item) => <li key={item.id}>
                <button type="button" className={pulsed === item.id ? "is-pulse" : undefined} aria-pressed={selected === item.id} aria-label={`View work order ${item.title}`} onAnimationEnd={() => setPulsed((current) => current === item.id ? null : current)} onClick={() => {
                  setSessionId(null);
                  setPulsed(item.id);
                  setSelected((current) => {
                    const next = current === item.id ? null : item.id;
                    try {
                      if (projectId) {
                        if (next) window.localStorage.setItem(`dream-command.open-work:${projectId}`, next);
                        else window.localStorage.removeItem(`dream-command.open-work:${projectId}`);
                      }
                    } catch { /* the choice lasts for this window */ }
                    return next;
                  });
                }}>
                  <strong>{item.title}</strong>
                  <span>{item.status}{item.status === "in_progress" ? ` · ${agentLine(working, progressCount === 1) ?? "No agent is editing this folder"}` : ""}{item.status === "in_progress" && !workIsComplete((graph?.tasks ?? []).filter((task) => task.workOrderId === item.id)) ? " · Held" : ""}</span>
                </button>
                {order && graph && selected === item.id ? <WorkOrderDetail order={order} graph={graph} titleOf={titleOf} working={item.status === "in_progress" ? agentLine(working, progressCount === 1) : null} /> : null}
              </li>)}
              {listed.length > 6 && !showAll ? <li><button type="button" onClick={() => setShowAll(true)}>Show the rest</button></li> : null}
              </ul>}
    <div className="wc-sidebar-head"><span>Working now</span></div>
    {live.length === 0 ? <p className="wc-empty">No live session is editing this folder.</p> : <ul className="wc-pr-list">{live.map((item) => {
      const agent = agents.find((known) => known.id === item.agent_id);
      const directory = item.cwd.replace(/\\/g, "/");
      const root = folder.replace(/\\/g, "/").replace(/\/+$/, "");
      const where = directory.toLowerCase() === root.toLowerCase() ? "Project folder" : directory.slice(root.length).replace(/^\//, "");
      const name = agent?.name ?? item.backend;
      return <li key={item.session_id}>
        <button type="button" className={pulsed === item.session_id ? "is-pulse" : undefined} aria-pressed={sessionId === item.session_id} aria-label={`View session ${name}`} onAnimationEnd={() => setPulsed((current) => current === item.session_id ? null : current)} onClick={() => { setSessionId((current) => current === item.session_id ? null : item.session_id); setSelected(null); setPulsed(item.session_id); try { if (projectId) window.localStorage.removeItem(`dream-command.open-work:${projectId}`); } catch { /* the choice lasts for this window */ } }}>
          <strong>{name}</strong>
          <span>{item.state} · {where}</span>
        </button>
        {session && sessionId === item.session_id ? <article className="wc-pr-detail" aria-label={`Session ${name}`}>
          <h3>{name}</h3>
          <p>{item.state} · {item.backend}</p>
          <p>{item.cwd}</p>
        </article> : null}
      </li>;
    })}</ul>}
    <p className="wc-empty">A session's directory is where it is editing. The app does not store which work order that session was started for.</p>
  </section>;
}

function WorkOrderDetail({ order, graph, titleOf, working }: { order: GraphWorkOrder; graph: WorkOrderGraph; titleOf: (id: string) => string; working: string | null }) {
  const milestone = graph.milestones.find((item) => item.id === order.milestoneId);
  const tasks = (graph.tasks ?? []).filter((item) => item.workOrderId === order.id);
  const held = order.status === "in_progress" && !workIsComplete(tasks);
  return <article className="wc-pr-detail" aria-label={`Work order ${order.title}`}>
    <h3>{order.title}</h3>
    <p>{order.status}{order.workOrderType ? ` · ${order.workOrderType}` : ""}</p>
    {order.status === "in_progress" ? <p>{working ?? "No agent is editing this folder."}</p> : null}
    {held ? <p>Held until every task is finished. It cannot move to review.</p> : null}
    <p>{milestone ? milestone.title : "No milestone is stored for this work order."}</p>
    {order.blockReason ? <p>{order.blockReason}</p> : null}
    {order.dependsOn.length ? <ul>{order.dependsOn.map((id) => <li key={id}>{titleOf(id)}</li>)}</ul> : <p>No dependencies are stored.</p>}
    {tasks.length ? <ul>{tasks.map((task) => <li key={task.id}>{task.title} · {task.status}</li>)}</ul> : <p>No tasks are stored on this work order.</p>}
    {order.updatedAt ? <p>Updated {order.updatedAt}</p> : null}
  </article>;
}

/** Real agents and sessions for this folder. Empty sections stay empty; nothing here is a sample. */
function CommandContext({ agents, onBringIn }: { agents: Agent[]; onBringIn?: () => void }) {
  return <aside className="tw-inspector wc-command-context" aria-label="Command context">
    <div className="tw-section">
      <h4>Registered agents</h4>
      {agents.length === 0 ? <p className="tw-muted">No agents are registered in this folder. {onBringIn ? <button type="button" className="wc-next" onClick={onBringIn}>Bring in a folder</button> : null}</p> : <ul className="wc-agent-cards">
        {agents.map((agent) => <li key={agent.id}><AgentFace agent={agent} /></li>)}
      </ul>}
    </div>
  </aside>;
}

/** A workspace thread is one view over several existing supervisor sessions. */
export function ConversationsPanel({ folder, client = tauriThreadsClient, sessionsClient = tauriSessionsClient, agentsClient = tauriAgentsClient, handoffsClient, selectedProjectId, layout = "workspace", prompt = "Message Dream Command...", pullRequests, workOrders, onBringIn, requestedThread = null, agentsVersion = 0 }: ConversationsPanelProps) {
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
  const [title, setTitle] = useState("");
  const [drafts, setDrafts] = useState<Record<string, string>>({});
  const [busy, setBusy] = useState<"create" | "send" | "interrupt" | "older" | "newer" | "delete" | null>(null);
  const [menuThread, setMenuThread] = useState<string | null>(null);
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
    ?? (recipientSession?.state === "running" ? "This agent is working. Write your reply, then interrupt its turn or wait until it finishes."
      : recipientSession?.state === "waiting_approval" ? "This agent needs an approval in Individual sessions."
        : recipientAgent && !backends.includes(recipientAgent.backend) ? `${recipientAgent.backend} is unavailable on this machine.` : null);
  const mentionChoices = mention?.kind === "pick" ? mentionMatches(listedAgents, mention.query) : [];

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
        setSelected(threadList[0]?.thread_id ?? null);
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
      const made = await client.create(cwd, title.trim());
      if (scopeRef.current !== scope || folderRef.current !== cwd) return;
      setThreads((held) => [made, ...(held ?? [])]);
      setSelected(made.thread_id);
      setCreating(false);
      setTitle("");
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
    setBusy("send");
    setError(null);
    try {
      await client.send(id, cwd, recipientAgent.id, text);
      if (scopeRef.current === scope) setDrafts((held) => held[draftKey(cwd, id)]?.trim() === text ? { ...held, [draftKey(cwd, id)]: "" } : held);
      await refreshAfterAction(id, cwd, scope);
    } catch (reason) { if (scopeRef.current === scope && folderRef.current === cwd) setError(errorWords(reason)); }
    finally { if (scopeRef.current === scope && folderRef.current === cwd) setBusy(null); }
  };

  const interruptForReply = async () => {
    if (!thread || !recipientSession || recipientSession.state !== "running" || !draft.trim() || busy) return;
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

  const removeThread = async (item: WorkspaceThread) => {
    if (busy) return;
    const scope = scopeRef.current;
    setBusy("delete");
    setError(null);
    try {
      await client.remove(item.thread_id, folder);
      if (scopeRef.current !== scope) return;
      setMenuThread(null);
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

  return <section className={`wc-panel${layout === "zen" ? " wc-layout-zen" : ""}${layout === "command" ? " wc-layout-command" : ""}`} aria-label="Workspace conversations">
    <header className="wc-head">
      <span className="wc-folder" title={folder}>{folder || "No folder open"}</span>
    </header>
    {!folder ? <p role="status">Open a project folder to start a conversation.</p> : null}
    {error ? <p className="wc-error" role="alert">{error}</p> : null}
    {folder ? <div className="wc-layout">
      <aside className="wc-sidebar" aria-label="Conversation threads">
        <div className="wc-sidebar-head"><span>Threads</span><button type="button" onClick={() => setCreating(true)} aria-label="New conversation" title="New conversation"><span aria-hidden="true">+</span><span className="wc-new-label"> New thread</span></button></div>
        {visibleThreads === null ? <p role="status">Loading conversations…</p> :
          <ul className="wc-thread-list">{visibleThreads.map((item) => <li key={item.thread_id} className="wc-thread-row">
            <button type="button" aria-current={!creating && item.thread_id === thread?.thread_id ? "page" : undefined} onClick={() => { setSelected(item.thread_id); setCreating(false); setMenuThread(null); }}>{item.title}</button>
            <time className="wc-thread-time" dateTime={new Date(item.created_ms).toISOString()}>{relativeTime(item.created_ms)}</time>
            <button type="button" className="wc-thread-menu" aria-label={`Actions for ${item.title}`} aria-expanded={menuThread === item.thread_id} onClick={() => setMenuThread((current) => current === item.thread_id ? null : item.thread_id)}>…</button>
            <button type="button" className="wc-thread-delete icon-button" aria-label={`Delete ${item.title}`} title={busy === "delete" ? "Deleting…" : `Delete ${item.title}`} disabled={busy !== null} onClick={() => removeThread(item)}><Trash2 size={14} aria-hidden="true" /></button>
          </li>)}</ul>}
        {layout === "command" ? <OpenWork folder={folder} projectId={selectedProjectId} agents={listedAgents} sessions={sessions} client={workOrders} /> : null}
        {layout === "command" ? <PullRequests folder={folder} client={pullRequests} /> : null}
      </aside>
      <div className={`wc-main${showStart ? " is-start" : ""}`}>
        {thread && !creating ? <>
          <div className="wc-thread-head"><h3>{thread.title}</h3><span>{members.length} {members.length === 1 ? "session" : "sessions"}</span>{layout === "command" ? null : <button type="button" className="icon-button" aria-label="Work & agents" title="Work & agents" aria-expanded={inspectorOpen} onClick={() => setInspectorOpen((open) => !open)}><PanelRight size={15} aria-hidden="true" /></button>}</div>
          <div className={`wc-thread-content${layout !== "command" && inspectorOpen ? " has-inspector" : ""}`}><div className="wc-thread-primary">
          {hasOlder || historical ? <div className="wc-pager">
            <button type="button" className="icon-button" aria-label="Earlier messages" title="Earlier messages" onClick={older} disabled={!hasOlder || busy !== null}><ChevronUp size={15} aria-hidden="true" /></button>
            {historical ? <button type="button" onClick={newer} disabled={busy !== null}>{newerAvailable ? "New messages · Next" : "Newer messages"}</button> : null}
          </div> : null}
          <div className="wc-log" role="log" aria-label="Workspace conversation" aria-live={historical ? "off" : "polite"} tabIndex={0}>
            {rows.length === 0 ? <p className="wc-empty">No messages in this conversation yet.</p> : null}
            {rows.map((row) => {
              const kind = row.event.kind;
              const agent = agentOfSession(row.event.session_id);
              const replyAgent = kind.type === "agent_text" ? agentForSession(row.event.session_id) : null;
              const answered = kind.type === "approval_requested" && rows.some((other) => (other.event.kind.type === "approval_answered" || other.event.kind.type === "approval_decided") && other.event.kind.request_id === kind.request_id);
              const text = kind.type === "message_sent" ? kind.text : kind.type === "agent_text" ? kind.text
                : kind.type === "approval_requested" ? `${agent} asks to use ${kind.tool}.${kind.detail ? ` ${kind.detail}` : ""}`
                  : kind.type === "backend_failed" ? `${agent} stopped: ${kind.reason}` : null;
              if (text === null) return null;
              const who = kind.type === "message_sent" ? (kind.from === "owner" ? `You → ${agent}` : `${kind.from} → ${agent}`) : agent;
              const time = timeOf(row.event.at_ms);
              return <article key={row.id} className={`wc-message ${kind.type === "message_sent" && kind.from === "owner" ? "wc-message-owner" : ""}`}>
                <div className="wc-message-meta"><strong>{who}</strong><span className="wc-message-actions">{time ? <time dateTime={time.toISOString()}>{time.toLocaleTimeString()}</time> : null}{replyAgent && backends.includes(replyAgent.backend) ? <button type="button" disabled={busy !== null} onClick={() => chooseAgent(replyAgent.id)}>Reply to {replyAgent.name}</button> : null}</span></div>
                <p>{text}</p>
                {kind.type === "approval_requested" && !answered ? <span className="wc-approval">
                  <button type="button" disabled={busy !== null} onClick={() => { void sessionsClient.answer(row.event.session_id, kind.request_id, true).catch((reason) => setError(errorWords(reason))); }}>Allow</button>
                  <button type="button" disabled={busy !== null} onClick={() => { void sessionsClient.answer(row.event.session_id, kind.request_id, false).catch((reason) => setError(errorWords(reason))); }}>Deny</button>
                </span> : null}
              </article>;
            })}
          </div>
          <form className="wc-compose" onSubmit={send}>
            <label htmlFor="wc-message">Message</label>
            <textarea id="wc-message" ref={composerRef} value={draft} rows={2} placeholder={prompt} onChange={(event) => setDrafts((held) => ({ ...held, [key]: event.target.value }))} onKeyDown={(event) => {
              if (event.key !== "Enter" || event.shiftKey) return;
              event.preventDefault();
              if (mention?.kind === "pick" && mentionChoices.length === 1) { putMention(mentionChoices[0].name); return; }
              event.currentTarget.form?.requestSubmit();
            }} />
            {mentionChoices.length > 0 ? <ul className="wc-mentions" role="listbox" aria-label="Agents in this workspace">{mentionChoices.map((agent) => <li key={agent.id} role="presentation"><button type="button" role="option" disabled={busy !== null || !backends.includes(agent.backend)} onClick={() => putMention(agent.name)}>{agent.name}</button></li>)}</ul> : null}
            <label className="wc-attach-file">Attach a file
              <input type="file" aria-label="Attach a file to the message" onChange={(event) => {
                const file = event.target.files?.[0];
                event.target.value = "";
                if (!file) return;
                if (file.size > 100_000) { setError("That file is too large to attach to the message."); return; }
                void file.text().then((body) => {
                  if (body.includes("\u0000")) { setError("That file is not text."); return; }
                  const block = `\n\n[file: ${file.name}]\n${body.slice(0, 2_000)}`;
                  setDrafts((held) => ({ ...held, [key]: `${held[key] ?? ""}${block}` }));
                  setError(null);
                });
              }} />
            </label>
            <div className="wc-compose-foot"><span>{recipientSession?.state === "running" && interruptRequestedId === recipientSession.session_id
              ? "Interrupt requested. Your reply is still a draft; send it when this turn ends."
              : sendBlock ?? (recipientSession?.state === "suspended" ? `Sending to ${recipientAgent?.name ?? "this agent"}. Its session will resume when you send.` : recipientAgent ? (mention?.kind === "agent" ? `Sending to ${recipientAgent.name}.` : `Sending to ${recipientAgent.name}. Type @ to reach another agent.`) : "")}</span>
              {recipientSession?.state === "running" && interruptRequestedId !== recipientSession.session_id ? <button type="button" className="icon-button" aria-label="Interrupt to reply" title={busy === "interrupt" ? "Interrupting…" : "Stops this agent's current turn. The reply remains a draft."} disabled={!draft.trim() || busy !== null} onClick={interruptForReply}><Square size={14} aria-hidden="true" /></button> : null}
              <button type="submit" disabled={!draft.trim() || !recipientAgent || busy !== null || !!sendBlock}><span className="wc-send-label">{busy === "send" ? "Sending…" : "Send"}</span><Send size={16} aria-hidden="true" /></button></div>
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
          {creating && thread ? <button className="wc-start-cancel" type="button" onClick={() => setCreating(false)}>Back to conversation</button> : null}
        </div> : <p className="wc-empty" role="status">Opening conversations…</p>}
      </div>
      {layout === "command" ? (thread && !creating ? <ThreadWorkInspector key={`${folder}\u0000${thread.thread_id}`} folder={folder} threadId={thread.thread_id} members={members} agents={listedAgents} sessions={sessions} availableBackends={backends} onChooseAgent={chooseAgent} agentSelectionDisabled={busy !== null} client={handoffsClient} /> : <CommandContext agents={listedAgents} onBringIn={onBringIn} />) : null}
    </div> : null}
  </section>;
}
