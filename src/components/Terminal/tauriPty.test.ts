import { beforeEach, describe, expect, it, vi } from "vitest";

const { invoke, FakeChannel } = vi.hoisted(() => {
  class FakeChannel {
    onmessage: (message: unknown) => void = () => {};
  }
  return { invoke: vi.fn(), FakeChannel };
});
vi.mock("@tauri-apps/api/core", () => ({ invoke, Channel: FakeChannel }));

import { tauriPtyClient } from "./tauriPty";

const listener = () => ({ onOutput: vi.fn(), onExit: vi.fn() });

describe("tauriPtyClient", () => {
  beforeEach(() => invoke.mockReset());

  it("starts a session through pty_spawn with the size, the directory and a channel, and returns the session id", async () => {
    invoke.mockResolvedValueOnce(7);
    const handle = await tauriPtyClient.spawn({ rows: 30, cols: 100, cwd: "C:/work" }, listener());
    expect(handle.id).toBe(7);
    const [command, args] = invoke.mock.calls[0];
    expect(command).toBe("pty_spawn");
    expect(args).toMatchObject({ rows: 30, cols: 100, cwd: "C:/work" });
    expect(args.onEvent).toBeInstanceOf(FakeChannel);
  });

  it("sends no directory as null, and asks for nothing but the size, the directory and the channel: never a program or arguments", async () => {
    invoke.mockResolvedValueOnce(1);
    await tauriPtyClient.spawn({ rows: 24, cols: 80 }, listener());
    const args = invoke.mock.calls[0][1];
    expect(args.cwd).toBeNull();
    expect(Object.keys(args).sort()).toEqual(["cols", "cwd", "onEvent", "rows"]);
  });

  it("gives each handle method its own command and the session id", async () => {
    invoke.mockResolvedValueOnce(9).mockResolvedValue(undefined);
    const handle = await tauriPtyClient.spawn({ rows: 24, cols: 80 }, listener());
    await handle.write("ls\r");
    await handle.resize(40, 120);
    await handle.ack(512);
    await handle.kill();
    expect(invoke.mock.calls.slice(1)).toEqual([
      ["pty_write", { id: 9, data: "ls\r" }],
      ["pty_resize", { id: 9, rows: 40, cols: 120 }],
      ["pty_ack", { id: 9, bytes: 512 }],
      ["pty_kill", { id: 9 }]
    ]);
  });

  it("turns bytes from the channel into output and an exit message into an exit, and ignores anything else", async () => {
    invoke.mockResolvedValueOnce(1);
    const l = listener();
    await tauriPtyClient.spawn({ rows: 24, cols: 80 }, l);
    const channel = invoke.mock.calls[0][1].onEvent as InstanceType<typeof FakeChannel>;

    const bytes = new Uint8Array([104, 105, 255, 0]).buffer;
    channel.onmessage(bytes);
    expect(l.onOutput).toHaveBeenCalledTimes(1);
    expect(Array.from(l.onOutput.mock.calls[0][0] as Uint8Array)).toEqual([104, 105, 255, 0]);

    channel.onmessage({ exit: 3 });
    expect(l.onExit).toHaveBeenLastCalledWith(3);
    channel.onmessage({ exit: null });
    expect(l.onExit).toHaveBeenLastCalledWith(null);

    channel.onmessage("surprise");
    channel.onmessage({ something: "else" });
    channel.onmessage(null);
    expect(l.onOutput).toHaveBeenCalledTimes(1);
    expect(l.onExit).toHaveBeenCalledTimes(2);
  });

  it("rejects with an Error that carries the message Rust sent, from any of the commands", async () => {
    invoke.mockRejectedValueOnce("too many terminals open (16)");
    await expect(tauriPtyClient.spawn({ rows: 24, cols: 80 }, listener())).rejects.toThrow("too many terminals open (16)");
    invoke.mockResolvedValueOnce(2).mockRejectedValueOnce("no such session: 2");
    const handle = await tauriPtyClient.spawn({ rows: 24, cols: 80 }, listener());
    await expect(handle.write("x")).rejects.toThrow("no such session: 2");
  });
});
