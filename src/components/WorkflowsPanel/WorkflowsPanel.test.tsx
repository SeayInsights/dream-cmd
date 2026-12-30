// @vitest-environment jsdom
import { cleanup, fireEvent, render, screen, waitFor } from "@testing-library/react";
import { afterEach, describe, expect, it, vi } from "vitest";
import { renderStepPrompt } from "./workflowEngine";
import { WorkflowsPanel } from "./WorkflowsPanel";
import type { SessionsClient } from "../SessionsPanel/sessions";

afterEach(() => cleanup());

describe("WorkflowsPanel and workflowEngine", () => {
  it("substitutes prev.output and named step outputs", () => {
    const rendered = renderStepPrompt(
      "Use {{prev.output}} and {{steps.plan.output}}",
      "step-two-result",
      { plan: "plan-result" }
    );
    expect(rendered).toBe("Use step-two-result and plan-result");
  });

  it("runs multi-step workflow and hands off output between steps", async () => {
    const sentPrompts: string[] = [];
    let seq = 0;
    const client: SessionsClient = {
      list: vi.fn(async () => []),
      registeredBackends: vi.fn(async () => ["claude"]),
      start: vi.fn(async () => {
        seq += 1;
        return { session_id: `s-${seq}`, cwd: "C:/repo", events: [] };
      }),
      dispatch: vi.fn(async () => {
        seq += 1;
        return { session_id: `s-${seq}`, cwd: "C:/repo", backend: "claude", agent_id: null, events: [] };
      }),
      subscribe: vi.fn(async () => () => {}),
      send: vi.fn(async (sessionId, text) => {
        sentPrompts.push(text);
        return [
          {
            v: 1,
            session_id: sessionId,
            seq: 1,
            at_ms: 1,
            kind: { type: "agent_text" as const, text: `out-for-${sessionId}` },
          },
        ];
      }),
      interrupt: vi.fn(async () => []),
      answer: vi.fn(async () => []),
      end: vi.fn(async () => []),
      resume: vi.fn(async () => []),
      replay: vi.fn(async () => []),
    };

    render(<WorkflowsPanel folder="C:/repo" sessionsClient={client} agentsClient={{ list: async () => [], backends: async () => [], create: async () => { throw new Error("unused"); }, update: async () => { throw new Error("unused"); }, setOrchestrator: async () => { throw new Error("unused"); }, remove: async () => {}, start: async () => { throw new Error("unused"); } }} />);
    fireEvent.click(screen.getByRole("button", { name: "Review" }));
    fireEvent.click(screen.getByRole("button", { name: "Run workflow" }));

    await waitFor(() => {
      expect(screen.getByText(/Progress: Plan → Implement → Review \(completed\)/)).toBeTruthy();
    });
    expect(sentPrompts).toHaveLength(3);
    expect(sentPrompts[1]).toContain("out-for-s-1");
    expect(sentPrompts[2]).toContain("out-for-s-2");
  });
});
