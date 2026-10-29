// @vitest-environment jsdom
import { act, cleanup, fireEvent, render, screen, within } from "@testing-library/react";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import { FakeGitClient } from "./fakeGit";
import type { GitFile, GitStatus } from "./gitClient";
import { GitPanel } from "./GitPanel";

// The test environment has no usable localStorage, and a stand-in lets a test see exactly what the panel stored.
class MemoryStorage {
  private items = new Map<string, string>();
  getItem(key: string): string | null {
    return this.items.get(key) ?? null;
  }
  setItem(key: string, value: string): void {
    this.items.set(key, String(value));
  }
  removeItem(key: string): void {
    this.items.delete(key);
  }
  clear(): void {
    this.items.clear();
  }
  get length(): number {
    return this.items.size;
  }
}

let storage: MemoryStorage;
beforeEach(() => {
  storage = new MemoryStorage();
  vi.stubGlobal("localStorage", storage);
});

afterEach(() => {
  cleanup();
  vi.unstubAllGlobals();
  vi.restoreAllMocks();
});

const settle = () => act(async () => void (await new Promise<void>((resolve) => setTimeout(resolve, 0))));

const file = (path: string): GitFile => ({ path, origPath: null, index: null, worktree: "M", kind: "ordinary" });
const status = (over: Partial<GitStatus> = {}): GitStatus => ({
  branch: { head: "main", detached: false, oid: "a".repeat(40), upstream: null, ahead: null, behind: null },
  files: [file("src/a.ts")],
  truncated: false,
  total: 1,
  notices: [],
  ...over
});

