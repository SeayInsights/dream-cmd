import {
  adaptersFixture,
  approvalsFixture,
  capabilitiesFixture,
  contractAtlasFixture,
  evidenceFixture,
  freshnessFixture,
  projectsFixture,
  statusFixture,
  workOrdersFixture
} from "../fixtures/dreamCommandFixtures";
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

function cloneFixture<T>(fixture: T): T {
  return structuredClone(fixture);
}

export class FixtureDreamCommandClient implements DreamCommandClient {
  async getStatus(): Promise<DreamCommandStatusResponse> {
    return cloneFixture(statusFixture);
  }

  async getProjects(): Promise<DreamCommandProjectsResponse> {
    return cloneFixture(projectsFixture);
  }

  async getCapabilities(): Promise<DreamCommandCapabilitiesResponse> {
    return cloneFixture(capabilitiesFixture);
  }

  async getIntelligenceFreshness(): Promise<DreamCommandFreshnessResponse> {
    return cloneFixture(freshnessFixture);
  }

  async getWorkOrders(): Promise<DreamCommandWorkOrdersResponse> {
    return cloneFixture(workOrdersFixture);
  }

  async getApprovals(): Promise<DreamCommandApprovalsResponse> {
    return cloneFixture(approvalsFixture);
  }

  async getEvidence(): Promise<DreamCommandEvidenceResponse> {
    return cloneFixture(evidenceFixture);
  }

  async getContractAtlas(): Promise<DreamCommandContractAtlasResponse> {
    return cloneFixture(contractAtlasFixture);
  }

  async getAdapterStatuses(): Promise<AdapterStatus[]> {
    return cloneFixture(adaptersFixture);
  }
}
