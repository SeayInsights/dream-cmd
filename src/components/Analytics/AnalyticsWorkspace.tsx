import { useEffect, useState } from "react";
import { Activity, Bot, Coins, Play, RefreshCw } from "lucide-react";
import type { AnalyticsReader, AnalyticsResponse } from "../../api/analytics";
import { WorkInvestigation } from "./WorkInvestigation";
import { ExportButton } from "../../shell/ExportButton";
import "./AnalyticsWorkspace.css";
import { IconButton, Select } from "../../ui";

const ranges = [7, 14, 30, 90, 180, 365] as const;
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
  const ticks = values.length ? [0, Math.floor(values.length / 2), values.length - 1].filter((index, position, all) => all.indexOf(index) === position) : [];
  const points = values.map((value, index) => {
    const x = padLeft + (values.length === 1 ? innerWidth / 2 : (index / (values.length - 1)) * innerWidth);
    const y = padTop + innerHeight - (value.count / maximum) * innerHeight;
    return { ...value, x, y };
  });
  const line = points.map((point, index) => `${index === 0 ? "M" : "L"}${point.x.toFixed(1)} ${point.y.toFixed(1)}`).join(" ");
  return (
    <section className="analytics-card analytics-chart" aria-label={title}>
      <h3>{title}</h3>
      {values.length ? (
        <svg className="analytics-line-chart" viewBox={`0 0 ${width} ${height}`} role="img" aria-label={values.map((value) => `${value.label}: ${number(value.count)}`).join("; ")}>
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
          <path className="analytics-line" d={line} />
          {points.map((point) => (
            <circle
              key={point.label}
              className={point.label === selected ? "analytics-line-point is-selected" : "analytics-line-point"}
              cx={point.x}
              cy={point.y}
              r={6}
              onClick={() => onSelect(point.label)}
            >
              <title>{`${point.label}: ${number(point.count)}. Select this day.`}</title>
            </circle>
          ))}
          {ticks.map((index) => (
            <text className="analytics-axis" key={values[index].label} x={points[index].x} y={height - 8} textAnchor="middle">{values[index].label.slice(5)}</text>
          ))}
        </svg>
      ) : <p className="analytics-empty">No recorded events in this range.</p>}
      {values.length ? <div className="analytics-chart-range"><span>{values[0].label}</span><span>Recorded events</span><span>{values[values.length - 1].label}</span></div> : null}
    </section>
  );
}

/** A small line of the numbers in order, with no axes: it shows the shape, and the figure beside it carries the value. */
function Sparkline({ values, label }: { values: number[]; label: string }) {
  if (values.length < 2) return null;
  const width = 96;
  const height = 24;
  const top = Math.max(1, ...values);
  const points = values.map((value, index) => `${((index / (values.length - 1)) * width).toFixed(1)},${(height - 2 - (value / top) * (height - 4)).toFixed(1)}`).join(" ");
  return <svg className="analytics-spark" viewBox={`0 0 ${width} ${height}`} role="img" aria-label={label}><polyline points={points} /></svg>;
}

/** How this period compares with the one before it, in words and a mark. A direction is not good or bad, so it is not coloured as either. */
function Change({ now, before, days }: { now: number; before: number | null; days: number }) {
  if (before === null) return <small className="analytics-change">No earlier period to compare.</small>;
  if (before === 0) return <small className="analytics-change">{now === 0 ? "No change" : "New: none in the previous"} {days} days</small>;
  const percent = Math.round(((now - before) / before) * 100);
  if (percent === 0) return <small className="analytics-change">No change vs the previous {days} days</small>;
  return <small className="analytics-change"><span aria-hidden="true">{percent > 0 ? "▲" : "▼"}</span> {percent > 0 ? "Up" : "Down"} {Math.abs(percent)}% vs the previous {days} days</small>;
}

const OUTCOME_MARK: Record<string, string> = { success: "✓", succeeded: "✓", completed: "✓", failed: "✕", error: "✕", cancelled: "–", canceled: "–" };

