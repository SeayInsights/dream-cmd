// @vitest-environment jsdom
import { cleanup, fireEvent, render, screen } from "@testing-library/react";
import { renderToStaticMarkup } from "react-dom/server";
import { afterEach, describe, expect, it, vi } from "vitest";
import { loadDreamCommandDashboard } from "./api/client";
import { FixtureDreamCommandClient } from "./api/FixtureDreamCommandClient";
import type { DreamCommandDashboardData, WorkOrder } from "./api/types";
import { AppView, ProjectSelector } from "./App";

const wo = (id: string, over: Partial<WorkOrder> = {}): WorkOrder => ({
  id,
  title: `Title ${id}`,
  projectId: "",
  state: "draft",
  status: "created",
  nextAction: `Action ${id}`,
  updatedAt: "2026-10-19 09:00:00",
  ...over
});

async function baseData(): Promise<DreamCommandDashboardData> {
  return loadDreamCommandDashboard(new FixtureDreamCommandClient());
}

afterEach(() => { cleanup(); vi.unstubAllGlobals(); });

describe("workspace widths", () => {
  it("resizes the project and right rails with keyboard and pointer, then restores their widths", async () => {
    const saved = new Map<string, string>();
    vi.stubGlobal("innerWidth", 1600);
    vi.stubGlobal("localStorage", { getItem: (key: string) => saved.get(key) ?? null, setItem: (key: string, value: string) => saved.set(key, value) });
    const data = await baseData();
    const props = { data, selectedId: data.projects.projects[0].id, onSelect: () => {}, topBar: <div>Top</div> };
    const first = render(<AppView {...props} />);
    const shell = first.container.querySelector(".app-shell") as HTMLElement;
    fireEvent.keyDown(screen.getByRole("separator", { name: "Resize project rail" }), { key: "ArrowRight" });
    expect(shell.style.getPropertyValue("--shell-project-width")).toBe("312px");
    const detail = screen.getByRole("separator", { name: "Resize right rail" });
    fireEvent.pointerDown(detail, { button: 0, pointerId: 1, clientX: 700 });
    fireEvent.pointerMove(detail, { pointerId: 1, clientX: 680 });
    fireEvent.pointerUp(detail, { pointerId: 1 });
    expect(shell.style.getPropertyValue("--shell-detail-width")).toBe("364px");
    first.unmount();
    const second = render(<AppView {...props} />);
    expect((second.container.querySelector(".app-shell") as HTMLElement).style.getPropertyValue("--shell-project-width")).toBe("312px");
    expect((second.container.querySelector(".app-shell") as HTMLElement).style.getPropertyValue("--shell-detail-width")).toBe("364px");
  });

  it("keeps the detail panel width separate and has no handle in Zen for a hidden project rail", async () => {
    const saved = new Map<string, string>();
    vi.stubGlobal("innerWidth", 1600);
    vi.stubGlobal("localStorage", { getItem: (key: string) => saved.get(key) ?? null, setItem: (key: string, value: string) => saved.set(key, value) });
    const data = await baseData();
    const props = { data, selectedId: data.projects.projects[0].id, onSelect: () => {}, topBar: <div>Top</div>, panel: <div>Details</div>, panelOpen: true };
    const view = render(<AppView {...props} mode="timeline" />);
    const detail = screen.getByRole("separator", { name: "Resize detail panel" });
    fireEvent.keyDown(detail, { key: "ArrowLeft" });
    expect((view.container.querySelector(".app-shell") as HTMLElement).style.getPropertyValue("--shell-detail-width")).toBe("820px");
    expect(saved.get("dream-command.detail-panel-width")).toBe("820");
    expect(saved.has("dream-command.right-rail-width")).toBe(false);
    view.rerender(<AppView {...props} mode="zen" />);
    expect(screen.queryByRole("separator", { name: "Resize project rail" })).toBeNull();
    expect(screen.getByRole("separator", { name: "Resize detail panel" })).not.toBeNull();
  });
});

