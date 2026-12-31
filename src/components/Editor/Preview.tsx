import { useEffect, useState } from "react";
import { FsError, type FsClient } from "../../fs/fsClient";
import { renderMarkdown } from "./markdown";

/** What a file can be shown as besides text. */
export type PreviewKind = "markdown" | "html" | "svg";

const PREVIEWS: Record<string, PreviewKind> = { md: "markdown", markdown: "markdown", html: "html", htm: "html", svg: "svg" };
const IMAGES = new Set(["png", "jpg", "jpeg", "gif", "webp", "bmp", "ico"]);
const extensionOf = (path: string) => path.slice(path.lastIndexOf(".") + 1).toLowerCase();

export const previewKindOf = (path: string): PreviewKind | null => (path.includes(".") ? PREVIEWS[extensionOf(path)] ?? null : null);
export const isImagePath = (path: string) => path.includes(".") && IMAGES.has(extensionOf(path));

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
  if (kind === "markdown") return `<!doctype html><html><head><meta charset="utf-8">${POLICY}<style>${themed()}</style></head><body>${renderMarkdown(text)}</body></html>`;
  return `<!doctype html><html><head><meta charset="utf-8">${POLICY}</head><body>${text}</body></html>`;
}

export function Preview({ kind, text, path }: { kind: PreviewKind; text: string; path: string }) {
  if (kind === "svg") {
    // A picture in an image element runs no script, whatever the file says.
    return <div className="ed-preview ed-picture"><img alt={path} src={`data:image/svg+xml;charset=utf-8,${encodeURIComponent(text)}`} /></div>;
  }
  return <div className="ed-preview"><iframe title={`Preview of ${path}`} sandbox="" srcDoc={previewDocument(kind, text)} /></div>;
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
