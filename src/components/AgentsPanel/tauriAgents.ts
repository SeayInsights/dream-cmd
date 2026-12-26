import { invoke } from "@tauri-apps/api/core";
import { SessionCallError } from "../SessionsPanel/sessions";
import type { AgentsClient } from "./agents";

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

// The commands take the fields of an agent and an id, and nothing else: no request text, no rule.
export function createTauriAgentsClient(): AgentsClient {
  return {
    list: (project) => rethrow(invoke("agent_list", { project })),
    backends: () => rethrow(invoke("agent_backends")),
    create: (project, fields) => rethrow(invoke("agent_create", { project, name: fields.name, backend: fields.backend, model: fields.model, role: fields.role, profile: fields.profile ?? null, toolRules: fields.tool_rules ?? null })),
    update: (id, fields) => rethrow(invoke("agent_update", { id, name: fields.name, backend: fields.backend, model: fields.model, role: fields.role, profile: fields.profile ?? null, toolRules: fields.tool_rules ?? null })),
    setOrchestrator: (id, orchestrator) => rethrow(invoke("agent_set_orchestrator", { id, orchestrator })),
    remove: (id) => rethrow(invoke("agent_remove", { id })),
    start: (id) => rethrow(invoke("agent_start", { id })),
    models: (backend) => rethrow(invoke("agent_models", { backend })),
    signedIn: (backend) => rethrow(invoke("agent_signed_in", { backend }))
  };
}

export const tauriAgentsClient: AgentsClient = createTauriAgentsClient();
