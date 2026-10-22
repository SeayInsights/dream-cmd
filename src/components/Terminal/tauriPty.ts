import { Channel, invoke } from "@tauri-apps/api/core";
import type { PtyClient, PtyListener } from "./ptyClient";

// Rust sends output as raw bytes and the end of the program as the JSON message {"exit": code}, both over
// a channel passed to pty_spawn. A channel needs no webview permission, unlike listening for events.
type ChannelMessage = ArrayBuffer | { exit: number | null };

function isBytes(message: unknown): message is ArrayBuffer {
  return Object.prototype.toString.call(message) === "[object ArrayBuffer]";
}

function isExit(message: unknown): message is { exit: number | null } {
  if (typeof message !== "object" || message === null || !("exit" in message)) return false;
  const code = (message as { exit: unknown }).exit;
  return code === null || typeof code === "number";
}

// Rust errors arrive as strings; give callers an Error that carries the message.
async function rethrow<T>(call: Promise<T>): Promise<T> {
  try {
    return await call;
  } catch (error) {
    throw error instanceof Error ? error : new Error(String(error));
  }
}

export const tauriPtyClient: PtyClient = {
  async spawn(options, listener: PtyListener) {
    const onEvent = new Channel<ChannelMessage>();
    onEvent.onmessage = (message) => {
      if (isBytes(message)) listener.onOutput(new Uint8Array(message));
      else if (isExit(message)) listener.onExit(message.exit);
    };
    const id = await rethrow(invoke<number>("pty_spawn", { cwd: options.cwd ?? null, rows: options.rows, cols: options.cols, onEvent }));
    return {
      id,
      write: (data) => rethrow(invoke<void>("pty_write", { id, data })),
      resize: (rows, cols) => rethrow(invoke<void>("pty_resize", { id, rows, cols })),
      ack: (bytes) => rethrow(invoke<void>("pty_ack", { id, bytes })),
      kill: () => rethrow(invoke<void>("pty_kill", { id }))
    };
  }
};
