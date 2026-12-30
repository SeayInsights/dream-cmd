import { CircleDashed, Gauge, GitBranch } from "lucide-react";
import type { DreamCommandDashboardData, DreamProject } from "../api/types";
import { postureClass } from "./ProjectSelector";

/** What Dream Command reads from Dream Studio and how fresh each source is: the part of the old Overview that is for checking the plumbing, kept as a tab of Insights. */
export function DataSources({ data, selectedProject }: { data: DreamCommandDashboardData; selectedProject: DreamProject | null }) {
  return (
    <div className="surface-grid data-sources">
      <div className="panel">
        <div className="panel-heading">
          <span className="section-label">Telemetry</span>
          <Gauge size={18} aria-hidden="true" />
        </div>
        <div className="freshness-list">
          {data.freshness.freshness
            .filter((signal) => signal.projectId === "*" || signal.projectId === selectedProject?.id)
            .map((signal) => (
              <div className="freshness-row" key={signal.id}>
                <div>
                  <strong>{signal.label}</strong>
                  <small>
                    {signal.source}
                    {signal.age ? ` · ${signal.age}` : ""}
                  </small>
                </div>
                <span className={postureClass(signal.state)}>{signal.state}</span>
              </div>
            ))}
        </div>
      </div>

      <div className="panel wide atlas-panel">
        <div className="panel-heading">
          <div>
            <span className="section-label">Data sources</span>
            <h3>What Dream Command reads from Dream Studio</h3>
          </div>
          <GitBranch size={18} aria-hidden="true" />
        </div>
        <div className="atlas-map">
          {data.contractAtlas.nodes.map((node) => (
            <div className={`atlas-node node-${node.state}`} key={node.id}>
              <CircleDashed size={15} aria-hidden="true" />
              <strong>{node.label}</strong>
              <small>{node.kind}</small>
            </div>
          ))}
        </div>
        <div className="edge-strip">
          {data.contractAtlas.edges.slice(0, 4).map((edge) => (
            <span key={`${edge.from}-${edge.to}-${edge.label}`}>{edge.label}</span>
          ))}
        </div>
      </div>
    </div>
  );
}
