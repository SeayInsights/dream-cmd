// @vitest-environment jsdom
import { act, cleanup, fireEvent, render, screen, within } from "@testing-library/react";
import { afterEach, describe, expect, it } from "vitest";
import type { GitDiff } from "../GitPanel";
import { FakeReviewClient } from "./fakeReview";
import { ReviewPanel, defaultWorktree } from "./ReviewPanel";
import type { GitWorktree, GitWorktrees, ReviewChanges, ReviewFile } from "./reviewClient";

afterEach(() => cleanup());

const settle = () => act(async () => void (await new Promise<void>((resolve) => setTimeout(resolve, 0))));

const MAIN = "C:/work/repo";
const AGENT = "C:/work/repo-wo-1111";
const OTHER = "C:/work/repo-wo-2222";

const wt = (path: string, over: Partial<GitWorktree> = {}): GitWorktree => ({
  path,
  head: "1234567890abcdef1234567890abcdef12345678",
  branch: "main",
  detached: false,
  bare: false,
  main: false,
  locked: false,
  prunable: false,
  ...over
});

const worktrees = (over: Partial<GitWorktrees> = {}): GitWorktrees => ({
  worktrees: [wt(MAIN, { main: true }), wt(AGENT, { branch: "wo-1111" }), wt(OTHER, { branch: "wo-2222" })],
  branches: ["main", "wo-1111", "wo-2222", "origin/main"],
  truncated: false,
  defaultBase: "main",
  notices: [],
  ...over
});

const file = (path: string, over: Partial<ReviewFile> = {}): ReviewFile => ({ path, status: "M", added: 2, removed: 1, binary: false, textName: true, ...over });

const changes = (over: Partial<ReviewChanges> = {}): ReviewChanges => ({
  base: "main",
  baseRef: "refs/heads/main",
  mergeBase: "aaaaaaa000000000000000000000000000000000",
  head: "bbbbbbb111111111111111111111111111111111",
  branch: "wo-1111",
  ahead: 2,
  behind: 1,
  files: [file("a.txt"), file("b/new.txt", { status: "A", added: 5, removed: 0 }), file("gone.txt", { status: "D", added: 0, removed: 4 })],
  truncated: false,
  total: 3,
  uncommitted: 0,
  notices: [],
  ...over
});

const diff = (text: string, over: Partial<GitDiff> = {}): GitDiff => ({ text, truncated: false, binary: false, notices: [], ...over });
const DIFF_A = diff("diff --git a/a.txt b/a.txt\n@@ -1 +1 @@\n-old line\n+new line\n");

const HEAD = "bbbbbbb111111111111111111111111111111111";
const dkey = (repo: string, path: string, base = "main", head = HEAD) => `${repo}|${base}|${head}|${path}`;

function fake(over: { worktrees?: GitWorktrees | Error; changes?: Record<string, ReviewChanges | Error>; diffs?: Record<string, GitDiff | Error> } = {}) {
  return new FakeReviewClient({
    worktrees: over.worktrees ?? worktrees(),
    changes: over.changes ?? { [`${AGENT}|main`]: changes() },
    diffs: over.diffs ?? { [dkey(AGENT, "a.txt")]: DIFF_A, [dkey(AGENT, "b/new.txt")]: diff("+five\n"), [dkey(AGENT, "gone.txt")]: diff("-gone\n") }
  });
}

async function shown(client = fake(), repo = MAIN) {
  const view = render(<ReviewPanel repo={repo} client={client} />);
  await settle();
  return { client, ...view };
}

const summaryText = () => screen.getByRole("status", { name: "Summary" }).textContent;

