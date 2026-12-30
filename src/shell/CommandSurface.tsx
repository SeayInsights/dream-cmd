import { Activity, Bot, Lock, Radar, Route, Sparkles } from "lucide-react";
import type { Capability, DreamCommandDashboardData, DreamProject } from "../api/types";
import { latestOpenWork } from "../api/nextAction";
import { postureClass } from "./ProjectSelector";
import { CommandCenterOverview } from "../components/CommandCenterOverview/CommandCenterOverview";
import { CommandInput } from "../components/CommandInput";
import type { PanelId, Place } from "../components/TopBar";
import { Button } from "../ui";

function frameIcon(frame: Capability["frame"]) {
  if (frame === "Observe") return <Radar size={16} aria-hidden="true" />;
  if (frame === "Assist") return <Sparkles size={16} aria-hidden="true" />;
  return <Route size={16} aria-hidden="true" />;
}

/** The Overview: the open project in a line, then what needs attention, how every project stands and what changed. The data-source map is in Insights. */
export function CommandSurface({
  data,
  selectedProject,
  onSelectProject,
  onOpenPanel,
  onGo,
  liveSessions,
  onRetry,
  embedded = false
}: {
  data: DreamCommandDashboardData;
  selectedProject: DreamProject;
  onSelectProject: (id: string) => void;
  onOpenPanel?: (panel: PanelId) => void;
  onGo?: (place: Place) => void;
  /** Sessions running now, for the card that opens Messages. */
  liveSessions?: number;
  /** Reads the dashboard again. */
  onRetry?: () => void;
  embedded?: boolean;
}) {
  const Surface = embedded ? "section" : "main";
  return (
    <Surface className="command-surface" aria-label={embedded ? "Workspace overview" : undefined}>
      <section className="hero-strip">
        <div>
          <span className="eyebrow">Open project</span>
          <h2>{selectedProject.name}</h2>
          <p>{selectedProject.summary}</p>
        </div>
        <span className={postureClass(selectedProject.posture)}>{selectedProject.posture}</span>
      </section>
      <CommandCenterOverview data={data} selectedProjectId={selectedProject.id} onSelectProject={onSelectProject} onOpenPanel={onOpenPanel} onGo={onGo} liveSessions={liveSessions} onRetry={onRetry} />
      {data.errors.length > 0 && (
        <section className="load-errors" role="alert">
          <strong>Some Dream Studio data could not be loaded</strong>
          <ul>
            {data.errors.map((routeError) => (
              <li key={routeError.route}>
                <code>{routeError.route}</code>: {routeError.message}
              </li>
            ))}
          </ul>
          {onRetry ? <Button onClick={onRetry}>Retry</Button> : null}
        </section>
      )}
    </Surface>
  );
}

export function RightRail({ data, selectedProject }: { data: DreamCommandDashboardData; selectedProject: DreamProject }) {
  const latest = latestOpenWork(data.workOrders.workOrders, selectedProject.id);
  const approvalsFailed = data.errors.some((routeError) => routeError.route === "approvals");
  return (
    <aside className="right-rail" aria-label="Operational rail">
      <section className="side-panel">
        <div className="panel-heading">
          <span className="section-label">Latest open work</span>
          <Activity size={18} aria-hidden="true" />
        </div>
        {latest ? (
          <>
            <strong>{latest.title}</strong>
            <p>
              {latest.status} · updated {latest.updatedAt}
            </p>
          </>
        ) : (
          <p>No open work orders for {selectedProject.name}.</p>
        )}
      </section>

      <section className="side-panel">
        <div className="panel-heading">
          <span className="section-label">Capabilities</span>
          <Bot size={18} aria-hidden="true" />
        </div>
        <div className="capability-list">
          {data.capabilities.capabilities.map((capability) => (
            <div className="capability-row" key={capability.id}>
              {frameIcon(capability.frame)}
              <div>
                <strong>{capability.name}</strong>
                <small>{capability.status}</small>
              </div>
            </div>
          ))}
        </div>
      </section>

      <section className="side-panel">
        <div className="panel-heading">
          <span className="section-label">Approvals</span>
          <Lock size={18} aria-hidden="true" />
        </div>
        <div className="approval-list">
          {approvalsFailed && <p className="status-empty">Could not load approvals.</p>}
          {!approvalsFailed && data.approvals.approvals.length === 0 && (
            <p className="status-empty">No approval requests recorded in Dream Studio.</p>
          )}
          {data.approvals.approvals.map((approval) => (
            <div className="approval-row" key={approval.id}>
              <strong>{approval.title}</strong>
              <span>{approval.state}</span>
            </div>
          ))}
        </div>
      </section>
    </aside>
  );
}

export function CommandBar({ data, draft, onDraftChange, onContinue, onOpenConversation }: { data: DreamCommandDashboardData; draft?: string; onDraftChange?: (draft: string) => void; onContinue?: () => void; onOpenConversation?: () => void }) {
  return (
    <footer className="command-bar">
      <span className="command-meta">{data.status.operator.environmentName}</span>
      <span className="command-meta">mode: {data.status.operator.dataMode}</span>
      <span className="command-meta">generated: {new Date(data.status.generatedAt).toLocaleString()}</span>
      {onOpenConversation ? <Button onClick={onOpenConversation}>Open agent conversation</Button> : null}
      {onDraftChange && onContinue ? <CommandInput draft={draft ?? ""} onDraftChange={onDraftChange} onContinue={onContinue} /> : null}
    </footer>
  );
}

