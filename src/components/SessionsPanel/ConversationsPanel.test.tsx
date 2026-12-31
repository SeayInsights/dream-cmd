// @vitest-environment jsdom
import { act, cleanup, fireEvent, render, screen, within } from "@testing-library/react";
import { afterEach, beforeEach, expect, it, vi } from "vitest";
import { FakeAgentsClient } from "../AgentsPanel/fakeAgents";
import { FakeHandoffsClient } from "../AgentsPanel/fakeHandoffs";
import { ConversationsPanel } from "./ConversationsPanel";
import { FakeSessionsClient } from "./fakeSessions";
import { SessionCallError } from "./sessions";
import type { ThreadEvent, ThreadMember, ThreadsClient, WorkspaceThread } from "./threads";
import { SessionsPanel } from "./SessionsPanel";

// the open tabs are kept in localStorage, which this test environment does not provide: a stand-in, emptied for each test
const stored = new Map<string, string>();
beforeEach(() => {
  stored.clear();
  vi.stubGlobal("localStorage", { getItem: (key: string) => stored.get(key) ?? null, setItem: (key: string, value: string) => void stored.set(key, value), removeItem: (key: string) => void stored.delete(key), clear: () => stored.clear() });
});
afterEach(() => {
  cleanup();
  vi.unstubAllGlobals();
});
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
  async remove(threadId: string, cwd: string) {
    this.threads = this.threads.filter((item) => item.thread_id !== threadId || item.workspace_cwd !== cwd);
  }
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
  const handoffs = new FakeHandoffsClient();
  threads.agents.set(alpha.id, "s-alpha");
  threads.agents.set(beta.id, "s-beta");
  return { agents, sessions, threads, handoffs, alpha, beta };
}

it("starts a workspace conversation from the main canvas and returns there from an existing thread", async () => {
  const { agents, sessions, threads, handoffs } = fixture();
  const view = render(<ConversationsPanel folder="C:\\work" client={threads} agentsClient={agents} sessionsClient={sessions} handoffsClient={handoffs} />);
  await settle();
  const main = view.container.querySelector(".wc-main") as HTMLElement;
  expect(within(main).getByRole("heading", { name: "What would you like to work on?" })).toBeTruthy();
  expect(screen.getByRole("tablist", { name: "Open conversations" })).toBeTruthy();
  expect(screen.getAllByRole("button", { name: "New conversation" }).length).toBeGreaterThan(0);

  fireEvent.change(within(main).getByRole("textbox", { name: "New conversation" }), { target: { value: "Build review" } });
  fireEvent.click(within(main).getByRole("button", { name: "Create" }));
  await settle();
  expect(threads.threads).toHaveLength(1);
  expect(within(main).getByRole("heading", { name: "Build review" })).toBeTruthy();
  const tabs = screen.getByRole("tablist", { name: "Open conversations" });
  expect(within(tabs).getByRole("tab", { name: "Build review" }).getAttribute("aria-selected")).toBe("true");

  fireEvent.click(screen.getByRole("button", { name: "New conversation" }));
  expect(within(main).getByRole("heading", { name: "What would you like to work on?" })).toBeTruthy();
  expect(within(tabs).getByRole("tab", { name: "Build review" }).getAttribute("aria-selected")).toBe("false");
  fireEvent.click(within(main).getByRole("button", { name: "Back to conversation" }));
  expect(within(main).getByRole("heading", { name: "Build review" })).toBeTruthy();
  expect(threads.threads).toHaveLength(1);

  // closing the tab does not delete the conversation: the history still lists it and opens it again as a tab
  fireEvent.click(screen.getByRole("button", { name: "Close Build review" }));
  expect(within(tabs).queryByRole("tab", { name: "Build review" })).toBeNull();
  expect(threads.threads).toHaveLength(1);
  fireEvent.click(screen.getByRole("button", { name: "Conversation history" }));
  fireEvent.click(within(screen.getByRole("menu", { name: "All conversations" })).getByRole("menuitem", { name: "Build review" }));
  await settle();
  expect(within(screen.getByRole("tablist", { name: "Open conversations" })).getByRole("tab", { name: "Build review" }).getAttribute("aria-selected")).toBe("true");
});

it("closes the conversation history when the owner presses elsewhere", async () => {
  const { agents, sessions, threads, handoffs } = fixture();
  render(<ConversationsPanel folder="C:\\work" client={threads} agentsClient={agents} sessionsClient={sessions} handoffsClient={handoffs} />);
  await settle();
  fireEvent.click(screen.getByRole("button", { name: "Conversation history" }));
  expect(screen.getByRole("menu", { name: "All conversations" })).toBeTruthy();
  fireEvent.pointerDown(document.body);
  expect(screen.queryByRole("menu", { name: "All conversations" })).toBeNull();
});

