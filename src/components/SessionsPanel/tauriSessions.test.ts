import { beforeEach, describe, expect, it, vi } from "vitest";

const { invoke, channels } = vi.hoisted(() => ({ invoke: vi.fn(), channels: [] as Array<{ onmessage: (message: unknown) => void }> }));
// the channel the window opens: a stand-in the test can send a message down
vi.mock("@tauri-apps/api/core", () => ({
  invoke,
  Channel: class {
    onmessage: (message: unknown) => void = () => {};
    constructor() {
      channels.push(this);
    }
  }
}));

import { SessionCallError } from "./sessions";
import { createTauriSessionsClient, tauriSessionsClient } from "./tauriSessions";

describe("tauriSessionsClient", () => {
  beforeEach(() => {
    invoke.mockReset();
    channels.length = 0;
  });

  it("reads registered providers and dispatches a reviewed command with an explicit target", async () => {
    invoke.mockResolvedValueOnce(["claude", "codex"]).mockResolvedValueOnce({ session_id: "s1" });
    await expect(tauriSessionsClient.registeredBackends()).resolves.toEqual(["claude", "codex"]);
    await expect(tauriSessionsClient.dispatch("C:\\work", "Review this", "codex")).resolves.toEqual({ session_id: "s1" });
    expect(invoke.mock.calls).toEqual([
      ["agent_backends"],
      ["session_dispatch", { cwd: "C:\\work", text: "Review this", backend: "codex", agentId: null }]
    ]);
  });

  it("asks each command for what it is named for, with the arguments Rust takes and nothing else, and passes the answer on unchanged", async () => {
    const answer = [{ seq: 1 }];
    invoke.mockResolvedValue(answer);
    await expect(tauriSessionsClient.list()).resolves.toBe(answer);
    await tauriSessionsClient.start("C:\\work");
    await tauriSessionsClient.send("s1", "hello");
    await tauriSessionsClient.interrupt("s1");
    await tauriSessionsClient.end("s1");
    await tauriSessionsClient.resume("s1");
    await tauriSessionsClient.replay("s1", 7);
    await tauriSessionsClient.answer("s1", "r1", false);
    await tauriSessionsClient.answer("s1", "r2", true);
    expect(invoke.mock.calls).toEqual([
      ["session_list"],
      ["session_start", { cwd: "C:\\work" }],
      ["session_send", { sessionId: "s1", text: "hello" }],
      ["session_interrupt", { sessionId: "s1" }],
      ["session_end", { sessionId: "s1" }],
      ["session_resume", { sessionId: "s1" }],
      ["session_replay", { sessionId: "s1", afterSeq: 7 }],
      ["session_answer", { sessionId: "s1", requestId: "r1", allow: false }],
      ["session_answer", { sessionId: "s1", requestId: "r2", allow: true }]
    ]);
  });

  it("keeps the code and the message of a refusal Rust sends as an object", async () => {
    invoke.mockRejectedValueOnce({ code: "bad_folder", message: "the folder is not there" });
    const error = await tauriSessionsClient.start("C:\\none").catch((e) => e);
    expect(error).toBeInstanceOf(SessionCallError);
    expect(error).toMatchObject({ code: "bad_folder", message: "the folder is not there" });
  });

  it("preserves the started session id when dispatch starts a session but cannot send", async () => {
    invoke.mockRejectedValueOnce({ code: "dispatch_send_failed", message: "send failed", session_id: "s1" });
    await expect(tauriSessionsClient.dispatch("C:\\work", "Hello", "claude")).rejects.toMatchObject({
      code: "dispatch_send_failed", message: "send failed", sessionId: "s1"
    });
  });

  it("gives anything else that fails as an error with the code `unexpected` and the words it carries", async () => {
    invoke.mockRejectedValueOnce("the command is not there");
    await expect(tauriSessionsClient.list()).rejects.toMatchObject({ code: "unexpected", message: "the command is not there" });
    invoke.mockRejectedValueOnce(new Error("the bridge broke"));
    await expect(tauriSessionsClient.list()).rejects.toMatchObject({ code: "unexpected", message: "the bridge broke" });
  });

  it("opens one channel, hands it to session_watch as the only argument, hands on what comes down it, and stops handing on when told to", async () => {
    invoke.mockResolvedValueOnce(undefined);
    const seen: unknown[] = [];
    const unsubscribe = await createTauriSessionsClient().subscribe((event) => seen.push(event));
    expect(channels).toHaveLength(1);
    expect(invoke.mock.calls).toEqual([["session_watch", { onEvent: channels[0] }]]);
    channels[0].onmessage({ seq: 4 });
    expect(seen).toEqual([{ seq: 4 }]);
    unsubscribe();
    channels[0].onmessage({ seq: 5 });
    expect(seen).toEqual([{ seq: 4 }]);
  });

  it("rejects with the supervisor's reason, as a SessionCallError, when the watch is refused, and hands on nothing", async () => {
    invoke.mockRejectedValueOnce({ code: "log_unavailable", message: "the sessions log cannot be opened" });
    const error = await createTauriSessionsClient().subscribe(() => {}).catch((e) => e);
    // an unwrapped refusal is a plain object, which a panel would show as "[object Object]"
    expect(error).toBeInstanceOf(SessionCallError);
    expect(error).toMatchObject({ code: "log_unavailable", message: "the sessions log cannot be opened" });
  });

  it("asks session_watch once for any number of subscribers at once, and hands every event to each of them until it unsubscribes", async () => {
    const client = createTauriSessionsClient();
    let answer: () => void = () => {};
    invoke.mockReturnValueOnce(new Promise<void>((resolve) => (answer = resolve)));
    const a: unknown[] = [];
    const b: unknown[] = [];
    const first = client.subscribe((event) => a.push(event));
    const second = client.subscribe((event) => b.push(event));
    // an event that comes before the watch is answered is not lost
    expect(channels).toHaveLength(1);
    channels[0].onmessage({ seq: 1 });
    answer();
    const [stopFirst, stopSecond] = await Promise.all([first, second]);
    expect(invoke.mock.calls).toEqual([["session_watch", { onEvent: channels[0] }]]);
    channels[0].onmessage({ seq: 2 });
    expect(a).toEqual([{ seq: 1 }, { seq: 2 }]);
    expect(b).toEqual([{ seq: 1 }, { seq: 2 }]);
    stopFirst();
    channels[0].onmessage({ seq: 3 });
    expect(a).toEqual([{ seq: 1 }, { seq: 2 }]);
    expect(b).toEqual([{ seq: 1 }, { seq: 2 }, { seq: 3 }]);
    stopSecond();
    // a later subscriber shares the same watch
    const c: unknown[] = [];
    await client.subscribe((event) => c.push(event));
    expect(invoke).toHaveBeenCalledTimes(1);
    channels[0].onmessage({ seq: 4 });
    expect(c).toEqual([{ seq: 4 }]);
  });

  it("asks session_watch again after a refusal, with a new channel, and the refused subscriber hears nothing", async () => {
    const client = createTauriSessionsClient();
    invoke.mockRejectedValueOnce({ code: "log_unavailable", message: "no log" });
    const refused: unknown[] = [];
    await expect(client.subscribe((event) => refused.push(event))).rejects.toBeInstanceOf(SessionCallError);
    invoke.mockResolvedValueOnce(undefined);
    const heard: unknown[] = [];
    await client.subscribe((event) => heard.push(event));
    expect(invoke).toHaveBeenCalledTimes(2);
    expect(channels).toHaveLength(2);
    channels[1].onmessage({ seq: 1 });
    expect(heard).toEqual([{ seq: 1 }]);
    expect(refused).toEqual([]);
  });
});
