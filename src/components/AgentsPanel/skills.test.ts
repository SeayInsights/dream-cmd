import { describe, expect, it } from "vitest";
import { instructionBytes, parseAgentImport, parseSkillFile, roleWithSkills, type SkillRecord } from "./skills";

describe("skill and agent import", () => {
  it("reads a markdown skill's name, description and body", () => {
    const skill = parseSkillFile("review.md", "---\nname: Review\ndescription: Looks at a diff\n---\nSay what changed.\n");
    expect(skill.name).toBe("Review");
    expect(skill.description).toBe("Looks at a diff");
    expect(skill.body).toBe("Say what changed.");
  });

  it("uses the file name when a markdown skill has no header", () => {
    const skill = parseSkillFile("notes.md", "Keep the change small.\n");
    expect(skill.name).toBe("notes");
    expect(skill.body).toBe("Keep the change small.");
  });

  it("reads one skill from JSON", () => {
    const skill = parseSkillFile("skill.json", JSON.stringify({ name: "Planner", description: "Splits work", body: "List the steps." }));
    expect(skill).toMatchObject({ name: "Planner", description: "Splits work", body: "List the steps." });
  });

  it("refuses a skill file with no body", () => {
    expect(() => parseSkillFile("empty.md", "---\nname: Empty\n---\n")).toThrow(/needs the skill text/);
  });

  it("reads a list of agents and one agent", () => {
    expect(parseAgentImport(JSON.stringify({ agents: [{ name: "Writer", backend: "grok", model: "grok-3", role: "Drafts", profile: "builder" }] }))).toMatchObject([
      { name: "Writer", backend: "grok", model: "grok-3", role: "Drafts", profile: "builder" }
    ]);
    expect(parseAgentImport(JSON.stringify({ name: "Reader", provider: "claude" }))).toMatchObject([
      { name: "Reader", backend: "claude", model: null, profile: null }
    ]);
  });

  it("refuses an agent with no provider and a profile this app does not use", () => {
    expect(() => parseAgentImport(JSON.stringify({ name: "Writer" }))).toThrow(/provider/);
    expect(() => parseAgentImport(JSON.stringify({ name: "Writer", backend: "grok", profile: "admin" }))).toThrow(/profile/);
  });

  it("adds equipped skill text after the saved instructions and counts bytes", () => {
    const skills: SkillRecord[] = [{ id: "s1", name: "Review", description: "Looks at a diff", body: "Name the risk." }];
    const merged = roleWithSkills("Drafts.", skills);
    expect(merged).toBe("Drafts.\n\n# Skill: Review\nLooks at a diff\nName the risk.");
    expect(instructionBytes("é")).toBe(2);
    expect(roleWithSkills("", skills).startsWith("# Skill: Review")).toBe(true);
  });
});
