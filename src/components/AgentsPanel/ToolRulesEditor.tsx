export type ToolRule = { tool: string; decision: "allow" | "ask" | "deny" };

export function ToolRulesEditor({ rules, onChange }: { rules: ToolRule[]; onChange: (rules: ToolRule[]) => void }) {
  return (
            <div className="ap-tool-rules">
              <div className="ap-tool-rules-head">
                <span>Tool overrides</span>
                <button
                  type="button"
                  onClick={() => onChange([...rules, { tool: "", decision: "deny" }])}
                >
                  Add tool rule
                </button>
              </div>
              {rules.map((rule, index) => (
                <div className="ap-tool-rule-row" key={index}>
                  <input
                    aria-label={`Tool name ${index + 1}`}
                    placeholder="Tool (e.g. Bash, Write)"
                    value={rule.tool}
                    onChange={(e) => {
                      const next = rules.slice();
                      next[index] = { ...rule, tool: e.target.value };
                      onChange(next);
                    }}
                  />
                  <select
                    aria-label={`Tool decision ${index + 1}`}
                    value={rule.decision}
                    onChange={(e) => {
                      const next = rules.slice();
                      next[index] = { ...rule, decision: e.target.value as "allow" | "ask" | "deny" };
                      onChange(next);
                    }}
                  >
                    <option value="allow">Allow</option>
                    <option value="ask">Ask</option>
                    <option value="deny">Deny</option>
                  </select>
                  <button
                    type="button"
                    onClick={() => onChange(rules.filter((_, i) => i !== index))}
                  >
                    Remove
                  </button>
                </div>
              ))}
            </div>
  );
}
