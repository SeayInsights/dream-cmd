// @vitest-environment jsdom
import { cleanup, fireEvent, render, screen, waitFor } from "@testing-library/react";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import { OnboardingDialog, ONBOARDED_KEY } from "./OnboardingDialog";
import type { ProfilesClient } from "../AgentsPanel/tauriProfiles";

const store = new Map<string, string>();
beforeEach(() => {
  store.clear();
  vi.stubGlobal("localStorage", {
    getItem: (k: string) => store.get(k) ?? null,
    setItem: (k: string, v: string) => store.set(k, v),
    clear: () => store.clear(),
  });
});

afterEach(() => {
  cleanup();
  vi.unstubAllGlobals();
});

describe("OnboardingDialog", () => {
  it("detects installed providers and marks onboarded on dismiss", async () => {
    const profiles: ProfilesClient = {
      list: vi.fn(async () => ({ active: "default", profiles: [{ id: "default", name: "Default", isolated: false }] })),
      select: vi.fn(async () => {}),
      create: vi.fn(async (name) => ({ id: name, name, isolated: true })),
      toolStatus: vi.fn(async () => ({ installed: true, signed_in: true, account: null, message: "", pending: false })),
      githubStatus: vi.fn(async () => ({ signed_in: false, account: null })),
      saveToken: vi.fn(async () => {}),
      signIn: vi.fn(async () => ({ installed: true, signed_in: false, account: null, message: "", pending: true })),
      signInRead: vi.fn(async (tool: string) => ({
        installed: tool === "claude" || tool === "codex",
        signed_in: tool === "claude",
        account: null,
        message: "",
        pending: false,
      })),
    };
    const onDismiss = vi.fn();
    render(<OnboardingDialog profiles={profiles} onDismiss={onDismiss} />);

    await waitFor(() => {
      expect(screen.getByText("Signed in")).toBeTruthy();
    });
    expect(screen.getByText("Not signed in")).toBeTruthy();
    fireEvent.click(screen.getByRole("button", { name: "Get started" }));
    expect(onDismiss).toHaveBeenCalledTimes(1);
    expect(store.get(ONBOARDED_KEY)).toBe("1");
  });
});
