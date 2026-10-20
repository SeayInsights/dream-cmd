import { useEffect, useState } from "react";
import {
  Activity,
  Archive,
  Bot,
  CheckCircle2,
  CircleDashed,
  ClipboardCheck,
  FileSearch,
  Gauge,
  GitBranch,
  LayoutDashboard,
  Lock,
  Radar,
  Route,
  ShieldCheck,
  Sparkles,
  TerminalSquare
} from "lucide-react";
import { createDreamCommandClient, loadDreamCommandDashboard } from "./api/client";
import type {
  AdapterState,
  AttentionLevel,
  Capability,
  DreamCommandDashboardData,
  DreamProject,
  FreshnessState
} from "./api/types";
import { pickDefaultProjectId } from "./api/defaultProject";
import { latestOpenWork } from "./api/nextAction";
import { roomQueue } from "./api/roomQueue";
import { AdapterList } from "./components/AdapterList";

const client = createDreamCommandClient();

function postureClass(posture: AttentionLevel | FreshnessState | AdapterState): string {
  return `state state-${posture}`;
}

function frameIcon(frame: Capability["frame"]) {
  if (frame === "Observe") return <Radar size={16} aria-hidden="true" />;
  if (frame === "Assist") return <Sparkles size={16} aria-hidden="true" />;
  return <Route size={16} aria-hidden="true" />;
}

function ProjectSelector({
  projects,
  selectedId,
  onSelect
}: {
  projects: DreamProject[];
  selectedId: string;
  onSelect: (id: string) => void;
}) {
  return (
    <aside className="left-rail" aria-label="Dream Rooms">
      <div className="brand-lockup">
        <div className="brand-mark">DC</div>
        <div>
          <h1>Dream Command</h1>
          <span>Operator shell</span>
        </div>
      </div>

      <div className="rail-section">
        <div className="section-label">Dream Rooms</div>
        <div className="room-list">
          {projects.map((project) => (
            <button
              className={`room-button ${project.id === selectedId ? "is-active" : ""}`}
              key={project.id}
              onClick={() => onSelect(project.id)}
              type="button"
            >
              <span className="room-glyph">
                <LayoutDashboard size={17} aria-hidden="true" />
              </span>
              <span className="room-copy">
                <strong>{project.name}</strong>
                <small>{project.room}</small>
              </span>
              <span className={postureClass(project.posture)} aria-label={project.posture} />
            </button>
          ))}
        </div>
      </div>

      <div className="rail-section compact">
        <div className="section-label">Modes</div>
        <div className="mode-stack">
          <span className="mode-pill is-active">Observe</span>
          <span className="mode-pill is-disabled">Assist</span>
          <span className="mode-pill is-disabled">Operate</span>
        </div>
      </div>
    </aside>
  );
}

function CommandSurface({
  data,
  selectedProject
}: {
  data: DreamCommandDashboardData;
  selectedProject: DreamProject;
}) {
  const queue = roomQueue(data.workOrders.workOrders, selectedProject.id);
  const projectEvidence = data.evidence.evidence.filter((item) => item.projectId === selectedProject.id);

  return (
    <main className="command-surface">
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
        </section>
      )}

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

        <div className="panel">
          <div className="panel-heading">
            <span className="section-label">Telemetry</span>
            <Gauge size={18} aria-hidden="true" />
          </div>
          <div className="freshness-list">
            {data.freshness.freshness.map((signal) => (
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
    </main>
  );
}

function ContractAtlas({ data }: { data: DreamCommandDashboardData }) {
  return (
    <div className="panel wide atlas-panel">
      <div className="panel-heading">
        <div>
          <span className="section-label">Contract Atlas</span>
          <h3>Authority projection map</h3>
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

function RightRail({ data, selectedProject }: { data: DreamCommandDashboardData; selectedProject: DreamProject }) {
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
              {latest.state} · updated {latest.updatedAt}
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
          <span className="section-label">Adapter Status</span>
          <TerminalSquare size={18} aria-hidden="true" />
        </div>
        <AdapterList adapters={data.adapters} />
      </section>

      <section className="side-panel">
        <div className="panel-heading">
          <span className="section-label">Approvals</span>
          <Lock size={18} aria-hidden="true" />
        </div>
        <div className="approval-list">
          {approvalsFailed && <p className="adapter-list-empty">Could not load approvals.</p>}
          {!approvalsFailed && data.approvals.approvals.length === 0 && (
            <p className="adapter-list-empty">No approval requests recorded in Dream Studio.</p>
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

function CommandBar({ data }: { data: DreamCommandDashboardData }) {
  return (
    <footer className="command-bar">
      <span>{data.status.operator.environmentName}</span>
      <span>mode: {data.status.operator.dataMode}</span>
      <span>generated: {new Date(data.status.generatedAt).toLocaleString()}</span>
      <button type="button" disabled>
        <TerminalSquare size={16} aria-hidden="true" />
        Command disabled
      </button>
    </footer>
  );
}

export function App() {
  const [data, setData] = useState<DreamCommandDashboardData | null>(null);
  const [selectedId, setSelectedId] = useState("");
  const [error, setError] = useState<string | null>(null);

  useEffect(() => {
    let active = true;

    loadDreamCommandDashboard(client)
      .then((dashboardData) => {
        if (!active) return;
        setData(dashboardData);
        setSelectedId(pickDefaultProjectId(dashboardData.projects.projects) ?? "");
      })
      .catch((caught: unknown) => {
        if (!active) return;
        setError(caught instanceof Error ? caught.message : "Unable to load Dream Command data.");
      });

    return () => {
      active = false;
    };
  }, []);

  if (error) {
    return (
      <div className="boot-screen">
        <strong>Dream Command could not load.</strong>
        <span>{error}</span>
      </div>
    );
  }

  if (!data) {
    return (
      <div className="boot-screen">
        <Radar size={28} aria-hidden="true" />
        <strong>Dream Command</strong>
      </div>
    );
  }

  return <AppView data={data} selectedId={selectedId} onSelect={setSelectedId} />;
}

export function AppView({
  data,
  selectedId,
  onSelect
}: {
  data: DreamCommandDashboardData;
  selectedId: string;
  onSelect: (id: string) => void;
}) {
  const selectedProject =
    data.projects.projects.find((project) => project.id === selectedId) ?? data.projects.projects[0] ?? null;

  if (!selectedProject) {
    return (
      <div className="boot-screen">
        <strong>No projects found in Dream Studio.</strong>
        {data.errors.map((routeError) => (
          <span key={routeError.route}>
            {routeError.route}: {routeError.message}
          </span>
        ))}
      </div>
    );
  }

  return (
    <div className="app-shell">
      <ProjectSelector projects={data.projects.projects} selectedId={selectedProject.id} onSelect={onSelect} />
      <CommandSurface data={data} selectedProject={selectedProject} />
      <RightRail data={data} selectedProject={selectedProject} />
      <CommandBar data={data} />
    </div>
  );
}