/** Ranked horizontal bars: the largest first, the label and the count on each, so no legend is needed. */
function RankedBars({ title, values, mark }: { title: string; values: { label: string; count: number }[]; mark?: boolean }) {
  const sorted = [...values].sort((a, b) => b.count - a.count);
  const top = Math.max(1, ...sorted.map((value) => value.count));
  return (
    <section className="analytics-card" aria-label={title}>
      <h3>{title}</h3>
      {sorted.length ? (
        <ul className="analytics-ranked">
          {sorted.map((value) => {
            const tone = mark ? (OUTCOME_MARK[value.label] === "✓" ? "good" : OUTCOME_MARK[value.label] === "✕" ? "bad" : "") : "";
            return (
              <li key={value.label} data-tone={tone || undefined}>
                <span className="analytics-ranked-label">{mark && OUTCOME_MARK[value.label] ? <span aria-hidden="true">{OUTCOME_MARK[value.label]} </span> : null}{value.label || "Unspecified"}</span>
                <span className="analytics-ranked-bar" aria-hidden="true"><i style={{ width: `${Math.max(2, (value.count / top) * 100)}%` }} /></span>
                <span className="analytics-ranked-count">{number(value.count)}</span>
              </li>
            );
          })}
        </ul>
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
  /** What came before: a read of twice the range, less this range. Absent when twice the range is more than the reader gives. */
  const [earlier, setEarlier] = useState<{ events: number; records: number; tokenRecords: number } | null>(null);
  const [error, setError] = useState<string | null>(null);
  const [loading, setLoading] = useState(false);
  const scopedProject = scope === "project" ? projectId : null;

  useEffect(() => {
    if (!reader) return;
    let current = true;
    setLoading(true);
    setError(null);
    setResponse(null);
    setEarlier(null);
    if (range * 2 <= 365) {
      void reader.read(scopedProject, range * 2).then((both) => {
        if (!current) return;
        setEarlier({ events: both.execution.eventCount, records: both.usage.recordCount, tokenRecords: both.usage.tokenRecordCount });
      }).catch(() => { /* no comparison is shown */ });
    }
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

  const [openFolds, setOpenFolds] = useState({ agents: false, records: false, investigation: false });
  const toggleFold = (key: "agents" | "records" | "investigation", event: { currentTarget: EventTarget | null }) => {
    const open = event.currentTarget instanceof HTMLDetailsElement ? event.currentTarget.open : false;
    setOpenFolds((current) => current[key] === open ? current : { ...current, [key]: open });
  };
  const showSection = (next: "usage" | "agents" | "costs" | "runs") => {
    setSection(next);
    setOpenFolds((current) => ({
      ...current,
      agents: next === "agents" ? true : current.agents,
      records: next === "costs" || next === "runs" ? true : current.records
    }));
    window.requestAnimationFrame(() => document.getElementById(`analytics-${next}`)?.scrollIntoView({ block: "start" }));
  };

  return (
    <main className="analytics-workspace" aria-label="Analytics workspace">
      <nav className="analytics-nav" aria-label="Analytics sections">
        <span>Overview</span>
        {(["usage", "agents", "costs", "runs"] as const).map((id) => {
          const label = id === "usage" ? "Usage" : id === "agents" ? "Agents" : id === "costs" ? "Costs" : "Runs";
          const Icon = id === "usage" ? Activity : id === "agents" ? Bot : id === "costs" ? Coins : Play;
          return <button key={id} type="button" aria-label={label} title={label} aria-current={section === id ? "page" : undefined} onClick={() => showSection(id)}><Icon size={15} aria-hidden="true" /><b>{label}</b></button>;
        })}
      </nav>
      <div className="analytics-main">
      <header className="analytics-heading">
        <div><h2>Cost & agent activity</h2><p>Recorded execution and AI usage. Empty series stay empty.</p></div>
        <div className="analytics-controls">
          <div className="analytics-field">
            <label htmlFor="analytics-scope">Scope</label>
            <Select id="analytics-scope" value={projectId ? scope : "all"} onChange={(event) => setScope(event.target.value as "project" | "all")}>
              <option value="project" disabled={!projectId}>{projectName ? `This project: ${projectName}` : "This project"}</option>
              <option value="all">All projects</option>
            </Select>
          </div>
          <div className="analytics-field">
            <label htmlFor="analytics-range">Range</label>
            <Select id="analytics-range" value={range} onChange={(event) => setRange(Number(event.target.value) as Range)}>
              {ranges.map((days) => <option key={days} value={days}>Last {days} days</option>)}
            </Select>
          </div>
          <ExportButton
            filename={`analytics-${new Date().toISOString().slice(0, 10)}.csv`}
            disabled={!data}
            rows={() => data ? [
              ["section", "name", "count or amount", "detail"],
              ["range", `${data.scope.from} to ${data.scope.to}`, data.scope.days, data.scope.projectId ?? "all projects"],
              ...data.execution.byDay.map((v) => ["events by day", v.label, v.count, ""]),
              ...data.execution.byType.map((v) => ["event type", v.label, v.count, ""]),
              ...data.execution.byOutcome.map((v) => ["outcome", v.label, v.count, ""]),
              ...data.usage.tokens.map((r) => ["tokens", `${r.provider} ${r.modelId}`, r.totalTokens, `${r.billingMode}, ${r.visibility}, ${r.recordCount} records`]),
              ...data.usage.costs.map((r) => ["cost record", `${r.amount} ${r.currency}`, r.recordCount, `${r.billingMode}, ${r.visibility}, ${r.source}`])
            ] : []}
          />
          <IconButton label="Refresh" onClick={() => setRevision((current) => current + 1)} disabled={!reader || loading} hint={!reader ? "Measured Analytics is available in the desktop app." : loading ? "Reading Analytics records. Refresh when that finishes." : "Read the records again"}><RefreshCw size={15} aria-hidden="true" /></IconButton>
        </div>
      </header>
      {!reader ? <div className="analytics-notice" role="status">Measured Analytics is available in the desktop app. This browser source has no Analytics reader.</div> : null}
      {loading ? <p role="status">Reading Analytics records…</p> : null}
      {error ? <div className="analytics-notice" role="alert">Analytics could not be read: {error}. Refresh once Dream Studio is reachable, or choose a shorter range.</div> : null}
      {data ? (
        <>
          <p className="analytics-period" id="analytics-usage">{date(data.scope.from)} – {date(data.scope.to)} · {data.scope.days} days · {data.scope.projectId ? projectName || "Selected project" : "All projects"}</p>
          <div className="analytics-stat-grid">
            <div className="analytics-stat"><span>Execution events</span><strong>{number(execution!.eventCount)}</strong><Change now={execution!.eventCount} before={earlier ? earlier.events - execution!.eventCount : null} days={data.scope.days} /><Sparkline values={execution!.byDay.map((day) => day.count)} label="Events by day, shape only" /></div>
            <div className="analytics-stat"><span>Usage records</span><strong>{number(usage!.recordCount)}</strong><Change now={usage!.recordCount} before={earlier ? earlier.records - usage!.recordCount : null} days={data.scope.days} /><small>{number(usage!.tokenRecordCount)} with tokens</small></div>
            <div className="analytics-stat"><span>Cost records</span><strong>{number(usage!.costRecordCount)}</strong><small>Kept apart by currency and source below, never added together</small></div>
          </div>
          <div className="analytics-section-heading" id="analytics-agents"><h3>Execution</h3><span>Source: {execution!.source}</span></div>
          <div className="analytics-legend" role="group" aria-label="Group by">
            {(["hour", "day", "agent"] as const).map((id) => {
              const label = id === "hour" ? "Hour" : id === "day" ? "Day" : "Agent";
              return <button key={id} type="button" aria-label={label} title={`Group by ${label.toLowerCase()}`} aria-pressed={groupBy === id} onClick={() => setGroupBy(id)}>{label}</button>;
            })}
          </div>
          <div className="analytics-stage">
          <div className="analytics-execution-grid">
            {groupBy === "day" ? <CountChart title="Events by day" values={execution!.byDay} selected={selectedDay} onSelect={setSelectedDay} /> : <section className="analytics-card analytics-chart" aria-label="Events by day"><h3>Events by day</h3><p className="analytics-empty">This range has no {groupBy} series. Choose Day to see the recorded series.</p></section>}
            <RankedBars title="Event type" values={execution!.byType} />
            <RankedBars title="Outcome" values={execution!.byOutcome} mark />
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
          <details className="analytics-fold" open={openFolds.agents} onToggle={(event) => toggleFold("agents", event)}>
            <summary>Agent utilization</summary>
            <section className="analytics-card" aria-label="Agent utilization">
              <p className="analytics-empty">No per-agent hourly series was recorded for this range.</p>
            </section>
          </details>
          <details className="analytics-fold" id="analytics-costs" open={openFolds.records} onToggle={(event) => toggleFold("records", event)}>
            <summary>Runs, tokens, and costs</summary>
            <div className="analytics-section-heading"><h3>AI usage</h3><span>Source: {usage!.source}</span></div>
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
          </details>
        </>
      ) : null}
      <details className="analytics-fold" open={openFolds.investigation} onToggle={(event) => toggleFold("investigation", event)}>
        <summary>Investigate work</summary>
        <WorkInvestigation reader={reader} projectId={projectId} days={range} revision={revision} active={scope === "project" && !!projectId} />
      </details>
      </div>
    </main>
  );
}
