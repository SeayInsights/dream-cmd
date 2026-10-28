// Local static server for the benchmark pages. It also serves the scenario files named in
// manifest.json, and logs every response so the harness can say how many bytes a page loaded.
// It listens on 127.0.0.1 only and serves nothing that is not in dist/ or the manifest.
import http from "node:http";
import { readFile } from "node:fs/promises";
import path from "node:path";
import { fileURLToPath } from "node:url";

const here = path.dirname(fileURLToPath(import.meta.url));
const defaultDist = path.join(here, "dist");
const repoRoot = path.resolve(here, "../../..");

const types = {
  ".html": "text/html; charset=utf-8",
  ".js": "text/javascript; charset=utf-8",
  ".mjs": "text/javascript; charset=utf-8",
  ".css": "text/css; charset=utf-8",
  ".json": "application/json; charset=utf-8",
  ".ttf": "font/ttf",
  ".woff2": "font/woff2",
  ".svg": "image/svg+xml"
};

// Loopback only: nothing on the network can reach this server.
export const HOST = "127.0.0.1";

// distDir is for tests, which serve a temporary directory instead of the built pages.
export async function startServer({ distDir = defaultDist } = {}) {
  const dist = path.resolve(distDir);
  const manifest = JSON.parse(await readFile(path.join(here, "manifest.json"), "utf8"));
  const log = [];

  const server = http.createServer(async (req, res) => {
    let url;
    try {
      url = new URL(req.url ?? "/", "http://127.0.0.1");
    } catch {
      res.writeHead(400, { "content-type": "text/plain" });
      res.end("bad request");
      return;
    }
    const send = (status, body, type) => {
      res.writeHead(status, { "content-type": type, "cache-control": "no-store" });
      res.end(body);
      log.push({ path: url.pathname, status, bytes: Buffer.byteLength(body) });
    };
    try {
      if (url.pathname.startsWith("/scenario/")) {
        const name = decodeURIComponent(url.pathname.slice("/scenario/".length));
        const entries = manifest.scenarios[name];
        if (!entries) return send(404, "unknown scenario", "text/plain");
        const files = [];
        for (const entry of entries) {
          const full = entry.base === "repo" ? path.join(repoRoot, entry.path) : entry.path;
          files.push({ name: path.basename(entry.path), text: await readFile(full, "utf8") });
        }
        return send(200, JSON.stringify(files), types[".json"]);
      }
      const relative = url.pathname === "/" ? "/index.html" : url.pathname;
      const full = path.normalize(path.join(dist, relative));
      // URL parsing already collapses ".." segments (including %2e and backslash forms), so this check is a
      // second line of defence; serve.test.ts covers the ways a path could still get past the parser.
      if (!full.startsWith(dist + path.sep)) return send(403, "forbidden", "text/plain");
      return send(200, await readFile(full), types[path.extname(full)] ?? "application/octet-stream");
    } catch {
      return send(404, "not found", "text/plain");
    }
  });

  await new Promise((resolve) => server.listen(0, HOST, resolve));
  return {
    host: HOST,
    // The address the socket is really bound to, which is what decides who can connect.
    boundAddress: server.address().address,
    port: server.address().port,
    log,
    close: () => new Promise((resolve) => server.close(resolve))
  };
}
