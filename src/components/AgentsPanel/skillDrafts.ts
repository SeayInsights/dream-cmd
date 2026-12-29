/**
 * Starting points for the skill wizard. Fixed text, not a model: an example is a skill someone can edit, and the outline is
 * the shape of a good skill filled with the person's own words.
 */
export interface SkillExample {
  id: string;
  name: string;
  description: string;
  body: string;
}

export const SKILL_EXAMPLES: readonly SkillExample[] = [
  {
    id: "review",
    name: "Review a change",
    description: "Use when asked to review a diff or a pull request.",
    body: "Read the whole change before commenting.\n1. Say what the change is for in one sentence.\n2. List what could break, most serious first, each with the file and line.\n3. Say what you did not check.\nDo not rewrite the change; point at the problem."
  },
  {
    id: "changelog",
    name: "Write a changelog entry",
    description: "Use when a change is done and needs a line in the changelog.",
    body: "Write one entry in the past tense, under 20 words, naming what a user can now do or no longer hits.\nLead with the user-visible effect, not the code that caused it.\nLink the work item, not the commit."
  },
  {
    id: "explain",
    name: "Explain code to a newcomer",
    description: "Use when asked what a file or function does and why it exists.",
    body: "Start with what it is for, then how it works, then what to be careful of.\nUse the names that are in the code.\nIf you are unsure, say so and point at the lines that decide it."
  }
];

/** A skill outline from a sentence about what it should do. The person edits it on the next steps. */
export function draftSkill(about: string): { name: string; description: string; body: string } {
  const text = about.trim().replace(/\s+/g, " ").replace(/[.]+$/, "");
  if (text === "") return { name: "", description: "", body: "" };
  const name = text.split(" ").slice(0, 5).join(" ").replace(/^./, (first) => first.toUpperCase());
  const lower = text.charAt(0).toLowerCase() + text.slice(1);
  return {
    name,
    description: `Use when ${lower}.`,
    body: `Goal: ${text}.\n1. Read what you were asked and the files it touches before you change anything.\n2. Do the work in small steps and say what each step changed.\n3. Check the result and say what you did not check.\nIf something is unclear, ask one question instead of guessing.`
  };
}
