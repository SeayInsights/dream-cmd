export interface AgentDraft {
  /** The agent being edited, or null for a new one. */
  id: string | null;
  name: string;
  backend: string;
  model: string;
  role: string;
  orchestrator: string;
  /** Empty: the profile in the rules file. Otherwise reviewer, builder, research, or custom. */
  profile: string;
  /** Per-tool allow / ask / deny overrides. */
  toolRules: Array<{ tool: string; decision: "allow" | "ask" | "deny" }>;
}
