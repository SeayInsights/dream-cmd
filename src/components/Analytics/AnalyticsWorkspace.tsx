import { useEffect, useState } from "react";
import type { AnalyticsReader, AnalyticsResponse } from "../../api/analytics";
import { WorkInvestigation } from "./WorkInvestigation";
import "./AnalyticsWorkspace.css";

const ranges = [7, 30, 90] as const;
type Range = typeof ranges[number];

function number(value: number): string {
  return new Intl.NumberFormat().format(value);
}

function date(value: string): string {
  const parsed = new Date(value);
  return Number.isNaN(parsed.getTime()) ? value : new Intl.DateTimeFormat(undefined, { dateStyle: "medium" }).format(parsed);
}

function CountChart({ title, values, selected, onSelect }: {
  title: string;
  values: { label: string; count: number }[];
  selected: string | null;
  onSelect: (label: string) => void;
}) {
  const width = 720;
  const height = 280;
  const padLeft = 48;
  const padRight = 16;
  const padTop = 16;
  const padBottom = 28;
  const maximum = Math.max(1, ...values.map((value) => value.count));
  const innerWidth = width - padLeft - padRight;
  const innerHeight = height - padTop - padBottom;
  const slot = values.length ? innerWidth / values.length : innerWidth;
  const barWidth = Math.max(3, Math.min(22, slot * 0.72));
  const ticks = values.length ? [0, Math.floor(values.length / 2), values.length - 1].filter((index, position, all) => all.indexOf(index) === position) : [];
  return (
    <section className="analytics-card analytics-chart" aria-label={title}>
      <h3>{title}</h3>
      {values.length ? (
        <svg className="analytics-bars-chart" viewBox={`0 0 ${width} ${height}`} role="img" aria-label={values.map((value) => `${value.label}: ${number(value.count)}`).join("; ")}>
          <rect className="analytics-plot" x={padLeft} y={padTop} width={innerWidth} height={innerHeight} />
          {[0, 0.25, 0.5, 0.75, 1].map((step) => {
            const y = padTop + (1 - step) * innerHeight;
            return (
              <g key={step}>
                <line x1={padLeft} x2={width - padRight} y1={y} y2={y} className="analytics-grid-line" />
                <text className="analytics-axis" x={padLeft - 8} y={y + 3} textAnchor="end">{number(Math.round(maximum * step))}</text>
              </g>
            );
          })}
          {values.map((value, index) => {
            const barHeight = (value.count / maximum) * innerHeight;
            const drawn = Math.max(barHeight, value.count > 0 ? 2 : 0);
            const x = padLeft + index * slot + (slot - barWidth) / 2;
            const y = padTop + innerHeight - drawn;
            return (
              <rect
                key={value.label}
                className={value.label === selected ? "analytics-bar-rect is-selected" : "analytics-bar-rect"}
                x={x}
                y={y}
                width={barWidth}
                height={drawn}
                rx={2}
                onClick={() => onSelect(value.label)}
              >
                <title>{`${value.label}: ${number(value.count)}`}</title>
              </rect>
            );
          })}
          {ticks.map((index) => (
            <text className="analytics-axis" key={values[index].label} x={padLeft + index * slot + slot / 2} y={height - 8} textAnchor="middle">{values[index].label.slice(5)}</text>
          ))}
        </svg>
      ) : <p className="analytics-empty">No recorded events in this range.</p>}
      {values.length ? <div className="analytics-chart-range"><span>{values[0].label}</span><span>Recorded events</span><span>{values[values.length - 1].label}</span></div> : null}
    </section>
  );
}

function Breakdown({ title, values }: { title: string; values: { label: string; count: number }[] }) {
  return (
    <section className="analytics-card">
      <h3>{title}</h3>
      {values.length ? (
        <table><thead><tr><th scope="col">{title}</th><th scope="col">Events</th></tr></thead><tbody>
          {values.map((value) => <tr key={value.label}><th scope="row">{value.label || "Unspecified"}</th><td>{number(value.count)}</td></tr>)}
        </tbody></table>
      ) : <p className="analytics-empty">No recorded events in this range.</p>}
    </section>
  );
}