describe("ReviewPanel: choosing what is reviewed", () => {
  it("reads the worktrees of the folder when shown, and then the changes of the first worktree an agent added against the default base", async () => {
    const { client } = await shown();
    expect(client.worktreeCalls).toEqual([MAIN]);
    expect(client.changeCalls).toEqual([{ repo: AGENT, base: "main" }]);
    const worktree = screen.getByRole("combobox", { name: "Worktree" }) as HTMLSelectElement;
    expect(worktree.value).toBe(AGENT);
    expect((screen.getByRole("combobox", { name: "Compare with" }) as HTMLSelectElement).value).toBe("main");
  });

  it("lists every worktree with its branch, marks the main one, and offers the branches as bases", async () => {
    await shown();
    const options = within(screen.getByRole("combobox", { name: "Worktree" })).getAllByRole("option").map((o) => o.textContent);
    expect(options).toEqual([`main — ${MAIN} · main working tree`, `wo-1111 — ${AGENT}`, `wo-2222 — ${OTHER}`]);
    const bases = within(screen.getByRole("combobox", { name: "Compare with" })).getAllByRole("option").map((o) => o.textContent);
    expect(bases).toEqual(["main", "wo-1111", "wo-2222", "origin/main"]);
  });

  it("says so when a worktree is detached, locked or its directory is missing, and does not let a missing one be chosen; a bare entry is not listed", async () => {
    const list = worktrees({
      worktrees: [
        wt(MAIN, { main: true }),
        wt(AGENT, { branch: null, detached: true }),
        wt(OTHER, { branch: "wo-2222", locked: true }),
        wt("C:/work/gone", { branch: "wo-gone", prunable: true }),
        wt("C:/work/bare.git", { bare: true, head: null, branch: null })
      ]
    });
    await shown(fake({ worktrees: list }));
    const options = within(screen.getByRole("combobox", { name: "Worktree" })).getAllByRole("option") as HTMLOptionElement[];
    expect(options.map((o) => o.textContent)).toEqual([
      `main — ${MAIN} · main working tree`,
      `(detached) — ${AGENT}`,
      `wo-2222 — ${OTHER} · locked`,
      "wo-gone — C:/work/gone · directory missing"
    ]);
    expect(options.map((o) => o.disabled)).toEqual([false, false, false, true]);
  });

  it("gives the whole label of the chosen worktree as a tooltip, because a long path is cut short in the box", async () => {
    await shown();
    const select = screen.getByRole("combobox", { name: "Worktree" });
    expect(select.getAttribute("title")).toBe(`wo-1111 — ${AGENT}`);
    fireEvent.change(select, { target: { value: MAIN } });
    await settle();
    expect(screen.getByRole("combobox", { name: "Worktree" }).getAttribute("title")).toBe(`main — ${MAIN} · main working tree`);
  });

  it("starts on the repository's own worktree when no agent has added one", () => {
    expect(defaultWorktree([wt(MAIN, { main: true })])).toBe(MAIN);
    expect(defaultWorktree([wt(MAIN, { main: true }), wt(AGENT)])).toBe(AGENT);
    expect(defaultWorktree([wt("C:/gone", { prunable: true }), wt(AGENT)])).toBe(AGENT);
    expect(defaultWorktree([wt("C:/x.git", { bare: true })])).toBeNull();
    expect(defaultWorktree([])).toBeNull();
  });

  it("reads the changes again for another worktree or another base, and not for the same choice twice", async () => {
    const client = fake({
      changes: {
        [`${AGENT}|main`]: changes(),
        [`${OTHER}|main`]: changes({ branch: "wo-2222", files: [file("other.txt")], total: 1 }),
        [`${AGENT}|origin/main`]: changes({ base: "origin/main", baseRef: "refs/remotes/origin/main", files: [file("x.txt")], total: 1 })
      },
      diffs: { [dkey(OTHER, "other.txt")]: diff("+o\n"), [dkey(AGENT, "x.txt", "origin/main")]: diff("+x\n"), [dkey(AGENT, "a.txt")]: DIFF_A }
    });
    await shown(client);
    fireEvent.change(screen.getByRole("combobox", { name: "Worktree" }), { target: { value: OTHER } });
    await settle();
    expect(client.changeCalls.at(-1)).toEqual({ repo: OTHER, base: "main" });
    expect(screen.getByRole("list", { name: "Changed files" }).textContent).toContain("other.txt");
    fireEvent.change(screen.getByRole("combobox", { name: "Worktree" }), { target: { value: AGENT } });
    fireEvent.change(screen.getByRole("combobox", { name: "Compare with" }), { target: { value: "origin/main" } });
    await settle();
    expect(client.changeCalls.at(-1)).toEqual({ repo: AGENT, base: "origin/main" });
    expect(screen.getByRole("list", { name: "Changed files" }).textContent).toContain("x.txt");
  });

  it("starts on the base the list names, not on the first branch", async () => {
    const client = fake({
      worktrees: worktrees({ branches: ["alpha", "develop", "main"], defaultBase: "develop" }),
      changes: { [`${AGENT}|develop`]: changes({ base: "develop" }) },
      diffs: { [dkey(AGENT, "a.txt", "develop")]: DIFF_A }
    });
    await shown(client);
    expect(client.changeCalls).toEqual([{ repo: AGENT, base: "develop" }]);
    expect((screen.getByRole("combobox", { name: "Compare with" }) as HTMLSelectElement).value).toBe("develop");
  });

  it("goes back to the first file when another worktree is chosen, even where the same path is listed", async () => {
    const client = fake({
      changes: { [`${AGENT}|main`]: changes(), [`${OTHER}|main`]: changes({ branch: "wo-2222" }) },
      diffs: { [dkey(AGENT, "a.txt")]: DIFF_A, [dkey(AGENT, "b/new.txt")]: diff("+five\n"), [dkey(OTHER, "a.txt")]: DIFF_A, [dkey(OTHER, "b/new.txt")]: diff("+five\n") }
    });
    await shown(client);
    fireEvent.click(screen.getByRole("button", { name: /b\/new\.txt/ }));
    await settle();
    expect(screen.getByText("File 2 of 3")).toBeTruthy();
    fireEvent.change(screen.getByRole("combobox", { name: "Worktree" }), { target: { value: OTHER } });
    await settle();
    expect(screen.getByText("File 1 of 3")).toBeTruthy();
  });

  it("asks for a base when nothing says which one, and reads nothing until one is chosen", async () => {
    const client = fake({ worktrees: worktrees({ defaultBase: null }) });
    await shown(client);
    expect(client.changeCalls).toEqual([]);
    expect(screen.getByText(/choose one to compare with/i)).toBeTruthy();
    expect((screen.getByRole("combobox", { name: "Compare with" }) as HTMLSelectElement).value).toBe("");
    fireEvent.change(screen.getByRole("combobox", { name: "Compare with" }), { target: { value: "main" } });
    await settle();
    expect(client.changeCalls).toEqual([{ repo: AGENT, base: "main" }]);
  });

  it("says when the repository has nothing to review, and reads no changes", async () => {
    const client = fake({ worktrees: worktrees({ worktrees: [wt("C:/x.git", { bare: true })] }) });
    await shown(client);
    expect(screen.getByText("This repository has no worktree to review.")).toBeTruthy();
    expect(client.changeCalls).toEqual([]);
  });

  it("says when the branch or worktree list was cut, and shows the notices Rust gave", async () => {
    await shown(fake({ worktrees: worktrees({ truncated: true, notices: ["A notice about the list."] }) }));
    expect(screen.getByText(/more branches or worktrees than this list holds/i)).toBeTruthy();
    expect(screen.getByText("A notice about the list.")).toBeTruthy();
  });
});

