// @vitest-environment jsdom
import { act, cleanup, fireEvent, render, screen, within } from "@testing-library/react";
import { afterEach, describe, expect, it } from "vitest";
import { FakeSessionsClient } from "./fakeSessions";
import { IndividualSessionsPanel } from "./SessionsPanel";

afterEach(() => cleanup());

const settle = () => act(async () => void (await new Promise<void>((resolve) => setTimeout(resolve, 0))));
const press = (name: RegExp | string) => fireEvent.click(screen.getByRole("button", { name }));
const chat = () => within(screen.getByRole("log", { name: "Chat" }));
const type = (text: string) => fireEvent.change(screen.getByRole("textbox", { name: "Message" }), { target: { value: text } });

async function open(setup: (client: FakeSessionsClient) => void = () => {}, folder = "C:\\work") {
  const client = new FakeSessionsClient();
  setup(client);
  const view = render(<IndividualSessionsPanel client={client} folder={folder} />);
  await settle();
  return { client, view };
}

describe("SessionsPanel list", () => {
  it("reviews a handed draft and dispatches only after choosing a registered provider and pressing send", async () => {
    const client = new FakeSessionsClient();
    client.availableBackends = ["claude", "codex"];
    render(<IndividualSessionsPanel client={client} folder="C:\\work" prefill={{ text: "Review this", ask: 1 }} />);
    await settle();
    expect(client.calls).not.toContain("dispatch");
    const provider = screen.getByRole("combobox", { name: "Provider" }) as HTMLSelectElement;
    expect(provider.value).toBe("");
    expect((screen.getByRole("button", { name: "Start and send" }) as HTMLButtonElement).disabled).toBe(true);
    fireEvent.change(screen.getByRole("textbox", { name: "Review message" }), { target: { value: "Review this carefully" } });
    fireEvent.change(provider, { target: { value: "codex" } });
    fireEvent.click(screen.getByRole("button", { name: "Start and send" }));
    await settle();
    expect(client.calls).toContain("dispatch");
    expect(client.log("s1").map((event) => event.kind)).toContainEqual({ type: "message_sent", from: "owner", text: "Review this carefully" });
    expect(screen.getByText(/Working · codex/i)).toBeTruthy();
    expect((screen.getByRole("textbox", { name: "Message" }) as HTMLTextAreaElement).value).toBe("");
  });

  it("keeps a reviewed draft when dispatch is refused", async () => {
    const client = new FakeSessionsClient();
    client.failNext("dispatch", "provider_unavailable", "provider unavailable");
    render(<IndividualSessionsPanel client={client} folder="C:\\work" prefill={{ text: "Try this", ask: 1 }} />);
    await settle();
    fireEvent.click(screen.getByRole("button", { name: "Start and send" }));
    await settle();
    expect(screen.getByRole("alert").textContent).toContain("provider unavailable");
    expect((screen.getByRole("textbox", { name: "Review message" }) as HTMLTextAreaElement).value).toBe("Try this");
  });

  it("selects a started session after its first send fails, retaining the draft without starting a duplicate", async () => {
    const client = new FakeSessionsClient();
    client.failNextDispatchSend = true;
    render(<IndividualSessionsPanel client={client} folder="C:\\work" prefill={{ text: "Try this", ask: 1 }} />);
    await settle();
    fireEvent.click(screen.getByRole("button", { name: "Start and send" }));
    await settle();
    expect(screen.getByRole("alert").textContent).toContain("message was refused");
    expect((screen.getByRole("textbox", { name: "Message" }) as HTMLTextAreaElement).value).toBe("Try this");
    expect(screen.queryByRole("button", { name: "Start and send" })).toBeNull();
    expect(client.calls.filter((call) => call === "dispatch")).toHaveLength(1);
  });

  it("blocks a second dispatch when the failure does not identify whether a session started", async () => {
    const client = new FakeSessionsClient();
    client.failNext("dispatch", "dispatch_send_failed", "the result was lost");
    render(<IndividualSessionsPanel client={client} folder="C:\\work" prefill={{ text: "Try this", ask: 1 }} />);
    await settle();
    fireEvent.click(screen.getByRole("button", { name: "Start and send" }));
    await settle();
    expect(screen.getByText(/A session may have started/)).toBeTruthy();
    expect((screen.getByRole("button", { name: "Start and send" }) as HTMLButtonElement).disabled).toBe(true);
    expect(client.calls.filter((call) => call === "dispatch")).toHaveLength(1);
  });

  it("places a prefilled draft in the existing composer without sending and preserves an unsent draft", async () => {
    const client = new FakeSessionsClient();
    client.seed("a", "idle");
    const view = render(<IndividualSessionsPanel client={client} folder="C:\\work" prefill={{ text: "First idea", ask: 1 }} />);
    await settle();
    press(/idle/i);
    await settle();
    const message = screen.getByRole("textbox", { name: "Message" }) as HTMLTextAreaElement;
    expect(message.value).toBe("First idea");
    type("My unsent edits");
    view.rerender(<IndividualSessionsPanel client={client} folder="C:\\work" prefill={{ text: "Second idea", ask: 2 }} />);
    expect(message.value).toBe("My unsent edits\n\nSecond idea");
    expect(client.calls.some((call) => call.startsWith("send"))).toBe(false);
  });
  it("listens first and then reads the sessions, and says when there are none", async () => {
    const { client } = await open();
    expect(client.calls).toEqual(["backends", "subscribe", "list"]);
    expect(screen.getByText("No session yet.")).toBeTruthy();
  });

  it("lists each session with its state in words, its folder and its backend", async () => {
    await open((c) => {
      c.seed("a", "idle", [], { cwd: "C:\\one" });
      c.seed("b", "waiting_approval", [], { cwd: "C:\\two" });
      c.seed("c", "suspended", [], { cwd: "C:\\three", backend: "codex" });
      c.seed("d", "ended");
      c.seed("e", "running");
    });
    const rows = within(screen.getByRole("list", { name: "Sessions" })).getAllByRole("listitem");
    expect(rows.map((row) => row.textContent)).toEqual([
      "IdleC:\\oneclaude",
      "Waiting for an approvalC:\\twoclaude",
      "SuspendedC:\\threecodex",
      "EndedC:\\workclaude",
      "WorkingC:\\workclaude"
    ]);
  });

  it("says why the list is missing when the supervisor cannot be reached, in its words", async () => {
    await open((c) => c.failNext("list", "log_unavailable", "the sessions log cannot be opened"));
    expect(screen.getByRole("alert").textContent).toBe("the sessions log cannot be opened (log_unavailable)");
    expect(screen.queryByText("No session yet.")).toBeNull();
  });

  it("says the live feed could not be started, and still reads the list", async () => {
    const { client } = await open((c) => c.failNext("subscribe", "unexpected", "no events"));
    expect(screen.getByRole("alert").textContent).toContain("The live feed could not be started");
    expect(screen.getByRole("alert").textContent).toContain("no events (unexpected)");
    expect(screen.getByText("No session yet.")).toBeTruthy();
    expect(client.calls).toEqual(["backends", "subscribe", "list"]);
  });

  it("stops listening when it goes away, and does nothing with an event that comes after", async () => {
    const { client, view } = await open((c) => c.seed("a", "idle"));
    expect(client.listening).toBe(1);
    view.unmount();
    expect(client.listening).toBe(0);
    const before = client.calls.length;
    client.push("a", { type: "agent_text", text: "late" });
    expect(client.calls.length).toBe(before);
  });
});

