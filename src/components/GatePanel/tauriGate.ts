import { invoke } from "@tauri-apps/api/core";
import type { GateClient } from "./gate";

async function rethrow<T>(call: Promise<T>): Promise<T> {
  try {
    return await call;
  } catch (error) {
    throw error instanceof Error ? error : new Error(typeof error === "string" ? error : (error as { message?: string })?.message ?? String(error));
  }
}

export const tauriGateClient: GateClient = {
  overview: () => rethrow(invoke("gate_overview")),
  removeAllowRule: (ruleId) => rethrow(invoke("gate_rule_remove", { ruleId }))
};
