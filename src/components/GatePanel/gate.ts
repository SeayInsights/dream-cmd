/** What the Gate page shows: the rules in force. Read-only, except that an allow rule can be taken away. */
export interface GateRule {
  id: string;
  target: string;
  decision: "allow" | "deny" | "ask";
  scope: string;
  set_at: string;
  set_by: string;
}

export interface GateOverview {
  profile: string | null;
  capabilities: Array<{ capability: string; decision: string }>;
  unknown_tools: string | null;
  rules: GateRule[];
  rules_problem: string | null;
  audit_problem: string | null;
}

export interface GateClient {
  overview(): Promise<GateOverview>;
  /** Only an allow rule can be removed: the command refuses any other. */
  removeAllowRule(ruleId: string): Promise<void>;
}
