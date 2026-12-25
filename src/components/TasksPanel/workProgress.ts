import type { SessionSummary } from "../SessionsPanel/sessions";

/** A task counts as finished only when Dream Studio stored it complete. */
export function taskFinished(status: string): boolean {
  return status === "complete" || status === "done";
}

/** Genuine completion: at least one task, and every task finished. An empty list is not proof. */
export function workIsComplete(tasks: { status: string }[]): boolean {
  return tasks.length > 0 && tasks.every((task) => taskFinished(task.status));
}

export function folderCovers(cwd: string, folder: string): boolean {
  const left = cwd.replace(/\\/g, "/").replace(/\/+$/, "").toLowerCase();
  const right = folder.replace(/\\/g, "/").replace(/\/+$/, "").toLowerCase();
  return right !== "" && (left === right || left.startsWith(`${right}/`));
}

export interface WorkingAgent {
  key: string;
  name: string;
  state: string;
}

/** Live sessions editing this folder. A session is not stored against a work order. */
export function agentsOnFolder(sessions: SessionSummary[], agents: { id: string; name: string }[], folder: string): WorkingAgent[] {
  const seen = new Set<string>();
  const out: WorkingAgent[] = [];
  for (const session of sessions) {
    if (session.state === "ended" || !folderCovers(session.cwd, folder)) continue;
    const agent = session.agent_id ? agents.find((item) => item.id === session.agent_id) : undefined;
    const name = agent?.name ?? session.backend;
    const key = session.agent_id || `${session.backend}:${session.session_id}`;
    if (seen.has(key)) continue;
    seen.add(key);
    out.push({ key, name, state: session.state });
  }
  return out;
}

/** sole: this is the only in-progress work order, so the folder's agents are the ones on it. */
export function agentLine(agents: WorkingAgent[], sole: boolean): string | null {
  if (agents.length === 0) return null;
  const names = agents.map((agent) => agent.name).join(", ");
  return sole ? `${names} · editing this folder` : `${names} · editing this folder. Not recorded on one work order.`;
}