it("brings the open tabs and the chosen one back after a restart, and drops a tab whose conversation is gone", async () => {
  const { agents, sessions, threads, handoffs } = fixture();
  const cwd = "C:\\\\work";
  await threads.create(cwd, "First");
  await threads.create(cwd, "Second");
  await threads.create(cwd, "Third");
  const panel = () => <ConversationsPanel folder={cwd} client={threads} agentsClient={agents} sessionsClient={sessions} handoffsClient={handoffs} />;
  const first = render(panel());
  await settle();
  fireEvent.click(screen.getByRole("button", { name: "Conversation history" }));
  fireEvent.click(within(screen.getByRole("menu", { name: "All conversations" })).getByRole("menuitem", { name: "First" }));
  await settle();
  const names = () => within(screen.getByRole("tablist", { name: "Open conversations" })).getAllByRole("tab").map((tab) => `${tab.textContent}:${tab.getAttribute("aria-selected")}`);
  expect(names()).toEqual(["Third:false", "First:true"]);
  first.unmount();
  threads.threads = threads.threads.filter((item) => item.title !== "Third");
  render(panel());
  await settle();
  expect(names()).toEqual(["First:true"]);
});

it("keeps Delete out of the thread row: it is the one item under the thread's More menu", async () => {
  const { agents, sessions, threads, handoffs } = fixture();
  render(<ConversationsPanel folder="C:\\work" client={threads} agentsClient={agents} sessionsClient={sessions} handoffsClient={handoffs} />);
  await settle();
  fireEvent.change(screen.getByRole("textbox", { name: "New conversation" }), { target: { value: "Build review" } });
  fireEvent.click(screen.getByRole("button", { name: "Create" }));
  await settle();
  fireEvent.click(screen.getByRole("button", { name: "Conversation history" }));
  expect(screen.queryByRole("menuitem", { name: /Delete/ }), "no Delete beside More until it is opened").toBeNull();
  expect(screen.queryByRole("button", { name: /Delete/ })).toBeNull();
  fireEvent.click(screen.getByRole("button", { name: "Actions for Build review" }));
  fireEvent.click(screen.getByRole("menuitem", { name: "Delete Build review" }));
  await settle();
  expect(threads.threads).toHaveLength(0);
});

it("keeps one workspace thread while a plain message goes to the orchestrator and @ picks another agent", async () => {
  const { agents, sessions, threads, handoffs, alpha, beta } = fixture();
  render(<ConversationsPanel folder="C:\work" client={threads} agentsClient={agents} sessionsClient={sessions} handoffsClient={handoffs} onBringIn={() => undefined} />);
  await settle();
  expect(screen.queryByRole("button", { name: "Bring in a template" })).toBeNull();
  fireEvent.change(screen.getByRole("textbox", { name: "New conversation" }), { target: { value: "Build review" } });
  fireEvent.click(screen.getByRole("button", { name: "Create" }));
  await settle();
  expect(screen.queryByRole("combobox", { name: "Send to agent" })).toBeNull();
  expect(screen.queryByRole("button", { name: "Bring in a template" })).toBeNull();
  const message = screen.getByRole("textbox", { name: "Message" });
  fireEvent.change(message, { target: { value: "Review this plan" } });
  // no routing line and no Resume button: typing does the routing, and sending wakes a suspended session
  expect(screen.queryByText(/Sending to/)).toBeNull();
  expect(screen.queryByRole("button", { name: /Resume/ })).toBeNull();
  // the header holds a title and one menu; search and export are in it
  expect(screen.queryByRole("searchbox", { name: "Search this conversation" })).toBeNull();
  expect(screen.queryByRole("button", { name: "Export this conversation" })).toBeNull();
  fireEvent.click(screen.getByRole("button", { name: "Conversation options" }));
  expect(screen.getByRole("menuitem", { name: "Export as Markdown" })).toBeTruthy();
  fireEvent.click(screen.getByRole("menuitem", { name: "Search this conversation" }));
  expect(screen.getByRole("searchbox", { name: "Search this conversation" })).toBeTruthy();
  // the add menu offers a file and a mention
  fireEvent.click(screen.getByRole("button", { name: "Add to message" }));
  fireEvent.click(screen.getByRole("menuitem", { name: "Mention an agent" }));
  expect((message as HTMLTextAreaElement).value).toBe("Review this plan @");
  fireEvent.change(message, { target: { value: "Review this plan" } });
  fireEvent.click(screen.getByRole("button", { name: "Send" }));
  await settle();
  // the text typed in the start box is the first message as well as the title
  expect(threads.calls).toEqual([`${alpha.id}:Build review`, `${alpha.id}:Review this plan`]);
  expect(within(screen.getByRole("log", { name: "Workspace conversation" })).getAllByText("You → Alpha").length, "the first message and this one").toBe(2);
  fireEvent.change(message, { target: { value: "@" } });
  const choices = screen.getByRole("listbox", { name: "Agents in this workspace" });
  expect(within(choices).getByRole("option", { name: "Alpha" })).toBeTruthy();
  expect(within(choices).getByRole("option", { name: "Beta" })).toBeTruthy();
  fireEvent.click(within(choices).getByRole("option", { name: "Beta" }));
  expect((message as HTMLTextAreaElement).value).toBe("@Beta ");
  fireEvent.change(message, { target: { value: "@Beta Now build it" } });
  fireEvent.click(screen.getByRole("button", { name: "Send" }));
  await settle();
  expect(threads.calls).toEqual([`${alpha.id}:Build review`, `${alpha.id}:Review this plan`, `${beta.id}:@Beta Now build it`]);
  expect(screen.getByRole("heading", { name: "Build review" })).toBeTruthy();
  expect(within(screen.getByRole("log", { name: "Workspace conversation" })).getAllByText(/^You →/)).toHaveLength(3);
});

