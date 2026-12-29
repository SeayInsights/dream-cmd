import type { ThreadEvent } from "./threads";

/** What the chat draws: one row as it is, or a run of tool calls as one group. */
export type RowGroup = { type: "row"; row: ThreadEvent } | { type: "tools"; rows: ThreadEvent[] };

/**
 * The rows of a conversation as the chat draws them. An agent's reply arrives as many small `agent_text` events (a few words
 * each); words of one session that follow one another are one message. Tool calls that follow one another are one group, so a
 * long piece of work is one line that opens to the list, not a line per call. Nothing is dropped: the rows are only joined.
 */
export function groupRows(rows: ThreadEvent[]): RowGroup[] {
  const out: RowGroup[] = [];
  for (const row of rows) {
    const kind = row.event.kind;
    const last = out[out.length - 1];
    if (kind.type === "agent_text" && last?.type === "row" && last.row.event.kind.type === "agent_text" && last.row.event.session_id === row.event.session_id) {
      last.row = { ...last.row, event: { ...last.row.event, kind: { type: "agent_text", text: last.row.event.kind.text + kind.text } } };
      continue;
    }
    if (kind.type === "tool_used") {
      if (last?.type === "tools" && last.rows[0].event.session_id === row.event.session_id) last.rows.push(row);
      else out.push({ type: "tools", rows: [row] });
      continue;
    }
    out.push({ type: "row", row });
  }
  return out;
}