describe("AppView", () => {
  it("puts a top bar above the screen and a panel in place of the operational rail, when it is given them", async () => {
    const data = await baseData();
    const project = data.projects.projects[0];
    const html = renderToStaticMarkup(
      <AppView data={data} selectedId={project.id} onSelect={() => {}} topBar={<div id="the-top-bar" />} panel={<div id="the-panel" />} />
    );
    expect(html).toContain('id="the-top-bar"');
    expect(html).toContain('id="the-panel"');
    expect(html).not.toContain("Latest open work");
    expect(html.indexOf("the-top-bar")).toBeLessThan(html.indexOf("left-rail"));
    expect(html).toContain("has-panel");
  });

  it("with no project, shows the notice in its own place beside the top bar and panel, and the bare notice when given neither", async () => {
    const data = await baseData();
    data.projects.projects = [];
    const bare = renderToStaticMarkup(<AppView data={data} selectedId="" onSelect={() => {}} />);
    expect(bare).toContain("No projects found in Dream Studio.");
    expect(bare).not.toContain("app-shell");
    const closed = renderToStaticMarkup(
      <AppView data={data} selectedId="" onSelect={() => {}} topBar={<div id="the-top-bar" />} panel={<div id="the-panel" />} panelOpen={false} />
    );
    expect(closed).toContain('class="app-shell mode-command no-project has-top-bar"');
    expect(closed).toContain('class="empty-centre"');
    expect(closed).toContain("No projects found in Dream Studio.");
    expect(closed).not.toContain("has-panel");
    expect(closed).toMatch(/<aside class="panel-slot"[^>]* hidden=""/);
    const open = renderToStaticMarkup(
      <AppView data={data} selectedId="" onSelect={() => {}} topBar={<div id="the-top-bar" />} panel={<div id="the-panel" />} panelOpen />
    );
    expect(open).toContain('class="app-shell mode-command no-project has-top-bar has-panel"');
    expect(open).not.toMatch(/<aside class="panel-slot"[^>]* hidden=""/);
    expect(open.indexOf("the-top-bar")).toBeLessThan(open.indexOf("empty-centre"));
    expect(open.indexOf("empty-centre")).toBeLessThan(open.indexOf("the-panel"));
  });

  it("keeps the operational rail, and adds no top bar, when it is given neither", async () => {
    const data = await baseData();
    const html = renderToStaticMarkup(<AppView data={data} selectedId={data.projects.projects[0].id} onSelect={() => {}} />);
    expect(html).toContain("Latest open work");
    expect(html).not.toContain("has-panel");
    expect(html).not.toContain("has-top-bar");
  });

  it("shows only the selected project's open work orders in the room queue", async () => {
    const data = await baseData();
    const project = data.projects.projects[0];
    data.workOrders.workOrders = [
      wo("open1", { projectId: project.id }),
      wo("closed1", { projectId: project.id, state: "approved_placeholder" }),
      wo("other1", { projectId: "someone-else" })
    ];
    const html = renderToStaticMarkup(<AppView data={data} selectedId={project.id} onSelect={() => {}} />);
    const roomQueue = html.split('<div class="queue-list">')[1]?.split("</section>")[0] ?? "";
    expect(roomQueue).toContain("Title open1");
    expect(roomQueue).not.toContain("Title closed1");
    expect(roomQueue).not.toContain("Title other1");
  });

  it("labels the right rail as the latest open work, with its state, not as a next action", async () => {
    const data = await baseData();
    const project = data.projects.projects[0];
    data.workOrders.workOrders = [wo("latest", { projectId: project.id, state: "ready_for_review", status: "ci_issues" })];
    const html = renderToStaticMarkup(<AppView data={data} selectedId={project.id} onSelect={() => {}} />);
    expect(html).toContain("Latest open work");
    expect(html).not.toContain("Next Action");
    expect(html).toContain("Title latest");
    expect(html).toContain("ci_issues");
    expect(html).not.toContain("ready_for_review");
  });

  it("falls back to the first project when the selected id matches nothing", async () => {
    const data = await baseData();
    const first = data.projects.projects[0];
    const html = renderToStaticMarkup(<AppView data={data} selectedId="" onSelect={() => {}} />);
    expect(html).toContain(first.name);
  });

  it("says there are no projects instead of crashing, and lists the route errors", async () => {
    const data = await baseData();
    data.projects.projects = [];
    data.errors = [{ route: "projects", message: "no such table: business_projects" }];
    const html = renderToStaticMarkup(<AppView data={data} selectedId="" onSelect={() => {}} />);
    expect(html).toContain("No projects found in Dream Studio.");
    expect(html).toContain("no such table: business_projects");
  });

  it("shows a banner for route errors on the normal screen", async () => {
    const data = await baseData();
    data.errors = [{ route: "evidence", message: "boom" }];
    const html = renderToStaticMarkup(
      <AppView data={data} selectedId={data.projects.projects[0].id} onSelect={() => {}} />
    );
    expect(html).toContain("Some Dream Studio data could not be loaded");
    expect(html).toContain("boom");
  });

  it("says approvals are empty only when the route succeeded, and that it failed when it did not", async () => {
    const ok = await baseData();
    ok.approvals.approvals = [];
    const id = ok.projects.projects[0].id;
    expect(renderToStaticMarkup(<AppView data={ok} selectedId={id} onSelect={() => {}} />)).toContain(
      "No approval requests recorded in Dream Studio."
    );

    const failed = await baseData();
    failed.approvals.approvals = [];
    failed.errors = [{ route: "approvals", message: "boom" }];
    const html = renderToStaticMarkup(<AppView data={failed} selectedId={id} onSelect={() => {}} />);
    expect(html).not.toContain("No approval requests recorded in Dream Studio.");
    expect(html).toContain("Could not load approvals");
  });

  it("shows each freshness signal's age when it has one", async () => {
    const data = await baseData();
    data.freshness.freshness = [
      { id: "f", label: "Last session handoff", state: "fresh", age: "2026-10-19T13:24:13Z", source: "raw_handoffs", projectId: "*" }
    ];
    const html = renderToStaticMarkup(
      <AppView data={data} selectedId={data.projects.projects[0].id} onSelect={() => {}} />
    );
    expect(html).toContain("2026-10-19T13:24:13Z");
  });

  it("lists open work in every state, not only drafts", async () => {
    const data = await baseData();
    const project = data.projects.projects[0];
    data.workOrders.workOrders = [
      wo("a", { projectId: project.id, state: "draft" }),
      wo("b", { projectId: project.id, state: "ready_for_review" }),
      wo("c", { projectId: project.id, state: "blocked" })
    ];
    const html = renderToStaticMarkup(<AppView data={data} selectedId={project.id} onSelect={() => {}} />);
    for (const id of ["a", "b", "c"]) expect(html).toContain(`Title ${id}`);
  });

  it("filters evidence to the selected project", async () => {
    const data = await baseData();
    const project = data.projects.projects[0];
    data.evidence.evidence = [
      { id: "e1", title: "Mine", projectId: project.id, kind: "handoff", status: "available", summary: "", capturedAt: "x" },
      { id: "e2", title: "Theirs", projectId: "someone-else", kind: "handoff", status: "available", summary: "", capturedAt: "x" }
    ];
    const html = renderToStaticMarkup(<AppView data={data} selectedId={project.id} onSelect={() => {}} />);
    expect(html).toContain("Mine");
    expect(html).not.toContain("Theirs");
  });

  it("says how many open work orders are not shown", async () => {
    const data = await baseData();
    const project = data.projects.projects[0];
    data.workOrders.workOrders = Array.from({ length: 30 }, (_, i) => wo(`w${i}`, { projectId: project.id }));
    const html = renderToStaticMarkup(<AppView data={data} selectedId={project.id} onSelect={() => {}} />);
    expect(html).toContain("+5 more open work orders not shown.");
  });

  it("shows capabilities, freshness and posture exactly as given", async () => {
    const data = await baseData();
    const project = data.projects.projects[0];
    data.projects.projects[0] = { ...project, posture: "blocked" };
    data.projects.projects[1] = { ...data.projects.projects[1], posture: "nominal" };
    data.projects.projects[2] = { ...data.projects.projects[2], posture: "unknown" };
    data.capabilities.capabilities = [{ id: "c", name: "Zed:Specific", frame: "Observe", status: "disabled", summary: "" }];
    data.freshness.freshness = [{ id: "f", label: "Odd Label", state: "stale", age: "", source: "src-x", projectId: "*" }];
    const html = renderToStaticMarkup(<AppView data={data} selectedId={project.id} onSelect={() => {}} />);
    expect(html).toContain("<strong>Zed:Specific</strong><small>disabled</small>");
    expect(html).toContain("Odd Label");
    expect(html).toContain("state-stale");
    expect(html).toContain("src-x");
    expect(html).toContain("state state-blocked");
    expect(html).toContain("state state-nominal");
    expect(html).toContain("state state-unknown");
  });

  it("shows the selected project, not just the first", async () => {
    const data = await baseData();
    const second = data.projects.projects[1];
    const html = renderToStaticMarkup(<AppView data={data} selectedId={second.id} onSelect={() => {}} />);
    expect(html).toContain(`<h2>${second.name}</h2>`);
  });

  it("calls onSelect with the project's id when its room is clicked", async () => {
    const data = await baseData();
    const projects = data.projects.projects;
    const calls: string[] = [];
    const tree = ProjectSelector({ projects, selectedId: "", onSelect: (id: string) => calls.push(id) });

    const buttons: Array<{ props: { onClick: () => void } }> = [];
    const walk = (node: unknown): void => {
      if (Array.isArray(node)) return node.forEach(walk);
      if (node === null || typeof node !== "object") return;
      const element = node as { type?: unknown; props?: { children?: unknown; onClick?: () => void } };
      if (element.type === "button") buttons.push(element as { props: { onClick: () => void } });
      walk(element.props?.children);
    };
    walk(tree);

    expect(buttons).toHaveLength(projects.length);
    buttons.forEach((button) => button.props.onClick());
    expect(calls).toEqual(projects.map((project) => project.id));
  });

  it("shows each open work order's recorded next-action text, including a block reason", async () => {
    const data = await baseData();
    const project = data.projects.projects[0];
    data.workOrders.workOrders = [
      wo("blocked1", { projectId: project.id, state: "blocked", status: "blocked", nextAction: "Blocked: waiting on review" })
    ];
    const html = renderToStaticMarkup(<AppView data={data} selectedId={project.id} onSelect={() => {}} />);
    expect(html).toContain("Blocked: waiting on review");
  });

  it("lists every adapter by name", async () => {
    const data = await baseData();
    data.adapters = [
      { id: "a1", name: "Adapter Alpha", state: "unknown", scope: "s1", note: "" },
      { id: "a2", name: "Adapter Beta", state: "offline", scope: "s2", note: "" }
    ];
    const html = renderToStaticMarkup(
      <AppView data={data} selectedId={data.projects.projects[0].id} onSelect={() => {}} />
    );
    expect(html).toContain("Adapter Alpha");
    expect(html).toContain("Adapter Beta");
  });

  it("shows the authority mode and the data mode it was given", async () => {
    const data = await baseData();
    data.status.authority.mode = "read_only";
    data.status.operator.dataMode = "tauri";
    const html = renderToStaticMarkup(
      <AppView data={data} selectedId={data.projects.projects[0].id} onSelect={() => {}} />
    );
    expect(html).toContain(">read_only<");
    expect(html).not.toContain("read_write");
    expect(html).toContain("mode: tauri");
    data.status.operator.dataMode = "api";
    expect(
      renderToStaticMarkup(<AppView data={data} selectedId={data.projects.projects[0].id} onSelect={() => {}} />)
    ).toContain("mode: api");
  });

  it("shows telemetry for the selected project and the global signals, not another project's", async () => {
    const data = await baseData();
    const [first, second] = data.projects.projects;
    data.freshness.freshness = [
      { id: "h1", label: "First handoff", state: "fresh", age: "", source: "raw_handoffs", projectId: first.id },
      { id: "h2", label: "Second handoff", state: "stale", age: "", source: "raw_handoffs", projectId: second.id },
      { id: "g", label: "Global count", state: "unknown", age: "", source: "reg_gotchas", projectId: "*" }
    ];
    const html = renderToStaticMarkup(<AppView data={data} selectedId={first.id} onSelect={() => {}} />);
    expect(html).toContain("First handoff");
    expect(html).toContain("Global count");
    expect(html).not.toContain("Second handoff");
  });

  it("shows the project's signals, the atlas nodes, evidence summaries, the latest work's time and approval rows", async () => {
    const data = await baseData();
    const project = data.projects.projects[0];
    data.projects.projects[0] = { ...project, signals: ["Signal Zero", "Signal One"] };
    data.contractAtlas.nodes = [
      { id: "n1", label: "Atlas Node One", kind: "adapter", state: "placeholder" },
      { id: "n2", label: "Atlas Node Two", kind: "adapter", state: "projected" }
    ];
    data.evidence.evidence = [
      { id: "e", title: "Ev", projectId: project.id, kind: "handoff", status: "available", summary: "Summary Text Here", capturedAt: "x" }
    ];
    data.workOrders.workOrders = [wo("u", { projectId: project.id, updatedAt: "2026-10-19 09:30:00", status: "in_review" })];
    data.approvals.approvals = [
      { id: "ap", workOrderId: "u", title: "Approval Row Title", state: "pending", risk: "unknown", note: "" }
    ];
    const html = renderToStaticMarkup(<AppView data={data} selectedId={project.id} onSelect={() => {}} />);
    for (const text of ["Signal Zero", "Signal One", "Atlas Node One", "Atlas Node Two", "Summary Text Here", "2026-10-19 09:30:00", "Approval Row Title"]) {
      expect(html, text).toContain(text);
    }
  });

  it("uses the selected project everywhere, not the first one", async () => {
    const data = await baseData();
    const [first, second] = data.projects.projects;
    data.projects.projects[0] = { ...first, posture: "nominal", signals: ["First signal"] };
    data.projects.projects[1] = { ...second, posture: "blocked", signals: ["Second signal"] };
    data.workOrders.workOrders = [
      wo("w1", { projectId: first.id, title: "First room work" }),
      wo("w2", { projectId: second.id, title: "Second room work", status: "ci_issues", updatedAt: "2026-10-19 11:00:00" })
    ];
    data.evidence.evidence = [
      { id: "e1", title: "First evidence", projectId: first.id, kind: "handoff", status: "available", summary: "", capturedAt: "x" },
      { id: "e2", title: "Second evidence", projectId: second.id, kind: "handoff", status: "available", summary: "", capturedAt: "x" }
    ];
    data.freshness.freshness = [
      { id: "f1", label: "First telemetry", state: "fresh", age: "", source: "s", projectId: first.id },
      { id: "f2", label: "Second telemetry", state: "stale", age: "", source: "s", projectId: second.id }
    ];

    const html = renderToStaticMarkup(<AppView data={data} selectedId={second.id} onSelect={() => {}} />);

    for (const present of ["Second room work", "Second evidence", "Second telemetry", "Second signal", "ci_issues"]) {
      expect(html, present).toContain(present);
    }
    const selectedRoom = html.split('<section class="hero-strip">')[1] ?? "";
    for (const absent of ["First room work", "First evidence", "First telemetry", "First signal"]) {
      expect(selectedRoom, absent).not.toContain(absent);
    }
    expect(html).toContain(`<h2>${second.name}</h2>`);
    expect(html).toContain('class="state state-blocked">blocked</span>');
    expect(selectedRoom).not.toContain('class="state state-nominal">nominal</span>');
  });

  it("shows the time the status route reports, not the current time", async () => {
    const data = await baseData();
    data.status.generatedAt = "2001-02-03T04:05:06Z";
    const html = renderToStaticMarkup(
      <AppView data={data} selectedId={data.projects.projects[0].id} onSelect={() => {}} />
    );
    expect(html).toContain(`generated: ${new Date("2001-02-03T04:05:06Z").toLocaleString()}`);
  });

  it("shows no telemetry row for a signal that belongs to no project", async () => {
    const data = await baseData();
    data.freshness.freshness = [
      { id: "orphan", label: "Orphan handoff", state: "fresh", age: "", source: "raw_handoffs", projectId: "" },
      { id: "elsewhere", label: "Elsewhere handoff", state: "fresh", age: "", source: "raw_handoffs", projectId: "no-such-project" }
    ];
    const html = renderToStaticMarkup(
      <AppView data={data} selectedId={data.projects.projects[0].id} onSelect={() => {}} />
    );
    expect(html).not.toContain("Orphan handoff");
    expect(html).not.toContain("Elsewhere handoff");
  });

  it("says exactly one open work order is hidden when there are 26", async () => {
    const data = await baseData();
    const project = data.projects.projects[0];
    data.workOrders.workOrders = Array.from({ length: 26 }, (_, i) => wo(`o${i}`, { projectId: project.id }));
    const html = renderToStaticMarkup(<AppView data={data} selectedId={project.id} onSelect={() => {}} />);
    expect(html).toContain("+1 more open work orders not shown.");
    data.workOrders.workOrders = data.workOrders.workOrders.slice(0, 25);
    expect(renderToStaticMarkup(<AppView data={data} selectedId={project.id} onSelect={() => {}} />)).not.toContain("more open work orders");
  });

  it("falls back to the first project when the selection matches nothing, by name", async () => {
    const data = await baseData();
    data.projects.projects[0] = { ...data.projects.projects[0], name: "Zed First Project" };
    const html = renderToStaticMarkup(<AppView data={data} selectedId="no-such-id" onSelect={() => {}} />);
    expect(html).toContain("<h2>Zed First Project</h2>");
  });
});
