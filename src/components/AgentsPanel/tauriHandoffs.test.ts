import { beforeEach, describe, expect, it, vi } from "vitest";
import handoffsCommandsRaw from "../../../src-tauri/src/commands/handoffs.rs?raw";

const { invoke } = vi.hoisted(() => ({ invoke: vi.fn() }));
vi.mock("@tauri-apps/api/core", () => ({ invoke }));

import { SessionCallError } from "../SessionsPanel/sessions";
import { tauriHandoffsClient } from "./tauriHandoffs";

const camel = (name: string) => name.replace(/_([a-z])/g, (_, letter: string) => letter.toUpperCase());

/** The arguments each Rust command takes, as the page must name them. */
function rustArguments(): Record<string, string[]> {
  const found: Record<string, string[]> = {};
  for (const match of handoffsCommandsRaw.matchAll(/#\[tauri::command\]\s*pub async fn (handoff_[a-z_]+)\(([^)]*)\)/g)) {
    const params = match[2].split(/,\s*(?=[a-z_]+:)/).map((p) => p.trim()).filter((p) => p !== "" && !p.startsWith("state:"));
    found[match[1]] = params.map((p) => camel(p.split(":")[0].trim()));
  }
  return found;
}

describe("tauriHandoffsClient", () => {
  beforeEach(() => invoke.mockReset());

  it("asks each command for what it is named for, with the arguments Rust takes and nothing else, and passes the answer on unchanged", async () => {
    const answer = [{ id: "h1" }];
    invoke.mockResolvedValue(answer);
    await expect(tauriHandoffsClient.list("C:\\work")).resolves.toBe(answer);
    await tauriHandoffsClient.read("h1");
    await tauriHandoffsClient.cancel("h1");
    await tauriHandoffsClient.retry("h1");
    expect(invoke.mock.calls).toEqual([
      ["handoff_list", { project: "C:\\work" }],
      ["handoff_read", { id: "h1" }],
      ["handoff_cancel", { id: "h1" }],
      ["handoff_retry", { id: "h1" }]
    ]);
  });

  it("names every argument the way the Rust command does, and the window has the two reads, the owner's cancel and retry, and no other command", async () => {
    const rust = rustArguments();
    expect(Object.keys(rust).sort()).toEqual(["handoff_cancel", "handoff_list", "handoff_read", "handoff_retry"]);
    invoke.mockResolvedValue(null);
    await tauriHandoffsClient.list("p");
    await tauriHandoffsClient.read("i");
    await tauriHandoffsClient.cancel("i");
    await tauriHandoffsClient.retry("i");
    for (const [command, args] of invoke.mock.calls as [string, Record<string, unknown> | undefined][]) {
      expect(Object.keys(args ?? {}).sort(), command).toEqual([...rust[command]].sort());
    }
    // no command sends or answers a hand-off: the window reads, and the owner can cancel an open one or retry a failed one
    expect([...handoffsCommandsRaw.matchAll(/pub async fn ([a-z_]+)\(/g)].map((m) => m[1]).filter((n) => !n.endsWith("_in"))).toEqual(["handoff_list", "handoff_read", "handoff_cancel", "handoff_retry"]);
  });

  it("turns a refusal into a SessionCallError with its code and its words, and anything else into an unexpected one", async () => {
    invoke.mockRejectedValueOnce({ code: "unknown_handoff", message: "there is no hand-off \"x\"" });
    const refused = await tauriHandoffsClient.read("x").catch((e) => e);
    expect(refused).toBeInstanceOf(SessionCallError);
    expect(refused).toMatchObject({ code: "unknown_handoff", message: "there is no hand-off \"x\"" });
    invoke.mockRejectedValueOnce("the call was refused");
    const error = await tauriHandoffsClient.list("p").catch((e) => e);
    expect(error).toMatchObject({ code: "unexpected", message: "the call was refused" });
    // an Error keeps its message, and an object that has a code and no message is not a refusal of the store's
    invoke.mockRejectedValueOnce(new Error("the bridge fell over"));
    expect(await tauriHandoffsClient.read("x").catch((e) => e)).toMatchObject({ code: "unexpected", message: "the bridge fell over" });
    invoke.mockRejectedValueOnce({ code: "x" });
    expect(await tauriHandoffsClient.read("x").catch((e) => e)).toMatchObject({ code: "unexpected" });
  });
});