describe("ReviewPanel: the changes", () => {
  it("lists each changed file with its kind of change and its lines, in the order given, and a binary file as binary", async () => {
    const client = fake({
      changes: { [`${AGENT}|main`]: changes({ files: [file("a.txt"), file("img.png", { status: "A", added: null, removed: null, binary: true })], total: 2 }) },
      diffs: { [dkey(AGENT, "a.txt")]: DIFF_A }
    });
    await shown(client);
    const rows = within(screen.getByRole("list", { name: "Changed files" })).getAllByRole("listitem");
    expect(rows.map((r) => r.textContent)).toEqual(["Ma.txt+2 −1", "Aimg.pngbinary"]);
    expect(within(rows[0]).getByTitle("Modified")).toBeTruthy();
    expect(within(rows[1]).getByTitle("Added")).toBeTruthy();
  });

  it("summarises how much changed, how far the branch is from the base, the commit read and how many files are reviewed", async () => {
    await shown();
    expect(summaryText()).toBe("3 files changed · +7 −5 · 2 commits ahead of main, 1 behind · at bbbbbbb · 0 of 3 reviewed");
  });

  it("says one file and one commit in the singular", async () => {
    await shown(fake({ changes: { [`${AGENT}|main`]: changes({ files: [file("a.txt")], total: 1, ahead: 1, behind: 0 }) } }));
    expect(summaryText()).toBe("1 file changed · +2 −1 · 1 commit ahead of main, 0 behind · at bbbbbbb · 0 of 1 reviewed");
  });

  it("leaves out the line totals, and says how many are shown, when the list was cut", async () => {
    await shown(fake({ changes: { [`${AGENT}|main`]: changes({ truncated: true, total: 9000 }) } }));
    expect(summaryText()).toBe("9,000 files changed · 2 commits ahead of main, 1 behind · at bbbbbbb · 0 of 3 reviewed");
    expect(screen.getByText("Showing the first 3 of 9,000 changed files.")).toBeTruthy();
  });

  it("shows what Rust said about how the list was made, such as the uncommitted files it leaves out", async () => {
    await shown(fake({ changes: { [`${AGENT}|main`]: changes({ uncommitted: 2, notices: ["2 changed files in this worktree are not committed and not part of this review."] }) } }));
    expect(screen.getByText("2 changed files in this worktree are not committed and not part of this review.")).toBeTruthy();
  });

  it("says there is nothing to review when the branch has no commits the base lacks, and when its commits change no files", async () => {
    const { unmount } = await shown(fake({ changes: { [`${AGENT}|main`]: changes({ files: [], total: 0, ahead: 0, behind: 0 }) } }));
    expect(screen.getByText("Nothing to review: wo-1111 has no commits that main lacks.")).toBeTruthy();
    expect(screen.queryByRole("list", { name: "Changed files" })).toBeNull();
    unmount();
    await shown(fake({ changes: { [`${AGENT}|main`]: changes({ files: [], total: 0, ahead: 3 }) } }));
    expect(screen.getByText("The 3 commits on wo-1111 change no files.")).toBeTruthy();
  });

  it("names a detached worktree in those words, without a branch name", async () => {
    await shown(fake({ changes: { [`${AGENT}|main`]: changes({ branch: null, files: [], total: 0, ahead: 0, behind: 0 }) } }));
    expect(screen.getByText("Nothing to review: this worktree has no commits that main lacks.")).toBeTruthy();
  });

  it("says loading while it reads, and a failed read in words with the reason, for the worktrees and for the changes", async () => {
    const worktreesFailing = fake({ worktrees: new Error("not a git repository: C:/work/repo") });
    const first = await shown(worktreesFailing);
    expect(screen.getByRole("alert").textContent).toBe("Could not read the worktrees: not a git repository: C:/work/repo");
    first.unmount();
    const changesFailing = fake({ changes: { [`${AGENT}|main`]: new Error("main is not a branch of this repository") } });
    await shown(changesFailing);
    expect(screen.getByRole("alert").textContent).toBe("Could not read the changes: main is not a branch of this repository");
  });

  it("says Reading while the worktrees and then the changes are being read", async () => {
    const client = fake();
    const releaseList = client.holdNext("worktrees");
    render(<ReviewPanel repo={MAIN} client={client} />);
    await settle();
    expect(screen.getByText("Reading the worktrees…")).toBeTruthy();
    const releaseChanges = client.holdNext("changes");
    releaseList();
    await settle();
    expect(screen.getByText("Reading the changes…")).toBeTruthy();
    releaseChanges();
    await settle();
    expect(screen.queryByText(/Reading the/)).toBeNull();
  });
});

