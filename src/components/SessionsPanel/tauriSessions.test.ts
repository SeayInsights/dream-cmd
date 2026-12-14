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
import { tauriSessionsClient } from "./tauriSessions";

describe("tauriSessionsClient", () => {
  beforeEach(() => {
    invoke.mockReset();
    channels.length = 0;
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
    expect(invoke.mock.calls).toEqual([
      ["session_list"],
      ["session_start", { cwd: "C:\\work" }],
      ["session_send", { sessionId: "s1", text: "hello" }],
      ["session_interrupt", { sessionId: "s1" }],
      ["session_end", { sessionId: "s1" }],
      ["session_resume", { sessionId: "s1" }],
      ["session_replay", { sessionId: "s1", afterSeq: 7 }]
    ]);
  });

  it("keeps the code and the message of a refusal Rust sends as an object", async () => {
    invoke.mockRejectedValueOnce({ code: "bad_folder", message: "the folder is not there" });
    const error = await tauriSessionsClient.start("C:\\none").catch((e) => e);
    expect(error).toBeInstanceOf(SessionCallError);
    expect(error).toMatchObject({ code: "bad_folder", message: "the folder is not there" });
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
    const unsubscribe = await tauriSessionsClient.subscribe((event) => seen.push(event));
    expect(channels).toHaveLength(1);
    expect(invoke.mock.calls).toEqual([["session_watch", { onEvent: channels[0] }]]);
    channels[0].onmessage({ seq: 4 });
    expect(seen).toEqual([{ seq: 4 }]);
    unsubscribe();
    channels[0].onmessage({ seq: 5 });
    expect(seen).toEqual([{ seq: 4 }]);
  });

  it("rejects with the supervisor's reason when the watch is refused, and hands on nothing", async () => {
    invoke.mockRejectedValueOnce({ code: "log_unavailable", message: "the sessions log cannot be opened" });
    await expect(tauriSessionsClient.subscribe(() => {})).rejects.toMatchObject({ code: "log_unavailable", message: "the sessions log cannot be opened" });
  });
});