describe("SessionsPanel start", () => {
  it("starts a Claude session in the open folder, selects it and shows it in the list", async () => {
    const { client } = await open();
    press(/start session/i);
    await settle();
    expect(client.calls.filter((c) => c === "start")).toHaveLength(1);
    expect(screen.getByText(/C:\\work$/, { selector: ".sp-folder" })).toBeTruthy();
    expect(chat().getByText("Session started with claude in C:\\work.")).toBeTruthy();
    expect(screen.getByRole("button", { name: /C:\\work/ }).getAttribute("aria-pressed")).toBe("true");
  });

  it("keeps what the live feed brought for the new session while the start was being answered", async () => {
    const { client } = await open();
    client.duringNextStart({ type: "backend_failed", reason: "the process died at once" }, "suspended");
    press(/start session/i);
    await settle();
    expect(chat().getByText("The agent's process failed: the process died at once")).toBeTruthy();
    expect(screen.getByText(/Suspended · claude/)).toBeTruthy();
  });

  it("says where it starts, and cannot start with no folder open, and says what to do", async () => {
    await open(() => {}, "");
    expect((screen.getByRole("button", { name: /start session/i }) as HTMLButtonElement).disabled).toBe(true);
    expect(screen.getByText(/open a folder in files first/i)).toBeTruthy();
  });

  it("shows the supervisor's refusal of a folder in its words and leaves the list as it was", async () => {
    const { client } = await open();
    client.failNext("start", "bad_folder", "the folder \"C:\\\\work\" cannot be used");
    press(/start session/i);
    await settle();
    expect(screen.getByRole("alert").textContent).toBe('the folder "C:\\\\work" cannot be used (bad_folder)');
    expect(screen.getByText("No session yet.")).toBeTruthy();
  });

  it("starts one session for one press, however many presses come while it is starting", async () => {
    const { client } = await open();
    const release = client.holdNext("start");
    press(/start session/i);
    await settle();
    expect((screen.getByRole("button", { name: /starting/i }) as HTMLButtonElement).disabled).toBe(true);
    release();
    await settle();
    expect(client.calls.filter((c) => c === "start")).toHaveLength(1);
  });
});

