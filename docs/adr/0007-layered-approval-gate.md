# 0007 — Layered approval gate owned by Dream Command

Status: accepted (2026-10-19)

## Context
Anthropic reports users accept 93% of manual permission prompts, which is approval fatigue. Agent Orchestrator's own page notes agents sitting idle waiting on tool approval, wasting tokens. Anthropic's auto mode uses a classifier per tool call; critics note that reasoning in the agent's own context means the agent can effectively approve itself.

## Decision
Dream Command owns the gate, with layers in this order:
1. Pre-authorized capability profiles set the envelope up front.
2. An OS-level sandbox bounds filesystem and network access.
3. Deterministic allow / ask / deny rules. These always take precedence over any model judgement.
4. An interactive prompt for what remains.

Rules: an agent never approves its own action; an unknown decision is denied; the UI renders the decisions the engine offers rather than branching on tool names; "allow always" carries an explicit scope (session, project or user). Every decision goes to a hash-chained, redacted audit log.

## Alternatives rejected
- **Prompt on everything:** fatigue and idle agents.
- **Classifier-only auto-approval:** non-deterministic and self-approving.
- **Bypass-permission flags:** banned.

## Consequences
We must implement the gate for each backend (ADR 0009) so behavior is uniform. Profiles need careful defaults.

## Evidence
Anthropic engineering post and sandboxing docs; secondary commentary. The 93% figure is Anthropic's own.
