// @vitest-environment jsdom
import { StrictMode } from "react";
import { act, cleanup, fireEvent, render, within } from "@testing-library/react";
import { afterEach, describe, expect, it, vi } from "vitest";
import { FakeGitClient } from "./fakeGit";
import type { GitBranch, GitFile, GitStatus } from "./gitClient";
import { GitPanel } from "./GitPanel";

afterEach(() => cleanup());

const settle = () => act(async () => void (await new Promise<void>((resolve) => setTimeout(resolve, 0))));

const branch = (over: Partial<GitBranch> = {}): GitBranch => ({
  head: "main",
  detached: false,
  oid: "a".repeat(40),
  upstream: null,
  ahead: null,
  behind: null,
  ...over
});
const file = (over: Partial<GitFile> & { path: string }): GitFile => ({
  origPath: null,
  index: null,
  worktree: null,
  kind: "ordinary",
  ...over
});
const status = (files: GitFile[], over: Partial<GitStatus> = {}): GitStatus => ({
  branch: branch(),
  files,
  truncated: false,
  total: files.length,
  notices: [],
  ...over
});

const modified = file({ path: "src/a.ts", worktree: "M" });
const staged = file({ path: "src/b.ts", index: "A" });
const both = file({ path: "src/c.ts", index: "M", worktree: "M" });
const fresh = file({ path: "notes/new.md", kind: "untracked" });
const conflict = file({ path: "src/d.ts", index: "U", worktree: "U", kind: "unmerged" });

async function open(client: FakeGitClient, repo = "C:/work/repo") {
  const view = render(<GitPanel repo={repo} client={client} />);
  await settle();
  return view;
}

const region = (view: { getByRole: (role: string, options: { name: string }) => HTMLElement }, name: string) =>
  view.getByRole("region", { name });

