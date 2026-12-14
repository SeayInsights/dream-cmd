import { beforeEach, describe, expect, it, vi } from "vitest";

const { invoke, listen } = vi.hoisted(() => ({ invoke: vi.fn(), listen: vi.fn() }));
vi.mock("@tauri-apps/api/core", () => ({ invoke }));
vi.mock("@tauri-apps/api/event", () => ({ listen }));

import { SessionCallError } from "./sessions";
import { EVENT_NAME, tauriSessionsClient } from "./tauriSessions";

describe("tauriSessionsClient", () => {
  beforeEach(() => {
    invoke.mockReset();
    listen.mockReset();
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

  it("listens for the event Rust sends, hands on the payload of each, and stops when told to", async () => {
    const stop = vi.fn();
    let deliver: (message: { payload: unknown }) => void = () => {};
    listen.mockImplementationOnce(async (_name: string, handler: typeof deliver) => {
      deliver = handler;
      return stop;
    });
    const seen: unknown[] = [];
    const unsubscribe = await tauriSessionsClient.subscribe((event) => seen.push(event));
    expect(listen.mock.calls[0][0]).toBe(EVENT_NAME);
    expect(EVENT_NAME).toBe("supervisor-event");
    deliver({ payload: { seq: 4 } });
    expect(seen).toEqual([{ seq: 4 }]);
    unsubscribe();
    expect(stop).toHaveBeenCalledTimes(1);
  });
});
