import { beforeEach, describe, expect, it, vi } from "vitest";

const { invoke } = vi.hoisted(() => ({ invoke: vi.fn() }));
vi.mock("@tauri-apps/api/core", () => ({ invoke }));

import { tauriReviewClient } from "./tauriReview";

describe("tauriReviewClient", () => {
  beforeEach(() => invoke.mockReset());

  it("asks git_worktrees for the repository and passes the answer on unchanged", async () => {
    const answer = { worktrees: [], branches: ["main"], truncated: false, defaultBase: "main", notices: [] };
    invoke.mockResolvedValueOnce(answer);
    await expect(tauriReviewClient.worktrees("C:/repo")).resolves.toBe(answer);
    expect(invoke).toHaveBeenCalledTimes(1);
    expect(invoke).toHaveBeenCalledWith("git_worktrees", { repo: "C:/repo" });
  });

  it("asks git_review_changes for the worktree and the base, by their argument names, and nothing else", async () => {
    invoke.mockResolvedValueOnce({});
    await tauriReviewClient.changes("C:/repo-wt", "main");
    expect(invoke).toHaveBeenCalledWith("git_review_changes", { repo: "C:/repo-wt", base: "main" });
    expect(Object.keys(invoke.mock.calls[0][1])).toEqual(["repo", "base"]);
  });

  it("asks git_review_diff for the worktree, base, head and path, and nothing else", async () => {
    const answer = { text: "@@", truncated: false, binary: false, notices: [] };
    invoke.mockResolvedValueOnce(answer);
    await expect(tauriReviewClient.diff("C:/repo-wt", "main", "abc123", "src/a.ts")).resolves.toBe(answer);
    expect(invoke).toHaveBeenCalledWith("git_review_diff", { repo: "C:/repo-wt", base: "main", head: "abc123", path: "src/a.ts" });
    expect(Object.keys(invoke.mock.calls[0][1])).toEqual(["repo", "base", "head", "path"]);
  });

  it("turns the string Rust sends for an error into an Error that carries it, for each of the three calls", async () => {
    invoke.mockRejectedValueOnce("not a git repository: C:/x");
    await expect(tauriReviewClient.worktrees("C:/x")).rejects.toThrow("not a git repository: C:/x");
    invoke.mockRejectedValueOnce("main is not a branch of this repository");
    const failure = tauriReviewClient.changes("C:/x", "main");
    await expect(failure).rejects.toBeInstanceOf(Error);
    await expect(failure).rejects.toThrow("main is not a branch of this repository");
    invoke.mockRejectedValueOnce("this worktree has moved on since the list was read: refresh to see its changes");
    await expect(tauriReviewClient.diff("C:/x", "main", "h", "a.txt")).rejects.toThrow("moved on");
  });

  it("leaves an Error as it is", async () => {
    const error = new Error("boom");
    invoke.mockRejectedValueOnce(error);
    await expect(tauriReviewClient.worktrees("C:/x")).rejects.toBe(error);
  });
});
