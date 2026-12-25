import { beforeEach, describe, expect, it, vi } from "vitest";
import connectionsCommandsRaw from "../../../src-tauri/src/commands/connections.rs?raw";

const { invoke } = vi.hoisted(() => ({ invoke: vi.fn() }));
vi.mock("@tauri-apps/api/core", () => ({ invoke }));

import { SessionCallError } from "../SessionsPanel/sessions";
import { tauriConnectionsClient } from "./tauriConnections";

const camel = (name: string) => name.replace(/_([a-z])/g, (_, letter: string) => letter.toUpperCase());

/** The arguments each Rust command takes, as the page must name them: Tauri turns `on_event` into `onEvent`. */
function rustArguments(): Record<string, string[]> {
  const found: Record<string, string[]> = {};
  for (const match of connectionsCommandsRaw.matchAll(/#\[tauri::command\]\s*pub async fn (connection_[a-z_]+)\(([^)]*)\)/g)) {
    const params = match[2].split(/,\s*(?=[a-z_]+:)/).map((p) => p.trim()).filter((p) => p !== "" && !p.startsWith("state:"));
    found[match[1]] = params.map((p) => camel(p.split(":")[0].trim()));
  }
  return found;
}

describe("tauriConnectionsClient", () => {
  beforeEach(() => invoke.mockReset());

  it("calls each of the connection commands with the arguments Rust takes and nothing else, and passes the answer on unchanged", async () => {
    const answer = [{ id: "c1" }];
    invoke.mockResolvedValue(answer);
    await expect(tauriConnectionsClient.list()).resolves.toBe(answer);
    await tauriConnectionsClient.add("notion", "mcp-stdio", ["npx", "-y", "s"], [{ name: "T", reference: "keychain:notion" }]);
    await tauriConnectionsClient.remove("c1");
    await tauriConnectionsClient.refresh("c1");
    await tauriConnectionsClient.tools("a1", "c1");
    await tauriConnectionsClient.allow("a1", "c1", "search");
    await tauriConnectionsClient.disallow("a1", "c1", "search");
    await tauriConnectionsClient.strict("a1");
    await tauriConnectionsClient.setStrict("a1", true);
    await tauriConnectionsClient.secretSet("notion", "the-value");
    await tauriConnectionsClient.secretRemove("notion");
    await tauriConnectionsClient.secretExists("keychain:notion");
    await tauriConnectionsClient.secretUnlock();
    const rust = rustArguments();
    expect(Object.keys(rust).length).toBeGreaterThanOrEqual(13);
    const called = invoke.mock.calls.map(([command, args]) => [command, Object.keys((args ?? {}) as object).sort()]);
    expect(called.map(([c]) => c).sort()).toEqual(Object.keys(rust).sort());
    for (const [command, keys] of called) expect(keys, String(command)).toEqual([...rust[command as string]].sort());
  });

  it("puts a secret's value in the arguments of connection_secret_set and of no other command", async () => {
    invoke.mockResolvedValue(undefined);
    await tauriConnectionsClient.add("notion", "mcp-http", ["https://example.test/mcp"], [{ name: "Authorization", reference: "keychain:notion" }]);
    await tauriConnectionsClient.secretSet("notion", "hunter2-value");
    await tauriConnectionsClient.secretExists("keychain:notion");
    const holding = invoke.mock.calls.filter(([, args]) => JSON.stringify(args ?? {}).includes("hunter2-value")).map(([command]) => command);
    expect(holding).toEqual(["connection_secret_set"]);
  });

  it("turns a refusal into a SessionCallError with its code and words, and any other failure into 'unexpected'", async () => {
    invoke.mockRejectedValueOnce({ code: "name_taken", message: "there is already a connection named \"notion\"" });
    await expect(tauriConnectionsClient.add("notion", "mcp-stdio", ["x"], [])).rejects.toMatchObject({ name: "SessionCallError", code: "name_taken", message: expect.stringContaining("already") });
    invoke.mockRejectedValueOnce(new Error("the bridge is down"));
    const error = await tauriConnectionsClient.list().catch((e: unknown) => e);
    expect(error).toBeInstanceOf(SessionCallError);
    expect(error).toMatchObject({ code: "unexpected", message: "the bridge is down" });
  });
});
