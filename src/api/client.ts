import { ApiDreamCommandClient } from "./ApiDreamCommandClient";
import { FixtureDreamCommandClient } from "./FixtureDreamCommandClient";
import { TauriDreamCommandClient } from "./TauriDreamCommandClient";
import type { DashboardRouteError, DataMode, DreamCommandClient, DreamCommandDashboardData } from "./types";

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

function errorMessage(reason: unknown): string {
  return reason instanceof Error ? reason.message : String(reason);
}

/** The words the Rust side starts its error with when there is no Dream Studio database to open. */
const DREAM_STUDIO_MISSING = "Dream Studio database not found";

function notConnected(detail: string): DreamCommandDashboardData {
  return {
    status: {
      route: "/api/dream-command/status",
      generatedAt: new Date().toISOString(),
      authority: { canonicalSource: "Dream Studio", projection: "Dream Command", mode: "read_only", mutationPolicy: [] },
      operator: { environmentName: "Dream Studio not connected", activeFrame: "Observe", dataMode: "tauri" },
      adapters: []
    },
    projects: { route: "/api/dream-command/projects", projects: [] },
    capabilities: { route: "/api/dream-command/capabilities", capabilities: [] },
    freshness: { route: "/api/dream-command/intelligence-freshness", freshness: [] },
    workOrders: { route: "/api/dream-command/work-orders", workOrders: [] },
    approvals: { route: "/api/dream-command/approvals", approvals: [] },
    evidence: { route: "/api/dream-command/evidence", evidence: [] },
    contractAtlas: { route: "/api/dream-command/contract-atlas", nodes: [], edges: [] },
    adapters: [],
    errors: [],
    dreamStudio: { connected: false, detail }
  };
}

// The status route is required: nothing can render without it, so its failure rejects.
// Every other route degrades to an empty value plus an entry in `errors`, so one bad
// query (for example a missing table) cannot blank the whole dashboard.
export async function loadDreamCommandDashboard(
  client: DreamCommandClient
): Promise<DreamCommandDashboardData> {
  const [status, projects, capabilities, freshness, workOrders, approvals, evidence, contractAtlas, adapters] =
    await Promise.allSettled([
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

  if (status.status === "rejected") {
    const detail = errorMessage(status.reason);
    // No Dream Studio on this machine is a state the app works in, not a failure: folders, chats and agents do not need it.
    if (detail.startsWith(DREAM_STUDIO_MISSING)) return notConnected(detail);
    throw status.reason instanceof Error ? status.reason : new Error(detail);
  }

  const errors: DashboardRouteError[] = [];
  function settle<T>(route: string, result: PromiseSettledResult<T>, empty: T): T {
    if (result.status === "fulfilled") return result.value;
    errors.push({ route, message: errorMessage(result.reason) });
    return empty;
  }

  return {
    status: status.value,
    projects: settle("projects", projects, { route: "/api/dream-command/projects", projects: [] }),
    capabilities: settle("capabilities", capabilities, {
      route: "/api/dream-command/capabilities",
      capabilities: []
    }),
    freshness: settle("freshness", freshness, {
      route: "/api/dream-command/intelligence-freshness",
      freshness: []
    }),
    workOrders: settle("work-orders", workOrders, { route: "/api/dream-command/work-orders", workOrders: [] }),
    approvals: settle("approvals", approvals, { route: "/api/dream-command/approvals", approvals: [] }),
    evidence: settle("evidence", evidence, { route: "/api/dream-command/evidence", evidence: [] }),
    contractAtlas: settle("contract-atlas", contractAtlas, {
      route: "/api/dream-command/contract-atlas",
      nodes: [],
      edges: []
    }),
    adapters: settle("adapters", adapters, []),
    errors
  };
}
