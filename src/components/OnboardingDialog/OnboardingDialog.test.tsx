// @vitest-environment jsdom
import { cleanup, fireEvent, render, screen, waitFor } from "@testing-library/react";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import { OnboardingDialog, ONBOARDED_KEY } from "./OnboardingDialog";
import type { ProfilesClient } from "../AgentsPanel/tauriProfiles";
import { OPEN_ACCOUNT_EVENT } from "../AccountDialog/openAccount";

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
      expect(screen.getByText("ready")).toBeTruthy();
    });
    expect(screen.getAllByText("not signed in").length).toBe(1);
    expect(screen.getAllByText("not installed").length).toBe(2);
    fireEvent.click(screen.getByRole("button", { name: "Get started" }));
    expect(onDismiss).toHaveBeenCalledTimes(1);
    expect(store.get(ONBOARDED_KEY)).toBe("1");
  });

  const none: ProfilesClient = {
    list: vi.fn(), select: vi.fn(), create: vi.fn(), githubStatus: vi.fn(), saveToken: vi.fn(),
    signIn: vi.fn(async () => ({ installed: true, signed_in: false, account: null, message: "", pending: false })),
    signInRead: vi.fn(async () => ({ installed: true, signed_in: false, account: null, message: "", pending: false }))
  } as unknown as ProfilesClient;

  it("marks the folder step done only when a folder is open, and offers to skip when nothing is signed in", async () => {
    const { rerender } = render(<OnboardingDialog profiles={none} folder="" onOpenFiles={() => {}} onDismiss={() => {}} />);
    await waitFor(() => expect(screen.getAllByText("not signed in").length).toBe(4));
    expect(screen.getByRole("button", { name: "Skip for now" })).toBeTruthy();
    expect(screen.getByRole("button", { name: "Choose a folder" })).toBeTruthy();
    rerender(<OnboardingDialog profiles={none} folder="C:\\work\\app" onOpenFiles={() => {}} onDismiss={() => {}} />);
    expect(screen.queryByRole("button", { name: "Choose a folder" })).toBeNull();
    expect(screen.getByText("(done)")).toBeTruthy();
  });

  it("sends a sign-in to the profile dialog instead of signing in here, and closes itself", async () => {
    const onDismiss = vi.fn();
    const opened = vi.fn();
    window.addEventListener(OPEN_ACCOUNT_EVENT, opened);
    render(<OnboardingDialog profiles={none} onDismiss={onDismiss} />);
    await waitFor(() => expect(screen.getAllByRole("button", { name: "Sign in from your profile" }).length).toBe(4));
    expect(screen.queryByRole("button", { name: /^Sign in to / })).toBeNull();
    fireEvent.click(screen.getAllByRole("button", { name: "Sign in from your profile" })[0]!);
    expect(opened).toHaveBeenCalledTimes(1);
    expect(onDismiss).toHaveBeenCalledTimes(1);
    window.removeEventListener(OPEN_ACCOUNT_EVENT, opened);
  });

  it("closes on Escape and remembers it was shown", async () => {
    const onDismiss = vi.fn();
    render(<OnboardingDialog profiles={none} onDismiss={onDismiss} />);
    fireEvent.keyDown(window, { key: "Escape" });
    expect(onDismiss).toHaveBeenCalledTimes(1);
    expect(store.get(ONBOARDED_KEY)).toBe("1");
  });
});
