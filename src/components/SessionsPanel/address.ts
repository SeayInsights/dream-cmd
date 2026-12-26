import type { Agent } from "../AgentsPanel/agents";

const BOUNDARY = /[\s.,!?;:]/;

/** The agent a message with no @ is for: the one named Orchestrator, else the one others answer to, else the first that answers to nobody. */
export function orchestratorOf(agents: Agent[]): Agent | null {
  const tops = agents.filter((agent) => agent.orchestrator_id == null);
  const named = tops.find((agent) => agent.name.trim().toLowerCase() === "orchestrator");
  if (named) return named;
  const referenced = new Set(agents.flatMap((agent) => (agent.orchestrator_id ? [agent.orchestrator_id] : [])));
  return tops.find((agent) => referenced.has(agent.id)) ?? tops[0] ?? null;
}

export type Mention =
  | { at: number; kind: "agent"; agent: Agent }
  | { at: number; kind: "pick"; query: string }
  | { at: number; kind: "unknown"; query: string };

function firstAt(text: string): number {
  for (let i = 0; i < text.length; i++) {
    if (text[i] === "@" && (i === 0 || /\s/.test(text[i - 1]))) return i;
  }
  return -1;
}

/** The first @ in the message. A finished name addresses that agent. A prefix opens the picker. Anything else is not an agent. */
export function findMention(text: string, agents: Agent[]): Mention | null {
  const at = firstAt(text);
  if (at < 0) return null;
  const rest = text.slice(at + 1);
  const named = agents.filter((agent) => agent.name.trim().length > 0).sort((a, b) => b.name.length - a.name.length);
  const stillTyping = named.some((agent) => agent.name.length > rest.length && agent.name.toLowerCase().startsWith(rest.toLowerCase()));
  if (!stillTyping) {
    for (const agent of named) {
      if (rest.length < agent.name.length) continue;
      if (rest.slice(0, agent.name.length).toLowerCase() !== agent.name.toLowerCase()) continue;
      const after = rest[agent.name.length];
      if (after !== undefined && !BOUNDARY.test(after)) continue;
      return { at, kind: "agent", agent };
    }
  }
  let query = "";
  for (let n = 1; n <= rest.length; n++) {
    const slice = rest.slice(0, n);
    if (!named.some((agent) => agent.name.toLowerCase().startsWith(slice.toLowerCase()))) {
      return { at, kind: "unknown", query: rest.match(/^[^\s.,!?;:]+/)?.[0] ?? slice };
    }
    query = slice;
    const next = rest[n];
    if (next !== undefined && BOUNDARY.test(next) && !named.some((agent) => agent.name.toLowerCase().startsWith(rest.slice(0, n + 1).toLowerCase()))) break;
  }
  return { at, kind: "pick", query };
}

export function mentionMatches(agents: Agent[], query: string): Agent[] {
  const needle = query.toLowerCase();
  return agents.filter((agent) => agent.name.toLowerCase().startsWith(needle));
}

export function insertMention(text: string, name: string, at: number, queryLength: number): string {
  const before = text.slice(0, at);
  const after = text.slice(at + 1 + queryLength).replace(/^\s+/, "");
  return after ? `${before}@${name} ${after}` : `${before}@${name} `;
}

/** Puts @name on the draft. An @ already in the text is replaced. The rest of the draft stays. */
export function addressDraft(text: string, name: string, agents: Agent[]): string {
  const mention = findMention(text, agents);
  if (mention) {
    const queryLength = mention.kind === "agent" ? mention.agent.name.length : mention.query.length;
    return insertMention(text, name, mention.at, queryLength);
  }
  const body = text.trim();
  return body ? `@${name} ${body}` : `@${name} `;
}

/** Who receives this message. No @ is the orchestrator. An unfinished or unknown @ does not send. */
export function messageTarget(text: string, agents: Agent[]): { agent: Agent | null; block: string | null } {
  const mention = findMention(text, agents);
  if (mention?.kind === "agent") return { agent: mention.agent, block: null };
  if (mention?.kind === "unknown") return { agent: null, block: `No agent is named ${mention.query}.` };
  if (mention?.kind === "pick") return { agent: null, block: "Pick an agent." };
  const orchestrator = orchestratorOf(agents);
  if (!orchestrator) return { agent: null, block: "Set up an orchestrator in Agents. A message with no @ goes to that agent." };
  return { agent: orchestrator, block: null };
}