describe("ReviewPanel: names that are not text, and counts git did not give", () => {
  const BAD = "caf\uFFFD.txt";
  const withBad = () =>
    fake({
      changes: {
        [`${AGENT}|main`]: changes({
          files: [file("a.txt"), file(BAD, { status: "A", added: null, removed: null, textName: false }), file(BAD, { status: "A", added: null, removed: null, textName: false })],
          total: 3
        })
      },
      diffs: { [dkey(AGENT, "a.txt")]: DIFF_A }
    });

  it("lists two rows whose approximate names are the same, each its own row, without a duplicate-key warning, and says their counts are not known", async () => {
    const errors: unknown[][] = [];
    const original = console.error;
    console.error = (...args: unknown[]) => void errors.push(args);
    try {
      await shown(withBad());
    } finally {
      console.error = original;
    }
    expect(errors.filter((e) => String(e[0]).includes("same key"))).toEqual([]);
    const rows = within(screen.getByRole("list", { name: "Changed files" })).getAllByRole("listitem");
    expect(rows.map((r) => r.textContent)).toEqual(["Ma.txt+2 −1", `A${BAD}name not text`, `A${BAD}name not text`]);
  });

  it("opens the row that was pressed, not the first row with the same path, and reads no diff for a name that is not text", async () => {
    const client = withBad();
    await shown(client);
    const rows = () => within(screen.getByRole("list", { name: "Changed files" })).getAllByRole("listitem");
    fireEvent.click(within(rows()[2]).getByRole("button"));
    await settle();
    expect(rows().map((r) => within(r).getByRole("button").getAttribute("aria-pressed"))).toEqual(["false", "false", "true"]);
    expect(screen.getByText("File 3 of 3")).toBeTruthy();
    expect(screen.getByText("This file's name is not valid text, so git cannot be asked for its diff here.")).toBeTruthy();
    // only the first file's diff was ever asked for
    expect(client.diffCalls.map((c) => c.path)).toEqual(["a.txt"]);
    // Previous goes back to the row before this one, not to the first row with the same name
    fireEvent.click(screen.getByRole("button", { name: "Previous file" }));
    await settle();
    expect(screen.getByText("File 2 of 3")).toBeTruthy();
  });

  it("says the line totals are not known when a name is not text, and shows no number git did not give", async () => {
    await shown(withBad());
    // only the one file that can be read counts towards "reviewed"
    expect(summaryText()).toBe("3 files changed · 2 commits ahead of main, 1 behind · at bbbbbbb · 0 of 1 reviewed");
  });

  it("does not offer to mark a file whose name is not text as reviewed, because its diff is never read", async () => {
    await shown(withBad());
    const rows = () => within(screen.getByRole("list", { name: "Changed files" })).getAllByRole("listitem");
    fireEvent.click(within(rows()[1]).getByRole("button"));
    await settle();
    const mark = screen.getByRole("button", { name: "Mark reviewed" }) as HTMLButtonElement;
    expect(mark.disabled).toBe(true);
    expect(mark.getAttribute("title")).toMatch(/cannot be marked as reviewed/);
    fireEvent.click(mark);
    // nothing is marked, in the summary or in either of the rows that share one approximate name
    expect(summaryText()).toContain("0 of 1 reviewed");
    expect(rows().map((r) => r.textContent?.includes("reviewed"))).toEqual([false, false, false]);
    // and the file that can be read still can
    fireEvent.click(within(rows()[0]).getByRole("button"));
    await settle();
    fireEvent.click(screen.getByRole("button", { name: "Mark reviewed" }));
    expect(summaryText()).toContain("1 of 1 reviewed");
  });

  it("keeps a mark with its own row: a real file named with the replacement character is not the row of the same approximate name that is not text", async () => {
    const same = "caf�.txt";
    const client = fake({
      changes: { [`${AGENT}|main`]: changes({ files: [file(same), file(same, { added: null, removed: null, textName: false })], total: 2 }) },
      diffs: { [dkey(AGENT, same)]: DIFF_A }
    });
    await shown(client);
    fireEvent.click(screen.getByRole("button", { name: "Mark reviewed" }));
    const rows = within(screen.getByRole("list", { name: "Changed files" })).getAllByRole("listitem");
    expect(rows.map((r) => r.textContent?.includes("reviewed"))).toEqual([true, false]);
    expect(summaryText()).toContain("1 of 1 reviewed");
  });

  it("says nothing about how many are reviewed when no file in the list can be read", async () => {
    const onlyBad = fake({ changes: { [`${AGENT}|main`]: changes({ files: [file(BAD, { added: null, removed: null, textName: false })], total: 1 }) } });
    await shown(onlyBad);
    expect(summaryText()).toBe("1 file changed · 2 commits ahead of main, 1 behind · at bbbbbbb");
  });

  it("says counts are unavailable for a text file with no numbers that is not binary, instead of showing 0 and 0", async () => {
    await shown(fake({ changes: { [`${AGENT}|main`]: changes({ files: [file("a.txt", { added: null, removed: null })], total: 1 }) } }));
    const row = within(screen.getByRole("list", { name: "Changed files" })).getAllByRole("listitem")[0];
    expect(row.textContent).toBe("Ma.txtcounts unavailable");
  });
});

