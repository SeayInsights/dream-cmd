import { useEffect, useState } from "react";
import { FsError, type FsClient, type FsOffice, type OfficeBlock } from "../../fs/fsClient";
import { parseDelimited } from "./csv";
import { renderMarkdown } from "./markdown";
import { documentHtml } from "./office";

/** What a file can be shown as besides text. */
export type PreviewKind = "markdown" | "html" | "svg" | "csv" | "tsv";

const PREVIEWS: Record<string, PreviewKind> = { md: "markdown", markdown: "markdown", html: "html", htm: "html", svg: "svg", csv: "csv", tsv: "tsv" };
const IMAGES = new Set(["png", "jpg", "jpeg", "gif", "webp", "bmp", "ico"]);
const extensionOf = (path: string) => path.slice(path.lastIndexOf(".") + 1).toLowerCase();

export const previewKindOf = (path: string): PreviewKind | null => (path.includes(".") ? PREVIEWS[extensionOf(path)] ?? null : null);
export const isPdfPath = (path: string) => path.includes(".") && extensionOf(path) === "pdf";
export const isImagePath = (path: string) => path.includes(".") && IMAGES.has(extensionOf(path));
export const isOfficePath = (path: string) => path.includes(".") && (extensionOf(path) === "xlsx" || extensionOf(path) === "docx");

// What a previewed document may do: nothing. No script, no form, no popup, no link followed (sandbox with no
// allowances), and, from the policy inside it, no request for anything but a picture already in the text.
const POLICY = `<meta http-equiv="Content-Security-Policy" content="default-src 'none'; img-src data:; style-src 'unsafe-inline'">`;

function themed(): string {
  const style = getComputedStyle(document.documentElement);
  const pick = (name: string, fallback: string) => style.getPropertyValue(name).trim() || fallback;
  return `body{margin:16px;font:14px/1.6 system-ui,sans-serif;color:${pick("--ui-foreground", "#222")};background:${pick("--ui-surface", "#fff")}}pre,code{font-family:ui-monospace,Consolas,monospace}pre{padding:10px;overflow:auto;background:rgba(127,127,127,.15);border-radius:6px}code{background:rgba(127,127,127,.15);padding:0 3px;border-radius:3px}pre code{background:none;padding:0}blockquote{margin:0;padding-left:12px;border-left:3px solid rgba(127,127,127,.5);opacity:.85}table{border-collapse:collapse}th,td{border:1px solid rgba(127,127,127,.5);padding:4px 8px}a{text-decoration:underline}hr{border:0;border-top:1px solid rgba(127,127,127,.5)}`;
}

/** The document of a preview: a page the file wrote itself (HTML), or the file rendered (Markdown). */
export function previewDocument(kind: PreviewKind, text: string): string {
  if (kind === "markdown") return themedPage(renderMarkdown(text));
  return `<!doctype html><html><head><meta charset="utf-8">${POLICY}</head><body>${text}</body></html>`;
}

/** A page of markup this app made (every text in it escaped first), in the window's colours. */
const themedPage = (body: string) => `<!doctype html><html><head><meta charset="utf-8">${POLICY}<style>${themed()}</style></head><body>${body}</body></html>`;

/** The one frame that shows a document: no allowance in its sandbox, and the policy above inside it. */
function Frame({ title, doc }: { title: string; doc: string }) {
  return <div className="ed-preview"><iframe title={title} sandbox="" srcDoc={doc} /></div>;
}

export function Preview({ kind, text, path }: { kind: PreviewKind; text: string; path: string }) {
  if (kind === "csv" || kind === "tsv") return <Table text={text} delimiter={kind === "csv" ? "," : "\t"} />;
  if (kind === "svg") {
    // A picture in an image element runs no script, whatever the file says.
    return <div className="ed-preview ed-picture"><img alt={path} src={`data:image/svg+xml;charset=utf-8,${encodeURIComponent(text)}`} /></div>;
  }
  return <Frame title={`Preview of ${path}`} doc={previewDocument(kind, text)} />;
}

const TABLE_ROWS = 1_000;

/** Separated text as a read-only table: the first row is the header, and at most the first 1,000 rows are drawn. */
function Table({ text, delimiter }: { text: string; delimiter: "," | "\t" }) {
  const { rows, total } = parseDelimited(text, delimiter, TABLE_ROWS + 1);
  return <Rows rows={rows} total={total} />;
}

/** Rows as a read-only table; `total` counts every row the source has, header included. */
function Rows({ rows, total }: { rows: string[][]; total: number }) {
  if (rows.length === 0) return <div className="ed-preview"><p className="ed-message">This file has no rows.</p></div>;
  const [head, ...body] = rows;
  const width = rows.reduce((most, row) => Math.max(most, row.length), 0);
  const cells = (row: string[]) => Array.from({ length: width }, (_, at) => row[at] ?? "");
  const shown = body.slice(0, TABLE_ROWS);
  return (
    <div className="ed-preview ed-table">
      <table>
        <thead><tr>{cells(head).map((cell, at) => <th key={at}>{cell}</th>)}</tr></thead>
        <tbody>{shown.map((row, at) => <tr key={at}>{cells(row).map((cell, index) => <td key={index}>{cell}</td>)}</tr>)}</tbody>
      </table>
      {total - 1 > shown.length ? <p className="ed-message" role="note">Showing the first {shown.length.toLocaleString()} rows of {(total - 1).toLocaleString()}.</p> : null}
    </div>
  );
}

