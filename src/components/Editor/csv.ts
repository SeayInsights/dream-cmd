// Comma- or tab-separated text to rows, for the Files table. Quoted fields may hold the separator, a line break and a
// doubled quote; a line break outside quotes ends the row. No type is guessed: every cell is text.

export function parseDelimited(source: string, delimiter: "," | "\t", maxRows = Infinity): { rows: string[][]; total: number } {
  const rows: string[][] = [];
  let total = 0;
  let row: string[] = [];
  let cell = "";
  let quoted = false;
  let any = false;
  const endRow = () => {
    row.push(cell);
    cell = "";
    // a blank line is no row
    if (!(row.length === 1 && row[0] === "" && !any)) { total += 1; if (rows.length < maxRows) rows.push(row); }
    row = [];
    any = false;
  };
  const text = source.startsWith("\uFEFF") ? source.slice(1) : source;
  for (let at = 0; at < text.length; at += 1) {
    const char = text[at];
    if (quoted) {
      if (char === '"') { if (text[at + 1] === '"') { cell += '"'; at += 1; } else quoted = false; }
      else cell += char;
    } else if (char === '"' && cell === "") { quoted = true; any = true; }
    else if (char === delimiter) { row.push(cell); cell = ""; any = true; }
    else if (char === "\n" || char === "\r") { if (char === "\r" && text[at + 1] === "\n") at += 1; endRow(); }
    else { cell += char; any = true; }
  }
  if (cell !== "" || row.length > 0 || any) endRow();
  return { rows, total };
}