it("shows_each_message_with_a_picture_a_name_and_a_time_and_replies_from_an_icon", async () => {
  const { agents, sessions, threads, handoffs } = fixture();
  threads.threads.push({ thread_id: "thread-1", title: "Build review", workspace_cwd: "C:\\work", created_ms: 1 });
  threads.memberRows.push({ session_id: "s-beta", attached_after_event_id: 0 });
  threads.rows.push({ id: 1, event: { v: 1, session_id: "s-beta", seq: 2, at_ms: 60_000, kind: { type: "agent_text", text: "First finding" } } });
  render(<ConversationsPanel folder="C:\work" client={threads} agentsClient={agents} sessionsClient={sessions} handoffsClient={handoffs} />);
  await screen.findByText("First finding");
  const log = within(screen.getByRole("log", { name: "Workspace conversation" }));
  const message = screen.getByText("First finding").closest("article") as HTMLElement;
  expect(within(message).getByText("Beta"), "the name is the message's heading line").toBeTruthy();
  expect(message.querySelector("time"), "and so is the time").toBeTruthy();
  expect(message.querySelector(".wc-avatar")?.textContent, "the picture is the agent's initials").toBe("B");
  const reply = log.getAllByRole("button", { name: "Reply to Beta" })[0];
  expect(reply.textContent, "Reply is an icon with a name, not a text link").toBe("");
});

it("targets_an_agent_from_its_reply", async () => {
  const { agents, sessions, threads, handoffs, beta } = fixture();
  threads.threads.push({ thread_id: "thread-1", title: "Build review", workspace_cwd: "C:\\work", created_ms: 1 });
  threads.memberRows.push({ session_id: "s-beta", attached_after_event_id: 0 });
  threads.rows.push({ id: 1, event: { v: 1, session_id: "s-beta", seq: 2, at_ms: 1, kind: { type: "agent_text", text: "I found the parser issue" } } });
  render(<ConversationsPanel folder="C:\work" client={threads} agentsClient={agents} sessionsClient={sessions} handoffsClient={handoffs} />);
  const reply = await screen.findByRole("button", { name: "Reply to Beta" });
  const message = screen.getByRole("textbox", { name: "Message" }) as HTMLTextAreaElement;
  fireEvent.change(message, { target: { value: "Please fix it" } });
  fireEvent.click(reply);
  expect(document.activeElement).toBe(message);
  expect(message.value).toBe("@Beta Please fix it");
  expect(threads.calls).toEqual([]);
  fireEvent.click(screen.getByRole("button", { name: "Send" }));
  await settle();
  expect(threads.calls).toEqual([`${beta.id}:@Beta Please fix it`]);
});

it("targets_a_thread_participant", async () => {
  const { agents, sessions, threads, handoffs } = fixture();
  sessions.availableBackends = ["claude"];
  threads.threads.push({ thread_id: "thread-1", title: "Build review", workspace_cwd: "C:\\work", created_ms: 1 });
  threads.memberRows.push({ session_id: "s-alpha", attached_after_event_id: 0 }, { session_id: "s-beta", attached_after_event_id: 0 }, { session_id: "unknown", attached_after_event_id: 0 });
  render(<ConversationsPanel folder="C:\work" client={threads} agentsClient={agents} sessionsClient={sessions} handoffsClient={handoffs} />);
  const participant = await screen.findByRole("button", { name: "Message Alpha" });
  expect(screen.queryByRole("button", { name: "Message Beta" })).toBeNull();
  const message = screen.getByRole("textbox", { name: "Message" }) as HTMLTextAreaElement;
  fireEvent.change(message, { target: { value: "Keep this draft" } });
  fireEvent.click(participant);
  expect(document.activeElement).toBe(message);
  expect(message.value).toBe("@Alpha Keep this draft");
  expect(threads.calls).toEqual([]);
});

it("lists agents once in the Command layout: in the left panel, not again on the right", async () => {
  const { agents, sessions, threads, handoffs } = fixture();
  threads.threads.push({ thread_id: "thread-1", title: "Build review", workspace_cwd: "C:/work", created_ms: 1 });
  threads.memberRows.push({ session_id: "s-alpha", attached_after_event_id: 0 });
  render(<ConversationsPanel folder="C:/work" client={threads} agentsClient={agents} sessionsClient={sessions} handoffsClient={handoffs} layout="command" />);
  await settle();
  await settle();
  const left = screen.getByRole("complementary", { name: /Threads, agents, worktrees and pull requests/ });
  expect(within(left).getByRole("region", { name: "Agents in this folder" })).toBeTruthy();
  expect(screen.queryByText("Agents in this conversation")).toBeNull();
  expect(screen.queryByText("Working now")).toBeNull();
  expect(screen.getByText(/Agent-to-agent work/)).toBeTruthy();
});

