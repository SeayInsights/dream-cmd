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
    source: "ai_usage_operational_records" | "ai_usage_operational_records+session_turns";
    recordCount: number;
    tokenRecordCount: number;
    costRecordCount: number;
    tokens: { provider: string; modelId: string; billingMode: string; visibility: string; totalTokens: number; recordCount: number }[];
    costs: { currency: string; billingMode: string; visibility: string; source: string; amount: string; recordCount: number }[];
  };
}

export interface AnalyticsWorkSelection {
  projectId: string;
  days: number;
  milestoneId: string | null;
  workOrderId: string | null;
  taskId: string | null;
}

export interface AnalyticsWorkResponse {
  schemaVersion: 1;
  projectId: string;
  from: string;
  to: string;
  days: number;
  milestones: { id: string; title: string; status: string; workOrderCount: number }[];
  workOrders: { id: string; title: string; status: string; taskCount: number }[];
  tasks: { id: string; title: string; status: string }[];
  milestonesTruncated: boolean;
  workOrdersTruncated: boolean;
  tasksTruncated: boolean;
  attribution: {
    executionSource: "execution_events";
    usageSource: "ai_usage_operational_records";
    executionEventCount: number;
    byDay: { label: string; count: number }[];
    usageRecordCount: number;
    tokenRecordCount: number;
    costRecordCount: number;
    tokensByVisibility: { label: string; count: number }[];
  } | null;
}

export interface AnalyticsReader {
  read(projectId: string | null, days: number): Promise<AnalyticsResponse>;
  readWork?(selection: AnalyticsWorkSelection): Promise<AnalyticsWorkResponse>;
}

export const tauriAnalyticsReader: AnalyticsReader = {
  async read(projectId, days) {
    try {
      return camelizeKeys<AnalyticsResponse>(await invoke("get_analytics", { projectId, days }));
    } catch (error) {
      throw error instanceof Error ? error : new Error(String(error));
    }
  },
  async readWork(selection) {
    try {
      return camelizeKeys<AnalyticsWorkResponse>(await invoke("get_analytics_work", { ...selection }));
    } catch (error) {
      throw error instanceof Error ? error : new Error(String(error));
    }
  }
};
