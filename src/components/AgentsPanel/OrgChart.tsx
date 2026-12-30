import { useState } from "react";
import type { Agent } from "./agents";
import type { Handoff } from "./handoffs";
import { Select } from "../../ui";

interface Node {
  agent: Agent;
  children: Node[];
}

/** The agents as a forest: each under the one it answers to; one whose orchestrator is not in the list stands at the top. */
export function buildForest(agents: Agent[]): Node[] {
  const byId = new Map(agents.map((agent) => [agent.id, { agent, children: [] as Node[] }]));
  const roots: Node[] = [];
  for (const node of byId.values()) {
    const parent = node.agent.orchestrator_id === null ? undefined : byId.get(node.agent.orchestrator_id);
    (parent ?? { children: roots }).children.push(node);
  }
  return roots;
}

/** The ids of an agent and everyone under it: where it cannot be moved to, because it would answer to its own report. */
export function withDescendants(agents: Agent[], id: string): Set<string> {
  const out = new Set<string>([id]);
  let grew = true;
  while (grew) {
    grew = false;
    for (const agent of agents) {
      if (agent.orchestrator_id !== null && out.has(agent.orchestrator_id) && !out.has(agent.id)) {
        out.add(agent.id);
        grew = true;
      }
    }
  }
  return out;
}

interface Edge {
  from: string;
  to: string;
  total: number;
  open: number;
}

/** Hand-offs counted per pair of agents, sender to target. */
export function edgesOf(handoffs: Handoff[]): Edge[] {
  const pairs = new Map<string, Edge>();
  for (const handoff of handoffs) {
    const key = `${handoff.sender_id}>${handoff.target_id}`;
    const edge = pairs.get(key) ?? { from: handoff.sender_id, to: handoff.target_id, total: 0, open: 0 };
    edge.total += 1;
    if (handoff.status === "sent" || handoff.status === "delivered") edge.open += 1;
    pairs.set(key, edge);
  }
  return [...pairs.values()];
}

/**
 * The agents of a project as a tree: who answers to whom, with the hand-offs between agents on each one. An agent is moved by dragging it
 * onto the agent it should answer to (or onto "Nobody" to put it at the top), or with the "Move under" choice on its card, which does
 * the same without a mouse. A move that would make an agent answer to its own report is refused here, and by the store.
 */
export function OrgChart({ agents, handoffs, nameOf, disabled, onMove }: { agents: Agent[]; handoffs: Handoff[] | null; nameOf: (id: string | null) => string | null | undefined; disabled: boolean; onMove: (id: string, orchestrator: string | null) => void }) {
  const [dragging, setDragging] = useState<string | null>(null);
  const [over, setOver] = useState<string | "top" | null>(null);
  const edges = handoffs === null ? [] : edgesOf(handoffs);
  const blockedFor = dragging === null ? new Set<string>() : withDescendants(agents, dragging);
  const canDrop = (target: string | null) => dragging !== null && !disabled && (target === null ? agents.find((a) => a.id === dragging)?.orchestrator_id !== null : !blockedFor.has(target) && agents.find((a) => a.id === dragging)?.orchestrator_id !== target);

  const drop = (target: string | null) => {
    const id = dragging;
    setDragging(null);
    setOver(null);
    if (id !== null && canDrop(target)) onMove(id, target);
  };

  const card = (node: Node) => {
    const { agent } = node;
    const out = edges.filter((edge) => edge.from === agent.id);
    const options = agents.filter((other) => !withDescendants(agents, agent.id).has(other.id));
    return (
      <li key={agent.id}>
        <div
          className={`oc-card${over === agent.id ? " oc-over" : ""}${dragging === agent.id ? " oc-dragging" : ""}`}
          draggable={!disabled}
          data-agent={agent.name}
          onDragStart={(event) => { setDragging(agent.id); event.dataTransfer?.setData("text/plain", agent.id); }}
          onDragEnd={() => { setDragging(null); setOver(null); }}
          onDragOver={(event) => { if (canDrop(agent.id)) { event.preventDefault(); setOver(agent.id); } }}
          onDragLeave={() => setOver((current) => (current === agent.id ? null : current))}
          onDrop={(event) => { event.preventDefault(); drop(agent.id); }}
        >
          <strong>{agent.name}</strong>
          <span className="oc-role">{agent.role || agent.backend}</span>
          {out.length > 0 ? (
            <ul className="oc-edges" aria-label={`Hand-offs from ${agent.name}`}>
              {out.map((edge) => <li key={edge.to}>to {nameOf(edge.to) ?? "an agent that is gone"}: {edge.total}{edge.open > 0 ? `, ${edge.open} open` : ""}</li>)}
            </ul>
          ) : null}
          <label className="oc-move">
            <span>Move under</span>
            <Select aria-label={`Move ${agent.name} under`} disabled={disabled} value={agent.orchestrator_id ?? ""} onChange={(event) => onMove(agent.id, event.target.value === "" ? null : event.target.value)}>
              <option value="">Nobody</option>
              {options.map((other) => <option key={other.id} value={other.id}>{other.name}</option>)}
            </Select>
          </label>
        </div>
        {node.children.length > 0 ? <ul>{node.children.map(card)}</ul> : null}
      </li>
    );
  };

  return (
    <section className="oc" aria-label="Org chart">
      <div
        className={`oc-top${over === "top" ? " oc-over" : ""}`}
        onDragOver={(event) => { if (canDrop(null)) { event.preventDefault(); setOver("top"); } }}
        onDragLeave={() => setOver((current) => (current === "top" ? null : current))}
        onDrop={(event) => { event.preventDefault(); drop(null); }}
      >
        Drop an agent here to take it out from under another
      </div>
      <ul className="oc-tree" role="tree" aria-label="Who answers to whom">{buildForest(agents).map(card)}</ul>
    </section>
  );
}
