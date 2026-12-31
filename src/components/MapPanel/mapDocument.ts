import type { ImportLink, MapFiles, MapImports } from "./mapClient";

/** Where the saved map lives in the project, so an agent can read it instead of reading the code again. */
export const MAP_DIR = ".dream-command";
export const MAP_MARKDOWN = `${MAP_DIR}/map.md`;
export const MAP_JSON = `${MAP_DIR}/map.json`;
export const MAP_SUMMARY = `${MAP_DIR}/map-summary.md`;

/** The most links and example lines written, and the most characters of the map sent to an agent to summarise. */
const MAX_LINKS = 60;
const MAX_EXAMPLES = 2;
export const SUMMARY_PROMPT_LIMIT = 12_000;

const nameOf = (layer: string) => (layer === "" ? "(top level)" : layer);

/** Mermaid flowchart source: a node per folder, an arrow per link (dotted when it points back up), numbered by file pairs. */
export function mermaidOf(imports: MapImports): string {
  const rank = new Map(imports.layers.map((layer) => [layer.name, layer.rank]));
  const id = new Map(imports.layers.map((layer, at) => [layer.name, `n${at}`]));
  const label = (text: string) => text.replace(/"/g, "#quot;");
  const lines = ["flowchart TD"];
  for (const layer of imports.layers) lines.push(`  ${id.get(layer.name)}["${label(nameOf(layer.name))} (${layer.files})"]`);
  for (const link of imports.links) {
    const from = id.get(link.from);
    const to = id.get(link.to);
    if (!from || !to) continue;
    const back = (rank.get(link.to) ?? 0) <= (rank.get(link.from) ?? 0);
    lines.push(`  ${from} ${back ? "-.->" : "-->"}|${link.pairs}| ${to}`);
  }
  return lines.join("\n");
}

const example = (link: ImportLink) => link.examples.slice(0, MAX_EXAMPLES).map((e) => `${e.from}:${e.line} → ${e.to}`).join("; ");

/** The map as Markdown, small enough to read whole. Every figure is counted from the files; nothing here was written by a model. */
export function mapMarkdown(files: MapFiles, imports: MapImports | null): string {
  const out = ["# Map of this folder", "", "Counted from the files by Dream Command. Regenerate it from the Map tab; do not edit it by hand.", "", `${files.total} files.`, "", "## Folders", ""];
  for (const layer of files.layers) {
    out.push(`- ${nameOf(layer.name)}: ${layer.files}${layer.inside.length > 0 ? ` (${layer.inside.map((sub) => `${sub.name} ${sub.files}`).join(", ")})` : ""}`);
  }
  out.push("", "## File types", "", files.types.map((type) => `${type.name} ${type.files}`).join(", "));
  if (imports && imports.layers.length > 0) {
    out.push("", "## How the folders import each other", "", `Read from ${imports.parsed} source files. Rows run from the folders nothing else imports (top) to the ones only others import (bottom).`, "");
    const rows = new Map<number, string[]>();
    for (const layer of imports.layers) rows.set(layer.rank, [...(rows.get(layer.rank) ?? []), `${nameOf(layer.name)} (${layer.files})`]);
    for (const [rank, names] of [...rows].sort((a, b) => a[0] - b[0])) out.push(`${rank + 1}. ${names.join(", ")}`);
    out.push("", "### Links", "");
    const links = [...imports.links].sort((a, b) => b.pairs - a.pairs).slice(0, MAX_LINKS);
    for (const link of links) out.push(`- ${nameOf(link.from)} → ${nameOf(link.to)} (${link.pairs} file pairs), for example ${example(link)}`);
    if (imports.links.length > links.length) out.push(`- … and ${imports.links.length - links.length} smaller links.`);
    const hubs = imports.files.filter((file) => file.importedBy > 0).sort((a, b) => b.importedBy - a.importedBy || a.path.localeCompare(b.path)).slice(0, 10);
    if (hubs.length > 0) out.push("", "### Most imported files", "", ...hubs.map((file) => `- ${file.path}: imported by ${file.importedBy} files`));
    for (const notice of imports.notices) out.push("", `Note: ${notice}`);
    out.push("", "### Diagram", "", "```mermaid", mermaidOf(imports), "```");
  }
  return `${out.join("\n")}\n`;
}

/** The same map as data, for a program to read. */
export function mapJson(files: MapFiles, imports: MapImports | null): string {
  return `${JSON.stringify({ total: files.total, folders: files.layers, types: files.types, imports: imports ? { parsed: imports.parsed, layers: imports.layers, links: imports.links } : null }, null, 2)}\n`;
}

/** The one request an agent gets: the map, cut to a limit, and a plain ask. The agent is told not to use tools, so it reads nothing else. */
export function summaryPrompt(markdown: string): string {
  const map = markdown.length > SUMMARY_PROMPT_LIMIT ? `${markdown.slice(0, SUMMARY_PROMPT_LIMIT)}\n… (the rest of the map was left out)` : markdown;
  return `Below is a map of a project folder, counted from its files. Write a short summary of the project for a new developer: what the main folders are for, how they depend on each other, and where to start reading. Use only this map; do not use any tool or read any file. At most 300 words, in Markdown.\n\n${map}`;
}
