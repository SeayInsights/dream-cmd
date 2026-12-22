import { invoke } from "@tauri-apps/api/core";
import type {
  AdapterStatus,
  DreamCommandApprovalsResponse,
  DreamCommandCapabilitiesResponse,
  DreamCommandClient,
  DreamCommandContractAtlasResponse,
  DreamCommandEvidenceResponse,
  DreamCommandFreshnessResponse,
  DreamCommandProjectsResponse,
  DreamCommandStatusResponse,
  DreamCommandTimelineResponse,
  DreamCommandWorkOrdersResponse,
  TimelineQuery
} from "./types";

function camelCase(key: string): string {
  return key.replace(/_([a-z0-9])/g, (_, char: string) => char.toUpperCase());
}

// The Rust commands serialize snake_case; the DreamCommandClient contract is camelCase.
// Only object keys change; string values (states, ids, routes) are left alone.
export function camelizeKeys<T>(value: unknown): T {
  if (Array.isArray(value)) {
    return value.map((item) => camelizeKeys(item)) as T;
  }
  if (value !== null && typeof value === "object") {
    return Object.fromEntries(
      Object.entries(value as Record<string, unknown>).map(([key, item]) => [camelCase(key), camelizeKeys(item)])
    ) as T;
  }
  return value as T;
}

export class TauriDreamCommandClient implements DreamCommandClient {
  private async call<T>(command: string, args?: Record<string, unknown>): Promise<T> {
    try {
      return camelizeKeys<T>(args === undefined ? await invoke(command) : await invoke(command, args));
    } catch (error) {
      // Tauri rejects with the Rust error string, not an Error.
      throw error instanceof Error ? error : new Error(String(error));
    }
  }

  getStatus(): Promise<DreamCommandStatusResponse> {
    return this.call("get_status");
  }

  getProjects(): Promise<DreamCommandProjectsResponse> {
    return this.call("get_projects");
  }

  getCapabilities(): Promise<DreamCommandCapabilitiesResponse> {
    return this.call("get_capabilities");
  }

  getIntelligenceFreshness(): Promise<DreamCommandFreshnessResponse> {
    return this.call("get_freshness");
  }

  getWorkOrders(): Promise<DreamCommandWorkOrdersResponse> {
    return this.call("get_work_orders");
  }

  getApprovals(): Promise<DreamCommandApprovalsResponse> {
    return this.call("get_approvals");
  }

  getEvidence(): Promise<DreamCommandEvidenceResponse> {
    return this.call("get_evidence");
  }

  getContractAtlas(): Promise<DreamCommandContractAtlasResponse> {
    return this.call("get_contract_atlas");
  }

  getAdapterStatuses(): Promise<AdapterStatus[]> {
    return this.call("get_adapters");
  }

  getTimeline(query: TimelineQuery): Promise<DreamCommandTimelineResponse> {
    return this.call("get_timeline", { query });
  }
}
