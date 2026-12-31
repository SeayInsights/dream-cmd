// Context the owner adds to a message: a few lines read locally (git status, a work order, another conversation) and
// shown as chips above the box. It is text in front of the message, so no model is asked to read anything.
import type { GitStatus } from "../GitPanel/gitClient";
import type { GraphWorkOrder } from "../TasksPanel/workOrderGraph";
import type { ThreadEvent } from "./threads";

export interface ContextChip { id: string; label: string; body: string }

/** The most one chip carries into a message. */
export const CONTEXT_LIMIT = 2_000;

const cut = (text: string) => (text.length > CONTEXT_LIMIT ? `${text.slice(0, CONTEXT_LIMIT)}\n… (cut at ${CONTEXT_LIMIT.toLocaleString()} characters)` : text);

export function changesChip(status: GitStatus): ContextChip | null {
  if (status.files.length === 0) return null;
  const lines = status.files.map((file) => `${(file.index ?? " ")}${(file.worktree ?? (file.kind === "untracked" ? "?" : " "))} ${file.path}`);
  const branch = status.branch.head ?? "a detached head";
  return { id: "changes", label: `Changes (${status.total})`, body: cut(`Changed files on ${branch}:\n${lines.join("\n")}`) };
}

export function workOrderChip(order: GraphWorkOrder): ContextChip {
  const lines = [`Work order ${order.id.slice(0, 8)}: ${order.title}`, `Status: ${order.status}`];
  if (order.blockReason) lines.push(`Blocked: ${order.blockReason}`);
  return { id: `order:${order.id}`, label: `Work order: ${order.title.length > 40 ? `${order.title.slice(0, 40)}…` : order.title}`, body: cut(lines.join("\n")) };
}

/** The last few written messages of a conversation. */
export function threadChip(threadId: string, title: string, events: ThreadEvent[], rows = 10): ContextChip | null {
  const lines = events.flatMap(({ event }) => event.kind.type === "message_sent" ? [`${event.kind.from === "owner" ? "You" : event.kind.from}: ${event.kind.text}`] : event.kind.type === "agent_text" ? [`Agent: ${event.kind.text}`] : []).slice(-rows);
  if (lines.length === 0) return null;
  return { id: `thread:${threadId}`, label: `Thread: ${title.length > 24 ? `${title.slice(0, 24)}…` : title}`, body: cut(`Conversation "${title}", last ${lines.length} messages:\n${lines.join("\n")}`) };
}

/** An estimate, not a count: about four characters to a token. No model is asked. */
export const estimateTokens = (text: string) => Math.ceil(text.length / 4);

/** The window the meter is measured against. Models differ; this is the common size, so the meter is a rough guide. */
export const CONTEXT_WINDOW_TOKENS = 200_000;

export const tokenWords = (tokens: number) => (tokens >= 1_000 ? `${(tokens / 1_000).toFixed(tokens >= 10_000 ? 0 : 1)}k` : String(tokens));

/** The message as it is sent: each chip's text in front of what the owner wrote. */
export function withContext(text: string, chips: ContextChip[]): string {
  return chips.length === 0 ? text : `${chips.map((chip) => `[context: ${chip.label}]\n${chip.body}`).join("\n\n")}\n\n${text}`;
}
