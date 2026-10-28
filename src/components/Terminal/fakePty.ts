import type { PtyClient, PtyHandle, PtyListener, PtySpawnOptions } from "./ptyClient";

// A stand-in for the Rust PTY, used by the terminal's tests. It records what the terminal asked of it
// and lets a test push output and exit back, and hold a spawn open to test what happens meanwhile.
export class FakePtyHandle implements PtyHandle {
  readonly writes: string[] = [];
  readonly resizes: Array<[number, number]> = [];
  readonly acks: number[] = [];
  kills = 0;
  writeError: Error | null = null;
  constructor(readonly id: number) {}
  async write(data: string): Promise<void> {
    if (this.writeError) throw this.writeError;
    this.writes.push(data);
  }
  async resize(rows: number, cols: number): Promise<void> {
    this.resizes.push([rows, cols]);
  }
  async ack(bytes: number): Promise<void> {
    this.acks.push(bytes);
  }
  async kill(): Promise<void> {
    this.kills += 1;
  }
}

export class FakePtyClient implements PtyClient {
  readonly spawns: Array<{ options: PtySpawnOptions; listener: PtyListener }> = [];
  readonly handles: FakePtyHandle[] = [];
  spawnError: Error | null = null;
  private gate: Promise<void> | null = null;
  private nextId = 1;

  /** Makes every spawn wait until the returned function is called. */
  hold(): () => void {
    let release: () => void = () => {};
    this.gate = new Promise<void>((resolve) => (release = resolve));
    return release;
  }

  async spawn(options: PtySpawnOptions, listener: PtyListener): Promise<PtyHandle> {
    this.spawns.push({ options, listener });
    if (this.gate) await this.gate;
    if (this.spawnError) throw this.spawnError;
    const handle = new FakePtyHandle(this.nextId++);
    this.handles.push(handle);
    return handle;
  }

  output(index: number, bytes: Uint8Array): void {
    this.spawns[index].listener.onOutput(bytes);
  }

  exit(index: number, code: number | null): void {
    this.spawns[index].listener.onExit(code);
  }
}