it("offers to bring in a folder when none is open, instead of a dead-end line", async () => {
  const { agents, sessions, threads, handoffs } = fixture();
  const onBringIn = vi.fn();
  render(<ConversationsPanel folder="" client={threads} agentsClient={agents} sessionsClient={sessions} handoffsClient={handoffs} layout="command" onBringIn={onBringIn} />);
  await settle();
  expect(screen.getByText("Open a project folder to start a conversation.")).toBeTruthy();
  fireEvent.click(screen.getByRole("button", { name: "Bring in a folder" }));
  expect(onBringIn).toHaveBeenCalledOnce();
});

it("retains a failed send draft and scopes conversations to the selected folder", async () => {
  const { agents, sessions, threads, handoffs } = fixture();
  threads.threads.push({ thread_id: "thread-1", title: "Workspace A", workspace_cwd: "C:\\work", created_ms: 1 });
  threads.threads.push({ thread_id: "thread-2", title: "Workspace B", workspace_cwd: "C:\\other", created_ms: 2 });
  threads.failSend = true;
  const view = render(<ConversationsPanel folder="C:\work" client={threads} agentsClient={agents} sessionsClient={sessions} handoffsClient={handoffs} />);
  await settle();
  fireEvent.change(screen.getByRole("textbox", { name: "Message" }), { target: { value: "Keep this draft" } });
  fireEvent.click(screen.getByRole("button", { name: "Send" }));
  await settle();
  expect(screen.getByRole("alert").textContent).toContain("did not receive");
  expect((screen.getByRole("textbox", { name: "Message" }) as HTMLTextAreaElement).value).toBe("Keep this draft");
  view.rerender(<ConversationsPanel folder="C:\other" client={threads} agentsClient={agents} sessionsClient={sessions} handoffsClient={handoffs} />);
  await settle();
  expect(screen.queryByRole("tab", { name: "Workspace A" })).toBeNull();
  expect(screen.getByRole("tab", { name: "Workspace B" })).toBeTruthy();
});

it("opens on the conversation, shows the raw agent sessions when asked for, and goes back", async () => {
  const { agents, sessions, threads, handoffs } = fixture();
  const view = render(<SessionsPanel folder="C:\work" client={sessions} agentsClient={agents} threadsClient={threads} handoffsClient={handoffs} />);
  await settle();
  expect(screen.getByRole("region", { name: "Workspace conversations" })).toBeTruthy();
  expect(screen.queryByRole("navigation", { name: "Session views" })).toBeNull();
  view.rerender(<SessionsPanel folder="C:\work" client={sessions} agentsClient={agents} threadsClient={threads} handoffsClient={handoffs} individualAsk={1} />);
  await settle();
  expect(screen.getByRole("region", { name: "Agent sessions" })).toBeTruthy();
  fireEvent.click(screen.getByRole("button", { name: "Back to conversations" }));
  await settle();
  expect(screen.getByRole("region", { name: "Workspace conversations" })).toBeTruthy();
});

it("shows participant work and project hand-offs without claiming a thread link", async () => {
  const { agents, sessions, threads, handoffs, alpha, beta } = fixture();
  const outsider = agents.seed({ name: "Outside agent", backend: "claude" });
  threads.threads.push({ thread_id: "thread-1", title: "Build review", workspace_cwd: "C:\\work", created_ms: 1 });
  threads.memberRows.push({ session_id: "s-alpha", attached_after_event_id: 0 }, { session_id: "s-beta", attached_after_event_id: 0 });
  handoffs.seed({ sender_id: alpha.id, target_id: beta.id, task: "Implement parser", status: "replied", reply: "Parser is ready" });
  handoffs.seed({ sender_id: outsider.id, target_id: outsider.id, task: "Unrelated project work" });
  render(<ConversationsPanel folder="C:\work" client={threads} agentsClient={agents} sessionsClient={sessions} handoffsClient={handoffs} />);
  await settle();
  await settle();

  await screen.findByText("Other project work · unlinked");
  const inspector = screen.getByRole("complementary", { name: "Agent work and hand-offs" });
  expect(within(inspector).getByText("Agents in this conversation")).toBeTruthy();
  expect(within(inspector).getByText(/Older project hand-offs remain separate/)).toBeTruthy();
  expect(within(inspector).getByText("Other project work · unlinked")).toBeTruthy();
  expect(within(inspector).getAllByText("Ready")).toHaveLength(2);
  act(() => { sessions.push("s-alpha", { type: "agent_text", text: "Work started" }, "running"); });
  await act(async () => { await new Promise((resolve) => setTimeout(resolve, 180)); });
  expect(within(inspector).getByText("Working")).toBeTruthy();
  expect(within(inspector).queryByText("Unrelated project work")).toBeNull();
  fireEvent.click(within(inspector).getByRole("button", { name: /Alpha → Beta.*Implement parser/ }));
  await settle();
  const details = within(inspector).getByRole("region", { name: "Hand-off details" });
  expect(within(details).getByText("Implement parser")).toBeTruthy();
  expect(within(details).getByText("Parser is ready")).toBeTruthy();
  expect(handoffs.calls).toContain("read h-1");
});