/** An Excel or Word file: read by the app into cells or blocks of text, never opened by a program. */
export function OfficeView({ root, path, client }: { root: string; path: string; client: FsClient }) {
  const [shown, setShown] = useState<{ path: string; office: FsOffice | null; problem: string | null } | null>(null);
  const [sheet, setSheet] = useState(0);
  useEffect(() => {
    let alive = true;
    setShown(null);
    setSheet(0);
    if (!client.readOffice) { setShown({ path, office: null, problem: "This build cannot show Excel or Word files." }); return; }
    client.readOffice(root, path).then(
      (office) => { if (alive) setShown({ path, office, problem: null }); },
      (error: unknown) => { if (alive) setShown({ path, office: null, problem: error instanceof FsError || error instanceof Error ? error.message : String(error) }); }
    );
    return () => { alive = false; };
  }, [root, path, client]);
  if (!shown || shown.path !== path) return <div role="status" className="ed-message">Loading…</div>;
  if (!shown.office) return <div role="alert" className="ed-banner ed-problem"><span>{shown.problem}</span></div>;
  if (shown.office.kind === "document") {
    const { blocks, truncated } = shown.office;
    return <Frame title={`Document ${path}`} doc={themedPage(documentHtml(blocks as OfficeBlock[], truncated))} />;
  }
  const { sheets } = shown.office;
  if (sheets.length === 0) return <div className="ed-preview"><p className="ed-message">This workbook has no sheets.</p></div>;
  const current = sheets[Math.min(sheet, sheets.length - 1)];
  return (
    <div className="ed-sheets">
      <div role="tablist" aria-label="Sheets" className="ed-sheet-tabs">
        {sheets.map((s, at) => (
          <button key={at} type="button" role="tab" aria-selected={s === current} className="ed-sheet-tab" onClick={() => setSheet(at)}>{s.name || `Sheet ${at + 1}`}</button>
        ))}
      </div>
      <Rows rows={current.rows} total={current.totalRows} />
    </div>
  );
}

/** A PDF file: shown by the window's own PDF viewer, from a blob made here. Nothing is fetched. */
export function PdfView({ root, path, client }: { root: string; path: string; client: FsClient }) {
  const [shown, setShown] = useState<{ path: string; url: string | null; problem: string | null } | null>(null);
  useEffect(() => {
    let alive = true;
    let url: string | null = null;
    setShown(null);
    if (!client.readPdf) { setShown({ path, url: null, problem: "This build cannot show PDFs." }); return; }
    client.readPdf(root, path).then(
      (pdf) => {
        if (!alive) return;
        const bytes = Uint8Array.from(atob(pdf.base64), (char) => char.charCodeAt(0));
        url = URL.createObjectURL(new Blob([bytes], { type: "application/pdf" }));
        setShown({ path, url, problem: null });
      },
      (error: unknown) => { if (alive) setShown({ path, url: null, problem: error instanceof Error ? error.message : String(error) }); }
    );
    return () => { alive = false; if (url) URL.revokeObjectURL(url); };
  }, [root, path, client]);
  if (!shown || shown.path !== path) return <div role="status" className="ed-message">Loading…</div>;
  return shown.url ? <div className="ed-preview"><iframe title={`PDF ${path}`} src={shown.url} /></div> : <div role="alert" className="ed-banner ed-problem"><span>{shown.problem}</span></div>;
}

/** A picture file: read as a picture, not as text. */
export function ImageView({ root, path, client }: { root: string; path: string; client: FsClient }) {
  const [shown, setShown] = useState<{ path: string; url: string | null; problem: string | null } | null>(null);
  useEffect(() => {
    let alive = true;
    setShown(null);
    if (!client.readImage) { setShown({ path, url: null, problem: "This build cannot show pictures." }); return; }
    client.readImage(root, path).then(
      (image) => { if (alive) setShown({ path, url: image.dataUrl, problem: null }); },
      (error: unknown) => { if (alive) setShown({ path, url: null, problem: error instanceof FsError || error instanceof Error ? error.message : String(error) }); }
    );
    return () => { alive = false; };
  }, [root, path, client]);
  if (!shown || shown.path !== path) return <div role="status" className="ed-message">Loading…</div>;
  return shown.url ? <div className="ed-preview ed-picture"><img alt={path} src={shown.url} /></div> : <div role="alert" className="ed-banner ed-problem"><span>{shown.problem}</span></div>;
}
