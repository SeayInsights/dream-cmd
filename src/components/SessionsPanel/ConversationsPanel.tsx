import { useEffect, useRef, useState, type FormEvent } from "react";
import type { AgentsClient, Agent } from "../AgentsPanel/agents";
import type { HandoffsClient } from "../AgentsPanel/handoffs";
import { tauriAgentsClient } from "../AgentsPanel/tauriAgents";
import type { SessionsClient, SessionSummary } from "./sessions";
import { SessionCallError } from "./sessions";
import { tauriSessionsClient } from "./tauriSessions";
import { tauriThreadsClient } from "./tauriThreads";
import type { ThreadEvent, ThreadMember, ThreadsClient, WorkspaceThread } from "./threads";
import { ThreadWorkInspector } from "./ThreadWorkInspector";
import "./ConversationsPanel.css";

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
}

/** Real agents and sessions for this folder. Empty sections stay empty; nothing here is a sample. */
function CommandContext({ agents, sessions, folder }: { agents: Agent[]; sessions: SessionSummary[]; folder: string }) {
  const live = sessions.filter((session) => session.cwd === folder && session.state !== "ended");
  return <aside className="tw-inspector wc-command-context" aria-label="Command context">
    <div className="tw-section">
      <h4>Registered agents</h4>
      {agents.length === 0 ? <p className="tw-muted">No agents are registered in this folder.</p> : <ul className="tw-participants">
        {agents.map((agent) => <li key={agent.id}><strong>{agent.name}</strong><span>{agent.backend}{agent.model ? ` · ${agent.model}` : ""}</span></li>)}
      </ul>}
    </div>
    <div className="tw-section">
      <h4>Sessions in this folder</h4>
      {live.length === 0 ? <p className="tw-muted">No live sessions in this folder.</p> : <ul className="tw-participants">
        {live.map((session) => {
          const agent = agents.find((item) => item.id === session.agent_id);
          return <li key={session.session_id}><strong>{agent?.name ?? session.backend}</strong><span>{session.state}</span></li>;
        })}
      </ul>}
    </div>
    <div className="tw-section">
      <h4>Linked work</h4>
      <p className="tw-muted">Not recorded until a conversation is open.</p>
    </div>
  </aside>;
}

