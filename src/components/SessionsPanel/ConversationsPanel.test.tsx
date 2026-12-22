// @vitest-environment jsdom
import { act, cleanup, fireEvent, render, screen, within } from "@testing-library/react";
import { afterEach, expect, it } from "vitest";
import { FakeAgentsClient } from "../AgentsPanel/fakeAgents";
import { ConversationsPanel } from "./ConversationsPanel";
import { FakeSessionsClient } from "./fakeSessions";
import { SessionCallError } from "./sessions";
import type { ThreadEvent, ThreadMember, ThreadsClient, WorkspaceThread } from "./threads";
import { SessionsPanel } from "./SessionsPanel";

afterEach(() => cleanup());
const settle = () => act(async () => void (await new Promise<void>((resolve) => setTimeout(resolve, 0))));

class FakeThreads implements ThreadsClient {
  threads: WorkspaceThread[] = [];
  rows: ThreadEvent[] = [];
  memberRows: ThreadMember[] = [];
  agents = new Map<string, string>();
  failSend = false;
  calls: string[] = [];

  async list(cwd: string) { return this.threads.filter((item) => item.workspace_cwd === cwd); }
  async create(cwd: string, title: string) {
    const made = { thread_id: `thread-${this.threads.length + 1}`, title, workspace_cwd: cwd, created_ms: 1 };
    this.threads.unshift(made);
    return made;
  }
  async members(_threadId: string, _cwd: string, afterSessionId: string | null = null) {
    return this.memberRows.filter((item) => item.session_id > (afterSessionId ?? "")).slice(0, 200);
  }
  async events(_threadId: string, _cwd: string, afterId: number, beforeId: number | null = null) {
    const eligible = beforeId === null ? afterId === 0 ? this.rows : this.rows.filter((item) => item.id > afterId) : this.rows.filter((item) => item.id < beforeId);
    return (beforeId !== null || afterId === 0 ? eligible.slice(-200) : eligible.slice(0, 200));
  }
  async attach(_threadId: string, _cwd: string, sessionId: string) { this.memberRows.push({ session_id: sessionId, attached_after_event_id: this.rows.at(-1)?.id ?? 0 }); return this.rows.at(-1)?.id ?? 0; }
  async send(_threadId: string, _cwd: string, agentId: string, text: string) {
    this.calls.push(`${agentId}:${text}`);
    if (this.failSend) throw new SessionCallError("thread_send_failed", "The agent did not receive the message");
    const sessionId = this.agents.get(agentId)!;
    if (!this.memberRows.some((item) => item.session_id === sessionId)) this.memberRows.push({ session_id: sessionId, attached_after_event_id: 0 });
    this.rows.push({ id: this.rows.length + 1, event: { v: 1, session_id: sessionId, seq: 2, at_ms: 1, kind: { type: "message_sent", from: "owner", text } } });
    return { session_id: sessionId, created_session: false };
  }
}

function fixture() {
  const agents = new FakeAgentsClient();
  const alpha = agents.seed({ name: "Alpha", backend: "claude" });
  const beta = agents.seed({ name: "Beta", backend: "codex" });
  const sessions = new FakeSessionsClient();
  sessions.availableBackends = ["claude", "codex"];
  sessions.seed("s-alpha", "idle", [], { backend: "claude" });
  sessions.seed("s-beta", "idle", [], { backend: "codex" });
  const baseList = sessions.list.bind(sessions);
  sessions.list = async () => (await baseList()).map((item) => ({ ...item, agent_id: item.session_id === "s-alpha" ? alpha.id : beta.id }));
  const threads = new FakeThreads();
  threads.agents.set(alpha.id, "s-alpha");
  threads.agents.set(beta.id, "s-beta");
  return { agents, sessions, threads, alpha, beta };
}

it("keeps one workspace thread and its draft while switching recipient agents", async () => {
  const { agents, sessions, threads, alpha, beta } = fixture();
  render(<ConversationsPanel folder="C:\work" client={threads} agentsClient={agents} sessionsClient={sessions} />);
  await settle();
  fireEvent.change(screen.getByRole("textbox", { name: "New conversation" }), { target: { value: "Build review" } });
  fireEvent.click(screen.getByRole("button", { name: "Create" }));
  await settle();
  const recipient = screen.getByRole("combobox", { name: "Send to agent" });
  fireEvent.change(recipient, { target: { value: alpha.id } });
  fireEvent.change(screen.getByRole("textbox", { name: "Message" }), { target: { value: "Review this plan" } });
  fireEvent.change(recipient, { target: { value: beta.id } });
  expect((screen.getByRole("textbox", { name: "Message" }) as HTMLTextAreaElement).value).toBe("Review this plan");
  fireEvent.click(screen.getByRole("button", { name: "Send" }));
  await settle();
  expect(threads.calls).toEqual([`${beta.id}:Review this plan`]);
  expect(within(screen.getByRole("log", { name: "Workspace conversation" })).getByText("You → Beta")).toBeTruthy();
  fireEvent.change(recipient, { target: { value: alpha.id } });
  fireEvent.change(screen.getByRole("textbox", { name: "Message" }), { target: { value: "Now build it" } });
  fireEvent.click(screen.getByRole("button", { name: "Send" }));
  await settle();
  expect(threads.calls).toEqual([`${beta.id}:Review this plan`, `${alpha.id}:Now build it`]);
  expect(screen.getByRole("heading", { name: "Build review" })).toBeTruthy();
  expect(within(screen.getByRole("log", { name: "Workspace conversation" })).getAllByText(/^You →/)).toHaveLength(2);
});

it("retains a failed send draft and scopes conversations to the selected folder", async () => {
  const { agents, sessions, threads, alpha } = fixture();
  threads.threads.push({ thread_id: "thread-1", title: "Workspace A", workspace_cwd: "C:\\work", created_ms: 1 });
  threads.threads.push({ thread_id: "thread-2", title: "Workspace B", workspace_cwd: "C:\\other", created_ms: 2 });
  threads.failSend = true;
  const view = render(<ConversationsPanel folder="C:\work" client={threads} agentsClient={agents} sessionsClient={sessions} />);
  await settle();
  fireEvent.change(screen.getByRole("combobox", { name: "Send to agent" }), { target: { value: alpha.id } });
  fireEvent.change(screen.getByRole("textbox", { name: "Message" }), { target: { value: "Keep this draft" } });
  fireEvent.click(screen.getByRole("button", { name: "Send" }));
  await settle();
  expect(screen.getByRole("alert").textContent).toContain("did not receive");
  expect((screen.getByRole("textbox", { name: "Message" }) as HTMLTextAreaElement).value).toBe("Keep this draft");
  view.rerender(<ConversationsPanel folder="C:\other" client={threads} agentsClient={agents} sessionsClient={sessions} />);
  await settle();
  expect(screen.queryByRole("button", { name: "Workspace A" })).toBeNull();
  expect(screen.getByRole("button", { name: "Workspace B" })).toBeTruthy();
});

it("offers the shared view and keeps individual session controls accessible", async () => {
  const { agents, sessions, threads } = fixture();
  render(<SessionsPanel folder="C:\work" client={sessions} agentsClient={agents} threadsClient={threads} />);
  await settle();
  expect(screen.getByRole("region", { name: "Workspace conversations" })).toBeTruthy();
  fireEvent.click(screen.getByRole("button", { name: "Individual sessions" }));
  await settle();
  expect(screen.getByRole("region", { name: "Agent sessions" })).toBeTruthy();
});