const trustSwitch = () => screen.getByRole("checkbox", { name: /run this repository's filters/i }) as HTMLInputElement;

async function open(client: FakeGitClient, repo = "C:/work/repo") {
  const view = render(<GitPanel repo={repo} client={client} />);
  await settle();
  return view;
}

describe("GitPanel: trusting a repository's filters", () => {
  it("starts with the repository untrusted: status and diff are asked for with the filters off", async () => {
    const client = new FakeGitClient(status());
    await open(client);
    expect(trustSwitch().checked).toBe(false);
    fireEvent.click(screen.getByRole("button", { name: /src\/a\.ts/ }));
    await settle();
    expect(client.statusTrusts).toEqual([false]);
    expect(client.diffTrusts).toEqual([false]);
  });

  it("puts the switch above the notice that points to it, because the notice says 'the switch above'", async () => {
    const client = new FakeGitClient(status({ notices: ["Not run, for safety: this repository's filter \"kw\". To run it, trust this repository (the switch above)."] }));
    await open(client);
    const notice = screen.getByText(/the switch above/);
    expect(trustSwitch().compareDocumentPosition(notice) & Node.DOCUMENT_POSITION_FOLLOWING).toBeTruthy();
  });

  it("explains what trusting means and asks before it does anything", async () => {
    const client = new FakeGitClient(status());
    await open(client);
    fireEvent.click(trustSwitch());
    const dialog = screen.getByRole("alertdialog");
    expect(dialog.textContent).toMatch(/programs/i);
    expect(dialog.textContent).toMatch(/as you/i);
    expect(trustSwitch().checked).toBe(false);
    expect(client.statusCalls).toHaveLength(1);
  });

  it("leaves the repository untrusted when the owner cancels", async () => {
    const client = new FakeGitClient(status());
    await open(client);
    fireEvent.click(trustSwitch());
    fireEvent.click(within(screen.getByRole("alertdialog")).getByRole("button", { name: /cancel/i }));
    await settle();
    expect(screen.queryByRole("alertdialog")).toBeNull();
    expect(trustSwitch().checked).toBe(false);
    expect(client.statusTrusts).toEqual([false]);
    expect(storage.length).toBe(0);
  });

  it("trusts the repository when the owner confirms: status and the open diff are read again with the filters on", async () => {
    const client = new FakeGitClient(status());
    await open(client);
    fireEvent.click(screen.getByRole("button", { name: /src\/a\.ts/ }));
    await settle();
    fireEvent.click(trustSwitch());
    fireEvent.click(within(screen.getByRole("alertdialog")).getByRole("button", { name: /trust this repository/i }));
    await settle();
    expect(screen.queryByRole("alertdialog")).toBeNull();
    expect(trustSwitch().checked).toBe(true);
    expect(client.statusTrusts.at(-1)).toBe(true);
    expect(client.diffTrusts.at(-1)).toBe(true);
    // the file that was open is still open: switching the filters on does not lose the owner's place
    expect(screen.getByRole("button", { name: /src\/a\.ts/ }).getAttribute("aria-pressed")).toBe("true");
  });

  it("asks for the open diff with the new trust at once, without waiting for the status read to finish", async () => {
    const client = new FakeGitClient(status());
    await open(client);
    fireEvent.click(screen.getByRole("button", { name: /src\/a\.ts/ }));
    await settle();
    // The status read that the change starts is held, so the only thing that can re-read the diff now is the choice.
    const release = client.holdStatus();
    fireEvent.click(trustSwitch());
    fireEvent.click(within(screen.getByRole("alertdialog")).getByRole("button", { name: /trust this repository/i }));
    await settle();
    expect(client.diffTrusts.at(-1)).toBe(true);
    release();
    await settle();
    expect(client.diffTrusts.at(-1)).toBe(true);
  });

  it("forgets a question that was asked for another repository, so a click cannot trust the wrong one", async () => {
    const client = new FakeGitClient(status());
    const view = render(<GitPanel repo="C:/work/one" client={client} />);
    await settle();
    fireEvent.click(trustSwitch());
    expect(screen.queryByRole("alertdialog")).not.toBeNull();
    view.rerender(<GitPanel repo="C:/work/two" client={client} />);
    await settle();
    expect(screen.queryByRole("alertdialog")).toBeNull();
    expect(trustSwitch().checked).toBe(false);
    expect(storage.length).toBe(0);
  });

  it("turns trust off at once, with no question, and reads again with the filters off", async () => {
    storage.setItem("dream-command.git-trust:C:/work/repo", "1");
    const client = new FakeGitClient(status());
    await open(client);
    expect(trustSwitch().checked).toBe(true);
    fireEvent.click(trustSwitch());
    await settle();
    expect(screen.queryByRole("alertdialog")).toBeNull();
    expect(trustSwitch().checked).toBe(false);
    expect(client.statusTrusts.at(-1)).toBe(false);
    expect(storage.getItem("dream-command.git-trust:C:/work/repo")).toBeNull();
  });

  it("remembers the choice for that repository, and only that repository", async () => {
    const first = new FakeGitClient(status());
    const view = await open(first);
    fireEvent.click(trustSwitch());
    fireEvent.click(within(screen.getByRole("alertdialog")).getByRole("button", { name: /trust this repository/i }));
    await settle();
    view.unmount();

    const again = new FakeGitClient(status());
    await open(again);
    expect(again.statusTrusts[0], "the same repository is still trusted").toBe(true);
    cleanup();

    const other = new FakeGitClient(status());
    await open(other, "C:/work/other");
    expect(other.statusTrusts[0], "another repository is not").toBe(false);
  });

  it("never reads a repository with the trust that belongs to the one before it", async () => {
    storage.setItem("dream-command.git-trust:C:/work/trusted", "1");
    const client = new FakeGitClient(status());
    const view = render(<GitPanel repo="C:/work/trusted" client={client} />);
    await settle();
    view.rerender(<GitPanel repo="C:/work/strange" client={client} />);
    await settle();
    expect(client.statusCalls).toEqual(["C:/work/trusted", "C:/work/strange"]);
    expect(client.statusTrusts).toEqual([true, false]);
    expect(trustSwitch().checked).toBe(false);
  });

  it("works when the browser's storage cannot be read or written, and trusts for the session", async () => {
    vi.spyOn(storage, "getItem").mockImplementation(() => {
      throw new Error("storage is blocked");
    });
    vi.spyOn(storage, "setItem").mockImplementation(() => {
      throw new Error("storage is blocked");
    });
    const client = new FakeGitClient(status());
    await open(client);
    expect(client.statusTrusts).toEqual([false]);
    fireEvent.click(trustSwitch());
    fireEvent.click(within(screen.getByRole("alertdialog")).getByRole("button", { name: /trust this repository/i }));
    await settle();
    expect(trustSwitch().checked).toBe(true);
    expect(client.statusTrusts.at(-1)).toBe(true);
  });
});
