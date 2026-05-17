import { ApiDreamCommandClient } from "./ApiDreamCommandClient";
import { FixtureDreamCommandClient } from "./FixtureDreamCommandClient";
import type { DataMode, DreamCommandClient, DreamCommandDashboardData } from "./types";

export function getConfiguredDataMode(): DataMode {
  const configuredMode = import.meta.env.VITE_DREAM_COMMAND_DATA_MODE;
  return configuredMode === "api" ? "api" : "fixture";
}

export function createDreamCommandClient(mode: DataMode = getConfiguredDataMode()): DreamCommandClient {
  if (mode === "api") {
    return new ApiDreamCommandClient(import.meta.env.VITE_DREAM_COMMAND_API_BASE_URL ?? "");
  }

  return new FixtureDreamCommandClient();
}

export async function loadDreamCommandDashboard(
  client: DreamCommandClient
): Promise<DreamCommandDashboardData> {
  const [
    status,
    projects,
    capabilities,
    freshness,
    workOrders,
    approvals,
    evidence,
    contractAtlas,
    adapters
  ] = await Promise.all([
    client.getStatus(),
    client.getProjects(),
    client.getCapabilities(),
    client.getIntelligenceFreshness(),
    client.getWorkOrders(),
    client.getApprovals(),
    client.getEvidence(),
    client.getContractAtlas(),
    client.getAdapterStatuses()
  ]);

  return {
    status,
    projects,
    capabilities,
    freshness,
    workOrders,
    approvals,
    evidence,
    contractAtlas,
    adapters
  };
}
