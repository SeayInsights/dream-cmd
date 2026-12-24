import { invoke } from "@tauri-apps/api/core";

export type BoardTransitionAction = "readyForReview" | "closeWithReason";
export type BoardChangeAction = "review" | "pushed" | "block" | "unblock" | "setOrder" | "addDep" | "removeDep";

export interface BoardChangeRequest {
  projectId: string;
  workOrderId: string;
  expectedStatus: string;
  expectedUpdatedAt: string;
  action: BoardChangeAction;
  value: string;
}

export interface BoardTransitionRequest {
  projectId: string;
  workOrderId: string;
  expectedStatus: string;
  expectedUpdatedAt: string;
  action: BoardTransitionAction;
  reason?: string;
}

export interface BoardWriteClient {
  transition(request: BoardTransitionRequest): Promise<{ status: string }>;
  change?(request: BoardChangeRequest): Promise<{ status: string; updatedAt: string }>;
  pending?(projectId: string, workOrderId: string): Promise<{ action: string } | null>;
  recover?(projectId: string, workOrderId: string): Promise<{ status: string; updatedAt: string }>;
  capabilities?(): Promise<{ reasonedClose: boolean; governedBoardChanges?: boolean }>;
}

export const tauriBoardWriteClient: BoardWriteClient = {
  capabilities: () => invoke("board_capabilities"),
  pending: (projectId, workOrderId) => invoke("board_pending", { projectId, workOrderId }),
  recover: (projectId, workOrderId) => invoke("board_recover", { projectId, workOrderId }),
  async change(request) {
    try {
      return await invoke<{ status: string; updatedAt: string }>("board_change", { request });
    } catch (error) {
      throw error instanceof Error ? error : new Error(String(error));
    }
  },
  async transition(request) {
    try {
      return await invoke<{ status: string }>("board_transition", { request });
    } catch (error) {
      throw error instanceof Error ? error : new Error(String(error));
    }
  }
};