describe("GitPanel: what it shows", () => {
  it("asks for the status of its repository once and starts watching it", async () => {
    const client = new FakeGitClient(status([modified]));
    await open(client, "C:/work/repo");
    expect(client.statusCalls).toEqual(["C:/work/repo"]);
    expect(client.watchCalls).toEqual(["C:/work/repo"]);
  });

  it("says it is loading until the first answer, and shows neither an empty list nor an error meanwhile", async () => {
    const client = new FakeGitClient(status([]));
    const release = client.holdStatus();
    const view = render(<GitPanel repo="r" client={client} />);
    await settle();
    expect(view.getByText("Loading changes…")).toBeTruthy();
    expect(view.queryByText("No changes")).toBeNull();
    expect(view.queryByRole("alert")).toBeNull();
    release();
    await settle();
    expect(view.queryByText("Loading changes…")).toBeNull();
  });

  it("groups files as staged, changes, conflicts and untracked, with a count on each", async () => {
    const client = new FakeGitClient(status([modified, staged, both, fresh, conflict]));
    const view = await open(client);
    const stagedGroup = within(region(view, "Staged changes"));
    const changesGroup = within(region(view, "Changes"));
    const conflictsGroup = within(region(view, "Conflicts"));
    const untrackedGroup = within(region(view, "Untracked files"));
    expect(stagedGroup.getAllByRole("button").map((b) => b.textContent)).toEqual(expect.arrayContaining(["Asrc/b.ts", "Msrc/c.ts"]));
    expect(stagedGroup.getAllByRole("button")).toHaveLength(2);
    expect(changesGroup.getAllByRole("button")).toHaveLength(2);
    expect(conflictsGroup.getAllByRole("button")).toHaveLength(1);
    expect(untrackedGroup.getAllByRole("button")).toHaveLength(1);
    expect(stagedGroup.getByText("(2)")).toBeTruthy();
    expect(untrackedGroup.getByText("(1)")).toBeTruthy();
  });

  it("lists a file that is changed both staged and unstaged in both groups", async () => {
    const client = new FakeGitClient(status([both]));
    const view = await open(client);
    expect(within(region(view, "Staged changes")).getByRole("button", { name: /src\/c\.ts/ })).toBeTruthy();
    expect(within(region(view, "Changes")).getByRole("button", { name: /src\/c\.ts/ })).toBeTruthy();
  });

  it("leaves out a group that has no files", async () => {
    const client = new FakeGitClient(status([modified]));
    const view = await open(client);
    expect(view.queryByRole("region", { name: "Staged changes" })).toBeNull();
    expect(view.queryByRole("region", { name: "Conflicts" })).toBeNull();
    expect(view.queryByRole("region", { name: "Untracked files" })).toBeNull();
  });

  it("names each status in words as well as by its letter", async () => {
    const client = new FakeGitClient(
      status([
        file({ path: "m", worktree: "M" }),
        file({ path: "d", worktree: "D" }),
        file({ path: "a", index: "A" }),
        file({ path: "t", worktree: "T" }),
        file({ path: "x", worktree: "X" }),
        file({ path: "u", kind: "untracked" })
      ])
    );
    const view = await open(client);
    expect(view.getByRole("button", { name: /Modified.*m$/ }).textContent).toBe("Mm");
    expect(view.getByRole("button", { name: /Deleted.*d$/ })).toBeTruthy();
    expect(view.getByRole("button", { name: /Added.*a$/ })).toBeTruthy();
    expect(view.getByRole("button", { name: /Type changed.*t$/ })).toBeTruthy();
    // a letter git might add later is shown as it is, not guessed at
    expect(view.getByRole("button", { name: /Status X.*x$/ })).toBeTruthy();
    expect(view.getByRole("button", { name: /Untracked.*u$/ })).toBeTruthy();
  });

  it("calls a conflict a conflict whatever letters git gave it (both added is not 'Added')", async () => {
    const client = new FakeGitClient(status([file({ path: "aa.txt", index: "A", worktree: "A", kind: "unmerged" })]));
    const view = await open(client);
    const row = within(region(view, "Conflicts")).getByRole("button", { name: /aa\.txt/ });
    expect(row.textContent).toBe("Uaa.txt");
    expect(row.querySelector("[aria-label]")?.getAttribute("aria-label")).toBe("Unmerged");
  });

  it("shows where a renamed file came from", async () => {
    const client = new FakeGitClient(status([file({ path: "new.txt", origPath: "old.txt", index: "R", kind: "renamed" })]));
    const view = await open(client);
    expect(view.getByText("old.txt", { exact: false })).toBeTruthy();
    expect(view.getByRole("button", { name: /Renamed/ }).textContent).toContain("new.txt");
  });

  it("shows file names as text, never as markup", async () => {
    const hostile = '<img src=x onerror="alert(1)">.txt';
    const client = new FakeGitClient(status([file({ path: hostile, worktree: "M" })]));
    const view = await open(client);
    expect(view.container.querySelector("img")).toBeNull();
    expect(view.getByText(hostile)).toBeTruthy();
  });

  it("says there are no changes when git reports none", async () => {
    const client = new FakeGitClient(status([]));
    const view = await open(client);
    expect(view.getByText("No changes")).toBeTruthy();
  });

  it("shows the branch, and the upstream with ahead and behind counts only when git gave them", async () => {
    const client = new FakeGitClient(status([], { branch: branch({ upstream: "origin/main", ahead: 2, behind: 1 }) }));
    const view = await open(client);
    expect(view.getByText("main")).toBeTruthy();
    expect(view.queryByText("No commits yet"), "a branch with a commit is not 'no commits yet'").toBeNull();
    expect(view.getByText("origin/main")).toBeTruthy();
    expect(view.getByLabelText("2 commits ahead").textContent).toBe("↑2");
    expect(view.getByLabelText("1 commit behind").textContent).toBe("↓1");

    cleanup();
    const plain = await open(new FakeGitClient(status([])));
    expect(plain.queryByLabelText(/ahead|behind/)).toBeNull();
    expect(plain.queryByText(/origin/)).toBeNull();
  });

  it("does not show a zero count as if it were unknown, or an unknown count as zero", async () => {
    const client = new FakeGitClient(status([], { branch: branch({ upstream: "origin/main", ahead: 0, behind: 3 }) }));
    const view = await open(client);
    expect(view.queryByLabelText(/ahead/)).toBeNull();
    expect(view.getByLabelText("3 commits behind").textContent).toBe("↓3");
  });

  it("says a head is detached and shows the short commit id, and says when there is no commit yet", async () => {
    const detached = new FakeGitClient(status([], { branch: branch({ head: null, detached: true, oid: "0123456789abcdef".padEnd(40, "0") }) }));
    const view = await open(detached);
    expect(view.getByText("Detached HEAD at 0123456")).toBeTruthy();
    cleanup();
    const none = await open(new FakeGitClient(status([], { branch: branch({ oid: null }) })));
    expect(none.getByText("main")).toBeTruthy();
    expect(none.getByText("No commits yet")).toBeTruthy();
  });

  it("shows what git's reader needs to know about how the list was made, and nothing when there is nothing to say", async () => {
    const told = "Not run, for safety: this repository's filter \"lfs\". Files it govern may be listed as modified when git itself would call them unchanged.";
    const client = new FakeGitClient(status([modified], { notices: [told, "Changes inside submodules are not checked."] }));
    const view = await open(client);
    const list = view.getByRole("list", { name: "Notices" });
    expect(within(list).getAllByRole("listitem").map((li) => li.textContent)).toEqual([told, "Changes inside submodules are not checked."]);
    cleanup();
    const plain = await open(new FakeGitClient(status([modified])));
    expect(plain.queryByRole("list", { name: "Notices" })).toBeNull();
  });

  it("shows a notice as text, never as markup (a filter's name comes from the repository's own configuration)", async () => {
    const hostile = 'Not run, for safety: this repository\'s filter "<img src=x onerror=alert(1)>".';
    const view = await open(new FakeGitClient(status([modified], { notices: [hostile] })));
    expect(view.container.querySelector("img")).toBeNull();
    expect(within(view.getByRole("list", { name: "Notices" })).getByText(hostile)).toBeTruthy();
  });

  it("says how many files are shown when the list was cut", async () => {
    const client = new FakeGitClient(status([modified, staged, fresh], { truncated: true, total: 5100 }));
    const view = await open(client);
    expect(view.getByText("Showing 3 of 5,100 changed files")).toBeTruthy();
    cleanup();
    const whole = await open(new FakeGitClient(status([modified])));
    expect(whole.queryByText(/Showing/)).toBeNull();
  });
});

