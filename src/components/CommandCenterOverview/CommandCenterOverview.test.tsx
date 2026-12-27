// @vitest-environment jsdom
import { cleanup, fireEvent, render, screen, within } from "@testing-library/react";
import { afterEach, describe, expect, it, vi } from "vitest";
import { loadDreamCommandDashboard } from "../../api/client";
import { FixtureDreamCommandClient } from "../../api/FixtureDreamCommandClient";
import { CommandCenterOverview } from "./CommandCenterOverview";

afterEach(cleanup);

describe("CommandCenterOverview", () => {
  it("shows actual projection totals and opens existing panels and project rooms", async () => {
    const data = await loadDreamCommandDashboard(new FixtureDreamCommandClient());
    const select = vi.fn();
    const open = vi.fn();
    render(<CommandCenterOverview data={data} selectedProjectId={data.projects.projects[0].id} onSelectProject={select} onOpenPanel={open} />);
    const totals = screen.getByRole("region", { name: "Operational totals" });
    expect(within(totals).getByText("Projects").nextElementSibling?.textContent).toBe(String(data.projects.projects.length));
    expect(within(totals).getByText("Open work orders").nextElementSibling?.textContent).toBe(String(data.workOrders.workOrders.filter((work) => work.state !== "approved_placeholder").length));
    fireEvent.click(screen.getByRole("button", { name: "Open tasks" }));
    expect(open).toHaveBeenCalledWith("tasks");
    fireEvent.click(screen.getByRole("button", { name: new RegExp(data.projects.projects[1].name) }));
    expect(select).toHaveBeenCalledWith(data.projects.projects[1].id);
    expect(screen.getByText(/global commands are unavailable/i)).toBeTruthy();
  });

  it("distinguishes a failed source from a real zero and avoids fabricated agent metrics", async () => {
    const data = await loadDreamCommandDashboard(new FixtureDreamCommandClient());
    data.errors = [{ route: "approvals", message: "source unavailable" }, { route: "adapters", message: "source unavailable" }];
    data.approvals.approvals = [];
    data.adapters = [];
    render(<CommandCenterOverview data={data} selectedProjectId={data.projects.projects[0].id} onSelectProject={vi.fn()} />);
    const totals = screen.getByRole("region", { name: "Operational totals" });
    expect(within(totals).getByText("Pending or held approvals").nextElementSibling?.textContent).toBe("Unavailable");
    expect(within(totals).getByText("Online adapters").nextElementSibling?.textContent).toBe("Unavailable");
    expect(screen.getByText(/some attention sources could not be loaded/i)).toBeTruthy();
    expect(screen.queryByText(/active agents/i)).toBeNull();
    expect(screen.getByRole("button", { name: "Open agents" }).hasAttribute("disabled")).toBe(true);
  });

  it("a failed load offers retry and retry loads again", async () => {
    const data = await loadDreamCommandDashboard(new FixtureDreamCommandClient());
    data.errors = [{ route: "projects", message: "database is locked" }, { route: "work-orders", message: "database is locked" }];
    const retry = vi.fn();
    render(<CommandCenterOverview data={data} selectedProjectId={data.projects.projects[0].id} onSelectProject={vi.fn()} onRetry={retry} />);
    // the cause is said where the failure is, not only in the warning list far below
    expect(screen.getAllByText("database is locked").length).toBeGreaterThan(0);
    const retries = screen.getAllByRole("button", { name: "Retry" });
    expect(retries.length).toBeGreaterThan(0);
    fireEvent.click(retries[0]);
    expect(retry).toHaveBeenCalledTimes(1);
  });

  it("with no projects it leads with starting an agent in a folder instead of stopping at \"none\"", async () => {
    const data = await loadDreamCommandDashboard(new FixtureDreamCommandClient());
    data.projects.projects = [];
    const open = vi.fn();
    render(<CommandCenterOverview data={data} selectedProjectId="" onSelectProject={vi.fn()} onOpenPanel={open} />);
    fireEvent.click(screen.getByRole("button", { name: "Start an agent in a folder" }));
    expect(open).toHaveBeenCalledWith("agents");
  });
});