describe("SessionsPanel chat", () => {
  const withSession = (c: FakeSessionsClient) =>
    c.seed("a", "idle", [
      { type: "message_sent", from: "owner", text: "hello" },
      { type: "agent_text", text: "Hi, " },
      { type: "agent_text", text: "there." },
      { type: "turn_ended", ok: true, reason: null }
    ]);

  it("reads the whole log of a session when it is chosen and shows it as a chat", async () => {
    const { client } = await open(withSession);
    expect(client.calls).not.toContain("replay");
    press(/idle/i);
    await settle();
    expect(client.calls).toContain("replay");
    expect(chat().getByText("hello")).toBeTruthy();
    expect(chat().getByText("Hi, there.")).toBeTruthy();
    expect(chat().getByText("The reply is finished.")).toBeTruthy();
    expect(chat().getByText("You")).toBeTruthy();
    expect(chat().getByText("Agent")).toBeTruthy();
  });

  it("reads the log once however often the session is chosen again", async () => {
    const { client } = await open(withSession);
    press(/idle/i);
    await settle();
    press(/idle/i);
    await settle();
    expect(client.calls.filter((c) => c === "replay")).toHaveLength(1);
  });

  it("shows the agent's reply as it arrives, in one entry, and the state it leaves the session in", async () => {
    const { client } = await open(withSession);
    press(/idle/i);
    await settle();
    type("again");
    press("Send");
    await settle();
    expect(chat().getByText("again")).toBeTruthy();
    expect(screen.getByText(/Working · claude/)).toBeTruthy();
    act(() => void client.push("a", { type: "agent_text", text: "Second " }));
    await settle();
    act(() => void client.push("a", { type: "agent_text", text: "answer" }));
    await settle();
    expect(chat().getByText("Second answer")).toBeTruthy();
    act(() => void client.push("a", { type: "turn_ended", ok: true, reason: null }, "idle"));
    await settle();
    expect(screen.getByText(/Idle · claude/)).toBeTruthy();
  });

  it("shows an event once when it comes both as the answer to a call and on the live feed", async () => {
    const { client } = await open(withSession);
    press(/idle/i);
    await settle();
    type("only once");
    press("Send");
    await settle();
    expect(chat().getAllByText("only once")).toHaveLength(1);
    expect(client.log("a").filter((e) => e.kind.type === "message_sent")).toHaveLength(2);
  });

  it("keeps what the live feed brought while the log was being read, and puts the two together in order", async () => {
    const { client } = await open(withSession);
    const release = client.holdNext("replay");
    press(/idle/i);
    await settle();
    act(() => void client.push("a", { type: "agent_text", text: "during" }, "running"));
    await settle();
    release();
    await settle();
    expect(screen.getByRole("log", { name: "Chat" }).textContent).toBe("Session started with claude in C:\\work." + "Youhello" + "AgentHi, there." + "The reply is finished." + "Agentduring");
    expect(chat().getByText("during")).toBeTruthy();
    expect(chat().getByText("Hi, there.")).toBeTruthy();
  });

  it("asks for what it missed when a number is lost on the way", async () => {
    const { client } = await open(withSession);
    press(/idle/i);
    await settle();
    client.skip("a", { type: "agent_text", text: "missed " });
    act(() => void client.push("a", { type: "agent_text", text: "and seen" }, "running"));
    await settle();
    expect(chat().getByText("missed and seen")).toBeTruthy();
    expect(client.calls.filter((c) => c === "replay")).toHaveLength(2);
  });

  it("does not show an event of a session that is not chosen, but shows its new state in the list", async () => {
    const { client } = await open((c) => {
      withSession(c);
      c.seed("b", "idle");
    });
    fireEvent.click(within(screen.getByRole("list", { name: "Sessions" })).getAllByRole("button")[0]);
    await settle();
    act(() => void client.push("b", { type: "agent_text", text: "elsewhere" }, "running"));
    await settle();
    expect(screen.queryByText("elsewhere")).toBeNull();
    expect(within(screen.getByRole("list", { name: "Sessions" })).getByText("Working")).toBeTruthy();
  });

  it("says why the log of a session could not be read", async () => {
    const { client } = await open(withSession);
    client.failNext("replay", "unknown_session", "there is no session a");
    press(/idle/i);
    await settle();
    expect(screen.getByRole("alert").textContent).toBe("The session's log could not be read: there is no session a (unknown_session)");
  });
});

