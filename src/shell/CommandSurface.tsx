import { Activity, Archive, Bot, CheckCircle2, CircleDashed, ClipboardCheck, FileSearch, Gauge, GitBranch, Lock, Radar, Route, ShieldCheck, Sparkles } from "lucide-react";
import type { Capability, DreamCommandDashboardData, DreamProject } from "../api/types";
import { latestOpenWork } from "../api/nextAction";
import { roomQueue } from "../api/roomQueue";
import { postureClass } from "./ProjectSelector";
import { CommandCenterOverview } from "../components/CommandCenterOverview/CommandCenterOverview";
import { CommandInput } from "../components/CommandInput";
import type { PanelId } from "../components/TopBar";

function frameIcon(frame: Capability["frame"]) {
  if (frame === "Observe") return <Radar size={16} aria-hidden="true" />;
  if (frame === "Assist") return <Sparkles size={16} aria-hidden="true" />;
  return <Route size={16} aria-hidden="true" />;
}

export function CommandSurface({
  data,
  selectedProject,
  onSelectProject,
  onOpenPanel,
  onRetry,
  embedded = false
}: {
  data: DreamCommandDashboardData;
  selectedProject: DreamProject;
  onSelectProject: (id: string) => void;
  onOpenPanel?: (panel: PanelId) => void;
  /** Reads the dashboard again. */
  onRetry?: () => void;
  embedded?: boolean;
}) {
  const queue = roomQueue(data.workOrders.workOrders, selectedProject.id);
  const projectEvidence = data.evidence.evidence.filter((item) => item.projectId === selectedProject.id);

  const Surface = embedded ? "section" : "main";
  return (
    <Surface className="command-surface" aria-label={embedded ? "Workspace overview" : undefined}>
      <CommandCenterOverview data={data} selectedProjectId={selectedProject.id} onSelectProject={onSelectProject} onOpenPanel={onOpenPanel} onRetry={onRetry} />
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
          {onRetry ? <button type="button" onClick={onRetry}>Retry</button> : null}
        </section>
      )}

      {onOpenPanel ? (
        <section className="start-strip" aria-label="Get started">
          <span>Start here</span>
          <button type="button" onClick={() => onOpenPanel("sessions")}>Chat</button>
          <button type="button" onClick={() => onOpenPanel("agents")}>Create an agent</button>
        </section>
      ) : null}

      <section className="hero-strip">
        <div>
          <span className="eyebrow">{data.status.authority.mode}</span>
          <h2>{selectedProject.name}</h2>
          <p>{selectedProject.summary}</p>
        </div>
        <div className="authority-chip">
          <ShieldCheck size={18} aria-hidden="true" />
          <span>{data.status.authority.canonicalSource}</span>
        </div>
      </section>

      <section className="surface-grid">
        <div className="panel wide">
          <div className="panel-heading">
            <div>
              <span className="section-label">Command Surface</span>
              <h3>{selectedProject.phase}</h3>
            </div>
            <span className={postureClass(selectedProject.posture)}>{selectedProject.posture}</span>
          </div>
          <div className="signal-grid">
            {selectedProject.signals.map((signal) => (
              <div className="signal-tile" key={signal}>
                <CheckCircle2 size={17} aria-hidden="true" />
                <span>{signal}</span>
              </div>
            ))}
          </div>
        </div>

        <details className="advanced-details">
          <summary>Advanced</summary>
          <div className="surface-grid">
        <div className="panel">
          <div className="panel-heading">
            <span className="section-label">Telemetry</span>
            <Gauge size={18} aria-hidden="true" />
          </div>
          <div className="freshness-list">
            {data.freshness.freshness
              .filter((signal) => signal.projectId === "*" || signal.projectId === selectedProject.id)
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

        <ContractAtlas data={data} />
          </div>
        </details>

        <div className="panel">
          <div className="panel-heading">
            <span className="section-label">Room Queue</span>
            <ClipboardCheck size={18} aria-hidden="true" />
          </div>
          {queue.items.length > 0 ? (
            <div className="queue-list">
              {queue.items.map((workOrder) => (
                <div className="queue-row" key={workOrder.id}>
                  <strong>{workOrder.title}</strong>
                  <span>{workOrder.nextAction}</span>
                </div>
              ))}
              {queue.hidden > 0 && <div className="empty-state">+{queue.hidden} more open work orders not shown.</div>}
            </div>
          ) : (
            <div className="empty-state">No open work orders for this room.</div>
          )}
        </div>

        <div className="panel">
          <div className="panel-heading">
            <span className="section-label">Evidence</span>
            <Archive size={18} aria-hidden="true" />
          </div>
          {projectEvidence.length > 0 ? (
            <div className="evidence-list">
              {projectEvidence.map((item) => (
                <div className="evidence-row" key={item.id}>
                  <FileSearch size={18} aria-hidden="true" />
                  <div>
                    <strong>{item.title}</strong>
                    <small>{item.summary}</small>
                  </div>
                </div>
              ))}
            </div>
          ) : (
            <div className="empty-state">No handoffs recorded for this project.</div>
          )}
        </div>
      </section>
    </Surface>
  );
}

function ContractAtlas({ data }: { data: DreamCommandDashboardData }) {
  return (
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
      {onOpenConversation ? <button type="button" onClick={onOpenConversation}>Open agent conversation</button> : null}
      {onDraftChange && onContinue ? <CommandInput draft={draft ?? ""} onDraftChange={onDraftChange} onContinue={onContinue} /> : null}
    </footer>
  );
}

