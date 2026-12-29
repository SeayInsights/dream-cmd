/**
 * What the app suggests making next, from fixed rules over what already exists. No model and no guessing: every suggestion
 * carries the reason it is made, and nothing here starts or creates anything. The owner picks one and the wizard opens filled in.
 */
import type { Handoff } from "./handoffs";
import { ageWords } from "./HandoffsSection";
import { ROLE_PRESETS, type RolePreset } from "./choices";
import { SKILL_EXAMPLES, type SkillExample } from "./skillDrafts";

export interface AgentSuggestion {
  preset: RolePreset;
  reason: string;
}

export interface SkillSuggestion {
  example: SkillExample;
  reason: string;
}

interface AgentLike {
  name: string;
  role: string;
  profile?: string | null;
}

/** An agent covers a role when its name or instructions say so, or its permission profile is the role's own (reviewer, builder). */
export const covers = (agent: AgentLike, preset: RolePreset): boolean => {
  const text = `${agent.name} ${agent.role}`.toLowerCase();
  if (text.includes(preset.id) || text.includes(preset.label.toLowerCase())) return true;
  return (preset.id === "reviewer" || preset.id === "builder") && agent.profile === preset.profile;
};

const REASONS: Record<string, string> = {
  planner: "Writes a short plan before anything is changed, so the builder starts from steps and not a guess.",
  builder: "Makes the change a task asks for and runs the tests. Without one, nothing here does the work.",
  reviewer: "Reads a change and reports problems with a failing case. It cannot edit files.",
  researcher: "Finds out what a task needs from the code and the web without touching your files."
};

/** The roles nothing covers yet, the most useful first: a reviewer once there is a builder, otherwise a builder, then the rest. */
export function suggestAgents(agents: readonly AgentLike[]): AgentSuggestion[] {
  const missing = ROLE_PRESETS.filter((preset) => !agents.some((agent) => covers(agent, preset)));
  const hasBuilder = !missing.some((preset) => preset.id === "builder");
  const order = hasBuilder ? ["reviewer", "planner", "researcher"] : ["builder", "reviewer", "planner", "researcher"];
  return order
    .map((id) => missing.find((preset) => preset.id === id))
    .filter((preset): preset is RolePreset => preset !== undefined)
    .map((preset) => ({
      preset,
      reason: preset.id === "reviewer" && hasBuilder
        ? "A builder can edit files, and nothing checks what it changes. A reviewer reads the change and cannot edit."
        : preset.id === "builder" && agents.length === 0
          ? "You have no agents yet, and a builder is the one that does the work."
          : REASONS[preset.id] ?? ""
    }));
}

export interface StartSuggestion {
  agentId: string;
  reason: string;
  /** Where the fact came from. Dream Studio ones are labelled so, and exist only while it is connected. */
  source: "local" | "dream-studio";
}

/**
 * Which agent to start next. Every rule but the last reads only what this app holds itself (the agents and the hand-offs between
 * them), so it works with no Dream Studio installed. `reviewWaiting` is the one Dream Studio fact: how many work orders are in
 * review. It is `null` or absent when the app is not reading a Dream Studio database, and then it adds nothing and is not mentioned.
 */
export function suggestStarts(input: {
  agents: readonly (AgentLike & { id: string })[];
  handoffs: readonly Handoff[];
  nameOf: (id: string) => string;
  canStart: (id: string) => boolean;
  now: number;
  reviewWaiting?: number | null;
}): StartSuggestion[] {
  const out: StartSuggestion[] = [];
  for (const agent of input.agents) {
    if (!input.canStart(agent.id)) continue;
    const waiting = input.handoffs.filter((handoff) => handoff.target_id === agent.id && handoff.status === "sent");
    if (waiting.length === 0) continue;
    const oldest = Math.min(...waiting.map((handoff) => handoff.created_ms));
    const from = [...new Set(waiting.map((handoff) => input.nameOf(handoff.sender_id)))].join(", ");
    const waited = ageWords(oldest, input.now);
    out.push({ agentId: agent.id, source: "local", reason: `${waiting.length === 1 ? "A task" : `${waiting.length} tasks`} from ${from} ${waiting.length === 1 ? "has" : "have"} been waiting for it${waited === "just now" ? "" : ` for ${waited}`}.` });
  }
  const reviewer = input.reviewWaiting ? input.agents.find((agent) => input.canStart(agent.id) && ROLE_PRESETS.some((preset) => preset.id === "reviewer" && covers(agent, preset))) : undefined;
  if (reviewer && input.reviewWaiting && !out.some((item) => item.agentId === reviewer.id)) {
    out.push({ agentId: reviewer.id, source: "dream-studio", reason: `${input.reviewWaiting} ${input.reviewWaiting === 1 ? "work order is" : "work orders are"} in review.` });
  }
  return out;
}

/** The example skills no skill here is about yet. An example is about the same thing when a skill's name has its key word. */
export function suggestSkills(skillNames: readonly string[]): SkillSuggestion[] {
  const names = skillNames.map((name) => name.toLowerCase());
  return SKILL_EXAMPLES
    .filter((example) => !names.some((name) => name === example.name.toLowerCase() || name.includes(example.id)))
    .map((example) => ({ example, reason: names.length === 0 ? "There are no skills in this folder yet." : "No skill in this folder is about this yet." }));
}
