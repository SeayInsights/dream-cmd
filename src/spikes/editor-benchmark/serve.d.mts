export interface BenchServer {
  host: string;
  port: number;
  log: { path: string; status: number; bytes: number }[];
  close(): Promise<void>;
}
export function startServer(): Promise<BenchServer>;
