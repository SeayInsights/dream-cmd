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
