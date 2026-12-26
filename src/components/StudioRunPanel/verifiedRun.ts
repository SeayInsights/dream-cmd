export interface VerifiedRunCapabilitiesData {
  commands?: string[];
  coverage_gaps?: string[];
  limits?: string[];
  providers?: Record<string, string>;
  providers_not_implemented?: Record<string, string>;
}

export interface VerifiedRunCapabilities {
  available: boolean;
  supported: boolean;
  interface_version: number;
  reason: string | null;
  data: VerifiedRunCapabilitiesData | null;
}

export interface VerifiedRunSummary {
  run_id: string;
  status?: string;
  verdict?: string | null;
  request?: string;
  provider?: string;
  model?: string;
  branch?: string | null;
  head_hash?: string | null;
}

export interface VerifiedRunDetail {
  run_id?: string;
  status?: string;
  verdict?: string | null;
  head_hash?: string | null;
  waivable_gates?: string[];
  evidence?: unknown[];
  events?: unknown[];
  checks?: unknown[];
  [key: string]: unknown;
}

export interface StartVerifiedRunArgs {
  repo: string;
  request: string;
  provider: string;
  model: string;
  branch?: string;
  checks?: string[];
}

export interface VerifiedRunClient {
  capabilities(): Promise<VerifiedRunCapabilities>;
  list(): Promise<VerifiedRunSummary[]>;
  show(runId: string, anchor?: string): Promise<VerifiedRunDetail>;
  start(args: StartVerifiedRunArgs): Promise<VerifiedRunDetail>;
  approve(runId: string, gate?: string, anchor?: string): Promise<VerifiedRunDetail>;
  promote(runId: string, anchor?: string): Promise<VerifiedRunDetail>;
}