describe("SessionsPanel actions", () => {
  const pick = async (state: Parameters<FakeSessionsClient["seed"]>[1]) => {
    const made = await open((c) => c.seed("a", state));
    fireEvent.click(within(screen.getByRole("list", { name: "Sessions" })).getAllByRole("button")[0]);
    await settle();
    return made;
  };
  const enabled = () => ({
    interrupt: !(screen.getByRole("button", { name: "Interrupt" }) as HTMLButtonElement).disabled,
    resume: !(screen.getByRole("button", { name: "Resume" }) as HTMLButtonElement).disabled,
    end: !(screen.getByRole("button", { name: "End" }) as HTMLButtonElement).disabled,
    send: !(screen.getByRole("button", { name: "Send" }) as HTMLButtonElement).disabled
  });

  it("offers each action only in the states the supervisor takes it in", async () => {
    await pick("idle");
    expect(enabled()).toEqual({ interrupt: false, resume: false, end: true, send: false });
    cleanup();
    await pick("running");
    expect(enabled()).toEqual({ interrupt: true, resume: false, end: true, send: false });
    cleanup();
    await pick("waiting_approval");
    expect(enabled()).toEqual({ interrupt: true, resume: false, end: true, send: false });
    cleanup();
    await pick("suspended");
    expect(enabled()).toEqual({ interrupt: false, resume: true, end: true, send: false });
    cleanup();
    await pick("ended");
    expect(enabled()).toEqual({ interrupt: false, resume: false, end: false, send: false });
  });

  it("allows a message only to an idle session, says why when it does not, and sends nothing empty", async () => {
    await pick("running");
    expect(screen.getByText(/the agent is working/i)).toBeTruthy();
    expect((screen.getByRole("textbox", { name: "Message" }) as HTMLTextAreaElement).disabled).toBe(true);
    cleanup();
    const { client } = await pick("idle");
    type("   ");
    expect(enabled().send).toBe(false);
    fireEvent.submit(screen.getByRole("textbox", { name: "Message" }).closest("form")!);
    await settle();
    expect(client.calls).not.toContain("send");
  });

  it("does not offer Send to a session that is not idle even when there is text in the box", async () => {
    await pick("running");
    type("text that was there before");
    expect(enabled().send).toBe(false);
  });

  it("sends one message for one submit, however many submits come while it is being sent", async () => {
    const { client } = await pick("idle");
    const release = client.holdNext("send");
    type("once");
    const form = screen.getByRole("textbox", { name: "Message" }).closest("form")!;
    fireEvent.submit(form);
    fireEvent.submit(form);
    await settle();
    release();
    await settle();
    expect(client.calls.filter((c) => c === "send")).toHaveLength(1);
  });

  it("sends the text as typed, trimmed, and empties the box when it was taken", async () => {
    const { client } = await pick("idle");
    type("  do the thing \n");
    press("Send");
    await settle();
    expect(client.log("a").at(-1)?.kind).toEqual({ type: "message_sent", from: "owner", text: "do the thing" });
    expect((screen.getByRole("textbox", { name: "Message" }) as HTMLTextAreaElement).value).toBe("");
  });

  it("shows a message it sent, and the state, when the live feed does not echo what a call did", async () => {
    const { client } = await pick("idle");
    client.echoCallEvents = false;
    type("no echo");
    press("Send");
    await settle();
    expect(chat().getByText("no echo")).toBeTruthy();
    expect(screen.getByText(/Working · claude/)).toBeTruthy();
  });

  it("keeps the text when the supervisor refuses the message, and says why", async () => {
    const { client } = await pick("idle");
    client.failNext("send", "backend_unavailable", "the agent's process is not there");
    type("keep me");
    press("Send");
    await settle();
    expect(screen.getByRole("alert").textContent).toBe("the agent's process is not there (backend_unavailable)");
    expect((screen.getByRole("textbox", { name: "Message" }) as HTMLTextAreaElement).value).toBe("keep me");
  });

  it("interrupts a running session and shows that it was", async () => {
    const { client } = await pick("running");
    press("Interrupt");
    await settle();
    expect(client.calls).toContain("interrupt");
    expect(chat().getByText("Interrupted.")).toBeTruthy();
  });

  it("offers every suspended session for resuming at the top, and resumes the one chosen", async () => {
    await open((c) => {
      c.seed("a", "idle", [], { cwd: "C:\\one" });
      c.seed("c", "suspended", [], { cwd: "C:\\three", backend: "codex" });
    });
    const banner = screen.getByRole("status", { name: "Sessions to resume" });
    expect(banner.textContent).toContain("1 session was stopped when the app last closed.");
    fireEvent.click(within(banner).getByRole("button", { name: /Resume codex in C:\\three/ }));
    await settle();
    expect(screen.queryByRole("status", { name: "Sessions to resume" })).toBeNull();
  });

  it("resumes a suspended session, which is then idle", async () => {
    await pick("suspended");
    press("Resume");
    await settle();
    expect(chat().getByText("Resumed.")).toBeTruthy();
    expect(screen.getByText(/Idle · claude/)).toBeTruthy();
  });

  it("ends a session, which is then ended and takes no more", async () => {
    await pick("idle");
    press("End");
    await settle();
    expect(chat().getByText("Session ended: ended by the owner")).toBeTruthy();
    expect(screen.getByText(/Ended · claude/)).toBeTruthy();
    expect(enabled()).toEqual({ interrupt: false, resume: false, end: false, send: false });
    expect(screen.getByText("The session has ended.")).toBeTruthy();
  });

  it("shows the supervisor's refusal of an action, in its words, and the state as it really is afterwards", async () => {
    const { client } = await pick("running");
    client.push("a", { type: "turn_ended", ok: true, reason: null }, "idle", false);
    press("Interrupt");
    await settle();
    expect(screen.getByRole("alert").textContent).toBe("a session that is idle cannot be interrupted (wrong_state)");
    expect(screen.getByText(/Idle · claude/)).toBeTruthy();
  });
});

