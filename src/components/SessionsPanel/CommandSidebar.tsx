import { useEffect, useState } from "react";
import { agentImageOf, agentInitials } from "../AgentsPanel/agentImage";
import type { Agent } from "../AgentsPanel/agents";
import { Tabs } from "../../ui";
import { Skeleton } from "../../shell/Skeleton";
import type { PullRequestClient } from "./pullRequests";
import type { SessionSummary } from "./sessions";
import { PullRequests, STATE_WORDS, WorkDot, sameFolder, type WorkState } from "./ConversationParts";

/** One worktree of the open repository, as the left panel needs it. */
export interface WorktreeInfo { path: string; branch: string | null; main: boolean; changed: number }
export type WorktreeReader = (repo: string) => Promise<WorktreeInfo[]>;

/** The state of one agent, from the sessions started as it. An ended session says nothing about it. */
export function agentWorkState(agent: Agent, sessions: SessionSummary[]): WorkState {
  const mine = sessions.filter((session) => session.agent_id === agent.id && session.state !== "ended");
  if (mine.some((session) => session.state === "running")) return "working";
  if (mine.some((session) => session.state === "waiting_approval")) return "waiting";
  return "idle";
}

/** Which worktree a folder belongs to: the deepest one that contains it, so a session inside a linked worktree is not counted for the main folder. */
function owningWorktree(cwd: string, rows: WorktreeInfo[]): WorktreeInfo | null {
  return rows.filter((row) => sameFolder(cwd, row.path)).sort((a, b) => b.path.length - a.path.length)[0] ?? null;
}

/** The registered agents of this folder, each with a dot that shows whether it is working now. */
export function AgentsList({ agents, sessions, selectedId, onChoose, onBringIn }: { agents: Agent[]; sessions: SessionSummary[]; selectedId?: string | null; onChoose?: (agentId: string) => void; onBringIn?: () => void }) {
  return <section className="wc-side-section wc-agents" aria-label="Agents in this folder">
    <div className="wc-sidebar-head"><span>Agents</span><span className="wc-side-count">{agents.length}</span></div>
    {agents.length === 0 ? <p className="wc-empty">No agents are registered in this folder. {onBringIn ? <button type="button" className="wc-next" onClick={onBringIn}>Bring in a folder</button> : null}</p>
      : <ul className="wc-agent-rows">{agents.map((agent) => {
        const state = agentWorkState(agent, sessions);
        const image = agentImageOf(agent.id);
        const body = <>
          {image ? <img src={image} alt="" /> : <span className="wc-agent-initials" aria-hidden="true">{agentInitials(agent.name)}</span>}
          <span className="wc-agent-copy"><strong>{agent.name}</strong><span>{STATE_WORDS[state]} · {agent.backend}</span></span>
          <WorkDot state={state} />
        </>;
        return <li key={agent.id}>{onChoose
          ? <button type="button" className="wc-agent-row" aria-pressed={selectedId === agent.id} title={`Send the next message to ${agent.name}`} onClick={() => onChoose(agent.id)}>{body}</button>
          : <div className="wc-agent-row">{body}</div>}</li>;
      })}</ul>}
  </section>;
}

const baseName = (path: string) => path.split(/[\\/]/).filter(Boolean).pop() ?? path;

/** Worktrees and open pull requests of the folder, one at a time. A dot pulses where an agent is working right now. */
export function WorkPlaces({ folder, sessions, pullRequests, worktrees }: { folder: string; sessions: SessionSummary[]; pullRequests?: PullRequestClient; worktrees?: WorktreeReader }) {
  const [view, setView] = useState<"worktrees" | "prs">("worktrees");
  const [loaded, setLoaded] = useState<{ folder: string; rows: WorktreeInfo[]; error: string | null } | null>(null);
  useEffect(() => {
    if (!worktrees) return;
    let active = true;
    setLoaded(null);
    const read = () => worktrees(folder).then(
      (rows) => { if (active) setLoaded({ folder, rows, error: null }); },
      (error) => { if (active) setLoaded({ folder, rows: [], error: error instanceof Error ? error.message : String(error) }); }
    );
    void read();
    const timer = setInterval(() => { if (!document.hidden) void read(); }, 10_000);
    return () => { active = false; clearInterval(timer); };
  }, [worktrees, folder]);
  const current = loaded?.folder === folder ? loaded : null;
  const rows = current?.rows ?? [];
  const live = sessions.filter((session) => session.state === "running");
  const busy = new Set<string>();
  for (const session of live) { const owner = owningWorktree(session.cwd, rows); if (owner) busy.add(owner.path); }
  const workingBranches = new Set(rows.filter((row) => row.branch && busy.has(row.path)).map((row) => row.branch as string));
  return <section className="wc-side-section wc-places" aria-label="Worktrees and pull requests">
    <Tabs label="Worktrees or pull requests" items={[{ id: "worktrees", label: "Worktrees" }, { id: "prs", label: "Pull requests" }]} value={view} onChange={(id) => setView(id as "worktrees" | "prs")} />
    {view === "prs" ? <PullRequests folder={folder} client={pullRequests} working={workingBranches} heading={false} />
      : !worktrees ? <p className="wc-empty">Worktrees are read from the folder in the desktop app.</p>
        : current === null ? <Skeleton label="Loading worktrees…" />
          : current.error ? <p className="wc-error" role="alert">{current.error}</p>
            : rows.length === 0 ? <p className="wc-empty">No worktrees. This folder is not a git repository.</p>
              : <ul className="wc-worktree-list" aria-label="Worktrees">{rows.map((row) => <li key={row.path} title={row.path}>
                <span className="wc-worktree-copy"><strong>{row.branch ?? baseName(row.path)}</strong><span>{row.main ? "This folder" : baseName(row.path)}{row.changed > 0 ? ` · ${row.changed} changed` : ""}</span></span>
                {busy.has(row.path) ? <WorkDot state="working" label="An agent is working here" /> : <span className="wc-dot is-idle" aria-hidden="true" />}
              </li>)}</ul>}
  </section>;
}
