import fs from "node:fs";
import http from "node:http";
import net from "node:net";
import os from "node:os";
import path from "node:path";
import { afterAll, beforeAll, describe, expect, it } from "vitest";
import { startServer, type BenchServer } from "./serve.mjs";

// The benchmark server listens on localhost and serves only its static directory and the files named
// in manifest.json. These tests send it requests a careless server would answer with other files,
// and one that used to crash it. The static directory is a temporary one holding a known file and,
// beside it, a secret, so a refusal is a refusal of the path and not for lack of anything to serve.
const SECRET = "SECRET-BESIDE-THE-STATIC-DIRECTORY";
let server: BenchServer; // default static directory, for the manifest scenarios
let sandbox: BenchServer; // temporary static directory
let root: string;

beforeAll(async () => {
  root = fs.mkdtempSync(path.join(os.tmpdir(), "bench-serve-"));
  fs.writeFileSync(path.join(root, "secret.txt"), SECRET);
  fs.mkdirSync(path.join(root, "dist", "assets"), { recursive: true });
  fs.writeFileSync(path.join(root, "dist", "ok.txt"), "served-ok");
  fs.writeFileSync(path.join(root, "dist", "assets", "a.js"), "export const a = 1;\n");
  server = await startServer();
  sandbox = await startServer({ distDir: path.join(root, "dist") });
});

afterAll(async () => {
  await server.close();
  await sandbox.close();
  fs.rmSync(root, { recursive: true, force: true });
});

function get(target: BenchServer, requestPath: string): Promise<{ status: number; body: string }> {
  return new Promise((resolve, reject) => {
    http
      .get({ host: "127.0.0.1", port: target.port, path: requestPath }, (res) => {
        const chunks: Buffer[] = [];
        res.on("data", (c: Buffer) => chunks.push(c));
        res.on("end", () => resolve({ status: res.statusCode ?? 0, body: Buffer.concat(chunks).toString("utf8") }));
      })
      .on("error", reject);
  });
}

function raw(target: BenchServer, request: string): Promise<string> {
  return new Promise((resolve, reject) => {
    const socket = net.connect(target.port, "127.0.0.1", () => socket.write(request));
    let out = "";
    socket.on("data", (d) => (out += d.toString("utf8")));
    socket.on("close", () => resolve(out));
    socket.on("error", reject);
    setTimeout(() => socket.destroy(), 1500);
  });
}

describe("benchmark server", () => {
  it("serves a manifest scenario as the files' names and text", async () => {
    const reply = await get(server, "/scenario/idle");
    expect(reply.status).toBe(200);
    const files = JSON.parse(reply.body) as { name: string; text: string }[];
    expect(files.map((f) => f.name)).toEqual(["App.tsx"]);
    expect(files[0].text).toContain("export");
  });

  it("refuses a scenario that is not in the manifest", async () => {
    expect((await get(server, "/scenario/not-a-scenario")).status).toBe(404);
    expect((await get(server, "/scenario/..%2f..%2fpackage.json")).status).toBe(404);
  });

  it("serves files from its static directory, so a refusal below is a refusal of the path", async () => {
    const ok = await get(sandbox, "/ok.txt");
    expect(ok.status).toBe(200);
    expect(ok.body).toBe("served-ok");
    const nested = await get(sandbox, "/assets/a.js");
    expect(nested.status).toBe(200);
    expect(nested.body).toContain("export const a");
  });

  it("logs each response with its path, its status and the bytes it sent, which are what the benchmark calls loaded bytes", async () => {
    const before = sandbox.log.length;
    const ok = await get(sandbox, "/ok.txt");
    const js = await get(sandbox, "/assets/a.js");
    const missing = await get(sandbox, "/nothing-here.txt");
    const entries = sandbox.log.slice(before);
    expect(entries).toEqual([
      { path: "/ok.txt", status: 200, bytes: Buffer.byteLength(ok.body) },
      { path: "/assets/a.js", status: 200, bytes: Buffer.byteLength(js.body) },
      { path: "/nothing-here.txt", status: 404, bytes: Buffer.byteLength(missing.body) }
    ]);
    // Known sizes, so a log that recorded zero or the wrong length could not agree with them.
    expect(entries.map((entry) => entry.bytes)).toEqual([9, 20, 9]);
  });

  it("logs the path without its query string, as the pages are requested with one", async () => {
    const before = sandbox.log.length;
    expect((await get(sandbox, "/ok.txt?scenario=idle")).body).toBe("served-ok");
    expect(sandbox.log.slice(before)).toEqual([{ path: "/ok.txt", status: 200, bytes: 9 }]);
  });

  it("logs a scenario response with the length of the JSON it sent, counting bytes and not characters", async () => {
    const before = server.log.length;
    const reply = await get(server, "/scenario/idle");
    const entry = server.log.slice(before)[0];
    expect(entry).toMatchObject({ path: "/scenario/idle", status: 200 });
    expect(entry.bytes).toBe(Buffer.byteLength(reply.body, "utf8"));
    expect(entry.bytes).toBeGreaterThan(1000);
  });

  it("never serves the secret beside its static directory, however many levels the path climbs or however it is written", async () => {
    const climbs: ((n: number) => string)[] = [
      (n) => "/" + "../".repeat(n),
      (n) => "/" + "..%2f".repeat(n),
      (n) => "/" + "..%2F".repeat(n),
      (n) => "/" + "%2e%2e/".repeat(n),
      (n) => "/" + "%2e%2e%2f".repeat(n),
      (n) => "/" + "..%5c".repeat(n),
      (n) => "/" + "..\\".repeat(n),
      (n) => "/assets/" + "../".repeat(n),
      (n) => "/assets/" + "..%2f".repeat(n),
      (n) => "/scenario/" + "..%2f".repeat(n)
    ];
    for (const climb of climbs) {
      for (let depth = 1; depth <= 10; depth++) {
        const probe = climb(depth) + "secret.txt";
        const reply = await get(sandbox, probe);
        expect(reply.body, probe).not.toContain(SECRET);
        expect(reply.status, probe).not.toBe(200);
      }
    }
  });

  it("listens on the loopback address and nothing wider", async () => {
    expect(server.host).toBe("127.0.0.1");
    expect(server.boundAddress).toBe("127.0.0.1");
    expect(sandbox.boundAddress).toBe("127.0.0.1");
  });

  it("is not reachable on any other address this machine has", async () => {
    const others = Object.values(os.networkInterfaces())
      .flat()
      .filter((a): a is os.NetworkInterfaceInfo => !!a && a.family === "IPv4" && !a.internal)
      .map((a) => a.address);
    // A machine with no address besides loopback has nothing to try; the test above covers it.
    for (const address of others) {
      const refused = await new Promise<boolean>((resolve) => {
        const socket = net.connect(server.port, address);
        socket.on("connect", () => {
          socket.destroy();
          resolve(false);
        });
        socket.on("error", () => resolve(true));
        setTimeout(() => {
          socket.destroy();
          resolve(true);
        }, 1500);
      });
      expect(refused, `reachable on ${address}`).toBe(true);
    }
  });

  it("answers a malformed request line with 400 and keeps serving", async () => {
    const reply = await raw(server, "GET http://[bad HTTP/1.1\r\nHost: x\r\nConnection: close\r\n\r\n");
    expect(reply).toMatch(/^HTTP\/1\.1 400/);
    expect((await get(server, "/scenario/idle")).status).toBe(200);
  });
});
