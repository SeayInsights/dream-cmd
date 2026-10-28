import type { PtyClient, PtyHandle } from "./ptyClient";

// The part of an xterm terminal the controller uses, so it can be driven by a stand-in in tests.
export interface Disposable {
  dispose(): void;
}

export interface TerminalLike {
  readonly rows: number;
  readonly cols: number;
  write(data: string | Uint8Array, callback?: () => void): void;
  onData(callback: (data: string) => void): Disposable;
  onResize(callback: (size: { rows: number; cols: number }) => void): Disposable;
}

const message = (error: unknown) => (error instanceof Error ? error.message : String(error));

/**
 * Connects a terminal to a PTY: keystrokes go in, output comes out, the size follows the window, and the
 * session ends with the terminal. It never leaves a session behind: closing before the session has
 * started ends it as soon as it exists.
 */
export class TerminalController {
  private handle: PtyHandle | null = null;
  private disposed = false;
  private exited = false;
  private errorShown = false;
  private pendingInput: string[] = [];
  private pendingAck = 0;
  private startSize = { rows: 0, cols: 0 };
  private latestSize = { rows: 0, cols: 0 };
  private subscriptions: Disposable[] = [];

  constructor(
    private readonly term: TerminalLike,
    private readonly client: PtyClient,
    private readonly options: { cwd?: string } = {}
  ) {}

  async start(): Promise<void> {
    this.startSize = { rows: this.term.rows, cols: this.term.cols };
    this.latestSize = { ...this.startSize };
    this.subscriptions.push(
      this.term.onData((data) => this.input(data)),
      this.term.onResize((size) => this.resized(size))
    );

    let handle: PtyHandle;
    try {
      handle = await this.client.spawn(
        { rows: this.startSize.rows, cols: this.startSize.cols, cwd: this.options.cwd },
        { onOutput: (bytes) => this.output(bytes), onExit: (code) => this.ended(code) }
      );
    } catch (error) {
      this.exited = true;
      if (!this.disposed) this.say(`[could not start the terminal: ${message(error)}]`);
      return;
    }

    if (this.disposed) {
      // Closed while starting: end the session now that it exists, so nothing is orphaned.
      void handle.kill().catch(() => {});
      return;
    }
    this.handle = handle;
    if (this.pendingAck > 0) this.acknowledge(this.pendingAck);
    this.pendingAck = 0;
    if (this.pendingInput.length > 0 && !this.exited) this.send(this.pendingInput.join(""));
    this.pendingInput = [];
    const { rows, cols } = this.latestSize;
    if (!this.exited && (rows !== this.startSize.rows || cols !== this.startSize.cols)) {
      handle.resize(rows, cols).catch((error) => this.problem(error));
    }
  }

  dispose(): void {
    if (this.disposed) return;
    this.disposed = true;
    this.subscriptions.forEach((s) => s.dispose());
    this.subscriptions = [];
    if (this.handle && !this.exited) void this.handle.kill().catch(() => {});
  }

  private input(data: string): void {
    if (this.disposed || this.exited) return;
    if (!this.handle) {
      this.pendingInput.push(data);
      return;
    }
    this.send(data);
  }

  private send(data: string): void {
    this.handle?.write(data).catch((error) => this.problem(error));
  }

  private resized(size: { rows: number; cols: number }): void {
    this.latestSize = { rows: size.rows, cols: size.cols };
    if (this.disposed || this.exited || !this.handle) return;
    this.handle.resize(size.rows, size.cols).catch((error) => this.problem(error));
  }

  private output(bytes: Uint8Array): void {
    if (this.disposed) return;
    // The PTY pauses when too much output is unacknowledged, so acknowledge only what the terminal has
    // actually taken: its callback fires when the bytes have been written, not when they were queued.
    this.term.write(bytes, () => {
      if (this.handle) this.acknowledge(bytes.length);
      else this.pendingAck += bytes.length;
    });
  }

  private acknowledge(bytes: number): void {
    // A failure here means the session has ended, which is already reported; nothing to add.
    this.handle?.ack(bytes).catch(() => {});
  }

  private ended(code: number | null): void {
    if (this.disposed || this.exited) return;
    this.exited = true;
    this.say(code === null ? "[process ended]" : `[process exited with code ${code}]`);
  }

  private say(text: string): void {
    this.term.write(`\r\n${text}\r\n`);
  }

  private problem(error: unknown): void {
    if (this.disposed || this.exited || this.errorShown) return;
    this.errorShown = true;
    this.say(`[terminal error: ${message(error)}]`);
  }
}