describe("ReviewPanel: reading one file", () => {
  it("reads a file's diff again for another base even when the commit and the path are the same", async () => {
    const OTHER_DIFF = diff("diff --git a/a.txt b/a.txt\n@@ -1 +1 @@\n-other\n+base");
    const client = fake({
      changes: { [`${AGENT}|main`]: changes({ files: [file("a.txt")], total: 1 }), [`${AGENT}|origin/main`]: changes({ base: "origin/main", baseRef: "refs/remotes/origin/main", files: [file("a.txt")], total: 1 }) },
      diffs: { [dkey(AGENT, "a.txt")]: DIFF_A, [dkey(AGENT, "a.txt", "origin/main")]: OTHER_DIFF }
    });
    await shown(client);
    expect(screen.getByRole("region", { name: "Diff of a.txt" }).textContent).toContain("+new line");
    const release = client.holdNext("diff");
    fireEvent.change(screen.getByRole("combobox", { name: "Compare with" }), { target: { value: "origin/main" } });
    await settle();
    // while the new base's diff is being read the old base's is not shown as if it were current
    expect(screen.getByRole("region", { name: "Diff of a.txt" }).textContent).toContain("Loading diff");
    expect(screen.getByRole("region", { name: "Diff of a.txt" }).textContent).not.toContain("+new line");
    release();
    await settle();
    expect(client.diffCalls.at(-1)).toEqual({ repo: AGENT, base: "origin/main", head: HEAD, path: "a.txt" });
    expect(screen.getByRole("region", { name: "Diff of a.txt" }).textContent).toContain("+base");
    expect(screen.getByRole("region", { name: "Diff of a.txt" }).textContent).not.toContain("+new line");
  });

  it("opens the first file's diff by itself, and another file's when it is chosen", async () => {
    const { client } = await shown();
    expect(client.diffCalls).toEqual([{ repo: AGENT, base: "main", head: HEAD, path: "a.txt" }]);
    expect(screen.getByRole("region", { name: "Diff of a.txt" }).textContent).toContain("+new line");
    fireEvent.click(screen.getByRole("button", { name: /b\/new\.txt/ }));
    await settle();
    expect(client.diffCalls.at(-1)).toEqual({ repo: AGENT, base: "main", head: HEAD, path: "b/new.txt" });
    expect(screen.getByRole("region", { name: "Diff of b/new.txt" })).toBeTruthy();
  });

  it("marks the chosen file in the list, and only that one", async () => {
    await shown();
    const pressed = screen.getAllByRole("button", { pressed: true }).map((b) => b.textContent);
    expect(pressed.some((t) => t?.includes("a.txt"))).toBe(true);
    expect(screen.getAllByRole("button", { name: /\.txt|new/ }).filter((b) => b.getAttribute("aria-pressed") === "true")).toHaveLength(1);
  });

  it("goes to the next and the previous file, and says which of how many it is at, with each end disabled", async () => {
    await shown();
    expect(screen.getByText("File 1 of 3")).toBeTruthy();
    const previous = screen.getByRole("button", { name: "Previous file" }) as HTMLButtonElement;
    const next = screen.getByRole("button", { name: "Next file" }) as HTMLButtonElement;
    expect(previous.disabled).toBe(true);
    expect(next.disabled).toBe(false);
    fireEvent.click(next);
    await settle();
    expect(screen.getByText("File 2 of 3")).toBeTruthy();
    expect(screen.getByRole("region", { name: "Diff of b/new.txt" })).toBeTruthy();
    fireEvent.click(next);
    await settle();
    expect(screen.getByText("File 3 of 3")).toBeTruthy();
    expect(next.disabled).toBe(true);
    expect(previous.disabled).toBe(false);
    fireEvent.click(previous);
    await settle();
    expect(screen.getByText("File 2 of 3")).toBeTruthy();
  });

  it("says a diff failed in words, such as a worktree that moved on, and offers a refresh", async () => {
    const client = fake({ diffs: { [dkey(AGENT, "a.txt")]: new Error("this worktree has moved on since the list was read: refresh to see its changes") } });
    await shown(client);
    expect(screen.getByRole("alert").textContent).toBe("Could not read the diff: this worktree has moved on since the list was read: refresh to see its changes");
    expect(screen.getByRole("button", { name: "Refresh" })).toBeTruthy();
  });

  it("shows a binary file as binary and a diff text as text, never as markup", async () => {
    const client = fake({ diffs: { [dkey(AGENT, "a.txt")]: diff("@@ -1 +1 @@\n-<b>old</b>\n+<img src=x onerror=alert(1)>\n") } });
    await shown(client);
    expect(document.querySelector(".git-diff-body img")).toBeNull();
    expect(document.querySelector(".git-diff-body b")).toBeNull();
    expect(screen.getByText("+<img src=x onerror=alert(1)>")).toBeTruthy();
  });
});