it("shows a hand-off only in its recorded conversation and keeps older work unlinked", async () => {
  const { agents, sessions, threads, handoffs, alpha, beta } = fixture();
  threads.threads.push(
    { thread_id: "thread-1", title: "First conversation", workspace_cwd: "C:\\work", created_ms: 1 },
    { thread_id: "thread-2", title: "Second conversation", workspace_cwd: "C:\\work", created_ms: 2 }
  );
  threads.memberRows.push({ session_id: "s-alpha", attached_after_event_id: 0 });
  handoffs.seed({ sender_id: alpha.id, target_id: beta.id, thread_id: "thread-1", task: "Linked task", status: "replied", reply: "Linked reply" });
  handoffs.seed({ sender_id: alpha.id, target_id: beta.id, thread_id: "thread-2", task: "Other thread task" });
  handoffs.seed({ sender_id: alpha.id, target_id: beta.id, task: "Older unlinked task" });
  render(<ConversationsPanel folder="C:\work" client={threads} agentsClient={agents} sessionsClient={sessions} handoffsClient={handoffs} />);
  await settle();
  await settle();
  await screen.findByText("In this conversation");
  const inspector = screen.getByRole("complementary", { name: "Agent work and hand-offs" });
  expect(within(inspector).getByText("In this conversation")).toBeTruthy();
  expect(within(inspector).getByText("Other project work · unlinked")).toBeTruthy();
  expect(within(inspector).queryByText("Other thread task")).toBeNull();
  fireEvent.click(within(inspector).getByRole("button", { name: /Linked task/ }));
  await settle();
  expect(within(inspector).getByText("Linked reply")).toBeTruthy();
  fireEvent.click(screen.getByRole("button", { name: "Conversation history" }));
  fireEvent.click(screen.getByRole("menuitem", { name: "Second conversation" }));
  await settle();
  expect(screen.queryByText("Linked task")).toBeNull();
  expect(screen.getByRole("button", { name: /Other thread task/ })).toBeTruthy();
});

it("drops old hand-off detail and list responses when the thread or folder changes", async () => {
  const { agents, sessions, threads, handoffs, alpha, beta } = fixture();
  threads.threads.push(
    { thread_id: "thread-1", title: "First conversation", workspace_cwd: "C:\\work", created_ms: 1 },
    { thread_id: "thread-2", title: "Second conversation", workspace_cwd: "C:\\work", created_ms: 2 },
    { thread_id: "thread-3", title: "Other folder", workspace_cwd: "C:\\other", created_ms: 3 }
  );
  threads.memberRows.push({ session_id: "s-alpha", attached_after_event_id: 0 });
  handoffs.seed({ sender_id: alpha.id, target_id: beta.id, task: "Project task" });
  const view = render(<ConversationsPanel folder="C:\work" client={threads} agentsClient={agents} sessionsClient={sessions} handoffsClient={handoffs} />);
  await settle();
  await settle();
  await screen.findByRole("button", { name: /Alpha → Beta.*Project task/ });
  const releaseRead = handoffs.holdNext("read");
  fireEvent.click(screen.getByRole("button", { name: /Alpha → Beta.*Project task/ }));
  fireEvent.click(screen.getByRole("button", { name: "Conversation history" }));
  fireEvent.click(screen.getByRole("menuitem", { name: "Second conversation" }));
  await settle();
  await act(async () => { releaseRead(); });
  expect(screen.queryByRole("region", { name: "Hand-off details" })).toBeNull();

  const releaseList = handoffs.holdNext("list");
  fireEvent.click(screen.getByRole("button", { name: "Refresh" }));
  view.rerender(<ConversationsPanel folder="C:\other" client={threads} agentsClient={agents} sessionsClient={sessions} handoffsClient={handoffs} />);
  await settle();
  await act(async () => { releaseList(); });
  await settle();
  expect(screen.getByRole("tab", { name: "Other folder" })).toBeTruthy();
  expect(screen.queryByText("Project task")).toBeNull();
});

it("interrupts a working agent explicitly and keeps the reply unsent until its turn ends", async () => {
  const { agents, sessions, threads, handoffs, alpha } = fixture();
  threads.threads.push({ thread_id: "thread-1", title: "Build review", workspace_cwd: "C:\\work", created_ms: 1 });
  threads.memberRows.push({ session_id: "s-alpha", attached_after_event_id: 0 });
  sessions.push("s-alpha", { type: "agent_text", text: "Working on it" }, "running", false);
  render(<ConversationsPanel folder="C:\work" client={threads} agentsClient={agents} sessionsClient={sessions} handoffsClient={handoffs} />);
  await settle();
  fireEvent.change(screen.getByRole("textbox", { name: "Message" }), { target: { value: "Please check the edge case" } });
  expect(screen.queryByRole("button", { name: "Send" })).toBeNull();
  fireEvent.click(screen.getByRole("button", { name: "Interrupt to reply" }));
  await settle();
  expect(sessions.calls).toContain("interrupt");
  expect(threads.calls).toEqual([]);
  expect((screen.getByRole("textbox", { name: "Message" }) as HTMLTextAreaElement).value).toBe("Please check the edge case");
  expect(screen.getByText(/Your reply is still a draft/)).toBeTruthy();

  act(() => { sessions.push("s-alpha", { type: "turn_ended", ok: false, reason: "interrupted" }, "idle"); });
  await act(async () => { await new Promise((resolve) => setTimeout(resolve, 180)); });
  expect((screen.getByRole("button", { name: "Send" }) as HTMLButtonElement).disabled).toBe(false);
  fireEvent.click(screen.getByRole("button", { name: "Send" }));
  await settle();
  expect(threads.calls).toEqual([`${alpha.id}:Please check the edge case`]);
});

