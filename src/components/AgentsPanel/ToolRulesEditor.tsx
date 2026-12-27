export type ToolRule = { tool: string; decision: "allow" | "ask" | "deny" };

/** Tool names the agents' hosts report most. A name outside this list is still allowed (a connection adds its own), but the owner is told it is unfamiliar. */
export const KNOWN_TOOLS = ["Bash", "Read", "Write", "Edit", "MultiEdit", "Glob", "Grep", "WebFetch", "WebSearch", "NotebookEdit", "Task", "TodoWrite"];

/** What is wrong with one rule's tool name, or null. A blank name is dropped on save, so it is called out here instead of vanishing. */
export function toolRuleProblem(rules: ToolRule[], index: number): string | null {
  const name = rules[index].tool.trim();
  if (name === "") return "Name a tool, or this rule is dropped when you save.";
  if (/\s/.test(name)) return "A tool name has no spaces.";
  if (rules.some((other, i) => i !== index && other.tool.trim().toLowerCase() === name.toLowerCase())) return "Another rule already names this tool; only the last one is kept.";
  if (!KNOWN_TOOLS.includes(name) && !name.startsWith("mcp__")) return "Not a tool name this app knows. Check the spelling: a misspelled name matches nothing.";
  return null;
}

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
              <datalist id="ap-known-tools">{KNOWN_TOOLS.map((tool) => <option key={tool} value={tool} />)}</datalist>
              {rules.map((rule, index) => (
                <div className="ap-tool-rule-row" key={index}>
                  <input
                    list="ap-known-tools"
                    aria-invalid={toolRuleProblem(rules, index) !== null}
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
                  {toolRuleProblem(rules, index) ? <p className="ap-note ap-rule-problem" role="status">{toolRuleProblem(rules, index)}</p> : null}
                </div>
              ))}
            </div>
  );
}