export function AnalyticsWorkspace({ reader, projectId, projectName }: { reader: AnalyticsReader | null; projectId: string | null; projectName?: string; projects?: { id: string; name: string }[]; onSelectProject?: (id: string) => void }) {
  const [scope, setScope] = useState<"project" | "all">("project");
  const [range, setRange] = useState<Range>(30);
  const [revision, setRevision] = useState(0);
  const [selectedDay, setSelectedDay] = useState<string | null>(null);
  const [section, setSection] = useState<"usage" | "agents" | "costs" | "runs">("usage");
  const [groupBy, setGroupBy] = useState<"hour" | "day" | "agent">("day");
  const [response, setResponse] = useState<AnalyticsResponse | null>(null);
  const [error, setError] = useState<string | null>(null);
  const [loading, setLoading] = useState(false);
  const scopedProject = scope === "project" ? projectId : null;

  useEffect(() => {
    if (!reader) return;
    let current = true;
    setLoading(true);
    setError(null);
    setResponse(null);
    reader.read(scopedProject, range).then((result) => {
      if (current) setResponse(result);
    }).catch((reason) => {
      if (current) setError(reason instanceof Error ? reason.message : String(reason));
    }).finally(() => {
      if (current) setLoading(false);
    });
    return () => { current = false; };
  }, [reader, scopedProject, range, revision]);

  const data = reader ? response : null;
  const usage = data?.usage;
  const execution = data?.execution;

  const showSection = (next: "usage" | "agents" | "costs" | "runs") => {
    setSection(next);
    document.getElementById(`analytics-${next}`)?.scrollIntoView({ block: "start" });
  };

  return (
    <main className="analytics-workspace" aria-label="Analytics workspace">
      <nav className="analytics-nav" aria-label="Analytics sections">
        <span>Overview</span>
        {(["usage", "agents", "costs", "runs"] as const).map((id) => (
          <button key={id} type="button" aria-current={section === id ? "page" : undefined} onClick={() => showSection(id)}>{id === "usage" ? "Usage" : id === "agents" ? "Agents" : id === "costs" ? "Costs" : "Runs"}</button>
        ))}
      </nav>
      <div className="analytics-main">
      <header className="analytics-heading">
        <div><h2>Cost & agent activity</h2><p>Recorded execution and AI usage. Empty series stay empty.</p></div>
        <div className="analytics-controls">
          <label htmlFor="analytics-scope">Scope</label>
          <select id="analytics-scope" value={projectId ? scope : "all"} onChange={(event) => setScope(event.target.value as "project" | "all")}>
            <option value="project" disabled={!projectId}>{projectName ? `This project: ${projectName}` : "This project"}</option>
            <option value="all">All projects</option>
          </select>
          <label htmlFor="analytics-range">Range</label>
          <select id="analytics-range" value={range} onChange={(event) => setRange(Number(event.target.value) as Range)}>
            {ranges.map((days) => <option key={days} value={days}>Last {days} days</option>)}
          </select>
          <button type="button" onClick={() => setRevision((current) => current + 1)} disabled={!reader || loading}>Refresh</button>
        </div>
      </header>
      {!reader ? <div className="analytics-notice" role="status">Measured Analytics is available in the desktop app. This browser source has no Analytics reader.</div> : null}
      {loading ? <p role="status">Reading Analytics records…</p> : null}
      {error ? <div className="analytics-notice" role="alert">Analytics could not be read: {error}</div> : null}
      {data ? (
        <>
          <p className="analytics-period" id="analytics-usage">{date(data.scope.from)} – {date(data.scope.to)} · {data.scope.days} days · {data.scope.projectId ? projectName || "Selected project" : "All projects"}</p>
          <div className="analytics-stat-grid">
            <div className="analytics-stat"><span>Execution events</span><strong>{number(execution!.eventCount)}</strong><small>Recorded events</small></div>
            <div className="analytics-stat"><span>Usage records</span><strong>{number(usage!.recordCount)}</strong><small>{number(usage!.tokenRecordCount)} with tokens</small></div>
            <div className="analytics-stat"><span>Cost records</span><strong>{number(usage!.costRecordCount)}</strong><small>By currency and provenance below</small></div>
          </div>
          <div className="analytics-section-heading" id="analytics-agents"><h3>Execution</h3><span>Source: {execution!.source}</span></div>
          <div className="analytics-legend" role="group" aria-label="Group by">
            {(["hour", "day", "agent"] as const).map((id) => <button key={id} type="button" aria-pressed={groupBy === id} onClick={() => setGroupBy(id)}>{id === "hour" ? "Hour" : id === "day" ? "Day" : "Agent"}</button>)}
          </div>
          <p className="analytics-card-note">No per-agent hourly series was recorded for this range.</p>
          <div className="analytics-stage">
          <div className="analytics-execution-grid">
            {groupBy === "day" ? <CountChart title="Events by day" values={execution!.byDay} selected={selectedDay} onSelect={setSelectedDay} /> : <section className="analytics-card analytics-chart" aria-label="Events by day"><h3>Events by day</h3><p className="analytics-empty">This range has no {groupBy} series. The recorded series is by day.</p></section>}
            <Breakdown title="Event type" values={execution!.byType} />
            <Breakdown title="Outcome" values={execution!.byOutcome} />
          </div>
          <aside className="analytics-drill" aria-label="Drilldown">
            <h3>Drilldown</h3>
            {selectedDay ? <p>{selectedDay}<br />{number(execution!.byDay.find((day) => day.label === selectedDay)?.count ?? 0)} recorded events</p> : <p>Select a day on the chart.</p>}
            <p>An hourly cost line is drawn only when hourly cost was stored. This range has no hourly cost series.</p>
            <h3>Summary</h3>
            <dl>
              <div><dt>Execution events</dt><dd>{number(execution!.eventCount)}</dd></div>
              <div><dt>Usage records</dt><dd>{number(usage!.recordCount)}</dd></div>
              <div><dt>Cost records</dt><dd>{number(usage!.costRecordCount)}</dd></div>
            </dl>
          </aside>
          </div>
          <section className="analytics-card" aria-label="Agent utilization">
            <h3>Agent utilization</h3>
            <p className="analytics-empty">No per-agent hourly series was recorded for this range.</p>
          </section>
          <div className="analytics-section-heading" id="analytics-costs"><h3>AI usage</h3><span>Source: {usage!.source}</span></div>
          <div className="analytics-data-grid">
            <section className="analytics-card" id="analytics-runs" aria-label="Recorded runs">
              <h3>Runs</h3>
              {usage!.tokens.length ? <div className="analytics-table-wrap"><table><thead><tr><th scope="col">Provider / model</th><th scope="col">Tokens</th><th scope="col">Records</th></tr></thead><tbody>
                {usage!.tokens.map((row) => <tr key={`run-${row.provider}-${row.modelId}-${row.billingMode}`}><th scope="row">{row.provider}<small>{row.modelId}</small></th><td>{number(row.totalTokens)}</td><td>{number(row.recordCount)}</td></tr>)}
              </tbody></table></div> : <p className="analytics-empty">No recorded session runs in this range.</p>}
            </section>
          </div>
          <div className="analytics-data-grid">
            <section className="analytics-card"><h3>Tokens by provider and model</h3>
              {usage!.tokens.length ? <div className="analytics-table-wrap"><table><thead><tr><th scope="col">Provider / model</th><th scope="col">Tokens</th><th scope="col">Billing</th><th scope="col">Visibility</th><th scope="col">Records</th></tr></thead><tbody>
                {usage!.tokens.map((row) => <tr key={[row.provider, row.modelId, row.billingMode, row.visibility].join("|")}><th scope="row">{row.provider}<small>{row.modelId}</small></th><td>{number(row.totalTokens)}</td><td>{row.billingMode}</td><td>{row.visibility}</td><td>{number(row.recordCount)}</td></tr>)}
              </tbody></table></div> : <p className="analytics-empty">No token measurements in this range.</p>}
            </section>
            <section className="analytics-card"><h3>Cost records</h3><p className="analytics-card-note">Amounts remain separate by currency, billing mode, visibility, and source. These are operational records, not a billed total.</p>
              {usage!.costs.length ? <div className="analytics-table-wrap"><table><thead><tr><th scope="col">Amount</th><th scope="col">Billing</th><th scope="col">Visibility</th><th scope="col">Source</th><th scope="col">Records</th></tr></thead><tbody>
                {usage!.costs.map((row) => <tr key={[row.currency, row.billingMode, row.visibility, row.source].join("|")}><th scope="row">{row.amount} {row.currency}</th><td>{row.billingMode}</td><td>{row.visibility}</td><td>{row.source}</td><td>{number(row.recordCount)}</td></tr>)}
              </tbody></table></div> : <p className="analytics-empty">No cost measurements in this range.</p>}
            </section>
          </div>
          <p className="analytics-coverage">Coverage: {number(usage!.recordCount)} usage records; {number(usage!.tokenRecordCount)} include token measurements; {number(usage!.costRecordCount)} include cost measurements. Missing measurements are not zero usage.</p>
        </>
      ) : null}
      <WorkInvestigation reader={reader} projectId={projectId} days={range} revision={revision} active={scope === "project" && !!projectId} />
      </div>
    </main>
  );
}