describe("ReviewPanel: marking files reviewed", () => {
  it("marks the chosen file reviewed and undoes it, counting them in the summary and showing it in the list", async () => {
    await shown();
    const mark = () => screen.getByRole("button", { name: /Mark reviewed|Reviewed: undo/ });
    expect(mark().textContent).toBe("Mark reviewed");
    fireEvent.click(mark());
    expect(mark().textContent).toBe("Reviewed: undo");
    expect(mark().getAttribute("aria-pressed")).toBe("true");
    expect(summaryText()).toContain("1 of 3 reviewed");
    const rows = within(screen.getByRole("list", { name: "Changed files" })).getAllByRole("listitem");
    expect(rows[0].textContent).toContain("reviewed");
    expect(rows[1].textContent).not.toContain("reviewed");
    fireEvent.click(mark());
    expect(summaryText()).toContain("0 of 3 reviewed");
  });

  it("keeps a file's mark when another file is read and the first is come back to", async () => {
    await shown();
    fireEvent.click(screen.getByRole("button", { name: "Mark reviewed" }));
    fireEvent.click(screen.getByRole("button", { name: "Next file" }));
    await settle();
    expect(screen.getByRole("button", { name: "Mark reviewed" })).toBeTruthy();
    fireEvent.click(screen.getByRole("button", { name: "Previous file" }));
    await settle();
    expect(screen.getByRole("button", { name: "Reviewed: undo" })).toBeTruthy();
  });

  it("keeps the marks of one worktree apart from another's", async () => {
    const client = fake({
      changes: { [`${AGENT}|main`]: changes(), [`${OTHER}|main`]: changes({ branch: "wo-2222" }) },
      diffs: { [dkey(AGENT, "a.txt")]: DIFF_A, [dkey(OTHER, "a.txt")]: DIFF_A }
    });
    await shown(client);
    fireEvent.click(screen.getByRole("button", { name: "Mark reviewed" }));
    fireEvent.change(screen.getByRole("combobox", { name: "Worktree" }), { target: { value: OTHER } });
    await settle();
    expect(summaryText()).toContain("0 of 3 reviewed");
    fireEvent.change(screen.getByRole("combobox", { name: "Worktree" }), { target: { value: AGENT } });
    await settle();
    expect(summaryText()).toContain("1 of 3 reviewed");
  });

  it("drops the marks when the worktree has moved on to another commit, because the files may have changed since", async () => {
    const MOVED = "ccccccc222222222222222222222222222222222";
    const client = fake({ diffs: { [dkey(AGENT, "a.txt")]: DIFF_A, [dkey(AGENT, "a.txt", "main", MOVED)]: DIFF_A } });
    await shown(client);
    fireEvent.click(screen.getByRole("button", { name: "Mark reviewed" }));
    expect(summaryText()).toContain("1 of 3 reviewed");
    client.changesResults[`${AGENT}|main`] = changes({ head: MOVED });
    fireEvent.click(screen.getByRole("button", { name: "Refresh" }));
    await settle();
    expect(summaryText()).toContain("at ccccccc");
    expect(summaryText()).toContain("0 of 3 reviewed");
  });
});

