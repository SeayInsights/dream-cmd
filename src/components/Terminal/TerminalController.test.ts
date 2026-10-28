import { describe, expect, it } from "vitest";
import { FakePtyClient } from "./fakePty";
import { TerminalController, type TerminalLike } from "./TerminalController";

// The controller is the wiring between a terminal widget and a PTY: keystrokes in, bytes out, resize,
// exit, and teardown. It is tested against stand-ins for both, so every rule is stated here once.
class FakeTerm implements TerminalLike {
  rows = 24;
  cols = 80;
  readonly written: Array<string | Uint8Array> = [];
  private pending: Array<() => void> = [];
  private dataListeners = new Set<(data: string) => void>();
  private resizeListeners = new Set<(size: { rows: number; cols: number }) => void>();

  write(data: string | Uint8Array, callback?: () => void): void {
    this.written.push(data);
    if (callback) this.pending.push(callback);
  }
  /** The terminal finishing the writes it was given, which is when the controller may acknowledge them. */
  flush(): void {
    const callbacks = this.pending;
    this.pending = [];
    callbacks.forEach((cb) => cb());
  }
  onData(callback: (data: string) => void) {
    this.dataListeners.add(callback);
    return { dispose: () => void this.dataListeners.delete(callback) };
  }
  onResize(callback: (size: { rows: number; cols: number }) => void) {
    this.resizeListeners.add(callback);
    return { dispose: () => void this.resizeListeners.delete(callback) };
  }
  type(data: string): void {
    [...this.dataListeners].forEach((l) => l(data));
  }
  resizeTo(rows: number, cols: number): void {
    this.rows = rows;
    this.cols = cols;
    [...this.resizeListeners].forEach((l) => l({ rows, cols }));
  }
  get listenerCount(): number {
    return this.dataListeners.size + this.resizeListeners.size;
  }
  text(): string {
    return this.written.map((w) => (typeof w === "string" ? w : new TextDecoder().decode(w))).join("");
  }
}

const settle = () => new Promise<void>((resolve) => setTimeout(resolve, 0));
const bytes = (s: string) => new TextEncoder().encode(s);

function setup() {
  const term = new FakeTerm();
  const client = new FakePtyClient();
  const controller = new TerminalController(term, client, { cwd: "C:/work" });
  return { term, client, controller };
}

