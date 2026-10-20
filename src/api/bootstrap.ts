import { loadDreamCommandDashboard } from "./client";
import { pickDefaultProjectId } from "./defaultProject";
import type { DreamCommandClient, DreamCommandDashboardData } from "./types";

export type BootstrapResult = { data: DreamCommandDashboardData; selectedId: string } | { error: string };

// Loads the dashboard and picks the project to show. A failure becomes a message, never a thrown
// rejection, so the screen can always render something.
export async function bootstrap(client: DreamCommandClient): Promise<BootstrapResult> {
  try {
    const data = await loadDreamCommandDashboard(client);
    return { data, selectedId: pickDefaultProjectId(data.projects.projects) ?? "" };
  } catch (caught) {
    return { error: caught instanceof Error ? caught.message : "Unable to load Dream Command data." };
  }
}
