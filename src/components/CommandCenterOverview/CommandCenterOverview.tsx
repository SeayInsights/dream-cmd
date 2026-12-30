import type { ReactNode } from "react";
import { Activity, ArrowUpRight, Bot, Cable, ClipboardCheck, ScrollText } from "lucide-react";
import { newestFirst } from "../../api/time";
import type { DreamCommandDashboardData } from "../../api/types";
import { EmptyState } from "../../shell/EmptyState";
import type { PanelId, Place } from "../TopBar";
import { IconButton } from "../../ui";
import "./CommandCenterOverview.css";

interface Props {
  data: DreamCommandDashboardData;
  selectedProjectId: string;
  onSelectProject: (id: string) => void;
  onOpenPanel?: (panel: PanelId) => void;
  /** Opens a page of the top bar. With it, and onOpenPanel, the totals and rows open the page they come from. */
  onGo?: (place: Place) => void;
  /** Reads the dashboard again; offered beside every failed source. */
  onRetry?: () => void;
}

/** A card that opens the page it comes from, or a plain one where nothing can be opened. */
function Card({ className, open, label, children }: { className: string; open?: () => void; label: string; children: ReactNode }) {
  return open ? <button type="button" className={`${className} is-link`} onClick={open} aria-label={label} title={label}>{children}</button> : <div className={className}>{children}</div>;
}

