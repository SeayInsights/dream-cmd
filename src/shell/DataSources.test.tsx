import { renderToStaticMarkup } from "react-dom/server";
import { describe, expect, it } from "vitest";
import { FixtureDreamCommandClient } from "../api/FixtureDreamCommandClient";
import { loadDreamCommandDashboard } from "../api/client";
import { DataSources } from "./DataSources";

describe("DataSources", () => {
  it("shows telemetry for the selected project and the global signals, not another project's or an orphan's", async () => {
    const data = await loadDreamCommandDashboard(new FixtureDreamCommandClient());
    const [first, second] = data.projects.projects;
    data.freshness.freshness = [
      { id: "h1", label: "First handoff", state: "fresh", age: "2026-10-19T13:24:13Z", source: "raw_handoffs", projectId: first.id },
      { id: "h2", label: "Second handoff", state: "stale", age: "", source: "raw_handoffs", projectId: second.id },
      { id: "g", label: "Global count", state: "unknown", age: "", source: "reg_gotchas", projectId: "*" },
      { id: "o", label: "Orphan handoff", state: "fresh", age: "", source: "raw_handoffs", projectId: "no-such-project" }
    ];
    const html = renderToStaticMarkup(<DataSources data={data} selectedProject={first} />);
    expect(html).toContain("First handoff");
    expect(html).toContain("2026-10-19T13:24:13Z");
    expect(html).toContain("Global count");
    expect(html).not.toContain("Second handoff");
    expect(html).not.toContain("Orphan handoff");
  });
});
