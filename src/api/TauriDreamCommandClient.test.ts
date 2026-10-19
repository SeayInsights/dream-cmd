import { beforeEach, describe, expect, it, vi } from "vitest";

const { invoke } = vi.hoisted(() => ({ invoke: vi.fn() }));
vi.mock("@tauri-apps/api/core", () => ({ invoke }));

import { TauriDreamCommandClient } from "./TauriDreamCommandClient";

// The Rust commands serialize snake_case (see src-tauri/src/commands/status.rs);
// the DreamCommandClient contract in types.ts is camelCase. The client owns that mapping.
const rustStatus = {
  route: "/api/dream-command/status",
  generated_at: "2026-10-19T00:00:00Z",
  authority: {
    canonical_source: "Dream Studio",
    projection: "Dream Command",
    mode: "read_only",
    mutation_policy: ["No writes to Dream Studio SQLite from Dream Command"],
  },
  operator: { environment_name: "local", active_frame: "Observe", data_mode: "api" },
  adapters: [{ id: "claude", name: "Claude", state: "online", scope: "cli", note: "" }],
  db_path: "C:/Users/test/.dream-studio/state/studio.db",
};

describe("TauriDreamCommandClient", () => {
  beforeEach(() => invoke.mockReset());

  it("maps the get_status payload to the camelCase DreamCommandStatusResponse", async () => {
    invoke.mockResolvedValueOnce(rustStatus);

    const status = await new TauriDreamCommandClient().getStatus();

    expect(invoke).toHaveBeenCalledWith("get_status");
    expect(status.generatedAt).toBe("2026-10-19T00:00:00Z");
    expect(status.authority.canonicalSource).toBe("Dream Studio");
    expect(status.operator.activeFrame).toBe("Observe");
    expect(status.operator.dataMode).toBe("api");
  });

  it("calls get_adapters for adapter statuses", async () => {
    invoke.mockResolvedValueOnce(rustStatus.adapters);

    const adapters = await new TauriDreamCommandClient().getAdapterStatuses();

    expect(invoke).toHaveBeenCalledWith("get_adapters");
    expect(adapters[0].name).toBe("Claude");
  });

  it("surfaces a Rust error string as a rejected promise", async () => {
    invoke.mockRejectedValueOnce("Dream Studio database not found at X");

    await expect(new TauriDreamCommandClient().getStatus()).rejects.toThrow(
      "Dream Studio database not found at X",
    );
  });
});
