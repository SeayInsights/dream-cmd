// @vitest-environment jsdom
import { cleanup, fireEvent, render, screen } from "@testing-library/react";
import { afterEach, describe, expect, it } from "vitest";
import { MemorySkillStore } from "../AgentsPanel/skillStore";
import type { FolderLibrary } from "../AgentsPanel/skills";
import { exportLibrary } from "../AgentsPanel/skills";
import { toolRuleProblem } from "../AgentsPanel/ToolRulesEditor";
import { TemplatesPanel } from "./TemplatesPanel";

afterEach(() => cleanup());

const library: FolderLibrary = {
  skills: [{ id: "review", name: "Review", description: "Looks at a diff", body: "Name the risk." }],
  templates: [{ id: "tpl", name: "Reader", backend: "claude", model: null, role: "Reads.", profile: null }],
  packages: [{ id: "software/engineer", description: "Builds software", templateId: "tpl", templateIds: ["tpl"], skillIds: ["review"] }],
  equipped: {}
};

describe("TemplatesPanel", () => {
  it("keeps bring-in with the templates and switches between agent and skill templates", async () => {
    const store = new MemorySkillStore();
    store.library = library;
    render(<TemplatesPanel folder="C:\\work" skills={store} />);
    expect(await screen.findByRole("region", { name: "Templates" })).toBeTruthy();
    expect(screen.getByRole("heading", { name: "Bring in" })).toBeTruthy();
    expect(screen.getByRole("button", { name: "Choose folder" })).toBeTruthy();
    const agents = screen.getByRole("region", { name: "Agent templates" });
    expect(agents.textContent).toContain("Reader");
    expect(agents.textContent).toContain("software/engineer");
    expect(screen.queryByRole("region", { name: "Skill templates" })).toBeNull();
    fireEvent.click(screen.getByRole("tab", { name: "Skill templates" }));
    const skills = screen.getByRole("region", { name: "Skill templates" });
    expect(skills.textContent).toContain("Review");
    expect(screen.queryByRole("region", { name: "Agent templates" })).toBeNull();
    expect(screen.getByRole("heading", { name: "Bring in" })).toBeTruthy();
    fireEvent.click(screen.getByRole("button", { name: "Read Review" }));
    expect(skills.textContent).toContain("Name the risk.");
    fireEvent.click(screen.getByRole("tab", { name: "Agent templates" }));
    fireEvent.click(screen.getByRole("button", { name: "Read Reader" }));
    expect(screen.getByRole("region", { name: "Agent templates" }).textContent).toContain("Reads.");
    fireEvent.click(screen.getByRole("button", { name: "Edit Reader" }));
    const templateForm = screen.getByRole("form", { name: "Edit Reader" });
    expect(templateForm.querySelector("select")).toBeNull();
    expect(templateForm.textContent).not.toContain("Provider");
    expect(templateForm.textContent).not.toContain("Model");
    fireEvent.change(screen.getByRole("textbox", { name: "Instructions" }), { target: { value: "Reads carefully." } });
    fireEvent.click(screen.getByRole("button", { name: "Save template" }));
    expect(store.library.templates[0]?.role).toBe("Reads carefully.");
    fireEvent.click(screen.getByRole("tab", { name: "Skill templates" }));
    fireEvent.click(screen.getByRole("button", { name: "Edit Review" }));
    // editing a skill opens the same wizard as making one, without its Start step
    expect(screen.getByRole("form", { name: "Edit Review" })).toBeTruthy();
    fireEvent.change(screen.getByRole("textbox", { name: "Skill text", hidden: true }), { target: { value: "Name the new risk." } });
    while (!screen.queryByRole("button", { name: "Save skill" })) fireEvent.click(screen.getByRole("button", { name: "Next" }));
    fireEvent.click(screen.getByRole("button", { name: "Save skill" }));
    expect(store.library.skills[0]?.body).toBe("Name the new risk.");
  });

  it("drafts a skill from an example or from a sentence, and the wizard saves what is on Review", async () => {
    const store = new MemorySkillStore();
    store.library = library;
    render(<TemplatesPanel folder="C:\\work" skills={store} />);
    await screen.findByRole("region", { name: "Templates" });
    fireEvent.click(screen.getByRole("tab", { name: "Skill templates" }));
    fireEvent.click(screen.getByRole("button", { name: "New skill" }));
    fireEvent.change(screen.getByRole("textbox", { name: "What should this skill do?" }), { target: { value: "check that every new endpoint has a test" } });
    fireEvent.click(screen.getByRole("button", { name: "Draft an outline" }));
    expect((screen.getByRole("textbox", { name: "Skill name", hidden: true }) as HTMLInputElement).value).toBe("Check that every new endpoint");
    expect((screen.getByRole("textbox", { name: "Use this when", hidden: true }) as HTMLInputElement).value).toBe("Use when check that every new endpoint has a test.");
    fireEvent.click(screen.getByRole("button", { name: "Review a change" }));
    expect((screen.getByRole("textbox", { name: "Skill name", hidden: true }) as HTMLInputElement).value).toBe("Review a change");
    while (!screen.queryByRole("button", { name: "Save skill" })) fireEvent.click(screen.getByRole("button", { name: "Next" }));
    fireEvent.click(screen.getByRole("button", { name: "Save skill" }));
    expect(store.library.skills.map((item) => item.name)).toEqual(["Review", "Review a change"]);
  });

  it("makes a new skill and a new agent template from nothing, and exports them without this project's ids", async () => {
    const store = new MemorySkillStore();
    store.library = library;
    render(<TemplatesPanel folder="C:\\work" skills={store} />);
    await screen.findByRole("region", { name: "Templates" });
    fireEvent.click(screen.getByRole("button", { name: "New agent template" }));
    expect((screen.getByRole("button", { name: "Save template" }) as HTMLButtonElement).disabled).toBe(true);
    fireEvent.change(screen.getByRole("textbox", { name: "Name" }), { target: { value: "Writer" } });
    fireEvent.change(screen.getByRole("textbox", { name: "Instructions" }), { target: { value: "Writes." } });
    fireEvent.click(screen.getByRole("button", { name: "Save template" }));
    expect(store.library.templates.map((item) => item.name)).toEqual(["Reader", "Writer"]);
    fireEvent.click(screen.getByRole("tab", { name: "Skill templates" }));
    fireEvent.click(screen.getByRole("button", { name: "New skill" }));
    fireEvent.change(screen.getByRole("textbox", { name: "Skill name", hidden: true }), { target: { value: "Plan" } });
    fireEvent.change(screen.getByRole("textbox", { name: "Skill text", hidden: true }), { target: { value: "Plan first." } });
    while (!screen.queryByRole("button", { name: "Save skill" })) fireEvent.click(screen.getByRole("button", { name: "Next" }));
    fireEvent.click(screen.getByRole("button", { name: "Save skill" }));
    expect(store.library.skills.map((item) => item.name)).toEqual(["Review", "Plan"]);
    const exported = JSON.parse(exportLibrary(store.library));
    expect(exported.agents.map((item: { name: string }) => item.name)).toEqual(["Reader", "Writer"]);
    expect(JSON.stringify(exported)).not.toContain("\"id\"");
  });

  it("calls out a blank, duplicate or unfamiliar tool name in a rule", () => {
    const rules = [{ tool: "Bash", decision: "deny" as const }, { tool: "bash", decision: "allow" as const }, { tool: "", decision: "ask" as const }, { tool: "Wrte", decision: "deny" as const }, { tool: "mcp__github__create_issue", decision: "ask" as const }];
    expect(toolRuleProblem(rules, 0)).toMatch(/Another rule/);
    expect(toolRuleProblem(rules, 2)).toMatch(/dropped/);
    expect(toolRuleProblem(rules, 3)).toMatch(/misspelled/);
    expect(toolRuleProblem(rules, 4)).toBeNull();
    expect(toolRuleProblem([{ tool: "Read", decision: "allow" }], 0)).toBeNull();
  });

  it("shows templates saved before packages existed", async () => {
    const store = new MemorySkillStore();
    store.read = () => Promise.resolve({
      skills: [{ id: "review", name: "Review", description: "", body: "Name the risk." }],
      templates: [{ id: "tpl", name: "Reader", backend: "", model: null, role: "Reads.", profile: null }],
      equipped: {}
    } as FolderLibrary);
    render(<TemplatesPanel folder="C:\\work" skills={store} />);
    expect((await screen.findByRole("region", { name: "Agent templates" })).textContent).toContain("Reader");
    fireEvent.click(screen.getByRole("tab", { name: "Skill templates" }));
    expect(screen.getByRole("region", { name: "Skill templates" }).textContent).toContain("Review");
  });
});
