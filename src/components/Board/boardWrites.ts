import { invoke } from "@tauri-apps/api/core";

export type BoardTransitionAction = "readyForReview" | "forceClose";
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
  capabilities?(): Promise<{ forceCloseWithReason: boolean; governedBoardChanges?: boolean }>;
}

export const tauriBoardWriteClient: BoardWriteClient = {
  capabilities: () => invoke("board_capabilities"),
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
