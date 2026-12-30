import type { CSSProperties } from "react";
import type { GanttRow } from "./ganttRows";

const day = (time: number) => new Date(time).toLocaleDateString(undefined, { month: "short", day: "numeric" });

/** Bars of work over time. A row is a button: choosing one opens the same drill-down panel as a card on the Board. */
export function WorkGantt({ rows, undated, from, to, isSelected, onSelect }: { rows: GanttRow[]; undated: number; from: number; to: number; isSelected: (row: GanttRow) => boolean; onSelect: (row: GanttRow) => void }) {
  if (rows.length === 0) return <p className="board-message">No work order here has a creation date to draw.</p>;
  const span = Math.max(to - from, 1);
  const ticks = [0, 0.25, 0.5, 0.75, 1].map((step) => from + span * step);
  return <div className="board-gantt" role="group" aria-label="Work over time">
    <p className="board-gantt-note">Bars run from when the work was created to its last update, or to today while it is open. Dream Studio keeps no planned dates.</p>
    <div className="board-gantt-axis" aria-hidden="true"><span /><span className="board-gantt-ticks">{ticks.map((tick, index) => <span key={tick} className={index === ticks.length - 1 ? "is-last" : ""} style={{ "--gantt-left": `${index * 25}%` } as CSSProperties}>{day(tick)}</span>)}</span></div>
    <ul className="board-gantt-rows">
      {rows.map((row) => {
        const bar = { "--gantt-left": `${((row.start - from) / span) * 100}%`, "--gantt-width": `${Math.max(((row.end - row.start) / span) * 100, 0.8)}%` } as CSSProperties;
        return <li key={`${row.kind}:${row.id}`}>
          <button type="button" className={`board-gantt-row is-${row.kind}${row.nested ? " is-nested" : ""}`} aria-pressed={isSelected(row)} title={`${row.label}: ${day(row.start)} to ${row.open ? "today" : day(row.end)}`} onClick={() => onSelect(row)}>
            <span className="board-gantt-label">{row.label}</span>
            <span className="board-gantt-track"><span className={`board-gantt-bar${row.open ? " is-open" : ""}`} style={bar} /></span>
          </button>
        </li>;
      })}
    </ul>
    {undated > 0 ? <p className="board-gantt-note">{undated} work order{undated === 1 ? " has" : "s have"} no readable creation date and {undated === 1 ? "is" : "are"} not drawn.</p> : null}
  </div>;
}
