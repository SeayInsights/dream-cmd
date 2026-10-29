import { beforeEach, describe, expect, it, vi } from "vitest";

const { invoke, FakeChannel } = vi.hoisted(() => {
  class FakeChannel {
    onmessage: (message: unknown) => void = () => {};
  }
  return { invoke: vi.fn(), FakeChannel };
});
vi.mock("@tauri-apps/api/core", () => ({ invoke, Channel: FakeChannel }));

import { tauriGitClient } from "./tauriGit";

describe("tauriGitClient", () => {
  beforeEach(() => invoke.mockReset());

  it("asks git_status for the repository and passes the answer on unchanged", async () => {
    const answer = { branch: {}, files: [], truncated: false, total: 0 };
    invoke.mockResolvedValueOnce(answer);
    await expect(tauriGitClient.status("C:/work/repo", false)).resolves.toBe(answer);
    expect(invoke).toHaveBeenCalledWith("git_status", { repo: "C:/work/repo", trustFilters: false });
  });

  it("asks git_diff with the repository, the path and the side, and nothing else", async () => {
    invoke.mockResolvedValueOnce({ text: "", truncated: false, binary: false });
    await tauriGitClient.diff("C:/work/repo", "src/a.ts", "staged", false);
    const [command, args] = invoke.mock.calls[0];
    expect(command).toBe("git_diff");
    expect(Object.keys(args).sort()).toEqual(["area", "path", "repo", "trustFilters"]);
    expect(args).toEqual({ repo: "C:/work/repo", path: "src/a.ts", area: "staged", trustFilters: false });
  });

  it("passes the owner's trust of the repository's filters to both commands as given", async () => {
    invoke.mockResolvedValueOnce({ branch: {}, files: [], truncated: false, total: 0 }).mockResolvedValueOnce({ text: "", truncated: false, binary: false });
    await tauriGitClient.status("r", true);
    await tauriGitClient.diff("r", "a", "unstaged", true);
    expect(invoke.mock.calls[0][1]).toEqual({ repo: "r", trustFilters: true });
    expect(invoke.mock.calls[1][1]).toEqual({ repo: "r", path: "a", area: "unstaged", trustFilters: true });
  });

  it("starts watching through git_watch with a channel, and calls back for each message on it", async () => {
    invoke.mockResolvedValueOnce(5);
    const onChange = vi.fn();
    await tauriGitClient.watch("C:/work/repo", onChange);
    const [command, args] = invoke.mock.calls[0];
    expect(command).toBe("git_watch");
    expect(Object.keys(args).sort()).toEqual(["onChange", "repo"]);
    expect(args.repo).toBe("C:/work/repo");
    expect(args.onChange).toBeInstanceOf(FakeChannel);
    args.onChange.onmessage({ changed: true });
    args.onChange.onmessage({ changed: true });
    expect(onChange).toHaveBeenCalledTimes(2);
  });

  it("stops watching through git_unwatch with the id it was given", async () => {
    invoke.mockResolvedValueOnce(5).mockResolvedValueOnce(undefined);
    const stop = await tauriGitClient.watch("r", () => {});
    await stop();
    expect(invoke.mock.calls[1]).toEqual(["git_unwatch", { id: 5 }]);
  });

  it("turns the string errors Rust sends into errors that carry the message", async () => {
    invoke.mockRejectedValueOnce("not a git repository: C:/x");
    await expect(tauriGitClient.status("C:/x", false)).rejects.toThrow("not a git repository: C:/x");
    invoke.mockRejectedValueOnce("that path is not allowed: it leaves the repository");
    await expect(tauriGitClient.diff("C:/x", "../y", "untracked", false)).rejects.toBeInstanceOf(Error);
    invoke.mockRejectedValueOnce("too many repositories are being watched (4)");
    await expect(tauriGitClient.watch("C:/x", () => {})).rejects.toThrow("too many repositories are being watched (4)");
  });
});
