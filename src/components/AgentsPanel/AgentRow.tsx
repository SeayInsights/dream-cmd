import type { Agent } from "./agents";
import { agentImageOf, agentInitials } from "./agentImage";
import type { AgentDraft } from "./draft";

export function AgentRow({ agent, draft, grokSignedIn, imageTick, busy, confirming, nameOf, canStart, onChat, onEdit, onRemove, onConfirm, onOpenTools }: {
  agent: Agent;
  draft: AgentDraft | null;
  grokSignedIn: boolean | null;
  imageTick: number;
  busy: { kind: string; id?: string } | null;
  confirming: string | null;
  nameOf: (id: string | null) => string | null;
  canStart: (agent: Agent) => boolean;
  onChat: () => void;
  onEdit: () => void;
  onRemove: () => void;
  onConfirm: (id: string | null) => void;
  onOpenTools?: (agentId: string) => void;
}) {
            const editing = draft?.id === agent.id;
            const backend = editing ? draft.backend : agent.backend;
            const model = editing ? (draft.model === "" ? null : draft.model) : agent.model;
            const profile = editing ? (draft.profile === "" ? null : draft.profile) : agent.profile;
            const shown = editing ? { ...agent, backend, model, profile } : agent;
  return (
            <li className="ap-agent">
              <div className="ap-agent-head">
                {(() => {
                  void imageTick;
                  const picture = agentImageOf(agent.id);
                  return picture ? <img className="ap-face" src={picture} alt="" /> : <span className="ap-face" aria-hidden="true">{agentInitials(agent.name)}</span>;
                })()}
                <strong className="ap-name">{agent.name}</strong>
                <span className="ap-provider">
                  {shown.backend} · <span className="ap-model">{shown.model ?? "default model"}</span>
                  {shown.backend === "grok" && grokSignedIn !== null ? (grokSignedIn ? " · signed in" : " · not signed in") : ""}
                  {shown.profile ? ` · ${shown.profile}` : ""}
                </span>
              </div>
              {agent.role !== "" ? <p className="ap-role">{agent.role}</p> : null}
              {agent.orchestrator_id !== null ? <p className="ap-note">Answers to {nameOf(agent.orchestrator_id)}</p> : null}
              {!canStart(shown) ? <p className="ap-note">{shown.backend === "codex" ? "Codex is unavailable. Check sign-in with codex login status and restart Dream Command. The agent is kept and can be edited." : `${shown.backend} cannot be started by this app yet: it is kept, and can be edited.`}</p> : null}
              <span className="ap-actions">
                <button type="button" onClick={() => onChat()} disabled={busy !== null || !canStart(shown)} aria-label={`Chat with ${agent.name}`}>
                  {busy?.kind === "chat" && busy.id === agent.id ? "Starting…" : "Chat"}
                </button>
                <button type="button" onClick={() => onEdit()} disabled={busy !== null} aria-label={`Edit ${agent.name}`}>
                  Edit
                </button>
                {onOpenTools ? <button type="button" onClick={() => onOpenTools(agent.id)} disabled={busy !== null} aria-label={`Configure tools for ${agent.name}`}>Tools</button> : null}
                {confirming === agent.id ? (
                  <span className="ap-confirm" role="group" aria-label={`Remove ${agent.name}`}>
                    <span>Remove {agent.name}?</span>
                    <button type="button" className="ap-danger" onClick={() => onRemove()} disabled={busy !== null}>
                      Remove
                    </button>
                    <button type="button" onClick={() => onConfirm(null)} disabled={busy !== null}>
                      Keep
                    </button>
                  </span>
                ) : (
                  <button type="button" onClick={() => onConfirm(agent.id)} disabled={busy !== null} aria-label={`Remove ${agent.name}`}>
                    Remove
                  </button>
                )}
              </span>
            </li>
  );
}
