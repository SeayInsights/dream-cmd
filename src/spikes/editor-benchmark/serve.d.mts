export interface BenchServer {
  host: string;
  boundAddress: string;
  port: number;
  log: { path: string; status: number; bytes: number }[];
  close(): Promise<void>;
}
export function startServer(options?: { distDir?: string }): Promise<BenchServer>;
