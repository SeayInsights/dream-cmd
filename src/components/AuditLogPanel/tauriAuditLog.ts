import { invoke } from "@tauri-apps/api/core";
import type { AuditLogClient } from "./auditLog";

// Rust errors arrive as strings; give callers an Error that carries the message.
async function rethrow<T>(call: Promise<T>): Promise<T> {
  try {
    return await call;
  } catch (error) {
    throw error instanceof Error ? error : new Error(String(error));
  }
}

// The command is sent a search text and nothing else: where the log is, is Rust's to know.
export const tauriAuditLogClient: AuditLogClient = {
  read: (query) => rethrow(invoke("audit_log_read", { query })),
  // no argument at all: not a path, not a time
  repair: () => rethrow(invoke("audit_log_repair"))
};