describe("GitPanel: errors", () => {
  it("shows why the status could not be read, with a way to try again", async () => {
    const client = new FakeGitClient(new Error("not a git repository: C:/work/repo"));
    const view = await open(client);
    expect(view.getByRole("alert").textContent).toContain("Could not read git status: not a git repository: C:/work/repo");
    expect(view.queryByText("No changes")).toBeNull();
    client.statusResult = status([modified]);
    fireEvent.click(view.getByRole("button", { name: "Try again" }));
    await settle();
    expect(client.statusCalls).toHaveLength(2);
    expect(view.queryByRole("alert")).toBeNull();
    expect(view.getByRole("button", { name: /src\/a\.ts/ })).toBeTruthy();
  });

  it("keeps the last list when a refresh fails, says it is out of date, and clears that when a refresh works", async () => {
    const client = new FakeGitClient(status([modified]));
    const view = await open(client);
    client.statusResult = new Error("git did not finish within 20 seconds");
    client.change();
    await settle();
    expect(view.getByRole("button", { name: /src\/a\.ts/ })).toBeTruthy();
    expect(view.getByRole("status").textContent).toContain("Out of date");
    expect(view.getByRole("status").textContent).toContain("git did not finish within 20 seconds");
    client.statusResult = status([staged]);
    client.change();
    await settle();
    expect(view.queryByRole("status")).toBeNull();
    expect(view.queryByRole("button", { name: /src\/a\.ts/ })).toBeNull();
    expect(view.getByRole("button", { name: /src\/b\.ts/ })).toBeTruthy();
  });

  it("still shows the list when watching fails, says it will not update by itself, and refreshes by hand", async () => {
    const client = new FakeGitClient(status([modified]));
    client.watchError = new Error("too many repositories are being watched (4)");
    const view = await open(client);
    expect(view.getByRole("button", { name: /src\/a\.ts/ })).toBeTruthy();
    expect(view.getByText(/Not updating automatically: too many repositories are being watched \(4\)/)).toBeTruthy();
    client.statusResult = status([staged]);
    fireEvent.click(view.getByRole("button", { name: "Refresh" }));
    await settle();
    expect(view.getByRole("button", { name: /src\/b\.ts/ })).toBeTruthy();
  });
});

