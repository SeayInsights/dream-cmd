import http from "node:http";
import net from "node:net";
import { afterAll, beforeAll, describe, expect, it } from "vitest";
import { startServer, type BenchServer } from "./serve.mjs";

// The benchmark server listens on localhost and serves only dist/ and the files named in
// manifest.json. These tests send it requests a careless server would answer with other files,
// and one that used to crash it.
let server: BenchServer;
beforeAll(async () => {
  server = await startServer();
});
afterAll(async () => {
  await server.close();
});

function get(path: string): Promise<{ status: number; body: string }> {
  return new Promise((resolve, reject) => {
    http
      .get({ host: "127.0.0.1", port: server.port, path }, (res) => {
        const chunks: Buffer[] = [];
        res.on("data", (c: Buffer) => chunks.push(c));
        res.on("end", () => resolve({ status: res.statusCode ?? 0, body: Buffer.concat(chunks).toString("utf8") }));
      })
      .on("error", reject);
  });
}

function raw(request: string): Promise<string> {
  return new Promise((resolve, reject) => {
    const socket = net.connect(server.port, "127.0.0.1", () => socket.write(request));
    let out = "";
    socket.on("data", (d) => (out += d.toString("utf8")));
    socket.on("close", () => resolve(out));
    socket.on("error", reject);
    setTimeout(() => socket.destroy(), 1500);
  });
}

describe("benchmark server", () => {
  it("serves a manifest scenario as the files' names and text", async () => {
    const reply = await get("/scenario/idle");
    expect(reply.status).toBe(200);
    const files = JSON.parse(reply.body) as { name: string; text: string }[];
    expect(files.map((f) => f.name)).toEqual(["App.tsx"]);
    expect(files[0].text).toContain("export");
  });

  it("refuses a scenario that is not in the manifest", async () => {
    expect((await get("/scenario/not-a-scenario")).status).toBe(404);
    expect((await get("/scenario/..%2f..%2fpackage.json")).status).toBe(404);
  });

  it("never serves a file outside dist/, whatever the path looks like", async () => {
    const probes = [
      "/../../../package.json",
      "/..%2f..%2f..%2fpackage.json",
      "/%2e%2e/%2e%2e/%2e%2e/package.json",
      "/..%5c..%5c..%5cpackage.json",
      "/assets/../../../../package.json",
      "/C:/Windows/win.ini",
      "/%43%3a/Windows/win.ini",
      "/package.json::$DATA"
    ];
    for (const probe of probes) {
      const reply = await get(probe);
      expect(reply.status, probe).not.toBe(200);
      expect(reply.body, probe).not.toContain('"name": "dream-cmd"');
      expect(reply.body, probe).not.toContain("[fonts]");
    }
  });

  it("answers a malformed request line with 400 and keeps serving", async () => {
    const reply = await raw("GET http://[bad HTTP/1.1\r\nHost: x\r\nConnection: close\r\n\r\n");
    expect(reply).toMatch(/^HTTP\/1\.1 400/);
    expect((await get("/scenario/idle")).status).toBe(200);
  });
});