/** A workspace thread is one view over several existing supervisor sessions. */
export function ConversationsPanel({ folder, client = tauriThreadsClient, sessionsClient = tauriSessionsClient, agentsClient = tauriAgentsClient, handoffsClient, layout = "workspace", prompt = "Message Dream Command..." }: ConversationsPanelProps) {
  const [threads, setThreads] = useState<WorkspaceThread[] | null>(null);
  const [loadedFolder, setLoadedFolder] = useState("");
  const [selected, setSelected] = useState<string | null>(null);
  const [creating, setCreating] = useState(false);
  const [agents, setAgents] = useState<Agent[]>([]);
  const [sessions, setSessions] = useState<SessionSummary[]>([]);
  const [backends, setBackends] = useState<string[]>([]);
  const [members, setMembers] = useState<ThreadMember[]>([]);
  const [rows, setRows] = useState<ThreadEvent[]>([]);
  const [recipient, setRecipient] = useState("");
  const [attachChoice, setAttachChoice] = useState("");
  const [title, setTitle] = useState("");
  const [drafts, setDrafts] = useState<Record<string, string>>({});
  const [busy, setBusy] = useState<"create" | "send" | "interrupt" | "attach" | "older" | "newer" | "delete" | null>(null);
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
  const thread = visibleThreads?.find((item) => item.thread_id === selected) ?? null;
  const key = thread ? draftKey(folder, thread.thread_id) : "";
  const draft = drafts[key] ?? "";
  const memberIds = new Set(members.map((member) => member.session_id));
  const sessionById = new Map(sessions.map((session) => [session.session_id, session]));
  const agentById = new Map(agents.map((agent) => [agent.id, agent]));
  const agentForSession = (sessionId: string) => {
    if (!memberIds.has(sessionId)) return null;
    const id = sessionById.get(sessionId)?.agent_id;
    return id ? agentById.get(id) ?? null : null;
  };
  const agentOfSession = (sessionId: string) => {
    const id = sessionById.get(sessionId)?.agent_id;
    return (id ? agentById.get(id)?.name : null) ?? sessionById.get(sessionId)?.backend ?? "Agent";
  };
  const recipientAgent = agents.find((agent) => agent.id === recipient) ?? null;
  const recipientSession = [...sessions].reverse().find((session) => session.agent_id === recipient && memberIds.has(session.session_id) && session.state !== "ended") ?? null;
  const sendBlock = recipientSession?.state === "running" ? "This agent is working. Write your reply, then interrupt its turn or wait until it finishes."
    : recipientSession?.state === "waiting_approval" ? "This agent needs an approval in Individual sessions."
      : recipientAgent && !backends.includes(recipientAgent.backend) ? `${recipientAgent.backend} is unavailable on this machine.` : null;

  const chooseAgent = (agentId: string) => {
    if (busy || !agentById.has(agentId)) return;
    setRecipient(agentId);
    composerRef.current?.focus();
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
    setRecipient("");
    setInterruptRequestedId(null);
    setAttachChoice("");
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
    setRecipient("");
    setInterruptRequestedId(null);
    setAttachChoice("");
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
    if (!thread || !recipient || !draft.trim() || busy || sendBlock) return;
    const id = thread.thread_id;
    const cwd = folder;
    const scope = scopeRef.current;
    const text = draft.trim();
    setBusy("send");
    setError(null);
    try {
      await client.send(id, cwd, recipient, text);
      if (scopeRef.current === scope) setDrafts((held) => held[draftKey(cwd, id)]?.trim() === text ? { ...held, [draftKey(cwd, id)]: "" } : held);
      await refreshAfterAction(id, cwd, scope);
    } catch (reason) { if (scopeRef.current === scope && folderRef.current === cwd) setError(errorWords(reason)); }
    finally { if (scopeRef.current === scope && folderRef.current === cwd) setBusy(null); }
  };

  const attach = async () => {
    if (!thread || !attachChoice || busy) return;
    const id = thread.thread_id;
    const cwd = folder;
    const scope = scopeRef.current;
    setBusy("attach");
    setError(null);
    try {
      await client.attach(id, cwd, attachChoice);
      await refreshAfterAction(id, cwd, scope);
      if (scopeRef.current === scope && folderRef.current === cwd) setAttachChoice("");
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

  const attachable = sessions.filter((session) => session.cwd === folder && session.state !== "ended" && !memberIds.has(session.session_id));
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
            <button type="button" className="wc-thread-delete" aria-label={`Delete ${item.title}`} disabled={busy !== null} onClick={() => removeThread(item)}>{busy === "delete" ? "Deleting…" : "Delete"}</button>
          </li>)}</ul>}
      </aside>
      <div className={`wc-main${showStart ? " is-start" : ""}`}>
        {thread && !creating ? <>
          <div className="wc-thread-head"><h3>{thread.title}</h3><span>{members.length} {members.length === 1 ? "session" : "sessions"}</span>{layout === "command" ? null : <button type="button" aria-expanded={inspectorOpen} onClick={() => setInspectorOpen((open) => !open)}>Work & agents</button>}</div>
          <div className={`wc-thread-content${layout !== "command" && inspectorOpen ? " has-inspector" : ""}`}><div className="wc-thread-primary">
          <div className="wc-pager">
            <button type="button" onClick={older} disabled={!hasOlder || busy !== null}>Earlier messages</button>
            {historical ? <button type="button" onClick={newer} disabled={busy !== null}>{newerAvailable ? "New messages · Next" : "Newer messages"}</button> : null}
          </div>
          <div className="wc-log" role="log" aria-label="Workspace conversation" aria-live={historical ? "off" : "polite"} tabIndex={0}>
            {rows.length === 0 ? <p className="wc-empty">No messages in this conversation yet.</p> : null}
            {rows.map((row) => {
              const kind = row.event.kind;
              const agent = agentOfSession(row.event.session_id);
              const replyAgent = kind.type === "agent_text" ? agentForSession(row.event.session_id) : null;
              const text = kind.type === "message_sent" ? kind.text : kind.type === "agent_text" ? kind.text
                : kind.type === "approval_requested" ? `${agent} needs approval for ${kind.tool}. Open Individual sessions to respond.`
                  : kind.type === "backend_failed" ? `${agent} stopped: ${kind.reason}` : null;
              if (text === null) return null;
              const who = kind.type === "message_sent" ? (kind.from === "owner" ? `You → ${agent}` : `${kind.from} → ${agent}`) : agent;
              const time = timeOf(row.event.at_ms);
              return <article key={row.id} className={`wc-message ${kind.type === "message_sent" && kind.from === "owner" ? "wc-message-owner" : ""}`}>
                <div className="wc-message-meta"><strong>{who}</strong><span className="wc-message-actions">{time ? <time dateTime={time.toISOString()}>{time.toLocaleTimeString()}</time> : null}{replyAgent && backends.includes(replyAgent.backend) ? <button type="button" disabled={busy !== null} onClick={() => chooseAgent(replyAgent.id)}>Reply to {replyAgent.name}</button> : null}</span></div>
                <p>{text}</p>
              </article>;
            })}
          </div>
          <form className="wc-compose" onSubmit={send}>
            <label htmlFor="wc-recipient">Send to agent</label>
            <select id="wc-recipient" value={recipient} disabled={busy !== null || agents.length === 0} onChange={(event) => setRecipient(event.target.value)} hidden={agents.length === 0}>
              <option value="">{agents.length === 0 ? "No agents registered" : "Agents"}</option>
              {agents.map((agent) => <option key={agent.id} value={agent.id} disabled={!backends.includes(agent.backend)}>{agent.name} · {agent.backend}{agent.model ? ` / ${agent.model}` : ""}</option>)}
            </select>
            {agents.length === 0 ? <p>No agents are registered in this folder. Create one in Agents first.</p> : null}
            <label htmlFor="wc-message">Message</label>
            <textarea id="wc-message" ref={composerRef} value={draft} rows={2} placeholder={prompt} onChange={(event) => setDrafts((held) => ({ ...held, [key]: event.target.value }))} />
            <div className="wc-compose-foot"><span>{recipientSession?.state === "running" && interruptRequestedId === recipientSession.session_id
              ? "Interrupt requested. Your reply is still a draft; send it when this turn ends."
              : sendBlock ?? (recipientSession?.state === "suspended" ? "This agent's session will resume when you send." : recipient ? "The agent's session will be opened here when needed." : "Choose who should receive this message.")}</span>
              {recipientSession?.state === "running" && interruptRequestedId !== recipientSession.session_id ? <button type="button" title="Stops this agent's current turn. The reply remains a draft." disabled={!draft.trim() || busy !== null} onClick={interruptForReply}>{busy === "interrupt" ? "Interrupting…" : "Interrupt to reply"}</button> : null}
              <button type="submit" disabled={!draft.trim() || !recipient || busy !== null || !!sendBlock}>{busy === "send" ? "Sending…" : "Send"}</button></div>
          </form>
          {attachable.length ? <div className="wc-attach"><label htmlFor="wc-existing">Add an existing session</label>
            <select id="wc-existing" value={attachChoice} onChange={(event) => setAttachChoice(event.target.value)}>
              <option value="">Choose a session in this folder</option>
              {attachable.map((session) => <option key={session.session_id} value={session.session_id}>{agents.find((agent) => agent.id === session.agent_id)?.name ?? session.backend} · {session.state}</option>)}
            </select>
            <button type="button" disabled={!attachChoice || busy !== null} onClick={attach}>Add session</button>
            <p>Only messages after attachment join this conversation. Earlier messages stay in Individual sessions.</p>
          </div> : null}
          </div>{layout !== "command" && inspectorOpen ? <ThreadWorkInspector key={`${folder}\u0000${thread.thread_id}`} folder={folder} threadId={thread.thread_id} members={members} agents={agents} sessions={sessions} availableBackends={backends} onChooseAgent={chooseAgent} agentSelectionDisabled={busy !== null} client={handoffsClient} /> : null}</div>
        </> : showStart ? <div className="wc-start">
          <p className="wc-empty">No messages in this folder yet.</p>
          <h3 className="sr-only">What would you like to work on?</h3>
          <form onSubmit={create} className="wc-create">
            <label htmlFor="wc-title">New conversation</label>
            <div className="wc-create-row"><textarea id="wc-title" value={title} maxLength={200} rows={1} onChange={(event) => setTitle(event.target.value)} onKeyDown={(event) => { if (event.key === "Enter" && !event.shiftKey) { event.preventDefault(); event.currentTarget.form?.requestSubmit(); } }} placeholder={prompt} autoFocus={creating} />
              <button type="submit" disabled={!title.trim() || busy !== null}>{busy === "create" ? "Creating…" : "Create"}</button></div>
          </form>
          {creating && thread ? <button className="wc-start-cancel" type="button" onClick={() => setCreating(false)}>Back to conversation</button> : null}
        </div> : <p className="wc-empty" role="status">Opening conversations…</p>}
      </div>
      {layout === "command" ? (thread && !creating ? <ThreadWorkInspector key={`${folder}\u0000${thread.thread_id}`} folder={folder} threadId={thread.thread_id} members={members} agents={agents} sessions={sessions} availableBackends={backends} onChooseAgent={chooseAgent} agentSelectionDisabled={busy !== null} client={handoffsClient} /> : <CommandContext agents={agents} sessions={sessions} folder={folder} />) : null}
    </div> : null}
  </section>;
}
