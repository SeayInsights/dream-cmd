// @vitest-environment jsdom
import { act, cleanup, fireEvent, render, screen, waitFor } from "@testing-library/react";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import type { SessionsClient } from "../SessionsPanel/sessions";
import { executeWorkflow, type WorkflowRun, type WorkflowStep } from "./workflowEngine";
import { WorkflowsPanel } from "./WorkflowsPanel";
import { readHistory, readSaved, MAX_HISTORY, recordRun } from "./workflowStore";

// this environment has no working localStorage of its own: a plain in-memory one stands in
beforeEach(() => {
  const data = new Map<string, string>();
  Object.defineProperty(window, "localStorage", {
    configurable: true,
    value: { getItem: (k: string) => data.get(k) ?? null, setItem: (k: string, v: string) => void data.set(k, v), removeItem: (k: string) => void data.delete(k), clear: () => data.clear() }
  });
});
afterEach(() => cleanup());

/** A sessions client whose steps answer "out-<n>", and which can fail the call named. */
function client(options: { failOn?: number } = {}) {
  const sent: string[] = [];
  let n = 0;
  const api = {
    list: vi.fn(async () => []),
    registeredBackends: vi.fn(async () => ["claude"]),
    start: vi.fn(async () => ({ session_id: `s-${++n}`, cwd: "C:/repo", events: [] })),
    dispatch: vi.fn(),
    subscribe: vi.fn(async () => () => {}),
    send: vi.fn(async (id: string, text: string) => {
      sent.push(text);
      if (options.failOn === sent.length) throw new Error("the provider is down");
      return [{ v: 1, session_id: id, seq: 1, at_ms: 1, kind: { type: "agent_text" as const, text: `out-${sent.length}` } }];
    }),
    interrupt: vi.fn(), answer: vi.fn(), end: vi.fn(), resume: vi.fn(), replay: vi.fn(async () => [])
  } as unknown as SessionsClient;
  return { api, sent };
}
const STEPS: WorkflowStep[] = [
  { id: "plan", title: "Plan", promptTemplate: "make a plan" },
  { id: "build", title: "Build", promptTemplate: "build: {{prev.output}}", askFirst: true },
  { id: "check", title: "Check", promptTemplate: "check {{steps.plan.output}} and {{prev.output}}" }
];
const run = (c: ReturnType<typeof client>, extra: Partial<Parameters<typeof executeWorkflow>[0]> = {}) => executeWorkflow({ name: "w", steps: STEPS, folder: "C:/repo", client: c.api, onUpdate: () => {}, ...extra });

