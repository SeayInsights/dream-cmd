import { afterEach, describe, expect, it, vi } from "vitest";
import { ApiDreamCommandClient } from "./ApiDreamCommandClient";
import { createDreamCommandClient, getConfiguredDataMode } from "./client";
import { FixtureDreamCommandClient } from "./FixtureDreamCommandClient";
import { TauriDreamCommandClient } from "./TauriDreamCommandClient";

afterEach(() => {
  vi.unstubAllEnvs();
  vi.unstubAllGlobals();
});

describe("data mode selection", () => {
  it("uses fixtures in a plain browser", () => {
    expect(getConfiguredDataMode()).toBe("fixture");
  });

  it("uses the Tauri client inside the desktop app", () => {
    vi.stubGlobal("window", { __TAURI_INTERNALS__: {} });
    expect(getConfiguredDataMode()).toBe("tauri");
  });

  it("lets an explicit setting win over detection", () => {
    vi.stubGlobal("window", { __TAURI_INTERNALS__: {} });
    vi.stubEnv("VITE_DREAM_COMMAND_DATA_MODE", "fixture");
    expect(getConfiguredDataMode()).toBe("fixture");
    vi.stubEnv("VITE_DREAM_COMMAND_DATA_MODE", "api");
    expect(getConfiguredDataMode()).toBe("api");
  });

  it("ignores an unknown setting", () => {
    vi.stubEnv("VITE_DREAM_COMMAND_DATA_MODE", "nonsense");
    expect(getConfiguredDataMode()).toBe("fixture");
  });

  it("builds the client that matches the mode", () => {
    expect(createDreamCommandClient("fixture")).toBeInstanceOf(FixtureDreamCommandClient);
    expect(createDreamCommandClient("tauri")).toBeInstanceOf(TauriDreamCommandClient);
    expect(createDreamCommandClient("api")).toBeInstanceOf(ApiDreamCommandClient);
  });

  it("chooses the client from the environment when called with no argument", () => {
    expect(createDreamCommandClient()).toBeInstanceOf(FixtureDreamCommandClient);
    vi.stubGlobal("window", { __TAURI_INTERNALS__: {} });
    expect(createDreamCommandClient()).toBeInstanceOf(TauriDreamCommandClient);
    vi.stubEnv("VITE_DREAM_COMMAND_DATA_MODE", "api");
    expect(createDreamCommandClient()).toBeInstanceOf(ApiDreamCommandClient);
  });

  it("honours an explicit tauri mode even outside the desktop app", () => {
    vi.stubEnv("VITE_DREAM_COMMAND_DATA_MODE", "tauri");
    expect(getConfiguredDataMode()).toBe("tauri");
  });

  it("passes the configured API base URL to the API client", async () => {
    vi.stubEnv("VITE_DREAM_COMMAND_API_BASE_URL", "https://api.example.test");
    const fetchMock = vi.fn(async () => ({ ok: true, status: 200, json: async () => ({}) }));
    vi.stubGlobal("fetch", fetchMock);

    await createDreamCommandClient("api").getStatus();

    expect(fetchMock).toHaveBeenCalledWith("https://api.example.test/api/dream-command/status", expect.anything());
  });
});