describe("GitPanel: staying current", () => {
  it("asks again and shows the new list when the files change", async () => {
    const client = new FakeGitClient(status([modified]));
    const view = await open(client);
    client.statusResult = status([modified, fresh]);
    client.change();
    await settle();
    expect(client.statusCalls).toHaveLength(2);
    expect(view.getByRole("button", { name: /notes\/new\.md/ })).toBeTruthy();
  });

  it("asks once more, not once per message, when changes arrive while it is already asking", async () => {
    const client = new FakeGitClient(status([modified]));
    await open(client);
    const release = client.holdStatus();
    client.change();
    await settle();
    expect(client.statusCalls).toHaveLength(2);
    client.change();
    client.change();
    client.change();
    await settle();
    expect(client.statusCalls, "no new request while one is in flight").toHaveLength(2);
    client.statusResult = status([staged]);
    release();
    await settle();
    expect(client.statusCalls, "one follow-up for everything that arrived meanwhile").toHaveLength(3);
  });

  it("shows the latest answer even if an older request answers after a newer one", async () => {
    const client = new FakeGitClient(status([modified]));
    const view = await open(client);
    client.statusResult = status([staged]);
    client.change();
    await settle();
    expect(view.getByRole("button", { name: /src\/b\.ts/ })).toBeTruthy();
    expect(view.queryByRole("button", { name: /src\/a\.ts/ })).toBeNull();
  });

  it("stops watching when it goes away", async () => {
    const client = new FakeGitClient(status([modified]));
    const view = await open(client);
    expect(client.watching).toBe(1);
    view.unmount();
    await settle();
    expect(client.watching).toBe(0);
    expect(client.stopped).toBe(1);
  });

  it("stops a watcher that was started just as the panel went away", async () => {
    const client = new FakeGitClient(status([modified]));
    const release = client.holdWatch();
    const view = render(<GitPanel repo="r" client={client} />);
    await settle();
    view.unmount();
    release();
    await settle();
    expect(client.watching, "a late watcher must not be left running").toBe(0);
    expect(client.stopped).toBe(1);
  });

  it("ignores an answer that arrives after it went away", async () => {
    const errors = vi.spyOn(console, "error").mockImplementation(() => {});
    const client = new FakeGitClient(status([modified]));
    const release = client.holdStatus();
    const view = render(<GitPanel repo="r" client={client} />);
    await settle();
    view.unmount();
    release();
    await settle();
    expect(errors).not.toHaveBeenCalled();
    errors.mockRestore();
  });

  it("starts one watcher and one request when React runs the effect twice in development", async () => {
    const client = new FakeGitClient(status([modified]));
    render(
      <StrictMode>
        <GitPanel repo="r" client={client} />
      </StrictMode>
    );
    await settle();
    expect(client.watching, "the first watcher is stopped, the second kept").toBe(1);
    expect(client.stopped).toBe(1);
  });

  it("does not show another repository's files while it loads this one, or when the other one answers late", async () => {
    const client = new FakeGitClient(status([modified]));
    const releaseFirst = client.holdStatus();
    const view = render(<GitPanel repo="C:/one" client={client} />);
    await settle();
    client.statusResult = status([staged]);
    const releaseSecond = client.holdStatus();
    view.rerender(<GitPanel repo="C:/two" client={client} />);
    await settle();
    expect(view.getByText("Loading changes…")).toBeTruthy();
    releaseSecond();
    await settle();
    expect(view.getByRole("button", { name: /src\/b\.ts/ })).toBeTruthy();
    // the first repository answers after the second: its files must not replace the second's
    releaseFirst();
    await settle();
    expect(view.queryByRole("button", { name: /src\/a\.ts/ })).toBeNull();
    expect(view.getByRole("button", { name: /src\/b\.ts/ })).toBeTruthy();
  });

  it("does not keep another repository's selection or its old list on screen after a change of repository", async () => {
    const client = new FakeGitClient(status([modified]));
    const view = render(<GitPanel repo="C:/one" client={client} />);
    await settle();
    fireEvent.click(view.getByRole("button", { name: /src\/a\.ts/ }));
    await settle();
    expect(view.getByRole("region", { name: /Diff of/ })).toBeTruthy();
    const release = client.holdStatus();
    view.rerender(<GitPanel repo="C:/two" client={client} />);
    await settle();
    expect(view.queryByRole("button", { name: /src\/a\.ts/ })).toBeNull();
    expect(view.queryByRole("region", { name: /Diff of/ })).toBeNull();
    // and nothing asks the new repository for the old repository's file
    expect(client.diffCalls.filter((c) => c.repo === "C:/two")).toEqual([]);
    release();
  });

  it("follows a change of repository: stops watching the old one and starts on the new one", async () => {
    const client = new FakeGitClient(status([modified]));
    const view = render(<GitPanel repo="C:/one" client={client} />);
    await settle();
    view.rerender(<GitPanel repo="C:/two" client={client} />);
    await settle();
    expect(client.watchCalls).toEqual(["C:/one", "C:/two"]);
    expect(client.statusCalls).toEqual(["C:/one", "C:/two"]);
    expect(client.watching).toBe(1);
  });
});

