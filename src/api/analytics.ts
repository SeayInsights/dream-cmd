import { invoke } from "@tauri-apps/api/core";
import { camelizeKeys } from "./TauriDreamCommandClient";

export interface AnalyticsResponse {
  schemaVersion: 1;
  scope: { projectId: string | null; from: string; to: string; days: number };
  execution: {
    source: "execution_events";
    eventCount: number;
    byDay: { label: string; count: number }[];
    byType: { label: string; count: number }[];
    byOutcome: { label: string; count: number }[];
  };
  usage: {
    source: "ai_usage_operational_records";
    recordCount: number;
    tokenRecordCount: number;
    costRecordCount: number;
    tokens: { provider: string; modelId: string; billingMode: string; visibility: string; totalTokens: number; recordCount: number }[];
    costs: { currency: string; billingMode: string; visibility: string; source: string; amount: string; recordCount: number }[];
  };
}

export interface AnalyticsReader {
  read(projectId: string | null, days: number): Promise<AnalyticsResponse>;
}

export const tauriAnalyticsReader: AnalyticsReader = {
  async read(projectId, days) {
    try {
      return camelizeKeys<AnalyticsResponse>(await invoke("get_analytics", { projectId, days }));
    } catch (error) {
      throw error instanceof Error ? error : new Error(String(error));
    }
  }
};
