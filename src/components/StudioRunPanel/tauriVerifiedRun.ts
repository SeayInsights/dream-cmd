import { invoke } from "@tauri-apps/api/core";
import type {
  StartVerifiedRunArgs,
  VerifiedRunCapabilities,
  VerifiedRunClient,
  VerifiedRunDetail,
  VerifiedRunSummary,
} from "./verifiedRun";

export const tauriVerifiedRunClient: VerifiedRunClient = {
  capabilities: () => invoke<VerifiedRunCapabilities>("verified_run_capabilities"),
  list: async () => {
    const res = await invoke<VerifiedRunSummary[] | null>("verified_run_list");
    return Array.isArray(res) ? res : [];
  },
  show: (runId, anchor) =>
    invoke<VerifiedRunDetail>("verified_run_show", { runId, cursor: null, limit: null, anchor: anchor ?? null }),
  start: (args: StartVerifiedRunArgs) =>
    invoke<VerifiedRunDetail>("verified_run_start", {
      repo: args.repo,
      request: args.request,
      provider: args.provider,
      model: args.model,
      branch: args.branch ?? null,
      checks: args.checks ?? null,
    }),
  approve: (runId, gate, anchor) =>
    invoke<VerifiedRunDetail>("verified_run_approve", { runId, gate: gate ?? null, anchor: anchor ?? null }),
  promote: (runId, anchor) =>
    invoke<VerifiedRunDetail>("verified_run_promote", { runId, anchor: anchor ?? null }),
};
