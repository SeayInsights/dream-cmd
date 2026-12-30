import type { ReactNode } from "react";
import { newestFirst } from "../../api/time";
import type { DreamCommandDashboardData } from "../../api/types";
import { EmptyState } from "../../shell/EmptyState";
import type { PanelId, Place } from "../TopBar";
import "./CommandCenterOverview.css";

interface Props {
  data: DreamCommandDashboardData;
  selectedProjectId: string;
  onSelectProject: (id: string) => void;
  /** Opens a tab of the side panel. With it, the approval and adapter cards and the rows under them open the page they come from. */
  onOpenPanel?: (panel: PanelId) => void;
  /** Opens a page of the top bar. */
  onGo?: (place: Place) => void;
  /** Sessions running now. Absent leaves the card out. */
  liveSessions?: number;
  /** Reads the dashboard again; offered beside every failed source. */
  onRetry?: () => void;
}

/** A card that opens the page it comes from, or a plain one where nothing can be opened. */
function Card({ className, open, label, children }: { className: string; open?: () => void; label: string; children: ReactNode }) {
  return open ? <button type="button" className={`${className} is-link`} onClick={open} aria-label={label} title={label}>{children}</button> : <div className={className}>{children}</div>;
}

/** What needs the owner, how each project stands and what changed lately, with every card opening the page it comes from. */
export function CommandCenterOverview({ data, selectedProjectId, onSelectProject, onOpenPanel, onGo, liveSessions, onRetry }: Props) {
  const toPlan = onGo ? () => onGo("plan") : undefined;
  const toMessages = onGo ? () => onGo("messages") : undefined;
  const toGate = onOpenPanel ? () => onOpenPanel("gate") : undefined;
  const toConnections = onOpenPanel ? () => onOpenPanel("connections") : undefined;
  const failed = (route: string) => data.errors.some((error) => error.route === route);
  const cause = (...routes: string[]) => routes.map((route) => data.errors.find((error) => error.route === route)?.message).find(Boolean);
  const retry = onRetry ? { label: "Retry", onClick: onRetry } : undefined;
  const openWork = data.workOrders.workOrders.filter((work) => work.state !== "approved_placeholder");
  const blocked = openWork.filter((work) => work.state === "blocked");
  const approvals = data.approvals.approvals.filter((approval) => approval.state === "pending" || approval.state === "held");
  const hiddenAttention = Math.max(0, blocked.length - 4) + Math.max(0, approvals.length - 4);
  const recent = [...openWork].sort((a, b) => newestFirst(a.updatedAt, b.updatedAt)).slice(0, 5);
  const onlineAdapters = data.adapters.filter((adapter) => adapter.state === "online").length;
  const projects = data.projects.projects;
  const openCount = (projectId: string) => openWork.filter((work) => work.projectId === projectId).length;

  return (
    <section className="command-overview" aria-label="Overview">
      <div className="command-overview-metrics" role="region" aria-label="Operational totals">
        <Card className="command-overview-metric" open={toPlan} label="Open the Plan page"><span>Open work orders</span><strong>{failed("work-orders") ? "Unavailable" : openWork.length}</strong></Card>
        <Card className="command-overview-metric" open={toPlan} label="Open the Plan page"><span>Blocked work orders</span><strong>{failed("work-orders") ? "Unavailable" : blocked.length}</strong></Card>
        <Card className="command-overview-metric" open={toGate} label="Open the approval gate"><span>Pending or held approvals</span><strong>{failed("approvals") ? "Unavailable" : approvals.length}</strong></Card>
        <Card className="command-overview-metric" open={toConnections} label="Open Connections"><span>Online adapters</span><strong>{failed("adapters") ? "Unavailable" : `${onlineAdapters} / ${data.adapters.length}`}</strong></Card>
        {typeof liveSessions === "number" ? <Card className="command-overview-metric" open={toMessages} label="Open Messages"><span>Live sessions</span><strong>{liveSessions}</strong></Card> : null}
      </div>

      <div className="command-overview-sections">
        <section className="command-overview-block" aria-labelledby="command-attention-title">
          <div className="command-overview-block-heading"><h3 id="command-attention-title">Needs attention</h3><span>Across projects</span></div>
          {failed("work-orders") || failed("approvals") ? <EmptyState kind="error" message="Some attention sources could not be loaded. See the data warning below." cause={cause("work-orders", "approvals")} action={retry} /> : blocked.length === 0 && approvals.length === 0 ? <EmptyState message="No blocked work orders or pending approvals recorded." /> : (
            <div className="command-attention-list">
              {approvals.slice(0, 4).map((approval) => <Card key={approval.id} className="command-attention-row" open={toGate} label={`Open the approval gate: ${approval.title}`}><span className="state state-watch">{approval.state}</span><div><strong>{approval.title}</strong><small>{approval.note || `Work order ${approval.workOrderId}`}</small></div></Card>)}
              {blocked.slice(0, 4).map((work) => <Card key={work.id} className="command-attention-row" open={toPlan} label={`Open the Plan page: ${work.title}`}><span className="state state-blocked">Blocked</span><div><strong>{work.title}</strong><small>{work.nextAction}</small></div></Card>)}
              {hiddenAttention > 0 ? <p className="command-overview-more">{hiddenAttention} more attention items</p> : null}
            </div>
          )}
        </section>

        <section className="command-overview-block" aria-labelledby="command-projects-title">
          <div className="command-overview-block-heading"><h3 id="command-projects-title">Projects</h3><span>{failed("projects") ? "Source unavailable" : `${projects.length} projects`}</span></div>
          {failed("projects") ? <EmptyState kind="error" message="Project status could not be loaded." cause={cause("projects")} action={retry} /> : projects.length === 0 ? <EmptyState message="No projects recorded yet." cause="Dream Studio has no project to show yet. You can still start an agent in a project folder." action={onOpenPanel ? { label: "Start an agent in a folder", onClick: () => onOpenPanel("agents") } : undefined} /> : (
            <div className="command-project-list">
              {projects.map((project) => (
                <button type="button" className="command-project-row" aria-current={project.id === selectedProjectId ? "true" : undefined} key={project.id} onClick={() => onSelectProject(project.id)}>
                  <span><strong>{project.name}</strong><small>{project.phase} · {openCount(project.id)} open</small></span>
                  <span className={`state state-${project.posture}`}>{project.posture}</span>
                </button>
              ))}
            </div>
          )}
        </section>

      <section className="command-overview-block command-overview-recent" aria-labelledby="command-recent-title">
        <div className="command-overview-block-heading"><h3 id="command-recent-title">Recent work order updates</h3><span>Recorded state</span></div>
        {failed("work-orders") ? <EmptyState kind="error" message="Work order updates could not be loaded." cause={cause("work-orders")} action={retry} /> : recent.length === 0 ? <EmptyState message="No open work orders recorded." /> : (
          <div className="command-recent-list">{recent.map((work) => <Card className="command-recent-row" key={work.id} open={toPlan} label={`Open the Plan page: ${work.title}`}><strong>{work.title}</strong><span>{work.status} · {work.updatedAt}</span></Card>)}</div>
        )}
      </section>
      </div>

      <p className="command-overview-readonly">Read only · {data.status.authority.canonicalSource}</p>
    </section>
  );
}
