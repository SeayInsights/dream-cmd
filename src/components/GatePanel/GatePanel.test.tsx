// @vitest-environment jsdom
import { cleanup, fireEvent, render, screen, waitFor } from "@testing-library/react";
import { afterEach, describe, expect, it, vi } from "vitest";
import { GatePanel } from "./GatePanel";
import type { GateClient, GateOverview } from "./gate";

const overview = (over: Partial<GateOverview> = {}): GateOverview => ({
  profile: "standard",
  capabilities: [{ capability: "read_files", decision: "allow" }, { capability: "run_commands", decision: "ask" }],
  unknown_tools: "ask",
  rules: [
    { id: "r1", target: "tool Bash", decision: "allow", scope: "user", set_at: "2026-12-26T10:00:00Z", set_by: "owner" },
    { id: "r2", target: "tool Write", decision: "deny", scope: "user", set_at: "2026-12-26T10:00:00Z", set_by: "owner" }
  ],
  rules_problem: null,
  audit_problem: null,
  ...over
});

afterEach(() => cleanup());

describe("GatePanel", () => {
  it("shows the profile and rules, and offers Remove on an allow rule only", async () => {
    const client: GateClient = { overview: async () => overview(), removeAllowRule: vi.fn() };
    render(<GatePanel client={client} />);
    expect(await screen.findByText("Profile: standard")).toBeTruthy();
    expect(screen.getByRole("button", { name: "Remove the rule: allow tool Bash" })).toBeTruthy();
    expect(screen.queryByRole("button", { name: /Remove the rule: deny/ })).toBeNull();
    expect(screen.getByText("Cannot be removed here")).toBeTruthy();
  });

  it("says in plain words how it decides and what each kind of tool does", async () => {
    const client: GateClient = { overview: async () => overview(), removeAllowRule: vi.fn() };
    render(<GatePanel client={client} />);
    const table = await screen.findByRole("table", { name: "What each kind of tool does" });
    expect(table.textContent).toContain("Read files");
    expect(table.textContent).toContain("Goes ahead");
    expect(table.textContent).toContain("Run commands");
    expect(table.textContent).toContain("Asks you");
    expect(table.textContent).not.toContain("read_files");
    const order = screen.getByRole("list", { name: "How the gate decides" });
    expect(order.textContent).toContain("A rule that refuses always wins");
    expect(order.textContent).toContain("can only turn an");
  });

  it("removes an allow rule, reloads, and shows the gate's refusal in words", async () => {
    const removeAllowRule = vi.fn().mockResolvedValueOnce(undefined).mockRejectedValueOnce("the audit log is unavailable, so nothing was changed");
    const client: GateClient = { overview: async () => overview(), removeAllowRule };
    render(<GatePanel client={client} />);
    fireEvent.click(await screen.findByRole("button", { name: "Remove the rule: allow tool Bash" }));
    expect(removeAllowRule).toHaveBeenCalledWith("r1");
    expect((await screen.findByRole("status")).textContent).toContain("The rule is removed");
    fireEvent.click(await screen.findByRole("button", { name: "Remove the rule: allow tool Bash" }));
    await waitFor(() => expect(screen.getByRole("alert").textContent).toContain("the audit log is unavailable"));
  });

  it("says when the rules file cannot be used instead of showing an empty gate", async () => {
    const client: GateClient = { overview: async () => overview({ profile: null, capabilities: [], unknown_tools: null, rules: [], rules_problem: "bad json" }), removeAllowRule: vi.fn() };
    render(<GatePanel client={client} />);
    expect((await screen.findByRole("alert")).textContent).toContain("The rules file cannot be used: bad json");
  });
});
