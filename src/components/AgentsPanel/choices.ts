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

/**
 * Specific models the wizard offers by name, for the providers whose CLI takes a full model id. The aliases above ("opus",
 * "sonnet") follow the latest of a kind; these pin one. Any other id is typed into the model box.
 */
export const MODEL_DETAILS: Readonly<Record<string, ReadonlyArray<{ id: string; label: string }>>> = {
  claude: [
    { id: "claude-opus-5-6", label: "Opus 5.6" },
    { id: "claude-sonnet-5-6", label: "Sonnet 5.6" },
    { id: "claude-sonnet-5-5", label: "Sonnet 5.5" },
    { id: "claude-haiku-5-5", label: "Haiku 5.5" }
  ],
  codex: [{ id: "gpt-6-astra", label: "GPT-6 Astra" }]
};

/** The words a model is shown under: "Sonnet 5.6" for a known id, and the id itself for anything typed. */
export const modelLabel = (provider: string, model: string): string => MODEL_DETAILS[provider]?.find((item) => item.id === model)?.label ?? model;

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

/** A starting point for a new agent: what it is for, in the instructions it is given, and the permissions that fit the job. */
export interface RolePreset {
  id: string;
  label: string;
  profile: string;
  role: string;
}

export const ROLE_PRESETS: readonly RolePreset[] = [
  { id: "planner", label: "Planner", profile: "research", role: "You are the planner. Read the code and the task, and write a short plan: the steps, the files each touches, and what could go wrong. Do not change files or run commands." },
  { id: "builder", label: "Builder", profile: "builder", role: "You are the builder. Make the change the task asks for, in small steps, and run the project's tests to check each step. Say what you changed and what you did not run." },
  { id: "reviewer", label: "Reviewer", profile: "reviewer", role: "You are the reviewer. Read the change and report real problems with a file, a line and a failing case for each. Do not edit files." },
  { id: "researcher", label: "Researcher", profile: "research", role: "You are the researcher. Find out what the task needs to know from the code and the web, and report what you found with where you found it. Do not edit files." }
];

/** The profile names as the review and preview show them. */
export const PROFILE_NAMES: Record<string, string> = { "": "The app's profile", reviewer: "Reviewer", builder: "Builder", research: "Research", custom: "Custom" };

/** What each permission profile lets a session do, in the words the form shows. Empty is the app's own profile. */
export const PROFILE_WORDS: Record<string, string> = {
  "": "Uses the profile the app is set to. See the Approval gate page.",
  reviewer: "Reads files. Edits, the network, commits and pushes are refused; commands ask you.",
  builder: "Reads and edits files. Commands, the network and commits ask you; a push is refused.",
  research: "Reads files and uses the network. Edits, commands and git are refused.",
  custom: "Every kind of tool asks you, unless you set rules for it below."
};