it("queues a message written while the agent works, and sends it when the turn ends", async () => {
  const { agents, sessions, threads, handoffs, alpha } = fixture();
  threads.threads.push({ thread_id: "thread-1", title: "Build review", workspace_cwd: "C:\\work", created_ms: 1 });
  threads.memberRows.push({ session_id: "s-alpha", attached_after_event_id: 0 });
  sessions.push("s-alpha", { type: "agent_text", text: "Working on it" }, "running", false);
  render(<ConversationsPanel folder="C:\work" client={threads} agentsClient={agents} sessionsClient={sessions} handoffsClient={handoffs} />);
  await settle();
  fireEvent.change(screen.getByRole("textbox", { name: "Message" }), { target: { value: "Then run the checks" } });
  fireEvent.click(screen.getByRole("button", { name: "Queue" }));
  await settle();
  expect(threads.calls).toEqual([]);
  expect(within(screen.getByRole("list", { name: "Queued messages" })).getByText(/Then run the checks/)).toBeTruthy();
  expect((screen.getByRole("textbox", { name: "Message" }) as HTMLTextAreaElement).value).toBe("");

  act(() => { sessions.push("s-alpha", { type: "turn_ended", ok: true, reason: null }, "idle"); });
  await act(async () => { await new Promise((resolve) => setTimeout(resolve, 180)); });
  await settle();
  expect(threads.calls).toEqual([`${alpha.id}:Then run the checks`]);
  expect(screen.queryByRole("list", { name: "Queued messages" })).toBeNull();
});

it("stops a working agent with no reply written, and shows a failed turn in the thread", async () => {
  const { agents, sessions, threads, handoffs } = fixture();
  threads.threads.push({ thread_id: "thread-1", title: "Build review", workspace_cwd: "C:\\work", created_ms: 1 });
  threads.memberRows.push({ session_id: "s-alpha", attached_after_event_id: 0 });
  threads.rows.push({ id: 1, event: { v: 1, session_id: "s-alpha", seq: 3, at_ms: 1, kind: { type: "turn_ended", ok: false, reason: "out of credit" } } });
  sessions.push("s-alpha", { type: "agent_text", text: "Working on it" }, "running", false);
  render(<ConversationsPanel folder="C:\work" client={threads} agentsClient={agents} sessionsClient={sessions} handoffsClient={handoffs} />);
  await settle();
  expect(within(screen.getByRole("log", { name: "Workspace conversation" })).getByText("Alpha\u0027s turn failed: out of credit")).toBeTruthy();
  fireEvent.click(screen.getByRole("button", { name: "Stop this agent\u0027s turn" }));
  await settle();
  expect(sessions.calls).toContain("interrupt");
});

it("shows tool calls as collapsed rows and lists the files the agent changed, each opening in the editor", async () => {
  const { agents, sessions, threads, handoffs } = fixture();
  const opened: string[] = [];
  threads.threads.push({ thread_id: "thread-1", title: "Build review", workspace_cwd: "C:\\work", created_ms: 1 });
  threads.memberRows.push({ session_id: "s-alpha", attached_after_event_id: 0 });
  threads.rows.push({ id: 1, event: { v: 1, session_id: "s-alpha", seq: 3, at_ms: 1, kind: { type: "tool_used", tool: "Read", summary: "src/a.ts" } } });
  threads.rows.push({ id: 2, event: { v: 1, session_id: "s-alpha", seq: 4, at_ms: 2, kind: { type: "tool_used", tool: "Edit", summary: "src/a.ts", file: "C:/work/src/a.ts" } } });
  threads.rows.push({ id: 3, event: { v: 1, session_id: "s-alpha", seq: 5, at_ms: 3, kind: { type: "tool_used", tool: "Write", file: "C:/work/src/a.ts" } } });
  render(<ConversationsPanel folder="C:\work" client={threads} agentsClient={agents} sessionsClient={sessions} handoffsClient={handoffs} onOpenFile={(path) => opened.push(path)} />);
  await settle();
  const log = screen.getByRole("log", { name: "Workspace conversation" });
  // three calls in a row are one group that opens to the list
  expect(within(log).getByText("Alpha used 3 tools: Read, Edit, Write")).toBeTruthy();
  expect(log.querySelectorAll(".wc-tool-list li").length).toBe(3);
  const strip = within(screen.getByRole("group", { name: "Files changed in this conversation" }));
  expect(strip.getAllByRole("button").length, "one file edited twice is listed once").toBe(1);
  fireEvent.click(strip.getByRole("button", { name: "a.ts" }));
  expect(opened).toEqual(["C:/work/src/a.ts"]);
});

