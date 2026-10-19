import { ApiDreamCommandClient } from "./ApiDreamCommandClient";
import { FixtureDreamCommandClient } from "./FixtureDreamCommandClient";
import { TauriDreamCommandClient } from "./TauriDreamCommandClient";
import type { DataMode, DreamCommandClient, DreamCommandDashboardData } from "./types";

function isRunningInTauri(): boolean {
  return typeof window !== "undefined" && "__TAURI_INTERNALS__" in window;
}

// An explicit VITE_DREAM_COMMAND_DATA_MODE wins; otherwise the desktop app reads live
// Dream Studio data through the Rust core and a plain browser stays on fixtures.
export function getConfiguredDataMode(): DataMode {
  const configuredMode = import.meta.env.VITE_DREAM_COMMAND_DATA_MODE;
  if (configuredMode === "api" || configuredMode === "fixture" || configuredMode === "tauri") {
    return configuredMode;
  }
  return isRunningInTauri() ? "tauri" : "fixture";
}

export function createDreamCommandClient(mode: DataMode = getConfiguredDataMode()): DreamCommandClient {
  if (mode === "tauri") {
    return new TauriDreamCommandClient();
  }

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
