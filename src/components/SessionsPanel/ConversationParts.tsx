import { useEffect, useRef, useState } from "react";
import { AGENT_IMAGE_EVENT, agentImageOf, agentInitials, readAgentImageFile, saveAgentImage } from "../AgentsPanel/agentImage";
import type { Agent } from "../AgentsPanel/agents";
import type { SessionsClient, SessionSummary } from "./sessions";
import { SessionCallError } from "./sessions";
import type { PullRequestClient, PullRequestDetail } from "./pullRequests";
import { tauriPullRequestClient } from "./tauriPullRequests";
import { tauriWorkOrderGraphClient } from "../TasksPanel/tauriWorkOrders";
import { agentLine, agentsOnFolder, workIsComplete } from "../TasksPanel/workProgress";
import type { GraphWorkOrder, WorkOrderGraph, WorkOrderGraphClient } from "../TasksPanel/workOrderGraph";
import { Skeleton } from "../../shell/Skeleton";

export const sameFolder = (cwd: string, folder: string) => {
  const left = cwd.replace(/\\/g, "/").replace(/\/+$/, "").toLowerCase();
  const right = folder.replace(/\\/g, "/").replace(/\/+$/, "").toLowerCase();
  return right !== "" && (left === right || left.startsWith(`${right}/`));
};

export const errorWords = (error: unknown) => error instanceof SessionCallError ? `${error.message} (${error.code})` : error instanceof Error ? error.message : String(error);
export const draftKey = (folder: string, threadId: string) => `${folder}\u0000${threadId}`;
export const elapsedWords = (ms: number) => {
  const seconds = Math.max(0, Math.round(ms / 1000));
  return seconds < 60 ? `${seconds}s` : `${Math.floor(seconds / 60)}m ${String(seconds % 60).padStart(2, "0")}s`;
};
export const timeOf = (at: number) => {
  const date = new Date(at);
  return Number.isNaN(date.valueOf()) ? null : date;
};
export const relativeTime = (at: number) => {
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


/** Open GitHub pull requests for the folder that is open, and the one the operator chooses to read. */
export function PullRequests({ folder, client }: { folder: string; client?: PullRequestClient }) {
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
      : current === null ? <Skeleton label="Loading pull requests…" />
        : current.error ? <p className="wc-error" role="alert">{current.error}</p>
          : current.rows.length === 0 ? <p className="wc-empty">No open pull requests for this folder.</p>
            : <ul className="wc-pr-list">{current.rows.map((row) => <li key={row.number}>
              <button type="button" aria-pressed={selected === row.number} aria-label={`View pull request ${row.number}: ${row.title}`} onClick={() => setSelected((current) => current === row.number ? null : row.number)}>
                <strong>#{row.number} {row.title}</strong>
                <span>{row.head} → {row.base}</span>
              </button>
            </li>)}</ul>}
    {selected !== null ? <article className="wc-pr-detail" aria-label={`Pull request ${selected}`}>
      {shown === null ? <Skeleton label="Loading pull request…" />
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

export function AgentFace({ agent }: { agent: Agent }) {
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
export function OpenWork({ folder, projectId, agents, sessions, client }: { folder: string; projectId?: string; agents: Agent[]; sessions: SessionSummary[]; client?: WorkOrderGraphClient }) {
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
        : orders === null ? <Skeleton label="Loading work orders…" />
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

export function WorkOrderDetail({ order, graph, titleOf, working }: { order: GraphWorkOrder; graph: WorkOrderGraph; titleOf: (id: string) => string; working: string | null }) {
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
export function CommandContext({ agents, onBringIn }: { agents: Agent[]; onBringIn?: () => void }) {
  return <aside className="tw-inspector wc-command-context" aria-label="Command context">
    <div className="tw-section">
      <h4>Registered agents</h4>
      {agents.length === 0 ? <p className="tw-muted">No agents are registered in this folder. {onBringIn ? <button type="button" className="wc-next" onClick={onBringIn}>Bring in a folder</button> : null}</p> : <ul className="wc-agent-cards">
        {agents.map((agent) => <li key={agent.id}><AgentFace agent={agent} /></li>)}
      </ul>}
    </div>
  </aside>;
}


/** What a tool can do, in words, from its name alone: a hint for the owner, never what the gate decides on. */
export function riskOf(tool: string): string | null {
  const name = tool.toLowerCase();
  if (/bash|shell|exec|command|terminal/.test(name)) return "Can run commands on this computer";
  if (/write|edit|patch|delete|remove|move|rename|create/.test(name)) return "Changes files";
  if (/web|fetch|http|search|browse/.test(name)) return "Reaches the network";
  if (/read|grep|glob|list|view/.test(name)) return "Reads files";
  return null;
}

/** Under an approval request: what the tool can do, and why the gate asked, in the gate's words. */
export function ApprovalWhy({ client, sessionId, requestId, tool }: { client: SessionsClient; sessionId: string; requestId: string; tool: string }) {
  const [why, setWhy] = useState<string | null>(null);
  useEffect(() => {
    let live = true;
    client.why?.(sessionId, requestId).then((text) => { if (live) setWhy(text); }, () => undefined);
    return () => { live = false; };
  }, [client, sessionId, requestId]);
  const risk = riskOf(tool);
  if (!risk && !why) return null;
  return <p className="wc-approval-why">{risk ? <strong>{risk}. </strong> : null}{why ? `Why you are asked: ${why}` : null}</p>;
}
