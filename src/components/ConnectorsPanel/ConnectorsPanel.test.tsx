// @vitest-environment jsdom
import { cleanup, render, screen } from "@testing-library/react";
import { afterEach, describe, expect, it } from "vitest";
import type { AdapterStatus } from "../../api/types";
import { ConnectorsPanel } from "./ConnectorsPanel";

afterEach(() => cleanup());

const adapter = (over: Partial<AdapterStatus>): AdapterStatus => ({
  id: "a",
  name: "Claude",
  state: "online",
  scope: "native",
  note: "",
  ...over
});

describe("ConnectorsPanel", () => {
  it("lists every adapter with the state it was given, without adding one", () => {
    render(
      <ConnectorsPanel
        adapters={[adapter({ id: "1", name: "Claude", state: "online" }), adapter({ id: "2", name: "Codex", state: "paused", note: "hooks off" })]}
        error={null}
      />
    );
    expect(screen.getByText("Claude")).toBeTruthy();
    expect(screen.getByText("online")).toBeTruthy();
    expect(screen.getByText("Codex")).toBeTruthy();
    expect(screen.getByText("paused")).toBeTruthy();
    expect(screen.getByText("hooks off")).toBeTruthy();
  });

  it("says no adapters are registered when the read worked and found none", () => {
    render(<ConnectorsPanel adapters={[]} error={null} />);
    expect(screen.getByText(/no adapters registered in dream studio/i)).toBeTruthy();
  });

  it("says the read failed, with the reason, and does not claim there are none", () => {
    render(<ConnectorsPanel adapters={[]} error="no such table: adapter_authority_profiles" />);
    expect(screen.getByRole("alert").textContent).toContain("no such table: adapter_authority_profiles");
    expect(screen.queryByText(/no adapters registered/i)).toBeNull();
  });

  it("distinguishes Studio adapters from provider sign-in and tool connections", () => {
    render(<ConnectorsPanel adapters={[]} error={null} />);
    expect(screen.getByRole("region", { name: "Studio adapters" })).toBeTruthy();
    expect(screen.getByText(/provider sign-in is checked by the provider CLI/i)).toBeTruthy();
    expect(screen.getByText(/tool access in Connections/i)).toBeTruthy();
  });
});
