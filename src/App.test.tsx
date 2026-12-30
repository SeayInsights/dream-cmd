// @vitest-environment jsdom
import { act, cleanup, fireEvent, render, screen, waitFor, within } from "@testing-library/react";
import { afterEach, beforeAll, beforeEach, describe, expect, it, onTestFinished, vi } from "vitest";
import { EditorView } from "@codemirror/view";
import { FakeFsClient } from "./fs/fakeFs";
import { FsError } from "./fs/fsClient";
import { FakeGitClient } from "./components/GitPanel/fakeGit";
import { FakeSessionsClient } from "./components/SessionsPanel/fakeSessions";
import { FakeAgentsClient } from "./components/AgentsPanel/fakeAgents";
import { FakeConnectionsClient } from "./components/ConnectionsPanel/fakeConnections";
import { FakeAuditLogClient } from "./components/AuditLogPanel/fakeAuditLog";
import type { AuditLogView } from "./components/AuditLogPanel/auditLog";
import { FakeWorkOrderGraphClient } from "./components/TasksPanel/fakeWorkOrders";
import type { GraphWorkOrder, WorkOrderGraph } from "./components/TasksPanel/workOrderGraph";
import { FakePtyClient } from "./components/Terminal/fakePty";
import { FixtureDreamCommandClient } from "./api/FixtureDreamCommandClient";
import { pickDefaultProjectId } from "./api/defaultProject";
import { readFileSync } from "node:fs";
import { resolve } from "node:path";
import type { AnalyticsResponse } from "./api/analytics";
import type { DreamCommandClient } from "./api/types";

// App builds its client once at import; route every call to whatever the test installs.
const current = vi.hoisted(() => ({ client: null as DreamCommandClient | null, mode: "fixture" as "fixture" | "tauri" }));
vi.mock("./api/client", async (importOriginal) => {
  const real = await importOriginal<typeof import("./api/client")>();
  const proxy = new Proxy(
    {},
    { get: (_target, method: string) => (...args: unknown[]) => (current.client as unknown as Record<string, (...a: unknown[]) => unknown>)[method](...args) }
  );
  return {
    ...real,
    getConfiguredDataMode: () => current.mode,
    // App must let the factory pick the mode; forcing one would show fixture data in the desktop app.
    createDreamCommandClient: (...args: unknown[]) => {
      if (args.length > 0) throw new Error("App must call createDreamCommandClient() with no mode");
      return proxy;
    }
  };
});

import { App } from "./App";

afterEach(() => {
  cleanup();
  vi.unstubAllGlobals();
});

describe("App load wiring", () => {
  it("opens the shared conversation on the main canvas with one composer and keeps Overview available", async () => {
    current.client = new FixtureDreamCommandClient();
    const { container } = render(<App />);
    await screen.findByRole("region", { name: "Workspace conversations" });
    const shell = container.querySelector(".app-shell") as HTMLElement;
    expect(shell.classList.contains("has-conversation")).toBe(true);
    expect((container.querySelector(".room-button.is-active") as HTMLButtonElement).getAttribute("aria-current")).toBe("page");
    expect(container.querySelector(".command-surface")).toBeNull();
    expect(container.querySelector(".command-bar")).toBeNull();
    expect(container.querySelector(".left-rail .sidebar")).toBeNull();
    const sessionSlot = container.querySelector(".sessions-slot");
    fireEvent.click(screen.getByRole("button", { name: "Overview" }));
    expect(container.querySelector(".hero-strip h2")).not.toBeNull();
    expect(container.querySelector(".sessions-slot")).toBe(sessionSlot);
    expect((sessionSlot as HTMLElement).hidden).toBe(false);
    fireEvent.click(screen.getByRole("button", { name: "Agents" }));
    expect(container.querySelector(".hero-strip h2")).toBeNull();
    expect((container.querySelector(".agents-slot") as HTMLElement).hidden).toBe(false);
    expect(container.querySelector(".sessions-slot")).toBe(sessionSlot);
    expect((sessionSlot as HTMLElement).hidden).toBe(false);
    // jsdom does not apply media queries. Read the source CSS from disk because
    // Vitest transforms a ?raw CSS import to an empty string in this environment.
    const layoutStyles = readFileSync(resolve(process.cwd(), "src/styles.css"), "utf8");
    const hiddenChatRules = [...layoutStyles.matchAll(/([^{}]+)\{([^{}]+)\}/g)].filter(([, selector, declarations]) =>
      selector.includes(".mode-command.has-conversation") && selector.includes(".sessions-slot") && /(?:display\s*:\s*none|visibility\s*:\s*hidden)/.test(declarations)
    );
    expect(hiddenChatRules).toEqual([]);
    const separator = screen.getByRole("separator", { name: "Resize detail panel" });
    const before = Number(separator.getAttribute("aria-valuenow"));
    fireEvent.keyDown(separator, { key: "ArrowRight" });
    expect(Number(separator.getAttribute("aria-valuenow"))).toBeLessThan(before);
    fireEvent.click(screen.getByRole("button", { name: "Open Command Center workspace" }));
    expect(container.querySelector(".sessions-slot")).toBe(sessionSlot);
    expect(shell.classList.contains("has-conversation")).toBe(true);
  });

  it("shows the loaded dashboard with the default project selected", async () => {
    const fixture = new FixtureDreamCommandClient();
    current.client = fixture;
    const projects = (await fixture.getProjects()).projects;
    const expected = projects.find((p) => p.id === pickDefaultProjectId(projects))?.name;

    const { container } = render(<App />);

    fireEvent.click(await screen.findByRole("button", { name: "Overview" }));
    await waitFor(() => expect(container.querySelector(".hero-strip h2")?.textContent).toBe(expected));
  });

  it("shows the load error with a Try again that reads the data again", async () => {
    const base = new FixtureDreamCommandClient();
    let failing = true;
    current.client = Object.assign(Object.create(base), {
      getStatus: () => failing ? Promise.reject(new Error("Failed to open Dream Studio database: disk I/O error")) : base.getStatus()
    }) as DreamCommandClient;

    const { container } = render(<App />);

    await waitFor(() => expect(container.textContent).toContain("Dream Command could not load."));
    expect(container.textContent).toContain("disk I/O error");
    failing = false;
    fireEvent.click(screen.getByRole("button", { name: "Try again" }));
    await screen.findByRole("region", { name: "Workspace conversations" });
    expect(container.textContent).not.toContain("could not load");
  });

  it("opens the workspace and says Dream Studio is not connected when there is no Dream Studio database", async () => {
    const base = new FixtureDreamCommandClient();
    current.client = Object.assign(Object.create(base), {
      getStatus: () => Promise.reject(new Error("Dream Studio database not found at X"))
    }) as DreamCommandClient;

    const { container } = render(<App />);

    await screen.findByRole("status", { name: "Dream Studio is not connected" });
    expect(container.textContent).not.toContain("could not load");
    expect(container.querySelector(".app-shell")).not.toBeNull();
  });

  it("says which screens need Dream Studio, and checks again, when it is not connected", async () => {
    const base = new FixtureDreamCommandClient();
    let reads = 0;
    current.client = Object.assign(Object.create(base), {
      getStatus: () => { reads += 1; return Promise.reject(new Error("Dream Studio database not found at X")); }
    }) as DreamCommandClient;
    render(<App />);
    // opening a workspace saves where the window was, and the tests after this one start from the default
    onTestFinished(() => window.localStorage?.clear());
    await screen.findByRole("status", { name: "Dream Studio is not connected" });
    fireEvent.click(screen.getByRole("button", { name: "Open Analytics workspace" }));
    const analytics = await screen.findByRole("region", { name: "Analytics needs Dream Studio" });
    expect(within(analytics).getByText(/Folders, chats, agents, files and the terminal work without it/)).toBeTruthy();
    const before = reads;
    fireEvent.click(within(analytics).getByRole("button", { name: "Check again" }));
    await waitFor(() => expect(reads).toBeGreaterThan(before));
  });

  it("shows the splash while loading", () => {
    current.client = {
      ...new FixtureDreamCommandClient(),
      getStatus: () => new Promise(() => {})
    } as unknown as DreamCommandClient;
    const { container } = render(<App />);
    expect(container.textContent).toContain("Dream Command");
    expect(container.querySelector("main")).toBeNull();
  });

  it("opens on the active project, not the first one", async () => {
    const base = new FixtureDreamCommandClient();
    const projects = (await base.getProjects()).projects;
    const reshaped = [
      { ...projects[0], phase: "paused" },
      { ...projects[1], phase: "active" },
      ...projects.slice(2).map((p) => ({ ...p, phase: "paused" }))
    ];
    current.client = Object.assign(Object.create(base), {
      getProjects: async () => ({ route: "/api/dream-command/projects", projects: reshaped })
    }) as DreamCommandClient;

    const { container } = render(<App />);

    fireEvent.click(await screen.findByRole("button", { name: "Overview" }));
    await waitFor(() => expect(container.querySelector(".hero-strip h2")?.textContent).toBe(reshaped[1].name));
  });

  it("switches rooms when one is clicked", async () => {
    const fixture = new FixtureDreamCommandClient();
    current.client = fixture;
    const projects = (await fixture.getProjects()).projects;
    const target = projects[projects.length - 1];

    const { container, findByText } = render(<App workspace={{ fs: new FakeFsClient() }} />);
    fireEvent.click(await screen.findByRole("button", { name: "Overview" }));
    await waitFor(() => expect(container.querySelector(".hero-strip h2")).toBeTruthy());
    const roomButton = (await findByText(target.name, { selector: ".room-copy strong" })).closest("button");
    expect(roomButton).not.toBeNull();
    fireEvent.click(roomButton as HTMLButtonElement);

    await waitFor(() => expect(container.querySelector(".hero-strip h2")?.textContent).toBe(target.name));
  });
});