describe("TerminalController", () => {
  it("starts one session at the size and in the directory the terminal has", async () => {
    const { term, client, controller } = setup();
    term.rows = 31;
    term.cols = 97;
    await controller.start();
    expect(client.spawns).toHaveLength(1);
    expect(client.spawns[0].options).toEqual({ rows: 31, cols: 97, cwd: "C:/work" });
  });

  it("sends keystrokes typed after the session started straight to it, in order", async () => {
    const { term, client, controller } = setup();
    await controller.start();
    term.type("l");
    term.type("s");
    term.type("\r");
    await settle();
    expect(client.handles[0].writes).toEqual(["l", "s", "\r"]);
  });

  it("holds keystrokes typed while the session is still starting and delivers them, in order, once it has", async () => {
    const { term, client, controller } = setup();
    const release = client.hold();
    const started = controller.start();
    term.type("a");
    term.type("b");
    term.type("c");
    expect(client.handles).toHaveLength(0);
    release();
    await started;
    await settle();
    expect(client.handles[0].writes.join("")).toBe("abc");
  });

  it("writes output to the terminal and acknowledges its length only after the terminal has taken it", async () => {
    const { term, client, controller } = setup();
    await controller.start();
    client.output(0, bytes("hello\r\n"));
    client.output(0, new Uint8Array([0xe2, 0x82]));
    expect(term.written).toHaveLength(2);
    await settle();
    expect(client.handles[0].acks, "nothing is acknowledged until the terminal has written it").toEqual([]);
    term.flush();
    await settle();
    expect(client.handles[0].acks).toEqual([7, 2]);
  });

  it("passes output bytes to the terminal unchanged, including bytes that are not valid text", async () => {
    const { term, client, controller } = setup();
    await controller.start();
    const raw = new Uint8Array([0x1b, 0x5b, 0x33, 0x31, 0x6d, 0xff, 0xfe, 0x00]);
    client.output(0, raw);
    expect(term.written[0]).toBeInstanceOf(Uint8Array);
    expect(Array.from(term.written[0] as Uint8Array)).toEqual(Array.from(raw));
  });

  it("acknowledges output that arrived before the session id was known once it is", async () => {
    const { term, client, controller } = setup();
    const release = client.hold();
    const started = controller.start();
    client.output(0, bytes("early"));
    term.flush();
    release();
    await started;
    await settle();
    expect(client.handles[0].acks).toEqual([5]);
  });

  it("sends a resize to the session", async () => {
    const { term, client, controller } = setup();
    await controller.start();
    term.resizeTo(40, 132);
    await settle();
    expect(client.handles[0].resizes).toEqual([[40, 132]]);
  });

  it("applies only the latest size, once, when the terminal was resized while the session was starting", async () => {
    const { term, client, controller } = setup();
    const release = client.hold();
    const started = controller.start();
    term.resizeTo(30, 100);
    term.resizeTo(35, 110);
    release();
    await started;
    await settle();
    expect(client.handles[0].resizes).toEqual([[35, 110]]);
  });

  it("sends no resize when the size is back to what the session started with", async () => {
    const { term, client, controller } = setup();
    const release = client.hold();
    const started = controller.start();
    term.resizeTo(30, 100);
    term.resizeTo(24, 80);
    release();
    await started;
    await settle();
    expect(client.handles[0].resizes).toEqual([]);
  });

  it("says once, after all earlier output, that the process ended, and stops sending keystrokes", async () => {
    const { term, client, controller } = setup();
    await controller.start();
    client.output(0, bytes("last words\r\n"));
    client.exit(0, 3);
    client.exit(0, 3);
    const text = term.text();
    expect(text).toContain("last words");
    expect(text.indexOf("last words")).toBeLessThan(text.indexOf("[process exited with code 3]"));
    expect(text.match(/\[process exited/g)).toHaveLength(1);
    term.type("ignored");
    await settle();
    expect(client.handles[0].writes).toEqual([]);
  });

  it("says plainly when the process ended without an exit code", async () => {
    const { term, client, controller } = setup();
    await controller.start();
    client.exit(0, null);
    expect(term.text()).toContain("[process ended]");
  });

  it("does not ask to kill a session that has already ended", async () => {
    const { client, controller } = setup();
    await controller.start();
    client.exit(0, 0);
    controller.dispose();
    await settle();
    expect(client.handles[0].kills).toBe(0);
  });

  it("kills a running session once on dispose, stops listening, and ignores later output", async () => {
    const { term, client, controller } = setup();
    await controller.start();
    expect(term.listenerCount).toBe(2);
    controller.dispose();
    controller.dispose();
    await settle();
    expect(client.handles[0].kills).toBe(1);
    expect(term.listenerCount).toBe(0);
    const before = term.written.length;
    client.output(0, bytes("after"));
    client.exit(0, 0);
    expect(term.written).toHaveLength(before);
  });

  it("kills a session that was still starting when it was disposed, as soon as it exists", async () => {
    const { client, controller } = setup();
    const release = client.hold();
    const started = controller.start();
    controller.dispose();
    release();
    await started;
    await settle();
    expect(client.handles).toHaveLength(1);
    expect(client.handles[0].kills, "no orphaned session").toBe(1);
    expect(client.handles[0].writes).toEqual([]);
  });

  it("shows why the session could not start, throws nothing, and sends no keystrokes", async () => {
    const { term, client, controller } = setup();
    client.spawnError = new Error("too many terminals open (16)");
    await expect(controller.start()).resolves.toBeUndefined();
    expect(term.text()).toContain("[could not start the terminal: too many terminals open (16)]");
    term.type("x");
    await settle();
    expect(client.handles).toHaveLength(0);
  });

  it("reports a failed write once, and not again for the next failures", async () => {
    const { term, client, controller } = setup();
    await controller.start();
    client.handles[0].writeError = new Error("no such session: 1");
    term.type("a");
    term.type("b");
    await settle();
    expect(term.text().match(/\[terminal error: no such session: 1\]/g)).toHaveLength(1);
  });

  it("reports nothing for a failure that arrives after the process ended or the terminal was closed", async () => {
    const { term, client, controller } = setup();
    await controller.start();
    client.handles[0].writeError = new Error("late");
    term.type("a");
    client.exit(0, 0);
    await settle();
    expect(term.text()).not.toContain("[terminal error");
  });
});