describe("ReviewPanel: refreshing and leaving", () => {
  it("reads again on Refresh and keeps the file that was open when it is still listed", async () => {
    const client = fake();
    await shown(client);
    fireEvent.click(screen.getByRole("button", { name: "Next file" }));
    await settle();
    fireEvent.click(screen.getByRole("button", { name: "Refresh" }));
    await settle();
    expect(client.worktreeCalls).toHaveLength(2);
    expect(client.changeCalls).toHaveLength(2);
    expect(screen.getByText("File 2 of 3")).toBeTruthy();
  });

  it("says it is reading again while a Refresh reads, and does not keep showing the old list as if it were current", async () => {
    const client = fake();
    await shown(client);
    expect(screen.getByRole("list", { name: "Changed files" })).toBeTruthy();
    const releaseChanges = client.holdNext("changes");
    fireEvent.click(screen.getByRole("button", { name: "Refresh" }));
    await settle();
    expect(screen.getByText("Reading the changes…")).toBeTruthy();
    expect(screen.queryByRole("list", { name: "Changed files" })).toBeNull();
    releaseChanges();
    await settle();
    expect(screen.getByRole("list", { name: "Changed files" })).toBeTruthy();
  });

  it("says it is reading, and shows nothing of the old worktree, while the changes of a newly chosen worktree are read", async () => {
    const client = fake({
      changes: { [`${AGENT}|main`]: changes(), [`${OTHER}|main`]: changes({ branch: "wo-2222", files: [file("fast.txt")], total: 1 }) },
      diffs: { [dkey(AGENT, "a.txt")]: DIFF_A, [dkey(OTHER, "fast.txt")]: diff("+f\n") }
    });
    await shown(client);
    const release = client.holdNext("changes");
    fireEvent.change(screen.getByRole("combobox", { name: "Worktree" }), { target: { value: OTHER } });
    await settle();
    expect(screen.getByText("Reading the changes…")).toBeTruthy();
    expect(screen.queryByRole("list", { name: "Changed files" })).toBeNull();
    expect(screen.queryByRole("status", { name: "Summary" })).toBeNull();
    release();
    await settle();
    expect(screen.getByRole("list", { name: "Changed files" }).textContent).toContain("fast.txt");
  });

  it("drops a failure for a worktree the owner has since left, whenever it arrives", async () => {
    const client = fake({
      changes: { [`${AGENT}|main`]: new Error("the old worktree failed late"), [`${OTHER}|main`]: changes({ branch: "wo-2222", files: [file("fast.txt")], total: 1 }) },
      diffs: { [dkey(OTHER, "fast.txt")]: diff("+f\n") }
    });
    const releaseSlow = client.holdNext("changes");
    render(<ReviewPanel repo={MAIN} client={client} />);
    await settle();
    fireEvent.change(screen.getByRole("combobox", { name: "Worktree" }), { target: { value: OTHER } });
    await settle();
    expect(screen.getByRole("list", { name: "Changed files" }).textContent).toContain("fast.txt");
    releaseSlow();
    await settle();
    expect(screen.queryByRole("alert")).toBeNull();
    expect(screen.getByRole("list", { name: "Changed files" }).textContent).toContain("fast.txt");
  });

  it("disables Refresh while it is reading", async () => {
    const client = fake();
    const release = client.holdNext("worktrees");
    render(<ReviewPanel repo={MAIN} client={client} />);
    await settle();
    expect((screen.getByRole("button", { name: "Refresh" }) as HTMLButtonElement).disabled).toBe(true);
    release();
    await settle();
    expect((screen.getByRole("button", { name: "Refresh" }) as HTMLButtonElement).disabled).toBe(false);
  });

  it("starts again for another folder and never shows the answer that was for the first", async () => {
    const client = fake();
    const releaseFirst = client.holdNext("worktrees");
    const { rerender } = render(<ReviewPanel repo={MAIN} client={client} />);
    await settle();
    rerender(<ReviewPanel repo="C:/work/second" client={client} />);
    await settle();
    expect(client.worktreeCalls).toEqual([MAIN, "C:/work/second"]);
    // the second folder's own answer is on screen; the first folder's, arriving late, changes nothing
    expect(screen.getByRole("list", { name: "Changed files" })).toBeTruthy();
    client.worktreesResult = worktrees({ worktrees: [wt("C:/elsewhere", { main: true, branch: "x" })], branches: ["x"], defaultBase: "x" });
    releaseFirst();
    await settle();
    expect((screen.getByRole("combobox", { name: "Worktree" }) as HTMLSelectElement).value).toBe(AGENT);
  });

  it("drops the answer for a worktree the owner has since left, whenever it arrives", async () => {
    const client = fake({
      changes: { [`${AGENT}|main`]: changes({ files: [file("slow.txt")], total: 1 }), [`${OTHER}|main`]: changes({ branch: "wo-2222", files: [file("fast.txt")], total: 1 }) },
      diffs: { [dkey(OTHER, "fast.txt")]: diff("+f\n"), [dkey(AGENT, "slow.txt")]: diff("+s\n") }
    });
    // the first worktree's changes are slow; the owner moves to another worktree before they arrive
    const releaseSlow = client.holdNext("changes");
    render(<ReviewPanel repo={MAIN} client={client} />);
    await settle();
    fireEvent.change(screen.getByRole("combobox", { name: "Worktree" }), { target: { value: OTHER } });
    await settle();
    releaseSlow();
    await settle();
    expect(screen.getByRole("list", { name: "Changed files" }).textContent).toContain("fast.txt");
    expect(screen.getByRole("list", { name: "Changed files" }).textContent).not.toContain("slow.txt");
  });
});
