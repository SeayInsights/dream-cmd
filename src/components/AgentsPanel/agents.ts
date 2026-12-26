// What the agents panel needs from the agents of a project, in plain types. The Rust commands (`agent_*`, through Tauri)
// implement it for the app; tests implement it with a stand-in. The components never see Tauri. The shapes are the ones Rust
// writes: src-tauri/src/agents/mod.rs (`Agent`) and src-tauri/src/app_supervisor.rs (`StartedSession`).

import type { StartedSession } from "../SessionsPanel/sessions";

export interface Agent {
  id: string;
  /** The folder of the project, as the app keeps it. */
  project: string;
  name: string;
  /** The provider that runs it: the name of a backend (`claude`). */
  backend: string;
  /** The model it runs on, or null for the provider's own default. */
  model: string | null;
  role: string;
  /** The one agent of the same project it answers to, or null. */
  orchestrator_id: string | null;
  /** `reviewer`, `builder`, `research`, `custom`, or null for the profile in the rules file. */
  profile?: string | null;
  /** Per-tool `allow` / `ask` / `deny` overrides for this agent's sessions. */
  tool_rules?: Record<string, "allow" | "ask" | "deny">;
}

/** What an agent is made of, apart from what it answers to. */
export interface AgentFields {
  name: string;
  backend: string;
  model: string | null;
  role: string;
  /** `reviewer`, `builder`, `research`, `custom`, or null for the profile in the rules file. */
  profile?: string | null;
  /** Per-tool `allow` / `ask` / `deny` overrides for this agent's sessions. */
  tool_rules?: Record<string, "allow" | "ask" | "deny">;
}

/** The agents of the open project. A refusal rejects with a `SessionCallError`: its `code` is for acting on, its message for showing. */
export interface AgentsClient {
  /** The agents of the project in `project`, in the order they were made. */
  list(project: string): Promise<Agent[]>;
  /** The names of the backends an agent can be started on. An agent set to another is stored and is refused at its start, with the reason. */
  backends(): Promise<string[]>;
  create(project: string, fields: AgentFields): Promise<Agent>;
  update(id: string, fields: AgentFields): Promise<Agent>;
  /** Makes `orchestrator` the one agent `id` answers to, or none. The store refuses itself, a cycle and another project's agent. */
  setOrchestrator(id: string, orchestrator: string | null): Promise<Agent>;
  /** Refused while other agents answer to it. */
  remove(id: string): Promise<void>;
  /** Starts a session as the agent, in its folder, on its backend and model. */
  start(id: string): Promise<StartedSession>;
  /** Model ids the backend offers. Missing or empty: the panel uses its built-in list. */
  models?(backend: string): Promise<string[]>;
  /** `true` or `false` for Grok. `null` for any other backend. Missing: the panel does not show a sign-in mark. */
  signedIn?(backend: string): Promise<boolean | null>;
}
