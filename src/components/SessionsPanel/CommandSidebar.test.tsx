// @vitest-environment jsdom
import { cleanup, render, screen, waitFor, within } from "@testing-library/react";
import { afterEach, expect, it } from "vitest";
import type { Agent } from "../AgentsPanel/agents";
import { AgentsList, WorkPlaces, type WorktreeInfo } from "./CommandSidebar";
import type { SessionSummary } from "./sessions";

afterEach(cleanup);

const agent = (id: string, name: string) => ({ id, name, backend: "claude" }) as Agent;
const session = (id: string, state: SessionSummary["state"], cwd: string, agent_id: string | null = null): SessionSummary => ({ session_id: id, backend: "claude", cwd, state, last_seq: 0, agent_id });

it("shows each agent's state from its own sessions: working, waiting for you, or ready", () => {
  render(<AgentsList agents={[agent("a", "Builder"), agent("b", "Reviewer"), agent("c", "Docs")]} sessions={[
    session("1", "running", "C:/work", "a"), session("2", "waiting_approval", "C:/work", "b"), session("3", "ended", "C:/work", "c")
  ]} />);
  const rows = within(screen.getByRole("list")).getAllByRole("listitem");
  expect(within(rows[0]).getByRole("img", { name: "Working" }).className).toContain("is-working");
  expect(within(rows[1]).getByRole("img", { name: "Waiting for you" }).className).toContain("is-waiting");
  expect(within(rows[2]).getByRole("img", { name: "Ready" }).className).toContain("is-idle");
});

it("marks the worktree an agent is working in, not the main folder around it, and the pull request on that branch", async () => {
  const rows: WorktreeInfo[] = [
    { path: "C:/work", branch: "main", main: true, changed: 0 },
    { path: "C:/work/.dream-command/sessions/s1", branch: "feat/menu", main: false, changed: 3 }
  ];
  const pullRequests = { async list() { return [{ number: 7, title: "Menu", url: "", head: "feat/menu", base: "main" }, { number: 8, title: "Docs", url: "", head: "docs", base: "main" }]; }, async read() { throw new Error("not read"); } };
  render(<WorkPlaces folder="C:/work" sessions={[session("s1", "running", "C:/work/.dream-command/sessions/s1")]} pullRequests={pullRequests} worktrees={async () => rows} />);
  const list = await screen.findByRole("list", { name: "Worktrees" });
  const [main, linked] = within(list).getAllByRole("listitem");
  expect(within(main).queryByRole("img")).toBeNull();
  expect(within(linked).getByRole("img", { name: "An agent is working here" })).toBeTruthy();
  screen.getByRole("tab", { name: "Pull requests" }).click();
  const prs = await screen.findByRole("region", { name: "Pull requests" });
  await waitFor(() => expect(within(prs).getAllByRole("button")).toHaveLength(2));
  const [menu, docs] = within(prs).getAllByRole("button");
  expect(within(menu).getByRole("img", { name: "An agent is working on this branch" })).toBeTruthy();
  expect(within(docs).queryByRole("img")).toBeNull();
});