// The test environment has no usable localStorage; a stand-in lets a test see what the shell stored and fail it on demand.
class MemoryStorage {
  private items = new Map<string, string>();
  failing = false;
  getItem(key: string): string | null {
    if (this.failing) throw new Error("storage is blocked");
    return this.items.get(key) ?? null;
  }
  setItem(key: string, value: string): void {
    if (this.failing) throw new Error("storage is blocked");
    this.items.set(key, String(value));
  }
  removeItem(key: string): void {
    this.items.delete(key);
  }
  get keys(): string[] {
    return [...this.items.keys()];
  }
}

describe("App shell", () => {
  // xterm asks the page for facts jsdom does not have (see Terminal.test.tsx): these answer "none".
  beforeAll(() => {
    window.matchMedia ??= ((query: string) => ({
      matches: false,
      media: query,
      onchange: null,
      addEventListener: () => {},
      removeEventListener: () => {},
      addListener: () => {},
      removeListener: () => {},
      dispatchEvent: () => false
    })) as unknown as typeof window.matchMedia;
    globalThis.ResizeObserver ??= class {
      observe() {}
      unobserve() {}
      disconnect() {}
    } as unknown as typeof ResizeObserver;
  });

  let storage: MemoryStorage;
  beforeEach(() => {
    storage = new MemoryStorage();
    vi.stubGlobal("localStorage", storage);
    current.client = new FixtureDreamCommandClient();
    current.mode = "fixture";
  });

  const settle = () => act(async () => void (await new Promise<void>((resolve) => setTimeout(resolve, 0))));
  const stands = () => ({
    fs: new FakeFsClient({ "README.md": "# one\n" }),
    git: new FakeGitClient({ branch: { head: "main", detached: false, oid: "a".repeat(40), upstream: null, ahead: null, behind: null }, files: [], truncated: false, total: 0, notices: [] }),
    pty: new FakePtyClient()
  });
  const loaded = async (workspace = stands()) => {
    const view = render(<App workspace={workspace} />);
    await showOverview(view.container);
    return { ...view, workspace };
  };
  const press = (name: RegExp) => fireEvent.click(screen.getByRole("button", { name }));
  const showOverview = async (container: HTMLElement) => {
    await waitFor(() => expect(container.querySelector(".app-shell.mode-command")).not.toBeNull());
    if (!container.querySelector(".hero-strip h2")) fireEvent.click(await screen.findByRole("button", { name: "Overview" }));
    await waitFor(() => expect(container.querySelector(".hero-strip h2")).toBeTruthy());
  };
  const openAudit = () => {
    if (!screen.queryByRole("group", { name: "More tools" })) fireEvent.click(screen.getByRole("button", { name: "More tools" }));
    fireEvent.click(screen.getByRole("button", { name: "Audit log" }));
  };
  const workspaceNames = { command: "Command Center", ide: "Code & files", analytics: "Analytics", zen: "Focus chat", board: "Plan" } as const;
  const planView = (view: "board" | "timeline" | "gantt") => fireEvent.change(screen.getByRole("combobox", { name: "Plan view" }), { target: { value: view } });
  const switchWorkspace = (mode: keyof typeof workspaceNames) => fireEvent.click(screen.getByRole("button", { name: `Open ${workspaceNames[mode]} workspace` }));
  const open = () => screen.queryByRole("tablist", { name: /workspace/i });

  const taskWo = (id: string, title: string, dependsOn: string[] = []): GraphWorkOrder => ({
    id,
    title,
    status: "created",
    workOrderType: "infrastructure",
    milestoneId: "m1",
    sequenceOrder: null,
    blockReason: null,
    createdAt: "2026-10-01 00:00:00",
    updatedAt: "2026-10-19 09:00:00",
    dependsOn
  });
  const taskGraph = (projectId: string, titles: Array<[string, string, string[]?]>): WorkOrderGraph => ({
    route: "/x",
    projectId,
    milestones: [{ id: "m1", title: "Workspace Core", status: "pending", orderIndex: 0 }],
    workOrders: titles.map(([id, title, deps]) => taskWo(id, title, deps ?? [])),
    referenced: [],
    countsByStatus: []
  });
  // the fixture's projects, so a test can say what each room's work orders are
  const projectIds = async () => (await new FixtureDreamCommandClient().getProjects()).projects.map((p) => p.id);
  const defaultProjectId = async () => {
    const projects = (await new FixtureDreamCommandClient().getProjects()).projects;
    return pickDefaultProjectId(projects) ?? projects[0].id;
  };
  const loadedWithTasks = async (tasks: FakeWorkOrderGraphClient) => {
    const view = render(<App workspace={stands()} tasks={tasks} />);
    await showOverview(view.container);
    return view;
  };

  it("expands the compact project rail without replacing the selected project or conversation", async () => {
    const { container, unmount } = await loaded();
    const shell = container.querySelector(".app-shell") as HTMLElement;
    const selectedProject = container.querySelector(".room-button.is-active") as HTMLButtonElement;
    const conversation = container.querySelector(".sessions-slot");
    expect(shell.classList.contains("project-rail-compact")).toBe(true);
    expect(shell.style.getPropertyValue("--shell-project-width")).toBe("56px");
    expect(screen.queryByRole("separator", { name: "Resize project rail" })).toBeNull();

    press(/^expand projects$/i);
    expect(shell.classList.contains("project-rail-compact")).toBe(false);
    expect(screen.getByRole("button", { name: "Collapse projects" }).getAttribute("aria-expanded")).toBe("true");
    expect(container.querySelector(".room-button.is-active")).toBe(selectedProject);
    expect(container.querySelector(".sessions-slot")).toBe(conversation);
    expect(storage.getItem("dream-command.project-rail-expanded")).toBe("true");

    press(/^collapse projects$/i);
    expect(shell.style.getPropertyValue("--shell-project-width")).toBe("56px");
    expect(container.querySelector(".sessions-slot")).toBe(conversation);
    unmount();
    const reopened = await loaded();
    expect(reopened.container.querySelector(".app-shell")?.classList.contains("project-rail-compact")).toBe(true);
  });

  it("opens Plan as a left-rail mode and keeps its selected project across mode switches", async () => {
    const projectId = await defaultProjectId();
    const boardGraph: WorkOrderGraph = {
      ...taskGraph(projectId, [["w-board", "Build the board"]]),
      closedWorkOrders: [],
      cancelledWorkOrders: [],
      tasks: [{ id: "t-board", workOrderId: "w-board", title: "Connect milestone data", status: "pending" }]
    };
    await loadedWithTasks(new FakeWorkOrderGraphClient({ [projectId]: boardGraph }));
    switchWorkspace("board");
    expect(await screen.findByRole("region", { name: "Kanban board" })).toBeTruthy();
    expect(screen.getByRole("button", { name: /Build the board/ })).toBeTruthy();
    switchWorkspace("command");
    fireEvent.keyDown(window, { key: "4", ctrlKey: true, altKey: true });
    expect(document.querySelector(".app-shell.mode-board")).toBeTruthy();
    expect(screen.getByRole("button", { name: /Build the board/ })).toBeTruthy();
  });

  it("waits for the registered folder before changing the selected project", async () => {
    current.mode = "tauri";
    const workspace = stands();
    const { container } = await loaded(workspace);
    press(/^files$/i);
    await waitFor(() => expect(workspace.fs.listCalls.length).toBeGreaterThan(0));
    const release = workspace.fs.holdNext("list:");
    const active = container.querySelector(".room-button.is-active") as HTMLButtonElement;
    const target = [...container.querySelectorAll(".room-button")].find((room) => room !== active) as HTMLButtonElement;
    const name = target.querySelector(".room-copy strong")?.textContent;
    const project = (await new FixtureDreamCommandClient().getProjects()).projects.find((item) => item.name === name)!;
    fireEvent.click(target);
    await waitFor(() => expect(workspace.fs.listCalls.some((call) => call.root === project.path)).toBe(true));
    expect(active.classList.contains("is-active")).toBe(true);
    release();
    await waitFor(() => expect(target.classList.contains("is-active")).toBe(true));
    expect((screen.getByRole("textbox", { name: "Folder" }) as HTMLInputElement).value).toBe(project.path);
    expect(storage.getItem("dream-command.workspace-root")).toBe(project.path);
  });

  it("opens the project belonging to the remembered folder in the desktop app", async () => {
    current.mode = "tauri";
    const projects = (await new FixtureDreamCommandClient().getProjects()).projects;
    const remembered = projects.find((project) => project.id !== pickDefaultProjectId(projects))!;
    storage.setItem("dream-command.workspace-root", remembered.path!.replace(/\//g, "\\").toUpperCase());
    const { container } = await loaded();
    expect((container.querySelector(".room-button.is-active") as HTMLButtonElement).textContent).toContain(remembered.name);
    press(/^files$/i);
    expect((screen.getByRole("textbox", { name: "Folder" }) as HTMLInputElement).value).toBe(remembered.path);
    expect(storage.getItem("dream-command.workspace-root")).toBe(remembered.path);
  });

  it("replaces an unregistered remembered folder with the selected project's folder", async () => {
    current.mode = "tauri";
    storage.setItem("dream-command.workspace-root", "C:/unregistered");
    const projects = (await new FixtureDreamCommandClient().getProjects()).projects;
    const selected = projects.find((project) => project.id === pickDefaultProjectId(projects))!;
    const { container } = await loaded();
    expect((container.querySelector(".room-button.is-active") as HTMLButtonElement).textContent).toContain(selected.name);
    expect(screen.getAllByRole("alert").some((alert) => alert.textContent?.includes("not registered to a project"))).toBe(true);
    press(/^files$/i);
    expect((screen.getByRole("textbox", { name: "Folder" }) as HTMLInputElement).value).toBe(selected.path);
    expect(storage.getItem("dream-command.workspace-root")).toBe(selected.path);
  });

  it("uses the registered folder when the app starts directly in the IDE", async () => {
    current.mode = "tauri";
    storage.setItem("dream-command.default-workspace-mode", "ide");
    storage.setItem("dream-command.workspace-root", "C:/unregistered");
    const projects = (await new FixtureDreamCommandClient().getProjects()).projects;
    const selected = projects.find((project) => project.id === pickDefaultProjectId(projects))!;
    const { container } = render(<App workspace={stands()} />);
    await waitFor(() => expect(container.querySelector(".app-shell.mode-ide")).toBeTruthy());
    expect((screen.getByRole("textbox", { name: "Folder" }) as HTMLInputElement).value).toBe(selected.path);
  });

  it("shows an explicit empty folder when the default project has no registered path", async () => {
    current.mode = "tauri";
    const fixture = new FixtureDreamCommandClient();
    const response = await fixture.getProjects();
    response.projects.find((project) => project.id === pickDefaultProjectId(response.projects))!.path = null;
    current.client = Object.assign(Object.create(fixture), { getProjects: async () => response }) as DreamCommandClient;
    const { container } = await loaded();
    expect(screen.getByRole("alert").textContent).toContain("no registered folder path");
    press(/^files$/i);
    expect((screen.getByRole("textbox", { name: "Folder" }) as HTMLInputElement).value).toBe("");
    expect(container.querySelector(".room-button.is-active")).toBeTruthy();
  });

  it("selects the registered project when its folder is opened manually", async () => {
    current.mode = "tauri";
    const projects = (await new FixtureDreamCommandClient().getProjects()).projects;
    const target = projects.find((project) => project.id !== pickDefaultProjectId(projects))!;
    const { container } = await loaded();
    press(/^files$/i);
    fireEvent.change(screen.getByRole("textbox", { name: "Folder" }), { target: { value: target.path } });
    press(/^open$/i);
    await waitFor(() => expect((container.querySelector("button.room-button[aria-current='page']") as HTMLButtonElement)?.textContent).toContain(target.name));
    press(/^sessions$/i);
    await waitFor(() => expect(container.querySelector(".status-path")?.getAttribute("title")).toContain(target.path));
  });

  it("labels an unregistered folder without disabling its conversation or highlighting another project", async () => {
    current.mode = "tauri";
    const { container } = await loaded();
    press(/^files$/i);
    fireEvent.change(screen.getByRole("textbox", { name: "Folder" }), { target: { value: "C:/custom-worktree" } });
    press(/^open$/i);
    await waitFor(() => expect(screen.getByRole("status", { name: "Custom folder: C:/custom-worktree" })).toBeTruthy());
    expect(container.querySelector("button.room-button[aria-current='page']")).toBeNull();
    expect(screen.getAllByRole("alert").some((alert) => alert.textContent?.includes("not registered to a Dream Studio project"))).toBe(true);
    press(/^sessions$/i);
    await waitFor(() => expect(container.querySelector(".status-path")?.getAttribute("title")).toContain("C:/custom-worktree"));
    press(/^tasks$/i);
    expect(within(container.querySelector(".tasks-panel") as HTMLElement).getByText("No project selected.")).toBeTruthy();
    switchWorkspace("board");
    expect(container.querySelector(".board-workspace")?.textContent).toContain("Select a project to see its work.");
    switchWorkspace("analytics");
    expect((container.querySelector("#analytics-scope") as HTMLSelectElement).value).toBe("all");
    expect((container.querySelector("#analytics-scope option[value='project']") as HTMLOptionElement).disabled).toBe(true);
    switchWorkspace("board");
    planView("timeline");
    expect((container.querySelector("#timeline-scope") as HTMLSelectElement).value).toBe("all");
    expect((container.querySelector("#timeline-scope option[value='project']") as HTMLOptionElement).disabled).toBe(true);
    switchWorkspace("command");
    await waitFor(() => expect(container.querySelector(".status-path")?.getAttribute("title")).toContain("C:/custom-worktree"));
    switchWorkspace("zen");
    expect(container.querySelector(".zen-surface h2")?.textContent).toBe("Custom folder");
    expect(container.querySelector(".zen-surface .zen-summary")?.textContent).toBe("C:/custom-worktree");
    fireEvent.click(screen.getByRole("button", { name: "Choose project" }));
    expect(container.querySelector(".zen-project-list [aria-current='page']")).toBeNull();
    expect(container.querySelector(".zen-work")).toBeNull();
    expect(container.querySelector(".zen-context")).toBeNull();
    switchWorkspace("ide");
    expect(container.querySelector(".ide-inspector")).toBeNull();
    expect((screen.getByRole("textbox", { name: "Folder" }) as HTMLInputElement).value).toBe("C:/custom-worktree");
  });

  it("keeps the current project and unsaved file when a requested folder switch is cancelled", async () => {
    current.mode = "tauri";
    const { container } = await loaded();
    press(/^files$/i);
    fireEvent.change(screen.getByRole("textbox", { name: "Folder" }), { target: { value: "C:/current" } });
    press(/^open$/i);
    await waitFor(() => expect(screen.getAllByRole("treeitem").some((item) => item.getAttribute("data-name") === "README.md")).toBe(true));
    fireEvent.click(screen.getAllByRole("treeitem").find((item) => item.getAttribute("data-name") === "README.md")!);
    await settle();
    const editor = EditorView.findFromDOM(document.querySelector(".cm-editor") as HTMLElement) as EditorView;
    act(() => editor.dispatch({ changes: { from: 0, insert: "UNSAVED " } }));
    const active = container.querySelector(".room-button.is-active") as HTMLButtonElement;
    const target = [...container.querySelectorAll(".room-button")].find((room) => room !== active) as HTMLButtonElement;
    fireEvent.click(target);
    await waitFor(() => expect(screen.getByRole("alertdialog", { name: "Unsaved changes" })).toBeTruthy());
    expect(active.classList.contains("is-active")).toBe(true);
    fireEvent.click(screen.getByRole("button", { name: "Keep editing" }));
    expect(active.classList.contains("is-active")).toBe(true);
    expect(editor.state.doc.toString()).toBe("UNSAVED # one\n");
  });

  it("invalidates a pending folder confirmation when a newer project choice has no path", async () => {
    current.mode = "tauri";
    const fixture = new FixtureDreamCommandClient();
    const response = await fixture.getProjects();
    const unavailable = response.projects.filter((project) => project.id !== pickDefaultProjectId(response.projects))[1];
    unavailable.path = null;
    current.client = Object.assign(Object.create(fixture), { getProjects: async () => response }) as DreamCommandClient;
    const view = await loaded();
    press(/^files$/i);
    fireEvent.change(screen.getByRole("textbox", { name: "Folder" }), { target: { value: "C:/current" } });
    press(/^open$/i);
    await waitFor(() => expect(screen.getAllByRole("treeitem").some((item) => item.getAttribute("data-name") === "README.md")).toBe(true));
    fireEvent.click(screen.getAllByRole("treeitem").find((item) => item.getAttribute("data-name") === "README.md")!);
    await settle();
    const editor = EditorView.findFromDOM(document.querySelector(".cm-editor") as HTMLElement) as EditorView;
    act(() => editor.dispatch({ changes: { from: 0, insert: "UNSAVED " } }));
    const buttons = [...view.container.querySelectorAll(".room-button")] as HTMLButtonElement[];
    const first = buttons.find((button) => button.querySelector(".room-copy strong")?.textContent !== unavailable.name && !button.classList.contains("is-active"))!;
    const second = buttons.find((button) => button.querySelector(".room-copy strong")?.textContent === unavailable.name)!;
    fireEvent.click(first);
    await waitFor(() => expect(screen.getByRole("alertdialog", { name: "Unsaved changes" })).toBeTruthy());
    fireEvent.click(second);
    await waitFor(() => expect(screen.queryByRole("alertdialog", { name: "Unsaved changes" })).toBeNull());
    expect(screen.getByText(/has no registered folder path in Dream Studio/i)).toBeTruthy();
    expect((view.container.querySelector(".room-button.is-active") as HTMLButtonElement).textContent).not.toContain(unavailable.name);
    expect((screen.getByRole("textbox", { name: "Folder" }) as HTMLInputElement).value).toBe("C:/current");
    expect(editor.state.doc.toString()).toBe("UNSAVED # one\n");
  });

  it("explains a project with no registered folder and leaves the current context selected", async () => {
    current.mode = "tauri";
    const fixture = new FixtureDreamCommandClient();
    const response = await fixture.getProjects();
    response.projects[1].path = null;
    current.client = Object.assign(Object.create(fixture), { getProjects: async () => response }) as DreamCommandClient;
    const { container } = await loaded();
    const active = container.querySelector(".room-button.is-active") as HTMLButtonElement;
    const target = [...container.querySelectorAll(".room-button")].find((room) => room.textContent?.includes(response.projects[1].name)) as HTMLButtonElement;
    fireEvent.click(target);
    expect(screen.getByText(/has no registered folder path in Dream Studio/i)).toBeTruthy();
    expect(active.classList.contains("is-active")).toBe(true);
  });

  it("keeps the current project when its registered folder is unreadable", async () => {
    current.mode = "tauri";
    const workspace = stands();
    const { container } = await loaded(workspace);
    press(/^files$/i);
    await waitFor(() => expect(workspace.fs.listCalls.length).toBeGreaterThan(0));
    workspace.fs.failNext("list:", new FsError("notFound", "folder was removed"));
    const active = container.querySelector(".room-button.is-active") as HTMLButtonElement;
    const target = [...container.querySelectorAll(".room-button")].find((room) => room !== active) as HTMLButtonElement;
    fireEvent.click(target);
    await waitFor(() => expect(screen.getByText(/folder was removed/i)).toBeTruthy());
    expect(active.classList.contains("is-active")).toBe(true);
    const projects = (await new FixtureDreamCommandClient().getProjects()).projects;
    const selected = projects.find((project) => project.id === pickDefaultProjectId(projects))!;
    expect(storage.getItem("dream-command.workspace-root")).toBe(selected.path);
  });

  it("switches the light and dark theme without dropping an open workspace", async () => {
    const { container } = await loaded();
    press(/^files$/i);
    const workspace = container.querySelector(".workspace-slot");
    expect(workspace).not.toBeNull();
    const project = container.querySelector(".room-button.is-active .room-copy strong")?.textContent;
    press(/use light theme/i);
    expect(document.documentElement.dataset.theme).toBe("light");
    expect(storage.getItem("dream-command.theme")).toBe("light");
    expect(container.querySelector(".workspace-slot")).toBe(workspace);
    expect(container.querySelector(".room-button.is-active .room-copy strong")?.textContent).toBe(project);
    press(/use system theme/i);
    expect(storage.getItem("dream-command.theme")).toBe("system");
    expect(document.documentElement.dataset.theme).toBe("dark");
    press(/use dark theme/i);
    expect(document.documentElement.dataset.theme).toBe("dark");
    expect(storage.getItem("dream-command.theme")).toBe("dark");
  });

  it("opens the command palette with Ctrl+K and switches workspace from it", async () => {
    await loaded();
    fireEvent.keyDown(window, { key: "k", ctrlKey: true });
    const input = screen.getByRole("textbox", { name: "Type a command" });
    fireEvent.change(input, { target: { value: "workspace plan" } });
    fireEvent.keyDown(input, { key: "Enter" });
    expect(screen.queryByRole("dialog", { name: "Command palette" })).toBeNull();
    expect(document.querySelector(".app-shell")?.classList.contains("mode-board")).toBe(true);
  });

  it("makes the text larger and smaller from the keyboard and keeps the size", async () => {
    await loaded();
    expect(storage.getItem("dream-command.text-size")).toBeNull();
    fireEvent.keyDown(window, { key: "=", ctrlKey: true });
    expect(document.documentElement.style.zoom).toBe("1.15");
    expect(storage.getItem("dream-command.text-size")).toBe("115");
    fireEvent.keyDown(window, { key: "0", ctrlKey: true });
    expect(document.documentElement.style.zoom).toBe("");
    expect(storage.getItem("dream-command.text-size")).toBe("100");
  });

  it("restores the selected theme when the window opens again", async () => {
    storage.setItem("dream-command.theme", "light");
    await loaded();
    expect(document.documentElement.dataset.theme).toBe("light");
    expect(screen.getByRole("button", { name: /use system theme/i })).toBeTruthy();
  });

  it("opens in Command Center by default and restores a chosen default workspace", async () => {
    const { unmount } = await loaded();
    expect(document.querySelector(".app-shell")?.classList.contains("mode-command")).toBe(true);
    switchWorkspace("ide");
    expect(document.querySelector(".app-shell")?.classList.contains("mode-ide")).toBe(true);
    expect(storage.getItem("dream-command.default-workspace-mode")).toBeNull();
    expect(screen.queryByRole("button", { name: /default workspace/i })).toBeNull();
    storage.setItem("dream-command.default-workspace-mode", "ide");

    unmount();
    const view = render(<App workspace={stands()} />);
    await waitFor(() => expect(view.container.querySelector(".ide-inspector h2")).not.toBeNull());
    expect(document.querySelector(".app-shell")?.classList.contains("mode-ide")).toBe(true);
    expect(screen.queryByRole("button", { name: /default workspace/i })).toBeNull();
  });

  it("resizes and hides IDE project context while saving the layout across mode switches", async () => {
    await loaded();
    switchWorkspace("ide");
    const inspector = screen.getByRole("complementary", { name: "Project inspector" });
    const separator = screen.getByRole("separator", { name: "Resize project inspector" });
    fireEvent.keyDown(separator, { key: "ArrowLeft" });
    expect(separator.getAttribute("aria-valuenow")).toBe("300");
    fireEvent.click(screen.getByRole("button", { name: "Hide project inspector" }));
    expect(inspector.querySelector("#ide-inspector-content")?.hasAttribute("hidden")).toBe(true);
    expect(screen.getByRole("button", { name: "Show project inspector" }).getAttribute("aria-expanded")).toBe("false");
    expect(JSON.parse(storage.getItem("dream-command.ide.project-inspector") ?? "null")).toEqual({ width: 300, collapsed: true });
    switchWorkspace("command");
    switchWorkspace("ide");
    fireEvent.click(screen.getByRole("button", { name: "Show project inspector" }));
    expect(screen.getByRole("separator", { name: "Resize project inspector" }).getAttribute("aria-valuenow")).toBe("300");
  });

  it("does not offer a default-workspace star on the rail", async () => {
    await loaded();
    switchWorkspace("ide");
    expect(document.querySelector(".app-shell")?.classList.contains("mode-ide")).toBe(true);
    expect(screen.queryByRole("button", { name: /default workspace/i })).toBeNull();
    expect(screen.getByRole("button", { name: /use light theme/i })).toBeTruthy();
  });

  it("keeps_workspace_switching_in_the_header", async () => {
    const { container } = await loaded();
    const header = container.querySelector(".top-bar") as HTMLElement;
    const projectRail = container.querySelector(".left-rail") as HTMLElement;
    expect(within(header).getByRole("heading", { level: 1, name: "Command Center" })).toBeTruthy();
    expect(projectRail.querySelector(".workspace-modes")).toBeNull();
    fireEvent.click(within(header).getByRole("button", { name: "Open Analytics workspace" }));
    expect(within(header).getByRole("heading", { level: 1, name: "Analytics" })).toBeTruthy();
    expect(within(header).queryByRole("button", { name: /default workspace/i })).toBeNull();
    fireEvent.click(within(header).getByRole("button", { name: "Open Focus chat workspace" }));
    expect(within(header).getByRole("heading", { level: 1, name: "Focus chat" })).toBeTruthy();
    expect(container.querySelectorAll(".workspace-modes")).toHaveLength(1);
  });

  it("switches available workspaces by shortcut without taking keys from a text field", async () => {
    await loaded();
    fireEvent.keyDown(window, { key: "2", ctrlKey: true, altKey: true });
    expect(document.querySelector(".app-shell")?.classList.contains("mode-ide")).toBe(true);
    const folder = screen.getByRole("textbox", { name: /folder/i });
    fireEvent.keyDown(folder, { key: "1", ctrlKey: true, altKey: true });
    expect(document.querySelector(".app-shell")?.classList.contains("mode-ide")).toBe(true);
    fireEvent.keyDown(window, { key: "1", ctrlKey: true, altKey: true });
    expect(document.querySelector(".app-shell")?.classList.contains("mode-command")).toBe(true);
    fireEvent.keyDown(window, { key: "4", ctrlKey: true, altKey: true });
    expect(document.querySelector(".app-shell")?.classList.contains("mode-board")).toBe(true);
    expect(screen.getByRole("region", { name: "Plan" })).toBeTruthy();
  });

  it("keeps the Timeline time range when switching to another workspace and back", async () => {
    await loaded();
    switchWorkspace("board");
    planView("timeline");
    await screen.findByText(/no live timeline source is connected/i);
    const range = screen.getByRole("combobox", { name: "Range" }) as HTMLSelectElement;
    fireEvent.change(range, { target: { value: "month" } });
    switchWorkspace("command");
    expect(screen.queryByRole("main", { name: "Timeline workspace" })).toBeNull();
    switchWorkspace("board");
    expect(screen.getByRole("combobox", { name: "Range" })).toBe(range);
    expect(range.value).toBe("month");
  });

  it("opens Analytics by shortcut and preserves its range and default across mode switches", async () => {
    const result: AnalyticsResponse = {
      schemaVersion: 1,
      scope: { projectId: null, from: "2026-11-22", to: "2026-12-21", days: 30 },
      execution: { source: "execution_events", eventCount: 0, byDay: [], byType: [], byOutcome: [] },
      usage: { source: "ai_usage_operational_records", recordCount: 0, tokenRecordCount: 0, costRecordCount: 0, tokens: [], costs: [] }
    };
    const reader = { read: vi.fn(async () => result) };
    const view = render(<App analytics={reader} />);
    await showOverview(view.container);
    fireEvent.keyDown(window, { key: "5", ctrlKey: true, altKey: true });
    await screen.findByRole("main", { name: "Analytics workspace" });
    expect(view.container.querySelector(".app-shell")?.classList.contains("mode-analytics")).toBe(true);
    const range = screen.getByRole("combobox", { name: "Range" }) as HTMLSelectElement;
    fireEvent.change(range, { target: { value: "90" } });
    await waitFor(() => expect(reader.read).toHaveBeenLastCalledWith(expect.any(String), 90));
    switchWorkspace("command");
    switchWorkspace("analytics");
    expect(screen.getByRole("combobox", { name: "Range" })).toBe(range);
    expect(range.value).toBe("90");
    storage.setItem("dream-command.default-workspace-mode", "analytics");
    expect(storage.getItem("dream-command.default-workspace-mode")).toBe("analytics");
    view.unmount();
    const reopened = render(<App analytics={reader} />);
    await waitFor(() => expect(reopened.container.querySelector(".app-shell.mode-analytics")).not.toBeNull());
  });

  it("keeps the live editor, unsaved text and terminal across mode switches", async () => {
    storage.setItem("dream-command.workspace-root", "C:/last");
    const { container, workspace } = await loaded();
    press(/^files$/i);
    await settle();
    fireEvent.click(screen.getAllByRole("treeitem").find((el) => el.getAttribute("data-name") === "README.md")!);
    await settle();
    const editor = EditorView.findFromDOM(document.querySelector(".cm-editor") as HTMLElement) as EditorView;
    act(() => editor.dispatch({ changes: { from: 0, insert: "UNSAVED " } }));
    fireEvent.click(screen.getByRole("tab", { name: /^terminal$/i }));
    await settle();
    expect(workspace.pty.spawns).toHaveLength(1);
    const slot = container.querySelector(".workspace-slot");
    const project = container.querySelector(".room-button.is-active .room-copy strong")?.textContent;

    switchWorkspace("ide");
    await settle();
    expect(container.querySelector(".workspace-slot")).toBe(slot);
    expect((slot as HTMLElement).hidden).toBe(false);
    expect((EditorView.findFromDOM(document.querySelector(".cm-editor") as HTMLElement) as EditorView)).toBe(editor);
    expect(editor.state.doc.toString()).toBe("UNSAVED # one\n");
    expect(workspace.pty.spawns).toHaveLength(1);
    expect(workspace.pty.handles[0].kills).toBe(0);
    expect(screen.getByRole("main", { name: "Development workspace" })).toBeTruthy();
    expect(screen.getByRole("complementary", { name: "Project inspector" }).textContent).toContain(project);

    switchWorkspace("command");
    await settle();
    expect(container.querySelector(".workspace-slot")).toBe(slot);
    expect(editor.state.doc.toString()).toBe("UNSAVED # one\n");
    expect(workspace.pty.handles[0].kills).toBe(0);
  });

  it("keeps the IDE editor visible beside sessions without replacing its unsaved file", async () => {
    storage.setItem("dream-command.workspace-root", "C:/last");
    const sessions = new FakeSessionsClient();
    const workspace = stands();
    const { container } = render(<App workspace={workspace} sessions={sessions} />);
    await showOverview(container);
    switchWorkspace("ide");
    await settle();
    fireEvent.click(screen.getAllByRole("treeitem").find((el) => el.getAttribute("data-name") === "README.md")!);
    await settle();
    const editor = EditorView.findFromDOM(document.querySelector(".cm-editor") as HTMLElement) as EditorView;
    act(() => editor.dispatch({ changes: { from: 0, insert: "UNSAVED " } }));
    press(/^sessions$/i);
    await settle();
    expect(container.querySelector(".app-shell")?.classList.contains("has-sidecar")).toBe(true);
    expect((container.querySelector(".workspace-slot") as HTMLElement).hidden).toBe(false);
    expect((container.querySelector(".sessions-slot") as HTMLElement).hidden).toBe(false);
    expect(EditorView.findFromDOM(document.querySelector(".cm-editor") as HTMLElement)).toBe(editor);
    expect(editor.state.doc.toString()).toBe("UNSAVED # one\n");
    press(/^sessions$/i);
    expect(container.querySelector(".app-shell")?.classList.contains("has-sidecar")).toBe(false);
    expect((container.querySelector(".sessions-slot") as HTMLElement).hidden).toBe(false);
    expect(editor.state.doc.toString()).toBe("UNSAVED # one\n");
  });

  it("remembers each mode's open panel and the selected project when switching back and forth", async () => {
    const sessions = new FakeSessionsClient();
    const { container } = render(<App workspace={stands()} sessions={sessions} />);
    await showOverview(container);
    const other = [...container.querySelectorAll(".room-button")].find((room) => !room.classList.contains("is-active")) as HTMLButtonElement;
    fireEvent.click(other);
    await waitFor(() => expect(other.classList.contains("is-active")).toBe(true));
    const selected = container.querySelector(".hero-strip h2")?.textContent;

    press(/^sessions$/i);
    await settle();
    const sessionSlot = container.querySelector(".sessions-slot") as HTMLElement;
    expect(sessionSlot.hidden).toBe(false);
    press(/individual sessions/i);
    await settle();
    expect(sessions.calls.filter((call) => call === "subscribe")).toHaveLength(1);

    switchWorkspace("ide");
    expect(container.querySelector(".ide-inspector h2")?.textContent).toBe(selected);
    expect(sessionSlot.hidden).toBe(false);
    expect((container.querySelector(".workspace-slot") as HTMLElement).hidden).toBe(false);

    switchWorkspace("command");
    expect(container.querySelector(".app-shell")?.classList.contains("has-conversation")).toBe(true);
    expect(container.querySelector(".room-button.is-active .room-copy strong")?.textContent).toBe(selected);
    expect(container.querySelector(".sessions-slot")).toBe(sessionSlot);
    expect(sessionSlot.hidden).toBe(false);
    expect(sessions.calls.filter((call) => call === "subscribe")).toHaveLength(1);
  });

  it("opens Zen on the shared conversation and keeps its project context across mode changes", async () => {
    const sessions = new FakeSessionsClient();
    const { container } = render(<App workspace={stands()} sessions={sessions} />);
    await showOverview(container);
    const other = [...container.querySelectorAll(".room-button")].find((room) => !room.classList.contains("is-active")) as HTMLButtonElement;
    fireEvent.click(other);
    await waitFor(() => expect(other.classList.contains("is-active")).toBe(true));
    const name = other.querySelector(".room-copy strong")?.textContent;
    switchWorkspace("zen");
    await settle();
    expect(screen.getByRole("banner", { name: "Zen workspace context" }).querySelector("h2")?.textContent).toBe(name);
    expect(screen.getByRole("region", { name: "Workspace conversations" })).toBeTruthy();
    expect(container.querySelectorAll(".zen-surface textarea")).toHaveLength(0);
    expect(screen.queryByRole("textbox", { name: "What would you like to work on?" })).toBeNull();
    const first = (await new FixtureDreamCommandClient().getProjects()).projects[0];
    fireEvent.click(screen.getByRole("button", { name: "Choose project" }));
    fireEvent.click(within(screen.getByRole("group", { name: "Projects" })).getByRole("button", { name: first.name }));
    await waitFor(() => expect(screen.getByRole("banner", { name: "Zen workspace context" }).querySelector("h2")?.textContent).toBe(first.name));
    const slot = container.querySelector(".sessions-slot") as HTMLElement;
    expect(slot.hidden).toBe(false);
    switchWorkspace("command");
    expect(slot.hidden).toBe(false);
    switchWorkspace("zen");
    expect(container.querySelector(".sessions-slot")).toBe(slot);
    expect(slot.hidden).toBe(false);
    expect(sessions.calls.some((call) => call.startsWith("send"))).toBe(false);
  });

  it("keeps the Zen conversation visible beside a tool and persists Zen as the default", async () => {
    const { container, unmount } = await loaded();
    fireEvent.keyDown(window, { key: "3", ctrlKey: true, altKey: true });
    expect(container.querySelector(".app-shell")?.classList.contains("mode-zen")).toBe(true);
    const conversation = container.querySelector(".sessions-slot") as HTMLElement;
    expect(conversation.hidden).toBe(false);
    press(/^files$/i);
    expect((container.querySelector(".workspace-slot") as HTMLElement).hidden).toBe(false);
    expect(conversation.hidden).toBe(false);
    expect(container.querySelector(".app-shell")?.classList.contains("has-zen-context")).toBe(true);
    press(/^sessions$/i);
    expect(conversation.hidden).toBe(false);
    expect((container.querySelector(".workspace-slot") as HTMLElement).hidden).toBe(true);
    storage.setItem("dream-command.default-workspace-mode", "zen");
    expect(storage.getItem("dream-command.default-workspace-mode")).toBe("zen");
    unmount();
    const reopened = render(<App workspace={stands()} sessions={new FakeSessionsClient()} />);
    await waitFor(() => expect(reopened.container.querySelector(".zen-surface h2")).not.toBeNull());
    expect((reopened.container.querySelector(".sessions-slot") as HTMLElement).hidden).toBe(false);
  });

  it("keeps an unsent session draft when switching away from and back to Zen", async () => {
    const sessions = new FakeSessionsClient();
    sessions.seed("a", "idle");
    const { container } = render(<App workspace={stands()} sessions={sessions} />);
    await showOverview(container);
    switchWorkspace("zen");
    press(/individual sessions/i);
    fireEvent.click(await screen.findByRole("button", { name: /idle/i }));
    const composer = await screen.findByRole("textbox", { name: "Message" });
    fireEvent.change(composer, { target: { value: "Investigate the failing build" } });
    switchWorkspace("command");
    switchWorkspace("zen");
    expect((screen.getByRole("textbox", { name: "Message" }) as HTMLTextAreaElement).value).toBe("Investigate the failing build");
    expect(sessions.calls.some((call) => call.startsWith("send"))).toBe(false);
  });

  it("keeps a command draft across workspaces and opens it in Sessions without executing", async () => {
    const sessions = new FakeSessionsClient();
    sessions.seed("a", "idle");
    const { container } = render(<App workspace={stands()} sessions={sessions} />);
    await showOverview(container);
    switchWorkspace("ide");
    const input = screen.getByRole("textbox", { name: "Command" }) as HTMLInputElement;
    const continueButton = screen.getByRole("button", { name: "Continue in Sessions" });
    expect(continueButton.hasAttribute("disabled")).toBe(true);
    fireEvent.change(input, { target: { value: "  Investigate the failing build  " } });
    expect(continueButton.hasAttribute("disabled")).toBe(false);
    switchWorkspace("command");
    expect(screen.queryByRole("textbox", { name: "Command" })).toBeNull();
    switchWorkspace("ide");
    expect((screen.getByRole("textbox", { name: "Command" }) as HTMLInputElement).value).toBe("  Investigate the failing build  ");
    fireEvent.submit(screen.getByRole("textbox", { name: "Command" }).closest("form")!);
    expect((screen.getByRole("textbox", { name: "Command" }) as HTMLInputElement).value).toBe("");
    await waitFor(() => expect((container.querySelector(".sessions-slot") as HTMLElement).hidden).toBe(false));
    expect(sessions.calls.some((call) => call.startsWith("send"))).toBe(false);
    fireEvent.click(screen.getByRole("button", { name: /idle/i }));
    await waitFor(() => expect((screen.getByRole("textbox", { name: "Message" }) as HTMLTextAreaElement).value).toBe("Investigate the failing build"));
    expect(sessions.calls.some((call) => call.startsWith("send"))).toBe(false);
  });

  it("reads no work orders until the owner presses Tasks, then reads the selected project's", async () => {
    const id = await defaultProjectId();
    const tasks = new FakeWorkOrderGraphClient({ [id]: taskGraph(id, [["a", "First one"]]) });
    await loadedWithTasks(tasks);
    await settle();
    expect(tasks.calls).toEqual([]);
    press(/^tasks$/i);
    await settle();
    expect(tasks.calls).toEqual([id]);
    expect(screen.getByRole("list", { name: /open work orders/i }).textContent).toContain("First one");
    expect(screen.getByRole("button", { name: /^tasks$/i }).getAttribute("aria-pressed")).toBe("true");
  });

  it("opens the existing Tasks panel from the Command Center shortcut", async () => {
    const id = await defaultProjectId();
    const tasks = new FakeWorkOrderGraphClient({ [id]: taskGraph(id, [["a", "Shortcut work"]]) });
    await loadedWithTasks(tasks);
    fireEvent.click(screen.getByRole("button", { name: "Open tasks" }));
    await settle();
    expect(tasks.calls).toEqual([id]);
    expect(screen.getByRole("list", { name: /open work orders/i }).textContent).toContain("Shortcut work");
  });

  it("names the selected project in the panel, and reads another project's when another room is clicked", async () => {
    const ids = await projectIds();
    const first = await defaultProjectId();
    const other = ids.find((i) => i !== first)!;
    const tasks = new FakeWorkOrderGraphClient({ [first]: taskGraph(first, [["a", "In the first"]]), [other]: taskGraph(other, [["b", "In the other"]]) });
    await loadedWithTasks(tasks);
    press(/^tasks$/i);
    await waitFor(() => expect(screen.getByRole("list", { name: /open work orders/i }).textContent).toContain("In the first"));
    const rooms = [...document.querySelectorAll(".room-button")] as HTMLButtonElement[];
    const target = rooms.find((room) => !room.classList.contains("is-active"))!;
    // the room that is clicked is the one whose project the panel then reads
    const nameOf = (room: HTMLElement) => room.querySelector(".room-copy strong")!.textContent;
    const projects = (await new FixtureDreamCommandClient().getProjects()).projects;
    const clicked = projects.find((p) => p.name === nameOf(target))!;
    tasks.set(clicked.id, taskGraph(clicked.id, [["c", "In the clicked one"]]));
    fireEvent.click(target);
    await waitFor(() => expect(tasks.calls).toEqual([first, clicked.id]));
    await waitFor(() => expect(screen.getByRole("list", { name: /open work orders/i }).textContent).toContain("In the clicked one"));
    expect(screen.getByRole("heading", { name: /work orders/i }).textContent).toContain(clicked.name);
  });

  it("shows one panel at a time: Tasks closes Files and Audit, and the other way", async () => {
    const id = await defaultProjectId();
    const tasks = new FakeWorkOrderGraphClient({ [id]: taskGraph(id, [["a", "x"]]) });
    await loadedWithTasks(tasks);
    press(/^files$/i);
    expect(open()).not.toBeNull();
    press(/^tasks$/i);
    await settle();
    expect(screen.getByRole("region", { name: /^work orders$/i })).toBeTruthy();
    expect((document.querySelector(".workspace-slot") as HTMLElement).hidden).toBe(true);
    openAudit();
    expect(screen.queryByRole("region", { name: /^work orders$/i })).toBeNull();
    expect(screen.getByRole("region", { name: /^audit log$/i })).toBeTruthy();
    press(/^tasks$/i);
    await settle();
    expect(screen.queryByRole("region", { name: /^audit log$/i })).toBeNull();
    expect(screen.getByRole("region", { name: /^work orders$/i })).toBeTruthy();
  });

  it("drops the task list when its panel is closed, and reads again when it is opened again", async () => {
    const id = await defaultProjectId();
    const tasks = new FakeWorkOrderGraphClient({ [id]: taskGraph(id, [["a", "x"]]) });
    await loadedWithTasks(tasks);
    press(/^tasks$/i);
    await settle();
    press(/^tasks$/i);
    expect(screen.queryByRole("region", { name: /^work orders$/i })).toBeNull();
    expect(screen.getByRole("region", { name: "Workspace conversations" })).toBeTruthy();
    press(/^tasks$/i);
    await settle();
    expect(tasks.calls).toEqual([id, id]);
  });

  const emptyAudit = (): AuditLogView => ({
    records: [],
    total: 0,
    matched: 0,
    truncated: false, full: false,
    verification: { ok: true, records: 0, verified: 0, unreadableLines: 0, broken: null, newestRecordsChecked: false }
  });

  it("reads no audit log until the owner presses Audit, then reads it once with no search, and drops it when the panel is closed", async () => {
    const audit = new FakeAuditLogClient(emptyAudit());
    const view = render(<App workspace={stands()} audit={audit} />);
    await showOverview(view.container);
    await settle();
    expect(audit.calls).toEqual([]);
    openAudit();
    await settle();
    expect(audit.calls).toEqual([null]);
    expect(screen.getByRole("region", { name: /^audit log$/i })).toBeTruthy();
    expect(screen.getByText(/no audit records yet/i)).toBeTruthy();
    fireEvent.click(screen.getByRole("button", { name: "More tools" }));
    expect(screen.getByRole("button", { name: "Audit log" }).getAttribute("aria-pressed")).toBe("true");
    openAudit();
    expect(screen.queryByRole("region", { name: /^audit log$/i })).toBeNull();
    openAudit();
    await settle();
    expect(audit.calls).toEqual([null, null]);
  });

  it("loads the conversation first, starts an individual session in the remembered folder, and keeps its chat when closed", async () => {
    storage.setItem("dream-command.workspace-root", "C:/last");
    const sessions = new FakeSessionsClient();
    const view = render(<App workspace={stands()} sessions={sessions} />);
    await showOverview(view.container);
    await settle();
    expect(sessions.calls).toEqual(["list", "backends"]);
    press(/^sessions$/i);
    await settle();
    expect(screen.getByRole("region", { name: "Workspace conversations" })).toBeTruthy();
    press(/individual sessions/i);
    await settle();
    expect(sessions.calls.slice(-3)).toEqual(["backends", "subscribe", "list"]);
    expect(screen.getByRole("region", { name: /agent sessions/i })).toBeTruthy();
    expect(screen.getByRole("button", { name: /^sessions$/i }).getAttribute("aria-pressed")).toBe("true");
    press(/start session/i);
    await settle();
    expect(sessions.log("s1")[0].kind).toEqual({ type: "session_started", backend: "claude", cwd: "C:/last" });
    // Closing the session detail returns to the shared conversation without losing its feed.
    press(/^sessions$/i);
    expect(screen.getByRole("region", { name: /agent sessions/i })).toBeTruthy();
    expect(sessions.listening).toBe(1);
    press(/^sessions$/i);
    await settle();
    expect(sessions.calls.filter((c) => c === "subscribe")).toHaveLength(1);
    expect(screen.getByText("Session started with claude in C:/last.")).toBeTruthy();
  });

  it("keeps the conversation beside another tool, and returns to it with its chat", async () => {
    storage.setItem("dream-command.workspace-root", "C:/last");
    const sessions = new FakeSessionsClient();
    const view = render(<App workspace={stands()} sessions={sessions} />);
    await showOverview(view.container);
    press(/^sessions$/i);
    await settle();
    press(/individual sessions/i);
    await settle();
    press(/start session/i);
    await settle();
    openAudit();
    await settle();
    expect(screen.getByRole("region", { name: /agent sessions/i })).toBeTruthy();
    expect(screen.getByRole("region", { name: /^audit log$/i })).toBeTruthy();
    press(/^sessions$/i);
    await settle();
    expect(screen.getByRole("region", { name: /agent sessions/i })).toBeTruthy();
    expect(screen.queryByRole("region", { name: /^audit log$/i })).toBeNull();
    expect(screen.getByText("Session started with claude in C:/last.")).toBeTruthy();
    expect(sessions.calls.filter((c) => c === "subscribe")).toHaveLength(1);
  });

  it("shares the conversation's agent roster with the Agents panel without losing its form", async () => {
    storage.setItem("dream-command.workspace-root", "C:/last");
    const agents = new FakeAgentsClient();
    agents.seed({ name: "writer", model: "claude-opus-5-5" }, "C:/last");
    agents.seed({ name: "elsewhere" }, "C:/other");
    const view = render(<App workspace={stands()} agents={agents} />);
    await showOverview(view.container);
    await settle();
    expect(agents.calls).toEqual(["list C:/last"]);
    press(/^agents$/i);
    await settle();
    expect(agents.calls).toEqual(["list C:/last", "list C:/last", "backends"]);
    expect(screen.getByRole("region", { name: /^agents$/i })).toBeTruthy();
    expect(screen.getByText("writer")).toBeTruthy();
    expect(screen.queryByText("elsewhere")).toBeNull();
    // a form half filled in is kept when the panel is closed and opened again, and nothing is read again
    press(/new agent/i);
    fireEvent.change(screen.getByLabelText("Name"), { target: { value: "half" } });
    press(/^agents$/i);
    expect(screen.queryByRole("region", { name: /^agents$/i })).toBeNull();
    press(/^agents$/i);
    await settle();
    expect((screen.getByLabelText("Name") as HTMLInputElement).value).toBe("half");
    expect(agents.calls).toEqual(["list C:/last", "list C:/last", "backends"]);
  });

  it("reads no connection until the owner presses Connections, offers the agents of the remembered folder, and keeps the panel built when it is closed", async () => {
    storage.setItem("dream-command.workspace-root", "C:/last");
    const agents = new FakeAgentsClient();
    agents.seed({ name: "writer" }, "C:/last");
    const connections = new FakeConnectionsClient();
    connections.seed({ name: "notion" });
    const view = render(<App workspace={stands()} agents={agents} connections={connections} />);
    await showOverview(view.container);
    await settle();
    expect(connections.calls).toEqual([]);
    press(/^connections$/i);
    await settle();
    expect(screen.getByRole("region", { name: /^connections$/i })).toBeTruthy();
    expect(screen.getByText("notion")).toBeTruthy();
    expect(agents.calls).toContain("list C:/last");
    // a form half filled in is kept when the panel is closed and opened again, and the connections are not read again
    press(/add a custom server/i);
    fireEvent.change(screen.getByLabelText("Name"), { target: { value: "half" } });
    const reads = connections.calls.filter((c) => c === "list").length;
    press(/^connections$/i);
    expect(screen.queryByRole("region", { name: /^connections$/i })).toBeNull();
    press(/^connections$/i);
    await settle();
    expect((screen.getByLabelText("Name") as HTMLInputElement).value).toBe("half");
    expect(connections.calls.filter((c) => c === "list")).toHaveLength(reads);
  });

  it("moves from an agent to that agent's tool grants and back without losing an unfinished connection", async () => {
    storage.setItem("dream-command.workspace-root", "C:/last");
    const agents = new FakeAgentsClient();
    agents.seed({ name: "writer" }, "C:/last");
    const reviewer = agents.seed({ name: "reviewer" }, "C:/last");
    const connections = new FakeConnectionsClient();
    const notion = connections.seed({ name: "notion" }, [{ name: "search", description: "Finds pages", input_schema: { type: "object" } }]);
    connections.seedStored(notion);
    const view = render(<App workspace={stands()} agents={agents} connections={connections} />);
    await showOverview(view.container);
    press(/^agents$/i);
    await settle();
    press(/configure tools for reviewer/i);
    await settle();
    expect(screen.getByRole("region", { name: /^connections$/i })).toBeTruthy();
    expect((screen.getByRole("combobox", { name: "Agent" }) as HTMLSelectElement).value).toBe(reviewer.id);
    fireEvent.click(screen.getByRole("checkbox", { name: "Allow search of notion" }));
    await settle();
    expect(connections.calls).toContain(`allow ${reviewer.id} ${notion.id} search`);
    press(/add a custom server/i);
    fireEvent.change(screen.getByLabelText("Name"), { target: { value: "unfinished" } });
    press(/back to agents/i);
    expect(screen.getByRole("region", { name: /^agents$/i })).toBeTruthy();
    press(/configure tools for reviewer/i);
    await settle();
    expect((screen.getByLabelText("Name") as HTMLInputElement).value).toBe("unfinished");
  });

  it("opens the chat of an agent in the Sessions panel: the session the agent started is the one selected", async () => {
    storage.setItem("dream-command.workspace-root", "C:/last");
    const agents = new FakeAgentsClient();
    const writer = agents.seed({ name: "writer" }, "C:/last");
    const sessions = new FakeSessionsClient();
    sessions.seed(`session-of-${writer.id}`, "idle", [{ type: "session_started", backend: "claude", cwd: "C:/last" }], { cwd: "C:/last" });
    sessions.seed("another", "idle", [{ type: "session_started", backend: "claude", cwd: "C:/elsewhere" }], { cwd: "C:/elsewhere" });
    const view = render(<App workspace={stands()} agents={agents} sessions={sessions} />);
    await showOverview(view.container);
    press(/^agents$/i);
    await settle();
    press(/chat with writer/i);
    await settle();
    expect(screen.getByRole("region", { name: /agent sessions/i })).toBeTruthy();
    expect(screen.queryByRole("region", { name: /^agents$/i })).toBeNull();
    expect(screen.getByRole("button", { name: /^sessions$/i }).getAttribute("aria-pressed")).toBe("true");
    // the chat shown is the agent's session, not the other one
    expect(screen.getByRole("log", { name: "Chat" }).textContent).toContain("Session started with claude in C:/last.");
    // the owner reads another session, then presses Chat for the same agent again: its session is the one shown again
    fireEvent.click(screen.getByRole("button", { name: /C:\/elsewhere/ }));
    await settle();
    expect(screen.getByRole("log", { name: "Chat" }).textContent).toContain("Session started with claude in C:/elsewhere.");
    press(/^agents$/i);
    await settle();
    press(/chat with writer/i);
    await settle();
    expect(screen.getByRole("log", { name: "Chat" }).textContent).toContain("Session started with claude in C:/last.");
  });

  it("starts a session in the folder the owner opens in Files next, not the one remembered", async () => {
    storage.setItem("dream-command.workspace-root", "C:/last");
    const sessions = new FakeSessionsClient();
    const view = render(<App workspace={stands()} sessions={sessions} />);
    await showOverview(view.container);
    press(/^files$/i);
    await settle();
    fireEvent.change(screen.getByRole("textbox", { name: /folder/i }), { target: { value: "C:/next" } });
    fireEvent.click(screen.getByRole("button", { name: /^open$/i }));
    await settle();
    press(/^sessions$/i);
    await settle();
    press(/individual sessions/i);
    await settle();
    press(/start session/i);
    await settle();
    expect(sessions.log("s1")[0].kind).toMatchObject({ cwd: "C:/next" });
  });

  it("cannot start a session while no folder is open, and says so", async () => {
    const sessions = new FakeSessionsClient();
    const view = render(<App workspace={stands()} sessions={sessions} />);
    await showOverview(view.container);
    press(/^sessions$/i);
    await settle();
    press(/individual sessions/i);
    await settle();
    expect((screen.getByRole("button", { name: /start session/i }) as HTMLButtonElement).disabled).toBe(true);
    expect(screen.getByText(/open a folder in files first/i)).toBeTruthy();
  });

  it("shows one panel at a time: Audit closes Tasks and the other way", async () => {
    const id = await defaultProjectId();
    const tasks = new FakeWorkOrderGraphClient({ [id]: taskGraph(id, [["a", "x"]]) });
    const audit = new FakeAuditLogClient(emptyAudit());
    const view = render(<App workspace={stands()} tasks={tasks} audit={audit} />);
    await showOverview(view.container);
    press(/^tasks$/i);
    await settle();
    openAudit();
    await settle();
    expect(screen.queryByRole("region", { name: /^work orders$/i })).toBeNull();
    expect(screen.getByRole("region", { name: /^audit log$/i })).toBeTruthy();
    press(/^tasks$/i);
    expect(screen.queryByRole("region", { name: /^audit log$/i })).toBeNull();
    expect(screen.getByRole("region", { name: /^work orders$/i })).toBeTruthy();
  });

  it("says why the audit log could not be read, in the panel, when the read fails", async () => {
    const audit = new FakeAuditLogClient(new Error("the audit log could not be read: access denied"));
    const view = render(<App workspace={stands()} audit={audit} />);
    await showOverview(view.container);
    openAudit();
    await settle();
    expect(within(screen.getByRole("region", { name: /^audit log$/i })).getByRole("alert").textContent).toContain("access denied");
  });

  it("says why the work orders could not be read, in the panel, when the read fails", async () => {
    const id = await defaultProjectId();
    const tasks = new FakeWorkOrderGraphClient({ [id]: new Error("no such table: work_order_dependencies") });
    await loadedWithTasks(tasks);
    press(/^tasks$/i);
    await settle();
    expect(within(screen.getByRole("region", { name: /^work orders$/i })).getByRole("alert").textContent).toContain("no such table: work_order_dependencies");
  });

  it("opens the Tasks panel with no project to read when Dream Studio has none", async () => {
    current.client = Object.assign(Object.create(new FixtureDreamCommandClient()), {
      getProjects: async () => ({ route: "/api/dream-command/projects", projects: [] })
    }) as DreamCommandClient;
    const tasks = new FakeWorkOrderGraphClient();
    render(<App workspace={stands()} tasks={tasks} />);
    await screen.findByText(/no projects found in dream studio/i);
    press(/^tasks$/i);
    expect(screen.getByText(/no project selected/i)).toBeTruthy();
    expect(tasks.calls).toEqual([]);
  });

  it("starts with the shared conversation as the main canvas", async () => {
    const { container } = await loaded();
    expect(open()).toBeNull();
    expect(screen.queryByText("Adapter Status")).toBeNull();
    expect(screen.queryByRole("button", { name: "Studio adapters" })).toBeNull();
    expect(screen.getByRole("region", { name: "Workspace conversations" })).toBeTruthy();
    expect((container.querySelector(".sessions-slot") as HTMLElement).hidden).toBe(false);
  });

  it("opens Files beside the conversation and closes only the Files dock", async () => {
    const { container } = await loaded();
    press(/^files$/i);
    expect(open()).not.toBeNull();
    expect((container.querySelector(".sessions-slot") as HTMLElement).hidden).toBe(false);
    expect(container.querySelector(".app-shell")?.classList.contains("has-context-panel")).toBe(true);
    expect(screen.getByRole("button", { name: /^files$/i }).getAttribute("aria-pressed")).toBe("true");
    press(/^files$/i);
    expect(screen.getByRole("button", { name: /^files$/i }).getAttribute("aria-pressed")).toBe("false");
    expect((container.querySelector(".sessions-slot") as HTMLElement).hidden).toBe(false);
    expect(container.querySelector(".app-shell")?.classList.contains("has-context-panel")).toBe(false);
  });

  it("keeps the workspace as it was when its panel is closed and opened again: the shell session survives", async () => {
    const { workspace } = await loaded();
    press(/^files$/i);
    fireEvent.click(screen.getByRole("tab", { name: /^terminal$/i }));
    await settle();
    expect(workspace.pty.spawns).toHaveLength(1);
    press(/^files$/i);
    openAudit();
    press(/^files$/i);
    await settle();
    expect(workspace.pty.spawns).toHaveLength(1);
    expect(workspace.pty.handles[0].kills).toBe(0);
    expect(screen.getByRole("tab", { name: /^terminal$/i }).getAttribute("aria-selected")).toBe("true");
  });

  it("does not start a terminal, or read a folder it remembered, until the owner opens the workspace", async () => {
    storage.setItem("dream-command.workspace-root", "C:/last");
    const { workspace } = await loaded();
    await settle();
    expect(workspace.pty.spawns).toHaveLength(0);
    expect(workspace.fs.listCalls).toHaveLength(0);
    expect(workspace.git.statusCalls).toHaveLength(0);
  });

  it("shows the Files panel at launch when that is the panel it remembered, instead of an empty pane", async () => {
    // seen in the real window: Files was pressed but nothing was drawn, because the workspace was only built when the button was pressed
    storage.setItem("dream-command.place", JSON.stringify({ mode: "command", tabs: ["command"], panel: "files" }));
    render(<App workspace={stands()} />);
    await waitFor(() => expect(screen.getByRole("textbox", { name: "Folder" })).toBeTruthy());
  });

  it("keeps the folder under one key that names no project", async () => {
    const { workspace } = await loaded();
    press(/^files$/i);
    fireEvent.change(screen.getByRole("textbox", { name: /folder/i }), { target: { value: "C:/next" } });
    fireEvent.click(screen.getByRole("button", { name: /^open$/i }));
    await settle();
    expect(storage.keys.filter((key) => key !== "dream-command.recent-folders")).toEqual(["dream-command.theme", "dream-command.place", "dream-command.workspace-root", "dream-command.thread-tabs"]);
    expect(workspace.fs.listCalls.at(-1)?.root).toBe("C:/next");
  });

  it("keeps the open file and its unsaved text when another room is clicked, because the workspace is not tied to a project", async () => {
    storage.setItem("dream-command.workspace-root", "C:/last");
    await loaded();
    press(/^files$/i);
    await settle();
    fireEvent.click(screen.getAllByRole("treeitem").find((el) => el.getAttribute("data-name") === "README.md")!);
    await settle();
    const live = () => EditorView.findFromDOM(document.querySelector(".cm-editor") as HTMLElement) as EditorView;
    const editor = document.querySelector(".cm-editor");
    act(() => {
      live().dispatch({ changes: { from: 0, insert: "UNSAVED " } });
    });
    const rooms = [...document.querySelectorAll(".room-button")] as HTMLButtonElement[];
    const other = rooms.find((room) => !room.classList.contains("is-active"))!;
    fireEvent.click(other);
    await settle();
    expect(document.querySelector(".cm-editor")).toBe(editor);
    expect(live().state.doc.toString()).toBe("UNSAVED # one\n");
  });

  it("opens the folder it remembered, and remembers the one opened next", async () => {
    storage.setItem("dream-command.workspace-root", "C:/last");
    const { workspace } = await loaded();
    press(/^files$/i);
    await settle();
    expect(workspace.fs.listCalls[0].root).toBe("C:/last");
    fireEvent.change(screen.getByRole("textbox", { name: /folder/i }), { target: { value: "C:/next" } });
    fireEvent.click(screen.getByRole("button", { name: /^open$/i }));
    await settle();
    expect(storage.getItem("dream-command.workspace-root")).toBe("C:/next");
  });

  it("works when the browser will not let it store anything", async () => {
    storage.failing = true;
    await loaded();
    press(/^files$/i);
    fireEvent.change(screen.getByRole("textbox", { name: /folder/i }), { target: { value: "C:/next" } });
    fireEvent.click(screen.getByRole("button", { name: /^open$/i }));
    await settle();
    expect(open()).not.toBeNull();
  });

  it("hides the Files dock when closed and keeps the conversation canvas", async () => {
    await loaded();
    const shell = () => document.querySelector(".app-shell") as HTMLElement;
    expect(shell().classList.contains("has-top-bar")).toBe(true);
    expect(shell().classList.contains("has-panel")).toBe(true);
    press(/^files$/i);
    expect(shell().classList.contains("has-panel")).toBe(true);
    expect((document.querySelector(".panel-slot") as HTMLElement).hidden).toBe(false);
    expect((document.querySelector(".workspace-slot") as HTMLElement).hidden).toBe(false);
    press(/^files$/i);
    expect(shell().classList.contains("has-panel")).toBe(true);
    expect((document.querySelector(".panel-slot") as HTMLElement).hidden).toBe(false);
    expect((document.querySelector(".sessions-slot") as HTMLElement).hidden).toBe(false);
    expect((document.querySelector(".workspace-slot") as HTMLElement).hidden).toBe(true);
    openAudit();
    expect((document.querySelector(".panel-slot") as HTMLElement).hidden).toBe(false);
    expect((document.querySelector(".workspace-slot") as HTMLElement).hidden).toBe(true);
  });

  it("stops watching git when the whole panel is closed or Audit is opened, on the Changes tab too", async () => {
    storage.setItem("dream-command.workspace-root", "C:/last");
    const { workspace } = await loaded();
    press(/^files$/i);
    fireEvent.click(screen.getByRole("tab", { name: /^changes$/i }));
    await settle();
    expect(workspace.git.watching).toBe(1);
    press(/^files$/i);
    await settle();
    expect(workspace.git.watching).toBe(0);
    press(/^files$/i);
    await settle();
    expect(workspace.git.watching).toBe(1);
    openAudit();
    await settle();
    expect(workspace.git.watching).toBe(0);
  });

  it("still has its top bar, and opens its panel, when Dream Studio has no project to show", async () => {
    current.client = Object.assign(Object.create(new FixtureDreamCommandClient()), {
      getProjects: async () => ({ route: "/api/dream-command/projects", projects: [] })
    }) as DreamCommandClient;
    render(<App workspace={stands()} />);
    await screen.findByText(/no projects found in dream studio/i);
    press(/^files$/i);
    expect(open()).not.toBeNull();
    openAudit();
    expect(screen.getByRole("region", { name: /^audit log$/i })).toBeTruthy();
    expect(screen.getByText(/no projects found in dream studio/i)).toBeTruthy();
  });
});
