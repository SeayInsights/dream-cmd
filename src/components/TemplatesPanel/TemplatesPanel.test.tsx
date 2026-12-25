// @vitest-environment jsdom
import { cleanup, fireEvent, render, screen } from "@testing-library/react";
import { afterEach, describe, expect, it } from "vitest";
import { MemorySkillStore } from "../AgentsPanel/skillStore";
import type { FolderLibrary } from "../AgentsPanel/skills";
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
    fireEvent.change(screen.getByRole("textbox", { name: "Skill text" }), { target: { value: "Name the new risk." } });
    fireEvent.click(screen.getByRole("button", { name: "Save skill" }));
    expect(store.library.skills[0]?.body).toBe("Name the new risk.");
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
