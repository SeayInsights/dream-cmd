import { invoke } from "@tauri-apps/api/core";
import { SessionCallError } from "../SessionsPanel/sessions";
import type { ConnectionsClient } from "./connections";

// A refusal arrives as `{ code, message }`; anything else (a string, an Error) is kept as the words it carries.
async function rethrow<T>(call: Promise<T>): Promise<T> {
  try {
    return await call;
  } catch (error) {
    if (typeof error === "object" && error !== null && "code" in error && "message" in error) {
      const { code, message } = error as { code: unknown; message: unknown };
      throw new SessionCallError(String(code), String(message));
    }
    throw new SessionCallError("unexpected", error instanceof Error ? error.message : String(error));
  }
}

// The commands take names, ids and the fields of a connection. A secret's value is an argument of `connection_secret_set` and of nothing else.
export function createTauriConnectionsClient(): ConnectionsClient {
  return {
    list: () => rethrow(invoke("connection_list")),
    add: (name, kind, address, secrets) => rethrow(invoke("connection_add", { name, kind, address, secrets })),
    remove: (id) => rethrow(invoke("connection_remove", { id })),
    refresh: (id) => rethrow(invoke("connection_refresh", { id })),
    tools: (agent, connection) => rethrow(invoke("connection_tools", { agent, connection })),
    allow: (agent, connection, tool) => rethrow(invoke("connection_allow", { agent, connection, tool })),
    disallow: (agent, connection, tool) => rethrow(invoke("connection_disallow", { agent, connection, tool })),
    strict: (agent) => rethrow(invoke("connection_strict", { agent })),
    setStrict: (agent, on) => rethrow(invoke("connection_set_strict", { agent, on })),
    secretSet: (entry, value) => rethrow(invoke("connection_secret_set", { entry, value })),
    secretRemove: (entry) => rethrow(invoke("connection_secret_remove", { entry })),
    secretExists: (reference) => rethrow(invoke("connection_secret_exists", { reference })),
    secretUnlock: () => rethrow(invoke("connection_secret_unlock"))
  };
}

export const tauriConnectionsClient: ConnectionsClient = createTauriConnectionsClient();