describe("SessionsPanel approvals", () => {
  const waiting = (c: FakeSessionsClient, id = "a", requestId = "r1", tool = "Bash") =>
    c.seed(id, "waiting_approval", [{ type: "approval_requested", request_id: requestId, tool }]);
  const choose = async (index = 0) => {
    fireEvent.click(within(screen.getByRole("list", { name: "Sessions" })).getAllByRole("button")[index]);
    await settle();
  };
  const group = () => within(screen.getByRole("group", { name: "Approval" }));
  const buttons = () => ({
    allow: screen.queryByRole("button", { name: "Allow" }) as HTMLButtonElement | null,
    deny: screen.queryByRole("button", { name: "Deny" }) as HTMLButtonElement | null
  });
  const answers = (client: FakeSessionsClient, id: string) => client.log(id).filter((event) => event.kind.type === "approval_answered").map((event) => event.kind);

  it("shows the tool a session waits on with Allow and Deny, says the answer is for this request only, and offers no rule that lasts", async () => {
    await open((c) => waiting(c));
    await choose();
    expect(group().getByText("Bash")).toBeTruthy();
    expect(screen.getByRole("group", { name: "Approval" }).textContent).toContain("for this request only");
    expect(buttons().allow?.disabled).toBe(false);
    expect(buttons().deny?.disabled).toBe(false);
    expect(screen.queryByRole("button", { name: /always|remember|every/i })).toBeNull();
  });

  // review of work order B, round 1: the owner's Allow of a connection's first call is kept for the agent and the connection (ADR 0023 decision 11)
  it("says an Allow of a connection's tool is remembered for the agent and the connection, and keeps saying 'this request only' for every other tool", async () => {
    await open((c) => waiting(c, "a", "ra", "mcp__dream-command__notion__search"));
    await choose();
    const text = screen.getByRole("group", { name: "Approval" }).textContent ?? "";
    expect(text).toContain("remembered for this agent and notion");
    expect(text).not.toContain("for this request only");
  });

  it("answers the request that waits with an allow or a deny, for that session and that request, and a refusal is shown in the supervisor's words while the request stays to be answered", async () => {
    const { client } = await open((c) => {
      waiting(c, "a", "ra", "Read");
      waiting(c, "b", "rb", "Bash");
    });
    await choose(1);
    // the request of the session that is chosen is the one answered, with the answer that was pressed
    press("Deny");
    await settle();
    expect(answers(client, "b")).toEqual([{ type: "approval_answered", request_id: "rb", allow: false }]);
    expect(answers(client, "a")).toEqual([]);
    expect(screen.queryByRole("group", { name: "Approval" })).toBeNull();
    expect(chat().getByText("You denied Bash.")).toBeTruthy();

    await choose(0);
    // a refused allow: the supervisor's words and code are shown, nothing was answered, and the request is still there to answer
    client.failNext("answer", "wrong_state", "the gate now denies this request (a deny rule applies), so the allow was not given and the approval keeps waiting; answer it with a deny to end it");
    press("Allow");
    await settle();
    expect(screen.getByRole("alert").textContent).toBe("the gate now denies this request (a deny rule applies), so the allow was not given and the approval keeps waiting; answer it with a deny to end it (wrong_state)");
    expect(answers(client, "a")).toEqual([]);
    expect(buttons().allow?.disabled).toBe(false);
    expect(buttons().deny?.disabled).toBe(false);
    // the owner answers it with a deny, which is delivered, and the error is gone with the next call
    press("Deny");
    await settle();
    expect(answers(client, "a")).toEqual([{ type: "approval_answered", request_id: "ra", allow: false }]);
    expect(screen.queryByRole("alert")).toBeNull();
    // and an allow that the supervisor takes goes for the request that waits
    act(() => void client.push("a", { type: "approval_requested", request_id: "ra2", tool: "Edit" }, "waiting_approval"));
    await settle();
    expect(group().getByText("Edit")).toBeTruthy();
    press("Allow");
    await settle();
    expect(answers(client, "a").at(-1)).toEqual({ type: "approval_answered", request_id: "ra2", allow: true });
    expect(chat().getByText("You allowed Edit.")).toBeTruthy();
  });

  it("shows the tool's detail arguments in the approval card when provided", async () => {
    await open((c) => c.seed("a", "waiting_approval", [{ type: "approval_requested", request_id: "r1", tool: "Bash", detail: "git status --short" }]));
    await choose();
    expect(group().getByLabelText("Tool arguments").textContent).toBe("git status --short");
  });

  it("keeps Allow and Deny after an interrupt, because the session still waits and the supervisor still takes an answer", async () => {
    const { client } = await open((c) => waiting(c));
    await choose();
    press("Interrupt");
    await settle();
    expect(client.log("a").at(-1)?.kind.type).toBe("interrupted");
    expect(screen.getByText(/Waiting for an approval · claude/)).toBeTruthy();
    expect(buttons().allow).not.toBeNull();
    press("Deny");
    await settle();
    expect(answers(client, "a")).toEqual([{ type: "approval_answered", request_id: "r1", allow: false }]);
  });

  it("shows no approval card and no waiting note for a session that does not wait, even one whose log still holds an open request", async () => {
    await open((c) => {
      c.seed("i", "idle", [{ type: "agent_text", text: "done" }]);
      c.seed("r", "running", [{ type: "approval_requested", request_id: "r9", tool: "Bash" }]);
      c.seed("s", "suspended");
      c.seed("e", "ended");
    });
    for (const index of [0, 1, 2, 3]) {
      await choose(index);
      expect(screen.queryByRole("group", { name: "Approval" }), `session ${index}`).toBeNull();
      expect(screen.queryByText(/waits for an approval/i), `session ${index}`).toBeNull();
      expect(buttons().allow).toBeNull();
    }
  });

  it("shows the owner's own answer in the chat without the live feed bringing it", async () => {
    const { client } = await open((c) => {
      waiting(c);
      c.echoCallEvents = false;
    });
    await choose();
    press("Deny");
    await settle();
    expect(chat().getByText("You denied Bash.")).toBeTruthy();
    expect(screen.queryByRole("group", { name: "Approval" })).toBeNull();
    expect(answers(client, "a")).toHaveLength(1);
  });

  it("says that no open request has been read when the session waits and the log has not shown one, and gives no button to answer nothing", async () => {
    const { client } = await open((c) => c.seed("a", "waiting_approval"));
    client.failNext("replay", "log_unavailable", "busy");
    await choose();
    expect(buttons().allow).toBeNull();
    expect(screen.getByText(/no open request has been read from its log yet/i)).toBeTruthy();
  });

  it("offers no answer once the request is answered, withdrawn or decided, even if the list still says the session waits", async () => {
    const { client } = await open((c) => waiting(c));
    await choose();
    expect(buttons().allow).not.toBeNull();
    for (const kind of [
      { type: "approval_withdrawn", request_id: "r1" } as const,
      { type: "approval_requested", request_id: "r2", tool: "Edit" } as const,
      { type: "approval_decided", request_id: "r2", allow: false, by: "the profile Reviewer denies Edit", audit_unavailable: false } as const
    ]) {
      act(() => void client.push("a", kind, "waiting_approval"));
      await settle();
      expect(buttons().allow !== null, kind.type).toBe(kind.type === "approval_requested");
    }
  });

  it("shows what the gate decided with who decided, and a refusal for want of an audit log in its own words, not as a rule's deny", async () => {
    const { client } = await open((c) =>
      c.seed("a", "running", [
        { type: "approval_requested", request_id: "r1", tool: "Edit" },
        { type: "approval_decided", request_id: "r1", allow: false, by: "the profile Reviewer denies edit_files", audit_unavailable: false },
        { type: "approval_requested", request_id: "r2", tool: "Write" },
        { type: "approval_decided", request_id: "r2", allow: false, by: "refused, because the decision (allow) could not be recorded", audit_unavailable: true },
        { type: "approval_requested", request_id: "r3", tool: "Read" },
        { type: "approval_decided", request_id: "r3", allow: true, by: "the profile Reviewer allows read_files", audit_unavailable: false }
      ])
    );
    await choose();
    const log = chat();
    expect(log.getByText("The gate denied Edit: the profile Reviewer denies edit_files.")).toBeTruthy();
    expect(log.getByText("The gate allowed Read: the profile Reviewer allows read_files.")).toBeTruthy();
    const refused = log.getByText(/Write was refused, and the decision could not be recorded in the audit log/);
    expect(refused.className).toContain("sp-notice-warn");
    expect(refused.textContent).not.toMatch(/gate denied|rule/i);

    // the owner's own answer refused for the same reason: said in the supervisor's words, nothing answered, the request still there
    act(() => void client.push("a", { type: "approval_requested", request_id: "r4", tool: "Bash" }, "waiting_approval"));
    await settle();
    client.failNext("answer", "log_unavailable", "the audit log is unavailable (the disk is full), so the approval was not given and keeps waiting");
    press("Allow");
    await settle();
    expect(screen.getByRole("alert").textContent).toBe("the audit log is unavailable (the disk is full), so the approval was not given and keeps waiting (log_unavailable)");
    expect(answers(client, "a")).toEqual([]);
    expect(buttons().deny?.disabled).toBe(false);
  });

  it("sends one answer for one press and no second answer while the first is in flight", async () => {
    const { client } = await open((c) => waiting(c));
    await choose();
    const release = client.holdNext("answer");
    press("Allow");
    await settle();
    expect(buttons().allow?.disabled).toBe(true);
    expect(buttons().deny?.disabled).toBe(true);
    fireEvent.click(screen.getByRole("button", { name: "Deny" }));
    fireEvent.click(screen.getByRole("button", { name: "Allow" }));
    release();
    await settle();
    expect(client.calls.filter((call) => call === "answer")).toHaveLength(1);
    expect(answers(client, "a")).toEqual([{ type: "approval_answered", request_id: "r1", allow: true }]);
  });
});

describe("SessionsPanel providers", () => {
  it("offers Retry when the providers could not be read and reads them again", async () => {
    const client = new FakeSessionsClient();
    let broken = true;
    client.registeredBackends = async () => {
      if (broken) throw new Error("the supervisor is not running");
      return ["claude"];
    };
    render(<IndividualSessionsPanel client={client} folder="C:\\work" />);
    await settle();
    expect(screen.getAllByText(/Could not load providers/).length).toBeGreaterThan(0);
    broken = false;
    fireEvent.click(screen.getAllByRole("button", { name: "Retry" })[0]);
    await settle();
    expect(screen.queryByText(/Could not load providers/)).toBeNull();
  });
});