describe("GitPanel: the diff of a file", () => {
  const diffText = "diff --git a/src/a.ts b/src/a.ts\n--- a/src/a.ts\n+++ b/src/a.ts\n@@ -1 +1 @@\n-old\n+new\n";

  it("tells the reader what to do while no file is selected, instead of leaving the diff side blank", async () => {
    const client = new FakeGitClient(status([modified]));
    const view = await open(client);
    expect(view.getByText("Select a file to see what changed.")).toBeTruthy();
    fireEvent.click(view.getByRole("button", { name: /src\/a\.ts/ }));
    await settle();
    expect(view.queryByText("Select a file to see what changed.")).toBeNull();
    fireEvent.click(view.getByRole("button", { name: /src\/a\.ts/ }));
    await settle();
    expect(view.getByText("Select a file to see what changed.")).toBeTruthy();
  });

  it("does not ask for a selection when there is nothing to select", async () => {
    const view = await open(new FakeGitClient(status([])));
    expect(view.queryByText("Select a file to see what changed.")).toBeNull();
    cleanup();
    const failing = await open(new FakeGitClient(new Error("not a git repository")));
    expect(failing.queryByText("Select a file to see what changed.")).toBeNull();
  });

  it("opens the diff of the file that is clicked, for the side of the group it was clicked in", async () => {
    const client = new FakeGitClient(status([both, fresh, conflict]));
    client.diffResult = { text: diffText, truncated: false, binary: false, notices: [] };
    const view = await open(client);
    fireEvent.click(within(region(view, "Staged changes")).getByRole("button", { name: /src\/c\.ts/ }));
    await settle();
    fireEvent.click(within(region(view, "Changes")).getByRole("button", { name: /src\/c\.ts/ }));
    await settle();
    fireEvent.click(within(region(view, "Untracked files")).getByRole("button", { name: /notes\/new\.md/ }));
    await settle();
    fireEvent.click(within(region(view, "Conflicts")).getByRole("button", { name: /src\/d\.ts/ }));
    await settle();
    expect(client.diffCalls).toEqual([
      { repo: "C:/work/repo", path: "src/c.ts", area: "staged" },
      { repo: "C:/work/repo", path: "src/c.ts", area: "unstaged" },
      { repo: "C:/work/repo", path: "notes/new.md", area: "untracked" },
      { repo: "C:/work/repo", path: "src/d.ts", area: "unstaged" }
    ]);
  });

  it("shows the diff next to the list and marks the selected row", async () => {
    const client = new FakeGitClient(status([modified]));
    client.diffResult = { text: diffText, truncated: false, binary: false, notices: [] };
    const view = await open(client);
    const row = view.getByRole("button", { name: /src\/a\.ts/ });
    expect(row.getAttribute("aria-pressed")).toBe("false");
    fireEvent.click(row);
    await settle();
    expect(row.getAttribute("aria-pressed")).toBe("true");
    const pane = view.getByRole("region", { name: "Diff of src/a.ts" });
    expect(within(pane).getByText("+new")).toBeTruthy();
  });

  it("shows what a diff's reader needs to know about how it was made", async () => {
    const client = new FakeGitClient(status([modified]));
    client.diffResult = { text: diffText, truncated: false, binary: false, notices: ["Not run, for safety: this repository's filter \"kw\"."] };
    const view = await open(client);
    fireEvent.click(view.getByRole("button", { name: /src\/a\.ts/ }));
    await settle();
    const pane = view.getByRole("region", { name: "Diff of src/a.ts" });
    expect(within(pane).getByRole("list", { name: "Notices" }).textContent).toContain("filter \"kw\"");
  });

  it("closes the diff when the selected row is clicked again", async () => {
    const client = new FakeGitClient(status([modified]));
    const view = await open(client);
    const row = view.getByRole("button", { name: /src\/a\.ts/ });
    fireEvent.click(row);
    await settle();
    fireEvent.click(row);
    await settle();
    expect(view.queryByRole("region", { name: /Diff of/ })).toBeNull();
    expect(row.getAttribute("aria-pressed")).toBe("false");
  });

  it("says why a diff could not be read", async () => {
    const client = new FakeGitClient(status([modified]));
    client.diffResult = new Error("that path is not allowed: it leaves the repository");
    const view = await open(client);
    fireEvent.click(view.getByRole("button", { name: /src\/a\.ts/ }));
    await settle();
    expect(view.getByRole("alert").textContent).toContain("Could not read the diff: that path is not allowed");
  });

  it("shows the diff of the file clicked last, even if an earlier one answers later", async () => {
    const client = new FakeGitClient(status([modified, staged]));
    const view = await open(client);
    const releaseFirst = client.holdDiff();
    client.diffResult = { text: "+first\n", truncated: false, binary: false, notices: [] };
    fireEvent.click(view.getByRole("button", { name: /src\/a\.ts/ }));
    await settle();
    client.diffResult = { text: "+second\n", truncated: false, binary: false, notices: [] };
    const releaseSecond = client.holdDiff();
    fireEvent.click(view.getByRole("button", { name: /src\/b\.ts/ }));
    await settle();
    releaseSecond();
    await settle();
    releaseFirst();
    await settle();
    const pane = view.getByRole("region", { name: "Diff of src/b.ts" });
    expect(within(pane).queryByText("+first")).toBeNull();
    expect(within(pane).getByText("+second")).toBeTruthy();
  });

  it("does not leave the previous file's diff on screen while the next file's diff loads", async () => {
    const client = new FakeGitClient(status([modified, staged]));
    client.diffResult = { text: "+from the first file\n", truncated: false, binary: false, notices: [] };
    const view = await open(client);
    fireEvent.click(view.getByRole("button", { name: /src\/a\.ts/ }));
    await settle();
    expect(view.getByText("+from the first file")).toBeTruthy();
    const release = client.holdDiff();
    fireEvent.click(view.getByRole("button", { name: /src\/b\.ts/ }));
    await settle();
    const pane = view.getByRole("region", { name: "Diff of src/b.ts" });
    expect(within(pane).queryByText("+from the first file"), "another file's lines under this file's name").toBeNull();
    expect(within(pane).getByText("Loading diff…")).toBeTruthy();
    release();
    await settle();
  });

  it("ignores a diff error from a file that is no longer the selected one", async () => {
    const client = new FakeGitClient(status([modified, staged]));
    const view = await open(client);
    client.diffResult = new Error("the first file's error");
    const releaseFirst = client.holdDiff();
    fireEvent.click(view.getByRole("button", { name: /src\/a\.ts/ }));
    await settle();
    client.diffResult = { text: "+the second file\n", truncated: false, binary: false, notices: [] };
    const releaseSecond = client.holdDiff();
    fireEvent.click(view.getByRole("button", { name: /src\/b\.ts/ }));
    await settle();
    releaseSecond();
    await settle();
    releaseFirst();
    await settle();
    expect(view.queryByRole("alert"), "the first file's error replaced the second file's diff").toBeNull();
    expect(within(view.getByRole("region", { name: "Diff of src/b.ts" })).getByText("+the second file")).toBeTruthy();
  });

  it("reloads the open diff when the files change, and closes it if the file is no longer listed", async () => {
    const client = new FakeGitClient(status([modified]));
    client.diffResult = { text: "+one\n", truncated: false, binary: false, notices: [] };
    const view = await open(client);
    fireEvent.click(view.getByRole("button", { name: /src\/a\.ts/ }));
    await settle();
    expect(client.diffCalls).toHaveLength(1);
    client.diffResult = { text: "+two\n", truncated: false, binary: false, notices: [] };
    client.change();
    await settle();
    expect(client.diffCalls).toHaveLength(2);
    expect(within(view.getByRole("region", { name: "Diff of src/a.ts" })).getByText("+two")).toBeTruthy();

    client.statusResult = status([]);
    client.change();
    await settle();
    expect(view.queryByRole("region", { name: /Diff of/ })).toBeNull();
  });
});
