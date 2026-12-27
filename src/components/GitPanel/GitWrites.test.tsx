// @vitest-environment jsdom
import { act, cleanup, fireEvent, render, screen } from "@testing-library/react";
import { afterEach, describe, expect, it } from "vitest";
import { FakeGitClient } from "./fakeGit";
import type { GitFile, GitStatus } from "./gitClient";
import { GitPanel } from "./GitPanel";

afterEach(() => cleanup());
const settle = () => act(async () => void (await new Promise<void>((resolve) => setTimeout(resolve, 0))));
const file = (over: Partial<GitFile> & { path: string }): GitFile => ({ origPath: null, index: null, worktree: null, kind: "ordinary", ...over });
const status = (files: GitFile[], head = "feat/x"): GitStatus => ({ branch: { head, detached: false, oid: "a".repeat(40), upstream: null, ahead: null, behind: null }, files, truncated: false, total: files.length, notices: [] });

async function open(client: FakeGitClient, opened: string[] = []) {
  render(<GitPanel repo="C:/work/repo" client={client} onOpenFile={(path) => opened.push(path)} />);
  await settle();
}
const press = async (name: string | RegExp) => { fireEvent.click(screen.getByRole("button", { name })); await settle(); };

describe("Git panel writes", () => {
  it("stages, unstages and opens a file, and discards only after the owner confirms", async () => {
    const client = new FakeGitClient(status([file({ path: "a.ts", worktree: "M" }), file({ path: "b.ts", index: "A" })])).withWrites();
    const opened: string[] = [];
    await open(client, opened);
    await press("Stage a.ts");
    await press("Unstage b.ts");
    await press("Open a.ts in the editor");
    expect(client.writes).toEqual(["stage a.ts", "unstage b.ts"]);
    expect(opened).toEqual(["a.ts"]);
    await press("Discard changes to a.ts");
    expect(client.writes, "asking is not discarding").toEqual(["stage a.ts", "unstage b.ts"]);
    expect(screen.getByRole("alertdialog", { name: "Confirm discard" }).textContent).toContain("This cannot be undone");
    await press("Keep");
    expect(client.writes.some((w) => w.startsWith("discard"))).toBe(false);
    await press("Discard changes to a.ts");
    await press("Discard");
    expect(client.writes.at(-1)).toBe("discard a.ts");
  });

  it("commits only with something staged and a message, and keeps the message when git refuses", async () => {
    const client = new FakeGitClient(status([file({ path: "a.ts", index: "M" })])).withWrites();
    await open(client);
    const commit = screen.getByRole("button", { name: "Commit" }) as HTMLButtonElement;
    expect(commit.disabled).toBe(true);
    fireEvent.change(screen.getByLabelText("Commit message"), { target: { value: "  Fix it " } });
    expect(commit.disabled).toBe(false);
    client.writeError = new Error("Please tell me who you are");
    await press("Commit");
    expect(screen.getByRole("alert").textContent).toContain("Please tell me who you are");
    expect((screen.getByLabelText("Commit message") as HTMLTextAreaElement).value).toBe("  Fix it ");
    client.writeError = null;
    await press("Commit");
    expect(client.writes.at(-1)).toBe("commit   Fix it ");
    expect((screen.getByLabelText("Commit message") as HTMLTextAreaElement).value).toBe("");
  });

  it("asks before it pushes, asks twice for the default branch, and sends the branch it named", async () => {
    const client = new FakeGitClient(status([], "feat/x")).withWrites();
    await open(client);
    await press("Push feat/x");
    expect(client.writes).toEqual([]);
    expect(screen.getByRole("alertdialog", { name: "Confirm push" }).textContent).toContain("never overwrites");
    await press("Push");
    expect(client.writes).toEqual(["push feat/x false"]);
    cleanup();
    const main = new FakeGitClient(status([], "main")).withWrites();
    await open(main);
    await press("Push main");
    expect(screen.getByRole("alertdialog", { name: "Confirm push" }).textContent).toContain("default branch");
    expect(main.writes).toEqual([]);
    await press("Yes, push main");
    expect(main.writes).toEqual(["push main true"]);
  });

  it("shows no write controls for a client that cannot write", async () => {
    await open(new FakeGitClient(status([file({ path: "a.ts", worktree: "M" })])));
    expect(screen.queryByRole("button", { name: "Stage a.ts" })).toBeNull();
    expect(screen.queryByRole("button", { name: "Commit" })).toBeNull();
  });
});
