// What the terminal needs from a PTY, in plain types. The Rust PTY (through Tauri) implements it for the
// app; tests implement it with a stand-in. The terminal never sees Tauri.

export interface PtySpawnOptions {
  rows: number;
  cols: number;
  /** Directory to start in. Without one the shell starts in the user's home. */
  cwd?: string;
}

export interface PtyListener {
  /** Bytes the program wrote, exactly as it wrote them. */
  onOutput(data: Uint8Array): void;
  /** The program ended; the code is null when the system gave none. Called at most once, after all output. */
  onExit(code: number | null): void;
}

export interface PtyHandle {
  readonly id: number;
  /** What the user typed. */
  write(data: string): Promise<void>;
  resize(rows: number, cols: number): Promise<void>;
  /** The terminal has taken this many bytes of output, so the PTY may send more. */
  ack(bytes: number): Promise<void>;
  kill(): Promise<void>;
}

export interface PtyClient {
  /** Opens a terminal running the user's default shell. It cannot be asked to run anything else. */
  spawn(options: PtySpawnOptions, listener: PtyListener): Promise<PtyHandle>;
}
