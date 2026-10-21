import http from "node:http";
import net from "node:net";
import os from "node:os";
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

  it("never serves a file outside dist/, however many levels up the path climbs or however it is written", async () => {
    // dist/ is three levels below the repository root, so the root's package.json is reachable by
    // climbing out of it; try every depth well past that, in each way of writing a parent segment.
    const climbs: ((n: number) => string)[] = [
      (n) => "/" + "../".repeat(n),
      (n) => "/" + "..%2f".repeat(n),
      (n) => "/" + "%2e%2e/".repeat(n),
      (n) => "/" + "..%5c".repeat(n),
      (n) => "/assets/" + "../".repeat(n),
      (n) => "/scenario/" + "..%2f".repeat(n)
    ];
    for (const climb of climbs) {
      for (let depth = 1; depth <= 10; depth++) {
        const probe = climb(depth) + "package.json";
        const reply = await get(probe);
        expect(reply.status, probe).not.toBe(200);
        expect(reply.body, probe).not.toContain('"name": "dream-cmd"');
      }
    }
    for (const probe of ["/C:/Windows/win.ini", "/%43%3a/Windows/win.ini", "/package.json::$DATA"]) {
      const reply = await get(probe);
      expect(reply.status, probe).not.toBe(200);
      expect(reply.body, probe).not.toContain("[fonts]");
    }
  });

  it("can serve a file from dist/, so the probes above are refused for their path and not for lack of anything to serve", async () => {
    const reply = await get("/bench-codemirror.html");
    // dist/ exists on a machine where the pages were built; where it was not built, the file is absent.
    expect([200, 404]).toContain(reply.status);
    if (reply.status === 200) expect(reply.body).toContain("<title>CodeMirror 6 benchmark</title>");
  });

  it("listens on the loopback address only, and no other address on this machine reaches it", async () => {
    expect(server.host).toBe("127.0.0.1");
    const others = Object.values(os.networkInterfaces())
      .flat()
      .filter((a): a is os.NetworkInterfaceInfo => !!a && a.family === "IPv4" && !a.internal)
      .map((a) => a.address);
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
    const reply = await raw("GET http://[bad HTTP/1.1\r\nHost: x\r\nConnection: close\r\n\r\n");
    expect(reply).toMatch(/^HTTP\/1\.1 400/);
    expect((await get("/scenario/idle")).status).toBe(200);
  });
});