describe("workflow approval, resume and history", () => {
  it("asks before a step that asks first, shows the prompt it would send, and stops the run when the answer is no", async () => {
    const c = client();
    const asked: string[] = [];
    const result = await run(c, { approve: async ({ prompt }) => { asked.push(prompt); return false; } });
    expect(asked).toEqual(["build: out-1"]);
    expect(c.sent, "the step that was refused, and those after it, never ran").toEqual(["make a plan"]);
    expect(result.status).toBe("cancelled");
    expect(result.steps.map((s) => s.status)).toEqual(["completed", "skipped", "skipped"]);
  });

  it("resumes a failed run from the step that failed, keeping what the earlier steps answered", async () => {
    const first = client({ failOn: 2 });
    const failed = await run(first, { approve: async () => true });
    expect(failed.status).toBe("failed");
    expect(failed.steps.map((s) => s.status)).toEqual(["completed", "failed", "skipped"]);
    const second = client();
    const resumed = await run(second, { approve: async () => true, resumeFrom: failed });
    // the second client counts from 1 again: the plan's answer "out-1" came from the first run, the build answered "out-1" in this one
    expect(second.sent, "the plan was not asked for again").toEqual(["build: out-1", "check out-1 and out-1"]);
    expect(resumed.status).toBe("completed");
    expect(resumed.steps.map((s) => s.status)).toEqual(["completed", "completed", "completed"]);
  });

  it("keeps the newest runs only, and saved workflows by name", () => {
    const base = { folder: "C:/repo", steps: STEPS, run: { id: "x", name: "w", status: "completed", steps: [] } as WorkflowRun };
    for (let i = 0; i < MAX_HISTORY + 5; i++) recordRun({ ...base, id: `r${i}`, at: i, run: { ...base.run, id: `r${i}` } });
    const kept = readHistory();
    expect(kept).toHaveLength(MAX_HISTORY);
    expect(kept[0].id).toBe(`r${MAX_HISTORY + 4}`);
  });

  it("saves a workflow from the panel under its name and loads it back after it was changed", async () => {
    const c = client();
    render(<WorkflowsPanel folder="C:/repo" sessionsClient={c.api} agentsClient={{ list: async () => [] } as never} />);
    fireEvent.change(screen.getByLabelText("Workflow name"), { target: { value: "my flow" } });
    fireEvent.click(screen.getByRole("button", { name: "Save this workflow" }));
    expect(readSaved().map((w) => w.name)).toEqual(["my flow"]);
    fireEvent.change(screen.getByLabelText("Workflow name"), { target: { value: "changed" } });
    fireEvent.change(screen.getByRole("combobox", { name: "Saved workflows" }), { target: { value: "my flow" } });
    fireEvent.click(screen.getByRole("button", { name: "Load" }));
    expect((screen.getByLabelText("Workflow name") as HTMLInputElement).value).toBe("my flow");
  });

  it("deleting a saved workflow offers undo, undo keeps it, and it is gone once the time is up", () => {
    vi.useFakeTimers();
    try {
      const c = client();
      render(<WorkflowsPanel folder="C:/repo" sessionsClient={c.api} agentsClient={{ list: async () => [] } as never} />);
      fireEvent.change(screen.getByLabelText("Workflow name"), { target: { value: "my flow" } });
      fireEvent.click(screen.getByRole("button", { name: "Save this workflow" }));
      const choose = () => fireEvent.change(screen.getByRole("combobox", { name: "Saved workflows" }), { target: { value: "my flow" } });
      choose();
      fireEvent.click(screen.getByRole("button", { name: "Delete" }));
      expect(screen.getByRole("status", { name: "Undo" }).textContent).toContain('Removed "my flow".');
      expect(screen.queryByRole("option", { name: "my flow" })).toBeNull();
      expect(readSaved()).toHaveLength(1);
      fireEvent.click(screen.getByRole("button", { name: "Undo" }));
      act(() => void vi.advanceTimersByTime(9000));
      expect(readSaved().map((w) => w.name)).toEqual(["my flow"]);
      expect(screen.getByRole("option", { name: "my flow" })).toBeTruthy();
      choose();
      fireEvent.click(screen.getByRole("button", { name: "Delete" }));
      act(() => void vi.advanceTimersByTime(9000));
      expect(readSaved()).toHaveLength(0);
    } finally {
      vi.useRealTimers();
    }
  });

  it("shows the approval card in the panel, and the run goes on when the owner starts the step", async () => {
    const c = client();
    render(<WorkflowsPanel folder="C:/repo" sessionsClient={c.api} agentsClient={{ list: async () => [] } as never} />);
    fireEvent.click(screen.getAllByLabelText("Ask me before this step starts")[1]);
    fireEvent.click(screen.getByRole("button", { name: "Review" }));
    fireEvent.click(screen.getByRole("button", { name: "Run workflow" }));
    const card = await screen.findByRole("alertdialog", { name: "Approve this step" });
    expect(card.textContent).toContain("Implement the following plan");
    expect(c.sent.length).toBe(1);
    await act(async () => { fireEvent.click(screen.getByRole("button", { name: "Start this step" })); });
    await waitFor(() => expect(screen.getByText(/\(completed\)/)).toBeTruthy());
    expect(c.sent.length).toBe(3);
  });

  it("is a wizard: it opens on the goal, the review lists what was chosen including where it pauses, and nothing runs before the last step", () => {
    const c = client();
    render(<WorkflowsPanel folder="C:/repo" sessionsClient={c.api} agentsClient={{ list: async () => [] } as never} />);
    expect(screen.getByRole("heading", { name: "Goal" })).toBeTruthy();
    expect(screen.queryByRole("button", { name: "Run workflow" })).toBeNull();
    fireEvent.click(screen.getAllByLabelText("Ask me before this step starts")[1]);
    fireEvent.click(screen.getByRole("button", { name: "Review" }));
    const review = screen.getByText("Pauses for you").closest("div") as HTMLElement;
    expect(review.textContent).toContain("Implement");
    expect(screen.getByText("Steps", { selector: "dt" }).closest("div")?.textContent).toContain("Plan → Implement → Review");
    expect(c.sent).toEqual([]);
    expect(screen.getByRole("button", { name: "Run workflow" })).toBeTruthy();
  });
});
