import type { ReactNode } from "react";
import { Tabs } from "../ui";
import "./PlanWorkspace.css";

export type InsightsView = "analytics" | "studio-runs" | "audit";

const VIEWS: { id: InsightsView; label: string }[] = [
  { id: "analytics", label: "Analytics" },
  { id: "studio-runs", label: "Verified runs" },
  { id: "audit", label: "Audit log" }
];

/** The Insights page: what ran and what it cost (Analytics), what Dream Studio verified (Verified runs) and what the gate decided (Audit log), chosen with the tabs under the bar. */
export function InsightsPage({ view, shown, onViewChange, analytics, runs, audit }: { view: InsightsView; /** False while another page is open: the records are read again when Insights comes back. */ shown: boolean; onViewChange: (view: InsightsView) => void; analytics: ReactNode; runs: ReactNode; audit: ReactNode }) {
  return (
    <section className="plan-workspace" aria-label="Insights">
      <header className="plan-header">
        <Tabs label="Insights view" items={VIEWS} value={view} onChange={(id) => onViewChange(id as InsightsView)} />
      </header>
      <div className="plan-body" hidden={view !== "analytics"}>{analytics}</div>
      {shown && view === "studio-runs" ? <div className="plan-body">{runs}</div> : null}
      {shown && view === "audit" ? <div className="plan-body">{audit}</div> : null}
    </section>
  );
}
