/**
 * What the New agent form offers, so the owner picks and does not have to remember a name.
 *
 * Providers: the ones the app knows exist. A provider the app cannot start yet is still offered, marked, because an agent kept
 * for it can be edited and started once it can (ADR 0021). A provider is code in this app, so a name that is not one of these
 * is not offered as free text.
 *
 * Models: the names the provider's own CLI accepts for "the latest of this kind" (`--model opus`), so nothing here goes out of
 * date when a new model is released. Any other name is typed: the model box takes both.
 */
export const PROVIDERS: readonly string[] = ["claude", "antigravity", "codex", "grok"];

export const MODEL_CHOICES: Readonly<Record<string, readonly string[]>> = {
  claude: ["opus", "sonnet", "haiku"],
  antigravity: [
    "gemini-4-neon-high",
    "gemini-4-neon-medium",
    "gemini-4-carbon-high",
    "gemini-4-carbon-medium",
    "gemini-4-hydrogen-high",
    "gemini-4-hydrogen-low",
    "gemini-pro-orchestrator-neon"
  ],
  // Ids `grok models` printed for Grok 1.0.116. A newer id is typed into the box.
  grok: ["grok-4.7", "grok-4.7-build-fast", "grok-4.6", "grok-4.5"]
};

export const modelsOf = (provider: string): readonly string[] => MODEL_CHOICES[provider] ?? [];

/** The model box follows the provider. A name that provider lists is kept. Anything else becomes that provider's first model, or empty when it has no list. */
export const modelFor = (provider: string, current: string): string => {
  const choices = modelsOf(provider);
  if (current !== "" && choices.includes(current)) return current;
  return choices[0] ?? "";
};

/** The agent being edited, so other panels can show the provider before it is saved. */
export const AGENT_DRAFT_EVENT = "dream-command-agent-draft";

export interface AgentDraftDetail {
  id: string;
  backend: string;
  model: string;
}
