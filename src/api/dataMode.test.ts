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
});
