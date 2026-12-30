// @vitest-environment jsdom
import { act, cleanup, fireEvent, render, screen } from "@testing-library/react";
import { afterEach, describe, expect, it } from "vitest";
import { FakeGitClient } from "./fakeGit";
import type { GitStatus, WorktreeRow } from "./gitClient";
import { GitPanel } from "./GitPanel";

afterEach(() => cleanup());
const settle = () => act(async () => void (await new Promise<void>((resolve) => setTimeout(resolve, 0))));
const status: GitStatus = { branch: { head: "main", detached: false, oid: "a".repeat(40), upstream: null, ahead: null, behind: null }, files: [], truncated: false, total: 0, notices: [] };
const row = (over: Partial<WorktreeRow> & { path: string }): WorktreeRow => ({ branch: "x", detached: false, main: false, locked: false, prunable: false, changed: 0, unreadable: false, ...over });

async function open(client: FakeGitClient) {
  render(<GitPanel repo="C:/work/repo" client={client} />);
  await settle();
  const details = screen.getByText("Worktrees").closest("details")!;
  details.open = true;
  fireEvent(details, new Event("toggle"));
  await settle();
}
const press = async (name: string | RegExp) => { fireEvent.click(screen.getByRole("button", { name })); await settle(); };

describe("Worktrees in the Git panel", () => {
  it("lists each worktree with how many files it has changed and makes a new one from a chosen base", async () => {
    const client = new FakeGitClient(status).withWrites();
    client.worktreeRows = [row({ path: "C:/work/repo", branch: "main", main: true }), row({ path: "C:/work/repo.worktrees/a", branch: "a", changed: 2 })];
    await open(client);
    const list = screen.getByRole("list", { name: "Worktrees" }).textContent ?? "";
    expect(list).toContain("this repository");
    expect(list).toContain("2 changed files");
    fireEvent.change(screen.getByLabelText("Branch for a new worktree"), { target: { value: "task-1" } });
    fireEvent.change(screen.getByLabelText("Start from"), { target: { value: "main" } });
    await press("Make worktree");
    expect(client.writes).toEqual(["worktree-add task-1 main"]);
  });

  it("says a bare repository is one and lists its worktrees, instead of failing to read a status", async () => {
    const client = new FakeGitClient(new Error("This folder is a bare repository: it has no working files of its own. Its worktrees are where the work is.")).withWrites();
    client.worktreeRows = [row({ path: "C:/work/repo.git", branch: null, main: true }), row({ path: "C:/work/repo.worktrees/a", branch: "a", changed: 1 })];
    render(<GitPanel repo="C:/work/repo.git" client={client} />);
    await settle();
    expect(screen.getByRole("status").textContent).toContain("This folder is a bare repository");
    expect(screen.queryByText(/Could not read git status/)).toBeNull();
    expect(screen.getByRole("list", { name: "Worktrees" }).textContent).toContain("C:/work/repo.worktrees/a");
  });

  it("opens a listed worktree as the project folder, but never offers it for the repository itself or a missing folder", async () => {
    const client = new FakeGitClient(new Error("This folder is a bare repository: it has no working files of its own. Its worktrees are where the work is.")).withWrites();
    client.worktreeRows = [row({ path: "C:/work/repo.git", branch: null, main: true }), row({ path: "C:/work/repo.worktrees/a", branch: "a" }), row({ path: "C:/gone", branch: "g", prunable: true })];
    const opened: string[] = [];
    render(<GitPanel repo="C:/work/repo.git" client={client} onOpenFolder={(path) => opened.push(path)} />);
    await settle();
    expect(screen.getAllByRole("button", { name: /as the project folder/ })).toHaveLength(1);
    await press("Open C:/work/repo.worktrees/a as the project folder");
    expect(opened).toEqual(["C:/work/repo.worktrees/a"]);
  });

  it("removes a worktree only after the owner confirms, never offers the repository itself, and forgets missing ones", async () => {
    const client = new FakeGitClient(status).withWrites();
    client.worktreeRows = [row({ path: "C:/work/repo", branch: "main", main: true }), row({ path: "C:/work/repo.worktrees/a", branch: "a" }), row({ path: "C:/gone", branch: "g", prunable: true })];
    await open(client);
    expect(screen.getAllByRole("button", { name: "Remove" }), "one worktree can be removed: not the repository, not the missing one").toHaveLength(1);
    await press("Remove");
    expect(client.writes, "asking is not removing").toEqual([]);
    await press("Cancel");
    await press("Remove");
    await press("Remove");
    expect(client.writes).toEqual(["worktree-remove C:/work/repo.worktrees/a"]);
    await press("Forget 1 missing");
    expect(client.writes.at(-1)).toBe("worktree-prune");
  });

  it("shows git's refusal when a worktree with changes cannot be removed", async () => {
    const client = new FakeGitClient(status).withWrites();
    client.worktreeRows = [row({ path: "C:/work/repo.worktrees/a", branch: "a", changed: 1 })];
    await open(client);
    client.writeError = new Error("contains modified or untracked files, use --force to delete it");
    await press("Remove");
    await press("Remove");
    expect(screen.getByRole("alert").textContent).toContain("modified or untracked files");
    expect(screen.getByRole("list", { name: "Worktrees" }).textContent).toContain("a");
  });
});
