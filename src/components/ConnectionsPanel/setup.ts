// Helpers for setting up a connection: a few well-known servers to start from, a reader for a project's `.mcp.json`, and plain words for
// why a connection could not be read. Nothing here talks to a server or writes anything: each result fills in the form the owner reviews.

import type { AddKind } from "./connections";

export interface Preset {
  id: string;
  label: string;
  name: string;
  kind: AddKind;
  command: string;
  args: string[];
  /** Said under the form: what to change before adding. */
  note: string;
}

/** Reference servers from the Model Context Protocol project. The owner reads and changes the form before anything is added. */
export const PRESETS: Preset[] = [
  { id: "filesystem", label: "Files in a folder", name: "files", kind: "mcp-stdio", command: "npx", args: ["-y", "@modelcontextprotocol/server-filesystem", "C:/path/to/folder"], note: "Replace the last argument with the one folder this server may read and write. It needs Node.js (npx)." },
  { id: "memory", label: "Memory (a small knowledge graph)", name: "memory", kind: "mcp-stdio", command: "npx", args: ["-y", "@modelcontextprotocol/server-memory"], note: "Keeps what an agent tells it in a file on this computer. It needs Node.js (npx)." },
  { id: "thinking", label: "Sequential thinking", name: "thinking", kind: "mcp-stdio", command: "npx", args: ["-y", "@modelcontextprotocol/server-sequential-thinking"], note: "Gives an agent a tool for working through a problem in steps. It needs Node.js (npx)." },
  { id: "fetch", label: "Fetch web pages", name: "fetch", kind: "mcp-stdio", command: "uvx", args: ["mcp-server-fetch"], note: "Lets an agent read web pages. It needs uv (uvx). It can reach any address your computer can." }
];

export interface Imported {
  name: string;
  kind: AddKind;
  command: string;
  args: string[];
  url: string;
  /** Names of environment variables or headers the server was given a value for. The values are never read: the owner chooses where each secret is kept. */
  secretNames: string[];
}

/** The server name as a connection name: letters, digits and `-`, at most 32. */
export function connectionName(raw: string): string {
  return raw.replace(/[^A-Za-z0-9-]+/g, "-").replace(/^-+|-+$/g, "").slice(0, 32);
}

/**
 * The servers a `.mcp.json` file lists (`{ "mcpServers": { "name": { "command", "args", "env" } | { "url", "headers" } } }`). Values of `env` and
 * `headers` are dropped; only their names are kept. A server that is neither a command nor an address is skipped and counted.
 */
export function parseMcpJson(text: string): { servers: Imported[]; skipped: number } | { error: string } {
  let root: unknown;
  try {
    root = JSON.parse(text);
  } catch {
    return { error: "That file is not valid JSON." };
  }
  const table = root !== null && typeof root === "object" ? (root as Record<string, unknown>).mcpServers : undefined;
  if (table === null || typeof table !== "object" || Array.isArray(table)) return { error: 'That file has no "mcpServers" list.' };
  const servers: Imported[] = [];
  let skipped = 0;
  for (const [rawName, value] of Object.entries(table as Record<string, unknown>)) {
    const entry = value !== null && typeof value === "object" ? (value as Record<string, unknown>) : {};
    const name = connectionName(rawName);
    const names = (field: unknown) => (field !== null && typeof field === "object" && !Array.isArray(field) ? Object.keys(field as object) : []);
    if (name === "") { skipped += 1; continue; }
    if (typeof entry.command === "string" && entry.command.trim() !== "") {
      const args = Array.isArray(entry.args) ? entry.args.filter((a): a is string => typeof a === "string") : [];
      servers.push({ name, kind: "mcp-stdio", command: entry.command.trim(), args, url: "", secretNames: names(entry.env) });
    } else if (typeof entry.url === "string" && /^https?:\/\//i.test(entry.url.trim())) {
      servers.push({ name, kind: "mcp-http", command: "", args: [], url: entry.url.trim(), secretNames: names(entry.headers) });
    } else {
      skipped += 1;
    }
  }
  return { servers, skipped };
}

/** Why a connection could not be read, in a few plain kinds with what to try. The message the server gave is still shown after it. */
export function classifyConnectionError(message: string): { kind: "missing-program" | "timeout" | "unauthorized" | "refused" | "other"; hint: string } {
  const text = message.toLowerCase();
  if (/not found|no such file|cannot find|is not recognized|enoent|program not/.test(text)) return { kind: "missing-program", hint: "The program could not be started. Check the command is installed and on your PATH (npx needs Node.js, uvx needs uv)." };
  if (/timed out|timeout|did not answer|too long/.test(text)) return { kind: "timeout", hint: "The server did not answer in time. A first start can be slow while it downloads; try Read tools again." };
  if (/401|403|unauthori[sz]ed|forbidden|invalid token|bad credentials|permission denied/.test(text)) return { kind: "unauthorized", hint: "The server refused the credentials. Check the secret the connection uses is set and still valid." };
  if (/refused|unreachable|dns|resolve|network|connect/.test(text)) return { kind: "refused", hint: "The address could not be reached. Check the address and your network." };
  return { kind: "other", hint: "" };
}
