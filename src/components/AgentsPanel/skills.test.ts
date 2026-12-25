import { describe, expect, it } from "vitest";
import { classifyImport, filesFromDirectory, instructionBytes, parseAgentFile, parseAgentImport, parsePackIndex, parseSkillFile, roleWithSkills, type ImportDirectory, type ImportNode, type SkillRecord } from "./skills";

type FakeTree = { [name: string]: string | FakeTree };

function fakeDir(children: FakeTree): ImportDirectory {
  const entries = async function* (node: FakeTree): AsyncGenerator<[string, ImportNode]> {
    for (const [name, child] of Object.entries(node)) {
      if (typeof child === "string") {
        const text = child;
        yield [name, { kind: "file", getFile: async () => ({ size: text.length, text: async () => text }) }];
      } else {
        const nested = child;
        yield [name, { kind: "directory", entries: () => entries(nested) }];
      }
    }
  };
  return { entries: () => entries(children) };
}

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

  it("reads a markdown agent and keeps the provider unset when the file does not name one", () => {
    const [agent] = parseAgentFile("role-software-engineer.md", "---\nname: role-software-engineer\ndescription: Implements a bounded change.\n---\n# Software Engineer\n\nRead the tests first.\n");
    expect(agent).toMatchObject({ name: "role-software-engineer", backend: "", model: null, profile: null });
    expect(agent.role).toBe("Implements a bounded change.\n\n# Software Engineer\n\nRead the tests first.");
  });

  it("reads a provider from a markdown agent header", () => {
    const [agent] = parseAgentFile("reviewer.md", "---\nname: Reviewer\nprovider: claude\nmodel: opus\nprofile: reviewer\n---\nName the risk.\n");
    expect(agent).toMatchObject({ name: "Reviewer", backend: "claude", model: "opus", role: "Name the risk.", profile: "reviewer" });
  });

  it("reads a catalog folder as packages and leaves the rest of the folder alone", () => {
    const index = "packs:\n  software/engineer:\n    description: Code quality and\n      review\n    skills:\n    - ds-quality\n    agents:\n    - role-software-engineer\n";
    expect(parsePackIndex(index)[0]).toMatchObject({ id: "software/engineer", description: "Code quality and review", skills: ["ds-quality"], agents: ["role-software-engineer"] });
    const found = classifyImport("folder", [
      { path: "dream-agent-skills/distribution-packs.yaml", text: index },
      { path: "dream-agent-skills/canonical/agents/role-software-engineer.md", text: "---\nname: role-software-engineer\ndescription: Implements a change.\n---\nRead the tests.\n" },
      { path: "dream-agent-skills/dist/plugin/skills/ds-quality/SKILL.md", text: "---\nname: quality\n---\nName the file and line.\n" },
      { path: "dream-agent-skills/dist/plugin/skills/ds-quality/modes/harden/SKILL.md", text: "Do not import this mode as its own skill.\n" }
    ]);
    expect(found.packages).toMatchObject([{ id: "software/engineer", skillIds: ["ds-quality"] }]);
    expect(found.templates.map((item) => item.name)).toEqual(["role-software-engineer"]);
    expect(found.skills.map((item) => item.id)).toEqual(["ds-quality"]);
    expect(found.skipped).toEqual([]);
  });

  it("brings in every agent markdown and keeps one skill folder as one skill", () => {
    const found = classifyImport("folder", [
      { path: "agents/role-one.md", text: "---\nname: role-one\n---\nFirst.\n" },
      { path: "agents/role-two.md", text: "---\nname: role-two\n---\nSecond.\n" },
      { path: "skills/review/SKILL.md", text: "---\nname: Review\n---\nRead the diff.\n" },
      { path: "skills/review/config.yml", text: "mode: review\n" },
      { path: "skills/review/modes/deep/SKILL.md", text: "Go deeper.\n" }
    ]);
    expect(found.templates.map((item) => item.name).sort()).toEqual(["role-one", "role-two"]);
    expect(found.skills).toHaveLength(1);
    expect(found.skills[0].name).toBe("Review");
    expect(found.skills[0].body).toContain("Read the diff.");
    expect(found.skills[0].body).toContain("mode: review");
    expect(found.skills[0].body).toContain("Go deeper.");
  });

  it("keeps a skill folder that was selected on its own, including the text beside SKILL.md", () => {
    const found = classifyImport("folder", [
      { path: "SKILL.md", text: "---\nname: Review\n---\nRead the diff.\n" },
      { path: "config.yml", text: "mode: review\n" },
      { path: "modes/deep/SKILL.md", text: "Go deeper.\n" }
    ]);
    expect(found.skills).toHaveLength(1);
    expect(found.skills[0].name).toBe("Review");
    expect(found.skills[0].body).toContain("Read the diff.");
    expect(found.skills[0].body).toContain("mode: review");
    expect(found.skills[0].body).toContain("Go deeper.");
    expect(found.templates).toEqual([]);
  });

  it("keeps every agent markdown when the agents folder itself is selected", () => {
    const found = classifyImport("folder", [
      { path: "role-one.md", text: "---\nname: role-one\n---\nOne.\n" },
      { path: "role-two.md", text: "---\nname: role-two\n---\nTwo.\n" },
      { path: "coverage.yml", text: "covered: true\n" }
    ]);
    expect(found.templates.map((item) => item.name).sort()).toEqual(["role-one", "role-two"]);
    expect(found.skills).toEqual([]);
  });

  it("keeps every agent a package names", () => {
    const found = classifyImport("folder", [
      { path: "distribution-packs.yaml", text: "packs:\n  team:\n    description: Two\n    skills: []\n    agents:\n    - role-one\n    - role-two\n" },
      { path: "canonical/agents/role-one.md", text: "---\nname: role-one\n---\nOne.\n" },
      { path: "canonical/agents/role-two.md", text: "---\nname: role-two\n---\nTwo.\n" }
    ]);
    expect(found.templates.map((item) => item.name).sort()).toEqual(["role-one", "role-two"]);
    expect(found.packages[0].templateIds).toHaveLength(2);
  });

  it("reads the rest of an agents folder after the first file is opened", async () => {
    const dir = (children: FakeTree): ImportDirectory => {
      let listing = true;
      const entries = async function* (): AsyncGenerator<[string, ImportNode]> {
        for (const [name, child] of Object.entries(children)) {
          if (!listing) return;
          if (typeof child === "string") {
            const text = child;
            yield [name, { kind: "file", getFile: async () => { listing = false; return { size: text.length, text: async () => text }; } }];
          } else {
            const nested = child;
            yield [name, { kind: "directory", entries: () => dir(nested).entries() }];
          }
        }
      };
      return { entries };
    };
    const files = await filesFromDirectory(dir({
      "coverage.yml": "covered: true\n",
      "role-one.md": "---\nname: role-one\n---\nOne.\n",
      "role-two.md": "---\nname: role-two\n---\nTwo.\n"
    }));
    expect(files.map((file) => file.path).sort()).toEqual(["coverage.yml", "role-one.md", "role-two.md"]);
    expect(classifyImport("folder", files).templates.map((item) => item.name).sort()).toEqual(["role-one", "role-two"]);
  });

  it("reads every file in an agents folder and every skill directory under skills", async () => {
    const agents = await filesFromDirectory(fakeDir({
      "coverage.yml": "covered: true\n",
      "README.md": "Notes.\n",
      "role-one.md": "---\nname: role-one\n---\nOne.\n",
      "role-two.md": "---\nname: role-two\n---\nTwo.\n"
    }));
    const foundAgents = classifyImport("folder", agents);
    expect(foundAgents.templates.map((item) => item.name).sort()).toEqual(["role-one", "role-two"]);
    expect(foundAgents.skills).toEqual([]);
    const skills = await filesFromDirectory(fakeDir({
      review: { "SKILL.md": "---\nname: Review\n---\nRead the diff.\n", "config.yml": "mode: review\n" },
      plan: { "SKILL.md": "---\nname: Plan\n---\nList the steps.\n", modes: { deep: { "SKILL.md": "Go deeper.\n" } } }
    }));
    const foundSkills = classifyImport("folder", skills);
    expect(foundSkills.skills.map((item) => item.name).sort()).toEqual(["Plan", "Review"]);
    expect(foundSkills.skills.find((item) => item.name === "Review")?.body).toContain("mode: review");
    expect(foundSkills.skills.find((item) => item.name === "Plan")?.body).toContain("Go deeper.");
  });

  it("still reads a folder of plain markdown notes when there is no skill directory", () => {
    const found = classifyImport("folder", [
      { path: "notes.md", text: "Keep the change small.\n" },
      { path: "other.md", text: "Say what changed.\n" }
    ]);
    expect(found.skills.map((item) => item.name).sort()).toEqual(["notes", "other"]);
    expect(found.templates).toEqual([]);
  });

  it("classifies JSON, Markdown, and other files by the choice the user made", () => {
    const agent = classifyImport("json", [{ path: "agents.json", text: JSON.stringify({ name: "Reader", provider: "claude" }) }]);
    expect(agent.templates[0]).toMatchObject({ name: "Reader", backend: "claude" });
    const skill = classifyImport("markdown", [{ path: "notes.md", text: "Keep the change small.\n" }]);
    expect(skill.skills[0]).toMatchObject({ name: "notes" });
    const other = classifyImport("other", [{ path: "brief.txt", text: "Say what changed.\n" }]);
    expect(other.skills[0].body).toBe("Say what changed.");
    const refused = classifyImport("json", [{ path: "notes.md", text: "Keep the change small.\n" }]);
    expect(refused.templates).toEqual([]);
    expect(refused.skills).toEqual([]);
    expect(refused.skipped[0]).toMatch(/not JSON/);
  });

  it("uses the file name when a markdown agent has no header", () => {
    const [agent] = parseAgentFile("notes.md", "Keep the change small.\n");
    expect(agent.name).toBe("notes");
    expect(agent.backend).toBe("");
    expect(agent.role).toBe("Keep the change small.");
  });

  it("adds equipped skill text after the saved instructions and counts bytes", () => {
    const skills: SkillRecord[] = [{ id: "s1", name: "Review", description: "Looks at a diff", body: "Name the risk." }];
    const merged = roleWithSkills("Drafts.", skills);
    expect(merged).toBe("Drafts.\n\n# Skill: Review\nLooks at a diff\nName the risk.");
    expect(instructionBytes("é")).toBe(2);
    expect(roleWithSkills("", skills).startsWith("# Skill: Review")).toBe(true);
  });
});