it("keeps the draft and reports a refused interrupt", async () => {
  const { agents, sessions, threads, handoffs } = fixture();
  threads.threads.push({ thread_id: "thread-1", title: "Build review", workspace_cwd: "C:\\work", created_ms: 1 });
  threads.memberRows.push({ session_id: "s-alpha", attached_after_event_id: 0 });
  sessions.push("s-alpha", { type: "agent_text", text: "Working on it" }, "running", false);
  sessions.failNext("interrupt", "wrong_state", "The turn already ended");
  render(<ConversationsPanel folder="C:\work" client={threads} agentsClient={agents} sessionsClient={sessions} handoffsClient={handoffs} />);
  await settle();
  fireEvent.change(screen.getByRole("textbox", { name: "Message" }), { target: { value: "Do not lose this" } });
  fireEvent.click(screen.getByRole("button", { name: "Interrupt to reply" }));
  await settle();
  expect(screen.getByRole("alert").textContent).toContain("The interrupt was not confirmed");
  expect((screen.getByRole("textbox", { name: "Message" }) as HTMLTextAreaElement).value).toBe("Do not lose this");
  expect(threads.calls).toEqual([]);
});

it("lists only the open pull requests for the open folder and opens the one that is chosen", async () => {
  const { agents, sessions, threads, handoffs } = fixture();
  const reads: number[] = [];
  const listed: string[] = [];
  const pullRequests = {
    async list(repo: string) {
      listed.push(repo);
      return [
        { number: 4, title: "Import chooser", url: "https://github.com/SeayInsights/dream-cmd/pull/4", head: "feat/import", base: "main" },
        { number: 12, title: "Other repo", url: "", head: "feat/other", base: "main" }
      ];
    },
    async read(repo: string, number: number) {
      expect(repo).toBe(listed[0]);
      reads.push(number);
      return { number, title: "Import chooser", url: "https://github.com/SeayInsights/dream-cmd/pull/4", head: "feat/import", base: "main", body: "Bring a folder in.", additions: 3, deletions: 1, files: [{ path: "src/a.ts", additions: 3, deletions: 1 }] };
    }
  };
  render(<ConversationsPanel folder="C:/work" client={threads} agentsClient={agents} sessionsClient={sessions} handoffsClient={handoffs} layout="command" pullRequests={pullRequests} />);
  await settle();
  fireEvent.click(screen.getByRole("tab", { name: "Pull requests" }));
  await settle();
  const prs = screen.getByRole("region", { name: "Pull requests" });
  fireEvent.click(within(prs).getByRole("button", { name: "View pull request 4: Import chooser" }));
  await settle();
  const detail = within(prs).getByRole("article", { name: "Pull request 4" });
  expect(detail.textContent).toContain("Bring a folder in.");
  expect(detail.textContent).toContain("src/a.ts");
  expect(reads).toEqual([4]);
  expect(listed).toEqual(["C:/work"]);
});

it("keeps the threads, agents and worktrees in the left panel of the command layout, and the work on the right", async () => {
  const { agents, sessions, threads, handoffs } = fixture();
  const view = render(<ConversationsPanel folder="C:/work" client={threads} agentsClient={agents} sessionsClient={sessions} handoffsClient={handoffs} layout="command" selectedProjectId="project-1" />);
  await settle();
  const left = screen.getByRole("complementary", { name: "Threads, agents, worktrees and pull requests" });
  expect(within(left).getByRole("tablist", { name: "Open conversations" })).toBeTruthy();
  expect(within(left).getByRole("region", { name: "Agents in this folder" })).toBeTruthy();
  expect(within(left).getByRole("tab", { name: "Worktrees" }).getAttribute("aria-selected")).toBe("true");
  expect(view.container.querySelector(".wc-main .wc-tabbar")).toBeNull();
  expect(within(view.container.querySelector(".wc-right") as HTMLElement).getByRole("region", { name: "Open work" })).toBeTruthy();
});

it("opens the work order that is chosen", async () => {
  const { agents, sessions, threads, handoffs } = fixture();
  render(<ConversationsPanel folder="C:/work" client={threads} agentsClient={agents} sessionsClient={sessions} handoffsClient={handoffs} layout="command" selectedProjectId="project-1" workOrders={{
    async graph() {
      return {
        route: "graph",
        projectId: "project-1",
        milestones: [{ id: "mile", title: "Launch", status: "active", orderIndex: 1 }],
        workOrders: [{ id: "wo", title: "Import folder", status: "in_progress", workOrderType: "ui_page", milestoneId: "mile", sequenceOrder: 1, blockReason: null, createdAt: "2026-12-24", updatedAt: "2026-12-24", dependsOn: [] }],
        tasks: [{ id: "task", workOrderId: "wo", title: "Read the folder", status: "ready" }],
        referenced: [],
        countsByStatus: []
      };
    }
  }} />);
  await settle();
  const work = screen.getByRole("region", { name: "Open work" });
  fireEvent.click(within(work).getByRole("button", { name: "View work order Import folder" }));
  const detail = within(work).getByRole("article", { name: "Work order Import folder" });
  expect(detail.textContent).toContain("Launch");
  expect(detail.textContent).toContain("Read the folder");
  expect(detail.textContent).toContain("in_progress");
  fireEvent.click(within(work).getByRole("button", { name: "View work order Import folder" }));
  expect(within(work).queryByRole("article", { name: "Work order Import folder" })).toBeNull();
  expect(within(work).getByRole("button", { name: "View work order Import folder" }).getAttribute("aria-pressed")).toBe("false");
});

