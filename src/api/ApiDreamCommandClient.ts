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
  DreamCommandWorkOrdersResponse
} from "./types";

export class ApiDreamCommandClient implements DreamCommandClient {
  constructor(private readonly baseUrl = "") {}

  private async getJson<T>(route: string): Promise<T> {
    const response = await fetch(`${this.baseUrl}${route}`, {
      method: "GET",
      headers: { Accept: "application/json" }
    });

    if (!response.ok) {
      throw new Error(`Dream Command facade request failed: ${route} ${response.status}`);
    }

    return response.json() as Promise<T>;
  }

  getStatus(): Promise<DreamCommandStatusResponse> {
    return this.getJson("/api/dream-command/status");
  }

  getProjects(): Promise<DreamCommandProjectsResponse> {
    return this.getJson("/api/dream-command/projects");
  }

  getCapabilities(): Promise<DreamCommandCapabilitiesResponse> {
    return this.getJson("/api/dream-command/capabilities");
  }

  getIntelligenceFreshness(): Promise<DreamCommandFreshnessResponse> {
    return this.getJson("/api/dream-command/intelligence-freshness");
  }

  getWorkOrders(): Promise<DreamCommandWorkOrdersResponse> {
    return this.getJson("/api/dream-command/work-orders");
  }

  getApprovals(): Promise<DreamCommandApprovalsResponse> {
    return this.getJson("/api/dream-command/approvals");
  }

  getEvidence(): Promise<DreamCommandEvidenceResponse> {
    return this.getJson("/api/dream-command/evidence");
  }

  getContractAtlas(): Promise<DreamCommandContractAtlasResponse> {
    return this.getJson("/api/dream-command/contract-atlas");
  }

  async getAdapterStatuses(): Promise<AdapterStatus[]> {
    const status = await this.getStatus();
    return status.adapters;
  }
}