export function CommandCenterOverview({ data, selectedProjectId, onSelectProject, onOpenPanel, onGo, onRetry }: Props) {
  const toPlan = onGo ? () => onGo("plan") : undefined;
  const toGate = onOpenPanel ? () => onOpenPanel("gate") : undefined;
  const toConnections = onOpenPanel ? () => onOpenPanel("connections") : undefined;
  const failed = (route: string) => data.errors.some((error) => error.route === route);
  const cause = (...routes: string[]) => routes.map((route) => data.errors.find((error) => error.route === route)?.message).find(Boolean);
  const retry = onRetry ? { label: "Retry", onClick: onRetry } : undefined;
  const openWork = data.workOrders.workOrders.filter((work) => work.state !== "approved_placeholder");
  const blocked = openWork.filter((work) => work.state === "blocked");
  const approvals = data.approvals.approvals.filter((approval) => approval.state === "pending" || approval.state === "held");
  const hiddenAttention = Math.max(0, blocked.length - 3) + Math.max(0, approvals.length - 3);
  const recent = [...openWork].sort((a, b) => newestFirst(a.updatedAt, b.updatedAt)).slice(0, 4);
  const onlineAdapters = data.adapters.filter((adapter) => adapter.state === "online").length;
  const projects = data.projects.projects;
  const actions: { label: string; panel: PanelId; icon: typeof Bot }[] = [
    { label: "Open agents", panel: "agents", icon: Bot },
    { label: "Open sessions", panel: "sessions", icon: Activity },
    { label: "Open tasks", panel: "tasks", icon: ClipboardCheck },
    { label: "Open connections", panel: "connections", icon: Cable },
    { label: "Open audit log", panel: "audit", icon: ScrollText }
  ];

  return (
    <section className="command-overview" aria-labelledby="command-overview-title">
      <div className="command-overview-heading">
        <div>
          <span className="section-label">Operations / all projects</span>
          <h2 id="command-overview-title">Command Center</h2>
          <p>Projects, blockers, and connected runtimes from the current Dream Studio projection.</p>
        </div>
        <span className="command-overview-source">Read only · {data.status.authority.canonicalSource}</span>
      </div>

      <div className="command-overview-metrics" role="region" aria-label="Operational totals">
        <div className="command-overview-metric"><span>Projects</span><strong>{failed("projects") ? "Unavailable" : projects.length}</strong></div>
        <Card className="command-overview-metric" open={toPlan} label="Open the Plan page"><span>Open work orders</span><strong>{failed("work-orders") ? "Unavailable" : openWork.length}</strong></Card>
        <Card className="command-overview-metric" open={toPlan} label="Open the Plan page"><span>Blocked work orders</span><strong>{failed("work-orders") ? "Unavailable" : blocked.length}</strong></Card>
        <Card className="command-overview-metric" open={toGate} label="Open the approval gate"><span>Pending or held approvals</span><strong>{failed("approvals") ? "Unavailable" : approvals.length}</strong></Card>
        <Card className="command-overview-metric" open={toConnections} label="Open Connections"><span>Online adapters</span><strong>{failed("adapters") ? "Unavailable" : `${onlineAdapters} / ${data.adapters.length}`}</strong></Card>
      </div>

      <div className="command-overview-sections">
        <section className="command-overview-block" aria-labelledby="command-projects-title">
          <div className="command-overview-block-heading"><h3 id="command-projects-title">Project health</h3><span>{failed("projects") ? "Source unavailable" : `${projects.length} projects`}</span></div>
          {failed("projects") ? <EmptyState kind="error" message="Project status could not be loaded." cause={cause("projects")} action={retry} /> : projects.length === 0 ? <EmptyState message="No projects recorded yet." cause="Dream Studio has no project to show yet. You can still start an agent in a project folder." action={onOpenPanel ? { label: "Start an agent in a folder", onClick: () => onOpenPanel("agents") } : undefined} /> : (
            <div className="command-project-list">
              {projects.map((project) => (
                <button type="button" className="command-project-row" aria-current={project.id === selectedProjectId ? "true" : undefined} key={project.id} onClick={() => onSelectProject(project.id)}>
                  <span><strong>{project.name}</strong><small>{project.phase}</small></span>
                  <span className={`state state-${project.posture}`}>{project.posture}</span>
                  <ArrowUpRight size={15} aria-hidden="true" />
                </button>
              ))}
            </div>
          )}
        </section>

        <section className="command-overview-block" aria-labelledby="command-attention-title">
          <div className="command-overview-block-heading"><h3 id="command-attention-title">Needs attention</h3><span>Across projects</span></div>
          {failed("work-orders") || failed("approvals") ? <EmptyState kind="error" message="Some attention sources could not be loaded. See the data warning below." cause={cause("work-orders", "approvals")} action={retry} /> : blocked.length === 0 && approvals.length === 0 ? <EmptyState message="No blocked work orders or pending approvals recorded." /> : (
            <div className="command-attention-list">
              {blocked.slice(0, 3).map((work) => <Card key={work.id} className="command-attention-row" open={toPlan} label={`Open the Plan page: ${work.title}`}><span className="state state-blocked">Blocked</span><div><strong>{work.title}</strong><small>{work.nextAction}</small></div></Card>)}
              {approvals.slice(0, 3).map((approval) => <Card key={approval.id} className="command-attention-row" open={toGate} label={`Open the approval gate: ${approval.title}`}><span className="state state-watch">{approval.state}</span><div><strong>{approval.title}</strong><small>{approval.note || `Work order ${approval.workOrderId}`}</small></div></Card>)}
              {hiddenAttention > 0 ? <p className="command-overview-more">{hiddenAttention} more attention items</p> : null}
            </div>
          )}
        </section>

        <section className="command-overview-block command-overview-recent" aria-labelledby="command-recent-title">
          <div className="command-overview-block-heading"><h3 id="command-recent-title">Recent work order updates</h3><span>Recorded state</span></div>
          {failed("work-orders") ? <EmptyState kind="error" message="Work order updates could not be loaded." cause={cause("work-orders")} action={retry} /> : recent.length === 0 ? <EmptyState message="No open work orders recorded." /> : (
            <div className="command-recent-list">{recent.map((work) => <Card className="command-recent-row" key={work.id} open={toPlan} label={`Open the Plan page: ${work.title}`}><strong>{work.title}</strong><span>{work.status} · {work.updatedAt}</span></Card>)}</div>
          )}
        </section>

        <section className="command-overview-block command-overview-actions" aria-labelledby="command-actions-title">
          <div className="command-overview-block-heading"><h3 id="command-actions-title">Open workspace tools</h3><span>View and manage</span></div>
          <div className="command-action-list">{actions.map(({ label, panel, icon: Icon }) => <IconButton key={panel} label={label} onClick={() => onOpenPanel?.(panel)} disabled={!onOpenPanel}><Icon size={16} /></IconButton>)}</div>
          <p className="command-overview-readonly">Global commands are unavailable while the Dream Studio projection is read only.</p>
        </section>
      </div>
    </section>
  );
}