it("adds the current changes as a chip above the box, sends them in front of the message, and clears the chip after sending", async () => {
  const { agents, sessions, threads, handoffs, alpha } = fixture();
  const git = { status: async () => ({ branch: { head: "main", detached: false, oid: null, upstream: null, ahead: null, behind: null }, files: [{ path: "src/a.ts", origPath: null, index: null, worktree: "M", kind: "ordinary" as const }], truncated: false, total: 1, notices: [] }) };
  render(<ConversationsPanel folder="C:\work" client={threads} agentsClient={agents} sessionsClient={sessions} handoffsClient={handoffs} git={git} />);
  await settle();
  fireEvent.change(screen.getByRole("textbox", { name: "New conversation" }), { target: { value: "Build review" } });
  fireEvent.click(screen.getByRole("button", { name: "Create" }));
  await settle();
  fireEvent.click(screen.getByRole("button", { name: "Add to message" }));
  fireEvent.click(screen.getByRole("menuitem", { name: "Add current changes" }));
  await settle();
  const chips = screen.getByRole("list", { name: "Context added to the message" });
  expect(within(chips).getByText("Changes (1)")).toBeTruthy();
  // a chip can be taken off again
  fireEvent.click(within(chips).getByRole("button", { name: "Remove Changes (1)" }));
  expect(screen.queryByRole("list", { name: "Context added to the message" })).toBeNull();
  fireEvent.click(screen.getByRole("button", { name: "Add to message" }));
  fireEvent.click(screen.getByRole("menuitem", { name: "Add current changes" }));
  await settle();
  fireEvent.change(screen.getByRole("textbox", { name: "Message" }), { target: { value: "Check these" } });
  fireEvent.click(screen.getByRole("button", { name: "Send" }));
  await settle();
  const sent = threads.calls[threads.calls.length - 1] ?? "";
  expect(sent.startsWith(`${alpha.id}:[context: Changes (1)]\nChanged files on main:\n`)).toBe(true);
  expect(sent.endsWith("src/a.ts\n\nCheck these")).toBe(true);
  expect(screen.queryByRole("list", { name: "Context added to the message" })).toBeNull();
});

it("shows a context meter that grows with the draft, takes a file dragged from Files, and says a pasted picture cannot be attached", async () => {
  const { agents, sessions, threads, handoffs } = fixture();
  const fs = {
    read: async (_root: string, path: string) => ({ text: `contents of ${path}`, bom: false, size: 10, version: "v" }),
    list: async () => ({ entries: [{ name: "a.ts", kind: "file" }, { name: "lib", kind: "directory" }], truncated: false, total: 2, hidden: [] })
  } as never;
  render(<ConversationsPanel folder="C:\work" client={threads} agentsClient={agents} sessionsClient={sessions} handoffsClient={handoffs} fs={fs} />);
  await settle();
  fireEvent.change(screen.getByRole("textbox", { name: "New conversation" }), { target: { value: "Build review" } });
  fireEvent.click(screen.getByRole("button", { name: "Create" }));
  await settle();
  const meter = () => Number(screen.getByRole("meter", { name: "Context used" }).getAttribute("aria-valuenow"));
  const before = screen.getByRole("meter", { name: "Context used" }).textContent;
  fireEvent.change(screen.getByRole("textbox", { name: "Message" }), { target: { value: "x".repeat(40_000) } });
  expect(meter(), "40,000 characters is about 10,000 of 200,000 tokens").toBe(5);
  expect(screen.getByRole("meter", { name: "Context used" }).textContent).not.toBe(before);
  fireEvent.change(screen.getByRole("textbox", { name: "Message" }), { target: { value: "Look at this" } });
  const form = screen.getByRole("textbox", { name: "Message" }).closest("form") as HTMLElement;
  const drop = (kind: string, path: string) => fireEvent.drop(form, { dataTransfer: { getData: (type: string) => (type === "application/x-dream-command-file" ? JSON.stringify({ root: "C:\\work", path, kind }) : ""), files: [] } });
  drop("file", "src/a.ts");
  await settle();
  expect((screen.getByRole("textbox", { name: "Message" }) as HTMLTextAreaElement).value).toBe("Look at this\n\n[file: src/a.ts]\ncontents of src/a.ts");
  drop("directory", "src");
  await settle();
  expect((screen.getByRole("textbox", { name: "Message" }) as HTMLTextAreaElement).value.endsWith("[folder: src]\na.ts\nlib/")).toBe(true);
  fireEvent.paste(screen.getByRole("textbox", { name: "Message" }), { clipboardData: { items: [{ type: "image/png" }] } });
  expect(screen.getByRole("status").textContent).toMatch(/picture cannot be attached/);
});
