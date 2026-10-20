import { renderToStaticMarkup } from "react-dom/server";
import { describe, expect, it } from "vitest";
import { loadDreamCommandDashboard } from "./api/client";
import { FixtureDreamCommandClient } from "./api/FixtureDreamCommandClient";
import type { DreamCommandDashboardData, WorkOrder } from "./api/types";
import { AppView } from "./App";

const wo = (id: string, over: Partial<WorkOrder> = {}): WorkOrder => ({
  id,
  title: `Title ${id}`,
  projectId: "",
  state: "draft",
  nextAction: `Action ${id}`,
  updatedAt: "2026-10-19 09:00:00",
  ...over
});

async function baseData(): Promise<DreamCommandDashboardData> {
  return loadDreamCommandDashboard(new FixtureDreamCommandClient());
}

describe("AppView", () => {
  it("shows only the selected project's open work orders in the room queue", async () => {
    const data = await baseData();
    const project = data.projects.projects[0];
    data.workOrders.workOrders = [
      wo("open1", { projectId: project.id }),
      wo("closed1", { projectId: project.id, state: "approved_placeholder" }),
      wo("other1", { projectId: "someone-else" })
    ];
    const html = renderToStaticMarkup(<AppView data={data} selectedId={project.id} onSelect={() => {}} />);
    expect(html).toContain("Title open1");
    expect(html).not.toContain("Title closed1");
    expect(html).not.toContain("Title other1");
  });

  it("labels the right rail as the latest open work, with its state, not as a next action", async () => {
    const data = await baseData();
    const project = data.projects.projects[0];
    data.workOrders.workOrders = [wo("latest", { projectId: project.id, state: "ready_for_review" })];
    const html = renderToStaticMarkup(<AppView data={data} selectedId={project.id} onSelect={() => {}} />);
    expect(html).toContain("Latest open work");
    expect(html).not.toContain("Next Action");
    expect(html).toContain("Title latest");
    expect(html).toContain("ready_for_review");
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
      { id: "f", label: "Last session handoff", state: "fresh", age: "2026-10-19T13:24:13Z", source: "raw_handoffs" }
    ];
    const html = renderToStaticMarkup(
      <AppView data={data} selectedId={data.projects.projects[0].id} onSelect={() => {}} />
    );
    expect(html).toContain("2026-10-19T13:24:13Z");
  });
});
