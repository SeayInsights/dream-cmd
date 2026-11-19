import { beforeEach, describe, expect, it, vi } from "vitest";

const { invoke } = vi.hoisted(() => ({ invoke: vi.fn() }));
vi.mock("@tauri-apps/api/core", () => ({ invoke }));

import { tauriAuditLogClient } from "./tauriAuditLog";

describe("tauriAuditLogClient", () => {
  beforeEach(() => invoke.mockReset());

  it("asks audit_log_read for the search, and passes the answer on unchanged", async () => {
    const answer = { records: [], total: 0, matched: 0, truncated: false, verification: { ok: true } };
    invoke.mockResolvedValueOnce(answer);
    await expect(tauriAuditLogClient.read("deny")).resolves.toBe(answer);
    expect(invoke).toHaveBeenCalledTimes(1);
    expect(invoke).toHaveBeenCalledWith("audit_log_read", { query: "deny" });
  });

  it("sends no search as null, and nothing but the search: where the log is is not the webview's to say", async () => {
    invoke.mockResolvedValue({});
    await tauriAuditLogClient.read(null);
    expect(invoke).toHaveBeenCalledWith("audit_log_read", { query: null });
    await tauriAuditLogClient.read("x");
    for (const call of invoke.mock.calls) expect(Object.keys(call[1])).toEqual(["query"]);
  });

  it("turns the string Rust sends for an error into an Error that carries it", async () => {
    invoke.mockRejectedValueOnce("the audit log could not be read: access denied");
    const failure = tauriAuditLogClient.read(null);
    await expect(failure).rejects.toBeInstanceOf(Error);
    await expect(failure).rejects.toThrow("the audit log could not be read: access denied");
  });

  it("leaves an Error as it is", async () => {
    const error = new Error("boom");
    invoke.mockRejectedValueOnce(error);
    await expect(tauriAuditLogClient.read(null)).rejects.toBe(error);
  });
});
