import { invoke } from "@tauri-apps/api/core";
import type { WorkOrderGraphClient } from "./workOrderGraph";

// Rust errors arrive as strings; give callers an Error that carries the message.
async function rethrow<T>(call: Promise<T>): Promise<T> {
  try {
    return await call;
  } catch (error) {
    throw error instanceof Error ? error : new Error(String(error));
  }
}

export const tauriWorkOrderGraphClient: WorkOrderGraphClient = {
  graph: (projectId) => rethrow(invoke("get_work_order_graph", { projectId }))
};
