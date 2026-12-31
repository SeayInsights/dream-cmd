import type { OfficeBlock } from "../../fs/fsClient";
import { escapeHtml } from "./markdown";

/**
 * The blocks of a Word file as a page of markup. The blocks are plain strings read by the app, and every string
 * is escaped before it goes in; the only tags made here are the ones below. The page is shown in the frame that
 * has no script, form, popup or same-origin allowance.
 */
export function documentHtml(blocks: OfficeBlock[], truncated: boolean): string {
  const out: string[] = [];
  let list = false;
  for (const block of blocks) {
    if (block.kind !== "listItem" && list) {
      out.push("</ul>");
      list = false;
    }
    if (block.kind === "listItem") {
      if (!list) out.push("<ul>");
      list = true;
      out.push(`<li>${escapeHtml(block.text)}</li>`);
    } else if (block.kind === "heading") {
      const level = Math.min(6, Math.max(1, Math.trunc(block.level) || 1));
      out.push(`<h${level}>${escapeHtml(block.text)}</h${level}>`);
    } else if (block.kind === "table") {
      const rows = block.rows.map((row) => `<tr>${row.map((cell) => `<td>${escapeHtml(cell).replace(/\n/g, "<br>")}</td>`).join("")}</tr>`);
      out.push(`<table>${rows.join("")}</table>`);
    } else {
      out.push(`<p>${escapeHtml(block.text).replace(/\t/g, "&emsp;")}</p>`);
    }
  }
  if (list) out.push("</ul>");
  if (truncated) out.push("<p><em>The rest of the document is not shown.</em></p>");
  return out.length === 0 ? "<p><em>This document has no text.</em></p>" : out.join("");
}
