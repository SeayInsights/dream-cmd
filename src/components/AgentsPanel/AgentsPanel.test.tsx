// @vitest-environment jsdom
import { act, cleanup, fireEvent, render, screen, within } from "@testing-library/react";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import { AgentsPanel } from "./AgentsPanel";
import { FakeAgentsClient } from "./fakeAgents";
import { FakeHandoffsClient } from "./fakeHandoffs";
import { MemorySkillStore } from "./skillStore";
import type { FolderLibrary } from "./skills";

afterEach(() => {
  cleanup();
  vi.useRealTimers();
});

// the tests of the agents do not read hand-offs: the window has none to show, and the stand-in keeps one identity so that a re-render is not a new client
const none = new FakeHandoffsClient();

const settle = () => act(async () => void (await new Promise<void>((resolve) => setTimeout(resolve, 0))));
// the undo time of a removal, passed: fake time that still moves, so settle() keeps working
const lapse = () => act(async () => void vi.advanceTimersByTime(8_100));
const press = (name: RegExp | string) => fireEvent.click(screen.getByRole("button", { name }));
const field = (name: string, value: string) => fireEvent.change(screen.getByLabelText(name), { target: { value } });
/** Walks the New agent wizard to its Review step and adds the agent. */
const add = () => {
  while (!screen.queryByRole("button", { name: "Add agent" })) press("Next");
  press("Add agent");
};
/** Goes to a step of the wizard by its name in the step rail. */
const toStep = (title: string) => fireEvent.click(within(screen.getByRole("list", { name: "Steps" })).getByRole("button", { name: title }));
/** Walks the Edit agent wizard to its Review step and saves the agent. */
const save = () => {
  toStep("Review");
  press("Save");
};
/** Opens the row's More menu and chooses Remove. */
const removeAgent = (name: string) => {
  press(`More actions for ${name}`);
  fireEvent.click(screen.getByRole("menuitem", { name: `Remove ${name}` }));
};
const rows = () => within(screen.getByRole("list", { name: "Agents of the project" })).getAllByRole("listitem");

async function open(setup: (client: FakeAgentsClient) => void = () => {}, folder = "C:\\work", onOpenChat = vi.fn(), onOpenTools?: (agentId: string) => void) {
  const client = new FakeAgentsClient();
  setup(client);
  const view = render(<AgentsPanel client={client} handoffs={none} folder={folder} onOpenChat={onOpenChat} onOpenTools={onOpenTools} />);
  await settle();
  return { client, view, onOpenChat };
}

// the longest text a role may be (8000 characters, past the 2000 an earlier limit allowed), over several lines, with blanks at both ends and a tab inside
const AWKWARD = ((): string => {
  const head = "\n  first line, spaces at both ends  \n\n\t- a tabbed line that starts with a dash\n";
  const tail = "\nlast line \n";
  return head + "a long line of text, ".repeat(400).slice(0, 8000 - head.length - tail.length) + tail;
})();

// every kind of character an instruction may hold, so that a text changed on its way (an escape, a dropped character, a stripped mark) is
// seen: it starts with a byte order mark and ends with a backslash
const EVERY = [
  "\uFEFFfirst line after a byte order mark",
  'C:\\Users\\x\\file.txt \\n \\" \\\\',
  "\"double\" 'single' `tick`",
  "& | < > ^ ! % $ ( ) ; { } [ ] * ? ~ #",
  "%PATH% $HOME ${x} $(y) %%",
  "\u{1F600} \u{1F9D1}\u200D\u{1F4BB}",
  "a\u00A0b c\u200Bd",
  "three blank lines follow\n\n\nthis line comes after them",
  "line separator\u2028then paragraph separator\u2029end",
  "decomposed accents e\u0301 a\u0308",
  "bidi \u200E\u200F\u202A\u202B\u202C\u202D\u202E\u2066\u2067\u2068\u2069 soft\u00ADhyphen joiner\u2060 selectors \uFE0F\u{E0100} ideographic\u3000space \u2000\u2001\u2002\u2003\u2009\u200A spaces    four\n\n\n\nnewlines \uFFFD private\uE000\uF8FF tag\u{E0041}\u{E007F} # starts with a hash",
  "x".repeat(200),
  "=".repeat(60) + "\n" + "-".repeat(60),
  "# a line that starts with a hash",
  "\u00E9 \u20AC \u4E2D\u6587 \u0627\u0644\u0639\u0631\u0628\u064A\u0629",
  "-",
  "--",
  "- x",
  "tab\there",
  "ends with a backslash \\"
].join("\n");

describe("AgentsPanel list", () => {
  it("offers tool setup for an existing agent and immediately after creating one", async () => {
    const onOpenTools = vi.fn();
    const { client } = await open((c) => void c.seed({ name: "writer" }), "C:\\work", vi.fn(), onOpenTools);
    press("Configure tools for writer");
    expect(onOpenTools).toHaveBeenCalledWith(client.agents[0].id);
    press("New agent");
    field("Name", "reviewer");
    add();
    await settle();
    expect(screen.getByText(/is ready. Choose the tools it can use next/)).toBeTruthy();
    press("Continue tool setup for reviewer");
    expect(onOpenTools).toHaveBeenLastCalledWith(client.agents[1].id);
  });

  it("says there are no agents, and asks for a folder when none is open", async () => {
    await open();
    expect(screen.getByText("No agent in this project yet.")).toBeTruthy();
    cleanup();
    const { client } = await open(() => {}, "");
    expect(screen.getByText(/Open a folder in Files first/)).toBeTruthy();
    expect((screen.getByRole("button", { name: "New agent" }) as HTMLButtonElement).disabled).toBe(true);
    expect(client.calls).not.toContain("list ");
  });

  it("lists the agents of the open project with provider, model, role and who each answers to, and not another project's", async () => {
    await open((c) => {
      const lead = c.seed({ name: "lead", model: "claude-opus-5-5", role: "plans the work" });
      c.seed({ name: "builder", orchestrator_id: lead.id });
      c.seed({ name: "elsewhere" }, "C:\\other");
    });
    expect(rows().map((row) => row.textContent)).toEqual([
      "Lleadclaude · claude-opus-5-5plans the workChatEdit",
      "Bbuilderclaude · default modelAnswers to leadChatEdit"
    ]);
  });

  it("says why the list is missing, in the store's words, and shows no list", async () => {
    await open((c) => c.failNext("list", "agents_unavailable", "the agents file could not be used: disk"));
    expect(screen.getByRole("alert").textContent).toBe("the agents file could not be used: disk (agents_unavailable) Retry");
    expect(within(screen.getByRole("alert")).getByRole("button", { name: "Retry" })).toBeTruthy();
    expect(screen.queryByText("No agent in this project yet.")).toBeNull();
  });

  it("shows another folder's agents after the folder changes, and nothing of the first while it is read", async () => {
    const client = new FakeAgentsClient();
    client.seed({ name: "here" }, "C:\\one");
    client.seed({ name: "there" }, "C:\\two");
    const view = render(<AgentsPanel client={client} handoffs={none} folder={"C:\\one"} onOpenChat={() => {}} />);
    await settle();
    expect(rows()[0].textContent).toContain("here");
    const release = client.holdNext("list");
    view.rerender(<AgentsPanel client={client} handoffs={none} folder={"C:\\two"} onOpenChat={() => {}} />);
    await settle();
    expect(screen.queryByText("here")).toBeNull();
    release();
    await settle();
    expect(rows()[0].textContent).toContain("there");
  });
});

describe("AgentsPanel folder changes during an action", () => {
  const one = "C:\\one";
  const two = "C:\\two";

  beforeEach(() => void vi.useFakeTimers({ shouldAdvanceTime: true }));

  async function twoFolders() {
    const client = new FakeAgentsClient();
    const a = client.seed({ name: "alpha" }, one);
    client.seed({ name: "beta" }, two);
    const view = render(<AgentsPanel client={client} handoffs={none} folder={one} onOpenChat={() => {}} />);
    await settle();
    return { client, view, a };
  }

  it("does not bring the first folder's agents back under the second's name when a remove finishes after the folder changed", async () => {
    const { client, view, a } = await twoFolders();
    removeAgent("alpha");
    const release = client.holdNext("remove");
    await lapse();
    await settle();
    view.rerender(<AgentsPanel client={client} handoffs={none} folder={two} onOpenChat={() => {}} />);
    await settle();
    expect(rows()[0].textContent).toContain("beta");
    release();
    await settle();
    expect(screen.getByText(two)).toBeTruthy();
    expect(rows().map((row) => row.textContent)).toEqual([expect.stringContaining("beta")]);
    expect(screen.queryByText("alpha")).toBeNull();
    expect(client.agents.some((agent) => agent.id === a.id)).toBe(false);
  });

  it("does not show a refusal of an action of the first folder under the second", async () => {
    const { client, view } = await twoFolders();
    press("New agent");
    field("Name", "alpha");
    const release = client.holdNext("create");
    add();
    await settle();
    view.rerender(<AgentsPanel client={client} handoffs={none} folder={two} onOpenChat={() => {}} />);
    await settle();
    release();
    await settle();
    // the name is taken in the first folder: the refusal is shown, naming that folder, and the second's list is its own
    expect(screen.getByRole("alert").textContent).toBe('In C:\\one: there is already an agent named "alpha" (name_taken)');
    expect(rows().map((row) => row.textContent)).toEqual([expect.stringContaining("beta")]);
  });
});

describe("AgentsPanel form", () => {
  it("suggests the role nothing covers yet, says why, and picking it fills the form without adding anything", async () => {
    const { client } = await open();
    press("New agent");
    const suggested = screen.getByRole("group", { name: "Suggested for you" });
    expect(within(suggested).getByText(/no agents yet/)).toBeTruthy();
    fireEvent.click(within(suggested).getByRole("button", { name: "Suggested: Builder" }));
    expect((screen.getByLabelText("Name") as HTMLInputElement).value).toBe("Builder");
    expect(client.agents).toEqual([]);
  });

  it("a role preset fills the name, instructions and permissions, and the form says what those permissions allow", async () => {
    const { client } = await open();
    press("New agent");
    press("Reviewer");
    expect((screen.getByLabelText("Name") as HTMLInputElement).value).toBe("Reviewer");
    expect((screen.getByLabelText("Permissions") as HTMLSelectElement).value).toBe("reviewer");
    expect((screen.getByLabelText("Instructions") as HTMLTextAreaElement).value).toContain("You are the reviewer");
    expect(screen.getByText(/Reads files\. Edits, the network, commits and pushes are refused/)).toBeTruthy();
    add();
    await settle();
    expect(client.agents).toMatchObject([{ name: "Reviewer", profile: "reviewer" }]);
  });

  it("adds an agent with a provider from the backends that exist, a model and a role, and shows it read back", async () => {
    const { client } = await open();
    press("New agent");
    expect(within(screen.getByLabelText("Provider")).getAllByRole("option", { hidden: true }).map((o) => o.textContent)).toEqual(["claude", "antigravity (not available yet)", "codex (not available yet)", "grok (not available yet)"]);
    field("Name", "  writer ");
    field("Model", "claude-sonnet-5-5[1m]");
    field("Permissions", "reviewer");
    field("Instructions", "writes the code");
    add();
    await settle();
    expect(client.agents).toMatchObject([{ name: "writer", backend: "claude", model: "claude-sonnet-5-5[1m]", role: "writes the code", profile: "reviewer", project: "C:\\work" }]);
    expect(rows()[0].textContent).toContain("claude · claude-sonnet-5-5[1m]");
    expect(rows()[0].textContent).toContain(" · reviewer");
    expect(screen.queryByRole("form")).toBeNull();
  });

  it("saves the instructions exactly as they were typed: long, over several lines, with blanks at both ends", async () => {
    expect(AWKWARD.length).toBe(8000);
    const { client } = await open();
    press("New agent");
    field("Name", "writer");
    field("Instructions", AWKWARD);
    add();
    await settle();
    expect(client.agents[0].role).toBe(AWKWARD);
  });

  it("saves every kind of character as it was typed: a byte order mark, backslashes, emoji, no-break and zero-width spaces, shell characters", async () => {
    const { client } = await open();
    press("New agent");
    expect((screen.getByLabelText("Instructions") as HTMLTextAreaElement).maxLength, "the box has no length limit of its own: the store's limit is 8000 bytes").toBe(-1);
    field("Name", "writer");
    field("Instructions", EVERY);
    add();
    await settle();
    expect(client.agents[0].role).toBe(EVERY);
    press("Edit writer");
    expect((screen.getByLabelText("Instructions") as HTMLTextAreaElement).value).toBe(EVERY);
  });

  it("lists claude before codex, both marked not available yet, when the app reports no backend", async () => {
    await open((c) => {
      c.names = [];
    });
    press("New agent");
    expect(within(screen.getByLabelText("Provider")).getAllByRole("option", { hidden: true }).map((o) => o.textContent)).toEqual(["claude (not available yet)", "antigravity (not available yet)", "codex (not available yet)", "grok (not available yet)"]);
  });

  it("starts a new Grok agent on Builder and says a running session keeps its flags", async () => {
    const { client } = await open((c) => {
      c.names = ["claude", "grok"];
      c.signedIn = async (backend) => (backend === "grok" ? false : null);
    });
    press("New agent");
    expect((screen.getByLabelText("Permissions") as HTMLSelectElement).value).toBe("");
    fireEvent.change(screen.getByLabelText("Provider"), { target: { value: "grok" } });
    expect((screen.getByLabelText("Permissions") as HTMLSelectElement).value).toBe("builder");
    expect(within(screen.getByLabelText("Permissions")).getByRole("option", { name: "Research", hidden: true })).toBeTruthy();
    expect(screen.getByText("A running session keeps the flags it started with. A profile change applies the next time that session starts.")).toBeTruthy();
    await settle();
    expect(within(screen.getByLabelText("Provider")).getByRole("option", { name: "grok · not signed in", hidden: true })).toBeTruthy();
    field("Name", "scout");
    add();
    await settle();
    expect(client.agents[0]).toMatchObject({ name: "scout", backend: "grok", profile: "builder" });
    expect(rows()[0].textContent).toContain("not signed in");
    expect(screen.queryByText(/Choose the tools/)).toBeNull();
  });

  it("stands up an orchestrator and opens its chat when the project has no agent", async () => {
    const onOpenChat = vi.fn();
    const { client } = await open(() => {}, "C:\\work", onOpenChat);
    expect(screen.getByRole("button", { name: "Set up the orchestrator" })).toBeTruthy();
    press("Set up the orchestrator");
    await settle();
    expect(client.agents[0]).toMatchObject({ name: "Orchestrator", backend: "claude", profile: "builder", model: null, orchestrator_id: null });
    expect(client.agents[0].role).toContain("register_agent");
    expect(onOpenChat).toHaveBeenCalledWith(`session-of-${client.agents[0].id}`);
    expect(screen.queryByRole("form")).toBeNull();
  });

  it("opens the chat after a provider other than Claude is saved", async () => {
    const onOpenChat = vi.fn();
    const onOpenTools = vi.fn();
    const { client } = await open((c) => {
      c.names = ["claude", "grok"];
    }, "C:\\work", onOpenChat, onOpenTools);
    press("New agent");
    field("Name", "scout");
    fireEvent.change(screen.getByLabelText("Provider"), { target: { value: "grok" } });
    add();
    await settle();
    expect(onOpenChat).toHaveBeenCalledWith(`session-of-${client.agents[0].id}`);
    expect(onOpenTools).not.toHaveBeenCalled();
    expect(screen.queryByText(/Choose the tools/)).toBeNull();
  });

  it("changes the model to one the new provider offers and keeps the name, instructions and who it answers to", async () => {
    const { client } = await open((c) => void c.seed({ name: "lead" }));
    press("New agent");
    field("Name", "writer");
    field("Model", "my-own-model");
    field("Instructions", "write the tests first");
    field("Answers to", client.agents[0].id);
    const typed = () => ["Name", "Model", "Instructions", "Answers to"].map((label) => (screen.getByLabelText(label) as HTMLInputElement).value);
    fireEvent.change(screen.getByLabelText("Provider"), { target: { value: "codex" } });
    expect(typed()).toEqual(["writer", "", "write the tests first", client.agents[0].id]);
    fireEvent.change(screen.getByLabelText("Provider"), { target: { value: "claude" } });
    expect(typed()).toEqual(["writer", "opus", "write the tests first", client.agents[0].id]);
    fireEvent.change(screen.getByLabelText("Provider"), { target: { value: "grok" } });
    expect(typed()).toEqual(["writer", "grok-4.7", "write the tests first", client.agents[0].id]);
    field("Model", "grok-4.5");
    fireEvent.change(screen.getByLabelText("Provider"), { target: { value: "grok" } });
    expect((screen.getByLabelText("Model") as HTMLInputElement).value).toBe("grok-4.5");
  });

  it("shows the provider being chosen on the agent card before it is saved", async () => {
    await open((c) => void c.seed({ name: "Orchestrator", backend: "grok", model: "grok-4.7", profile: "builder" }));
    expect(rows()[0].textContent).toContain("grok");
    expect(rows()[0].textContent).toContain("grok-4.7");
    press("Edit Orchestrator");
    fireEvent.change(screen.getByLabelText("Provider"), { target: { value: "claude" } });
    expect(rows()[0].textContent).toContain("claude");
    expect(rows()[0].textContent).toContain("opus");
    expect(rows()[0].textContent).not.toContain("grok-4.7");
  });

  it("lists the providers the app reports first and the ones it does not report after them, marked not available yet", async () => {
    await open((c) => {
      c.names = ["gemini", "claude"];
    });
    press("New agent");
    expect(within(screen.getByLabelText("Provider")).getAllByRole("option", { hidden: true }).map((o) => o.textContent)).toEqual(["gemini", "claude", "antigravity (not available yet)", "codex (not available yet)", "grok (not available yet)"]);
  });

  it("tells the owner what the model and instructions boxes are for, and does not spell-check or complete a model name", async () => {
    await open();
    press("New agent");
    const model = screen.getByLabelText("Model") as HTMLInputElement;
    const instructions = screen.getByLabelText("Instructions") as HTMLTextAreaElement;
    expect(model.placeholder).toBe("the provider's default: pick one or type a name");
    expect(model.getAttribute("spellcheck")).toBe("false");
    expect(model.getAttribute("autocomplete")).toBe("off");
    expect(instructions.placeholder).toBe("What this agent is for and how it should work. It is given to the agent when its session starts.");
  });

  it("saves a text of only blanks as it was typed", async () => {
    const { client } = await open();
    press("New agent");
    field("Name", "writer");
    field("Instructions", "  \n \t \n");
    add();
    await settle();
    expect(client.agents[0].role).toBe("  \n \t \n");
  });

  it("opens an agent's instructions in the Edit form as they were saved and saves them whole when only the name is changed", async () => {
    const { client } = await open((c) => void c.seed({ name: "scout", role: AWKWARD }));
    press("Edit scout");
    expect((screen.getByLabelText("Instructions") as HTMLTextAreaElement).value).toBe(AWKWARD);
    field("Name", "scout two");
    save();
    await settle();
    expect(client.agents[0]).toMatchObject({ name: "scout two", role: AWKWARD });
  });

  it("keeps the provider an agent already has in its Edit form even when the app lists neither it nor offers it", async () => {
    const { client } = await open((c) => void c.seed({ name: "scout", backend: "gemini" }));
    press("Edit scout");
    expect(within(screen.getByLabelText("Provider")).getAllByRole("option", { hidden: true }).map((o) => o.textContent)).toEqual(["claude", "antigravity (not available yet)", "codex (not available yet)", "grok (not available yet)", "gemini (not available yet)"]);
    expect((screen.getByLabelText("Provider") as HTMLSelectElement).value).toBe("gemini");
    field("Instructions", "looks around");
    save();
    await settle();
    expect(client.agents[0]).toMatchObject({ backend: "gemini", role: "looks around" });
  });

  it("offers only the agent's own provider, not marked unavailable, while the providers could not be read", async () => {
    await open((c) => {
      c.seed({ name: "scout" });
      c.failNext("backends", "agents_unavailable", "the providers could not be read");
    });
    press("Edit scout");
    expect(within(screen.getByLabelText("Provider")).getAllByRole("option", { hidden: true }).map((o) => o.textContent)).toEqual(["claude"]);
  });

  it("opens an existing agent in the same step-by-step wizard as a new one, ending in Save", async () => {
    await open((c) => void c.seed({ name: "scout" }));
    press("Edit scout");
    const form = screen.getByRole("form", { name: "Edit agent" });
    expect(within(form).getByRole("list", { name: "Steps" })).toBeTruthy();
    expect(within(form).queryByRole("button", { name: "Save" })).toBeNull();
    toStep("Review");
    expect(within(form).getByRole("button", { name: "Save" })).toBeTruthy();
  });

  it("lists the models of the chosen provider to pick from, keeps the box open to a typed name, and saves a picked one", async () => {
    const { client } = await open();
    press("New agent");
    const listed = () => Array.from(document.querySelectorAll("#ap-models option")).map((o) => (o as HTMLOptionElement).value);
    expect(listed()).toEqual(["opus", "sonnet", "haiku"]);
    expect(screen.getByLabelText("Model").getAttribute("list")).toBe("ap-models");
    fireEvent.change(screen.getByLabelText("Provider"), { target: { value: "antigravity" } });
    expect(listed()).toContain("gemini-4-neon-high");
    fireEvent.change(screen.getByLabelText("Provider"), { target: { value: "grok" } });
    expect(listed()).toEqual(["grok-4.7", "grok-4.7-build-fast", "grok-4.6", "grok-4.5"]);
    fireEvent.change(screen.getByLabelText("Provider"), { target: { value: "codex" } });
    expect(listed()).toEqual([]);
    fireEvent.change(screen.getByLabelText("Provider"), { target: { value: "claude" } });
    field("Name", "picker");
    field("Model", "sonnet");
    add();
    await settle();
    expect(client.agents[0]).toMatchObject({ name: "picker", backend: "claude", model: "sonnet" });
    expect(rows()[0].textContent).toContain("claude · sonnet");
  });

  it("shows the instructions of an agent in the form for editing and only the first lines in the list", async () => {
    const long = "line one\nline two\nline three\nline four\nline five";
    const { client } = await open((c) => void c.seed({ name: "writer", role: long }));
    expect(rows()[0].querySelector(".ap-role")?.textContent).toBe(long);
    press("Edit writer");
    expect((screen.getByLabelText("Instructions") as HTMLTextAreaElement).value).toBe(long);
    expect(screen.getByLabelText("Instructions").getAttribute("rows")).toBe("7");
    field("Instructions", `${long}\nline six`);
    save();
    await settle();
    expect(client.agents[0].role).toBe(`${long}\nline six`);
  });

  it("offers specific models by name on the Provider step and creates the agent with the one picked", async () => {
    const { client } = await open();
    press("New agent");
    press("Next");
    field("Name", "pinned");
    press("Next");
    press("Sonnet 5.6");
    expect((screen.getByLabelText("Model") as HTMLInputElement).value).toBe("claude-sonnet-5-6");
    add();
    expect(screen.getAllByText("Sonnet 5.6").length).toBeGreaterThan(1);
    await settle();
    expect(client.agents[0]).toMatchObject({ name: "pinned", model: "claude-sonnet-5-6" });
  });

  it("keeps no model when the field is empty, and cannot add without a name", async () => {
    const { client } = await open();
    press("New agent");
    press("Next");
    expect((screen.getByRole("button", { name: "Next" }) as HTMLButtonElement).disabled).toBe(true);
    field("Name", "plain");
    add();
    await settle();
    expect(client.agents[0].model).toBeNull();
  });

  it("sets who a new agent answers to, after it is made", async () => {
    const { client } = await open((c) => void c.seed({ name: "lead" }));
    press("New agent");
    field("Name", "worker");
    field("Answers to", client.agents[0].id);
    add();
    await settle();
    expect(client.agents[1].orchestrator_id).toBe(client.agents[0].id);
    expect(rows()[1].textContent).toContain("Answers to lead");
  });

  it("shows the store's refusal of a name taken, keeps the form and what was typed, and adds nothing", async () => {
    const { client } = await open((c) => void c.seed({ name: "writer" }));
    press("New agent");
    field("Name", "writer");
    field("Instructions", "second");
    add();
    await settle();
    expect(screen.getByRole("alert").textContent).toBe('there is already an agent named "writer" (name_taken)');
    expect((screen.getByLabelText("Instructions") as HTMLTextAreaElement).value).toBe("second");
    expect(client.agents).toHaveLength(1);
  });

  it("says the agent was saved when the orchestrator was refused, and keeps the form open on what was asked", async () => {
    const { client } = await open((c) => void c.seed({ name: "lead" }));
    client.failNext("setOrchestrator", "orchestrator_refused", "that would make a cycle");
    press("New agent");
    field("Name", "worker");
    field("Answers to", client.agents[0].id);
    add();
    await settle();
    expect(screen.getByRole("alert").textContent).toBe("worker was saved, but it could not be set to answer to lead: that would make a cycle (orchestrator_refused)");
    expect(client.agents.map((a) => a.name)).toEqual(["lead", "worker"]);
    expect(screen.getByRole("form", { name: "Edit agent" })).toBeTruthy();
  });

  it("edits an agent's fields and what it answers to, and an agent cannot be offered as its own orchestrator", async () => {
    const { client } = await open((c) => {
      c.seed({ name: "lead" });
      c.seed({ name: "worker" });
    });
    press("Edit worker");
    toStep("Permissions");
    expect(within(screen.getByLabelText("Answers to")).getAllByRole("option").map((o) => o.textContent)).toEqual(["Nobody (an orchestrator or on its own)", "lead"]);
    field("Name", "builder");
    field("Model", "claude-opus-5-5");
    field("Answers to", client.agents[0].id);
    save();
    await settle();
    expect(client.agents[1]).toMatchObject({ name: "builder", model: "claude-opus-5-5", orchestrator_id: client.agents[0].id });
  });

  it("keeps an agent whose provider is not one this app can start, offers it in the form as not available, and turns its chat off with the reason", async () => {
    const { client } = await open((c) => void c.seed({ name: "reviewer", backend: "codex", model: "gpt-5" }));
    expect(screen.getByText("Codex is unavailable. Check sign-in with codex login status and restart Dream Command. The agent is kept and can be edited.")).toBeTruthy();
    expect((screen.getByRole("button", { name: "Chat with reviewer" }) as HTMLButtonElement).disabled).toBe(true);
    press("Edit reviewer");
    expect(within(screen.getByLabelText("Provider")).getAllByRole("option", { hidden: true }).map((o) => o.textContent)).toEqual(["claude", "antigravity (not available yet)", "codex (not available yet)", "grok (not available yet)"]);
    field("Instructions", "reads the diff");
    save();
    await settle();
    expect(client.agents[0]).toMatchObject({ backend: "codex", role: "reads the diff" });
  });

  it("creates an antigravity agent with a Gemini model when the app reports antigravity available", async () => {
    const { client } = await open((c) => {
      c.names = ["antigravity", "claude"];
    });
    press("New agent");
    fireEvent.change(screen.getByLabelText("Provider"), { target: { value: "antigravity" } });
    const listed = Array.from(document.querySelectorAll("#ap-models option")).map((o) => (o as HTMLOptionElement).value);
    expect(listed).toContain("gemini-4-hydrogen-low");
    field("Name", "gemini-worker");
    field("Model", "gemini-4-hydrogen-low");
    field("Instructions", "use concise answers");
    add();
    await settle();
    expect(client.agents[0]).toMatchObject({ name: "gemini-worker", backend: "antigravity", model: "gemini-4-hydrogen-low", role: "use concise answers" });
  });
});

describe("AgentsPanel remove and chat", () => {
  beforeEach(() => void vi.useFakeTimers({ shouldAdvanceTime: true }));

  it("removing an agent offers undo and undo brings it back", async () => {
    const { client } = await open((c) => void c.seed({ name: "worker" }));
    removeAgent("worker");
    expect(screen.getByRole("status", { name: "Undo" }).textContent).toContain("Removed worker.");
    expect(screen.queryByRole("list", { name: "Agents of the project" })?.textContent ?? "").not.toContain("worker");
    press("Undo");
    await lapse();
    await settle();
    expect(client.agents).toHaveLength(1);
    expect(rows()).toHaveLength(1);
    removeAgent("worker");
    await lapse();
    await settle();
    expect(client.agents).toHaveLength(0);
    expect(screen.getByText("No agent in this project yet.")).toBeTruthy();
  });

  it("says why an agent others answer to is not removed, and it stays listed", async () => {
    const { client } = await open((c) => {
      const lead = c.seed({ name: "lead" });
      c.seed({ name: "worker", orchestrator_id: lead.id });
    });
    removeAgent("lead");
    await settle();
    expect(screen.getByRole("alert").textContent).toBe("other agents answer to this one; change them first (orchestrator_refused)");
    expect(client.agents).toHaveLength(2);
    expect(rows()).toHaveLength(2);
  });

  it("starts a session as the agent and hands its session to the caller to show", async () => {
    const { client, onOpenChat } = await open((c) => void c.seed({ name: "writer" }));
    press("Chat with writer");
    await settle();
    expect(client.calls).toContain(`start ${client.agents[0].id}`);
    expect(onOpenChat).toHaveBeenCalledWith(`session-of-${client.agents[0].id}`);
  });

  it("says why a chat could not start, in the supervisor's words, and shows no chat", async () => {
    const { client, onOpenChat } = await open((c) => void c.seed({ name: "writer" }));
    client.failNext("start", "too_many_sessions", "16 sessions are open (not ended) and at most 16 may be; end one first");
    press("Chat with writer");
    await settle();
    expect(screen.getByRole("alert").textContent).toBe("16 sessions are open (not ended) and at most 16 may be; end one first (too_many_sessions)");
    expect(onOpenChat).not.toHaveBeenCalled();
  });

  it("does not start two sessions from two presses while one is being started", async () => {
    const { client } = await open((c) => void c.seed({ name: "writer" }));
    const release = client.holdNext("start");
    press("Chat with writer");
    await settle();
    fireEvent.click(screen.getByRole("button", { name: "Chat with writer" }));
    release();
    await settle();
    expect(client.calls.filter((call) => call.startsWith("start"))).toHaveLength(1);
  });
});

describe("AgentsPanel edits that leave things as they are", () => {
  it("does not let a slow list of the earlier folder replace the later folder's list", async () => {
    const client = new FakeAgentsClient();
    client.seed({ name: "here" }, "C:\\one");
    client.seed({ name: "there" }, "C:\\two");
    const releaseOne = client.holdNext("list");
    const view = render(<AgentsPanel client={client} handoffs={none} folder={"C:\\one"} onOpenChat={() => {}} />);
    await settle();
    view.rerender(<AgentsPanel client={client} handoffs={none} folder={"C:\\two"} onOpenChat={() => {}} />);
    await settle();
    expect(screen.queryByText("there")).not.toBeNull();
    releaseOne();
    await settle();
    expect(screen.queryByText("here")).toBeNull();
    expect(screen.queryByText("there")).not.toBeNull();
  });

  it("keeps what an agent answers to when an edit does not touch it, and clears it when Nobody is chosen", async () => {
    const { client } = await open((c) => {
      const lead = c.seed({ name: "lead" });
      c.seed({ name: "worker", orchestrator_id: lead.id });
    });
    const lead = client.agents[0];
    press("Edit worker");
    expect((screen.getByLabelText("Answers to") as HTMLSelectElement).value).toBe(lead.id);
    field("Instructions", "new role");
    save();
    await settle();
    expect(client.agents[1]).toMatchObject({ role: "new role", orchestrator_id: lead.id });
    expect(client.calls.some((call) => call.startsWith("setOrchestrator"))).toBe(false);
    press("Edit worker");
    field("Answers to", "");
    save();
    await settle();
    expect(client.agents[1].orchestrator_id).toBeNull();
  });

  it("closes the form on Cancel and changes nothing", async () => {
    const { client } = await open((c) => void c.seed({ name: "writer" }));
    press("New agent");
    field("Name", "other");
    press("Cancel");
    expect(screen.queryByRole("form")).toBeNull();
    press("Edit writer");
    field("Name", "renamed");
    press("Cancel");
    expect(screen.queryByRole("form")).toBeNull();
    expect(client.agents.map((a) => a.name)).toEqual(["writer"]);
  });

  it("drops a half-filled new-agent form when the folder changes, so it cannot make an agent in the other folder", async () => {
    const client = new FakeAgentsClient();
    const view = render(<AgentsPanel client={client} handoffs={none} folder={"C:\\one"} onOpenChat={() => {}} />);
    await settle();
    press("New agent");
    field("Name", "half");
    view.rerender(<AgentsPanel client={client} handoffs={none} folder={"C:\\two"} onOpenChat={() => {}} />);
    await settle();
    expect(screen.queryByRole("form")).toBeNull();
  });

  it("sends a model without the spaces around it", async () => {
    const { client } = await open();
    press("New agent");
    field("Name", "a");
    field("Model", "  claude-opus-5-5 ");
    add();
    await settle();
    expect(client.agents[0].model).toBe("claude-opus-5-5");
  });

  it("takes an earlier refusal off the screen when the next action works", async () => {
    const { client } = await open((c) => void c.seed({ name: "writer" }));
    client.failNext("start", "too_many_sessions", "full");
    press("Chat with writer");
    await settle();
    expect(screen.queryByRole("alert")).not.toBeNull();
    press("Chat with writer");
    await settle();
    expect(screen.queryByRole("alert")).toBeNull();
  });
});

describe("AgentsPanel when the folder is typed in another form than the app keeps it", () => {
  beforeEach(() => void vi.useFakeTimers({ shouldAdvanceTime: true }));

  it("closes the form of an agent that was removed, though the app keeps its folder as C:\\A and the page holds C:/A", async () => {
    const client = new FakeAgentsClient();
    // the fake lists by the folder as given; the agent's own `project` is the app's form of it
    client.list = async (project: string) => client.agents.filter((a) => a.project.replace(/\\/g, "/") === project).map((a) => ({ ...a }));
    client.seed({ name: "alpha" }, "C:\\A");
    render(<AgentsPanel client={client} handoffs={none} folder="C:/A" onOpenChat={() => {}} />);
    await settle();
    press("Edit alpha");
    removeAgent("alpha");
    await lapse();
    await settle();
    expect(client.agents).toHaveLength(0);
    expect(screen.queryByRole("form")).toBeNull();
    expect(screen.queryByText("alpha")).toBeNull();
  });
});

describe("AgentsPanel answers that arrive late", () => {
  it("does not let an older list of the same folder replace a newer one", async () => {
    const client = new FakeAgentsClient();
    const releaseOld = client.holdNext("list");
    render(<AgentsPanel client={client} handoffs={none} folder="C:\\work" onOpenChat={() => {}} />);
    await settle();
    // while the first list is still on its way, an agent is added and the list is read again
    press("New agent");
    field("Name", "fresh");
    add();
    await settle();
    expect(rows()[0].textContent).toContain("fresh");
    releaseOld();
    await settle();
    expect(screen.queryByText("No agent in this project yet.")).toBeNull();
    expect(rows()[0].textContent).toContain("fresh");
  });

  it("says in which folder an agent could not be ordered, and does not open its form, when another folder was opened after the save", async () => {
    const client = new FakeAgentsClient();
    const one = "C:\\one";
    const lead = client.seed({ name: "lead" }, one);
    client.seed({ name: "other" }, "C:\\two");
    const view = render(<AgentsPanel client={client} handoffs={none} folder={one} onOpenChat={() => {}} />);
    await settle();
    press("New agent");
    field("Name", "worker");
    field("Answers to", lead.id);
    client.failNext("setOrchestrator", "orchestrator_refused", "that would make a cycle");
    const release = client.holdNext("setOrchestrator");
    add();
    await settle();
    view.rerender(<AgentsPanel client={client} handoffs={none} folder={"C:\\two"} onOpenChat={() => {}} />);
    await settle();
    release();
    await settle();
    // the notice is shown, naming the folder it is about; the form of the first folder is not opened in the second
    expect(screen.getByRole("alert").textContent).toBe("In C:\\one: worker was saved, but it could not be set to answer to lead: that would make a cycle (orchestrator_refused)");
    expect(screen.queryByRole("form")).toBeNull();
    expect(rows().map((row) => row.textContent)).toEqual([expect.stringContaining("other")]);
  });
});

describe("AgentsPanel hand-offs", () => {
  const handoffRows = () => within(screen.getByRole("list", { name: "Hand-offs of the project" })).getAllByRole("listitem");

  async function openWith(setup: (agents: FakeAgentsClient, handoffs: FakeHandoffsClient, ids: { boss: string; writer: string }) => void, folder = "C:\\work") {
    const client = new FakeAgentsClient();
    const handoffs = new FakeHandoffsClient();
    const boss = client.seed({ name: "boss" });
    const writer = client.seed({ name: "writer", orchestrator_id: boss.id });
    setup(client, handoffs, { boss: boss.id, writer: writer.id });
    const view = render(<AgentsPanel client={client} handoffs={handoffs} folder={folder} onOpenChat={() => {}} />);
    await settle();
    return { client, handoffs, view, boss, writer };
  }

  it("suggests starting the agent a hand-off is waiting for, with the reason, and says nothing of Dream Studio", async () => {
    const onOpenChat = vi.fn();
    const client = new FakeAgentsClient();
    const handoffs = new FakeHandoffsClient();
    const boss = client.seed({ name: "boss" });
    const writer = client.seed({ name: "writer", orchestrator_id: boss.id });
    handoffs.seed({ sender_id: boss.id, target_id: writer.id, task: "draft it", status: "sent" });
    render(<AgentsPanel client={client} handoffs={handoffs} folder={"C:\\work"} onOpenChat={onOpenChat} />);
    await settle();
    const group = screen.getByRole("group", { name: "Suggested to start" });
    expect(within(group).getByText(/A task from boss has been waiting for it/)).toBeTruthy();
    expect(screen.queryByText(/Dream Studio/)).toBeNull();
    fireEvent.click(within(group).getByRole("button", { name: "Start writer" }));
    await settle();
    expect(onOpenChat).toHaveBeenCalledWith(`session-of-${writer.id}`);
  });

  it("lists the hand-offs of the project, newest first, with who gave it to whom, how it stands and the first line of the task, and not another project's", async () => {
    await openWith((_, h, ids) => {
      h.seed({ sender_id: ids.boss, target_id: ids.writer, task: "first task\nwith a second line", status: "replied", reply: "done" });
      h.seed({ sender_id: ids.boss, target_id: ids.writer, task: "second task", status: "sent" });
      h.seed({ sender_id: ids.boss, target_id: ids.writer, task: "elsewhere", status: "failed", failure: "x" }, "C:\\other");
    });
    expect(handoffRows().map((row) => row.textContent)).toEqual([
      "boss → writerwaiting for its agentsecond taskShowCancel",
      "boss → writeranswered just now" + "first task" + "Show"
    ]);
  });

  it("says it in words when a hand-off failed or is with its agent, and names an agent that is gone", async () => {
    await openWith((_, h, ids) => {
      h.seed({ sender_id: ids.boss, target_id: "agent-gone", task: "t1", status: "failed", failure: "the session ended" });
      h.seed({ sender_id: ids.boss, target_id: ids.writer, task: "t2", status: "delivered" });
    });
    expect(handoffRows().map((row) => row.textContent)).toEqual(["boss → writerwith its agentt2Show" + "Cancel", "boss → an agent that is no longer therefailed just nowt1ShowRetry"]);
  });

  it("says there is none, and shows no hand-off section when no folder is open", async () => {
    await openWith(() => {});
    expect(screen.getByText("No hand-off in this project yet.")).toBeTruthy();
    cleanup();
    await openWith(() => {}, "");
    expect(screen.queryByRole("region", { name: "Hand-offs" })).toBeNull();
  });

  it("shows a hand-off in full when asked, its reply or why it failed, as text and not as markup, and hides it again", async () => {
    await openWith((_, h, ids) => {
      h.seed({ sender_id: ids.boss, target_id: ids.writer, task: "write <b>the</b> parser\nsecond line", status: "replied", reply: "<script>alert(1)</script> done" });
      h.seed({ sender_id: ids.boss, target_id: ids.writer, task: "broken", status: "failed", failure: "the agent ended its turn without answering" });
    });
    press("Show hand-off: write <b>the</b> parser");
    await settle();
    const detail = screen.getByRole("group", { name: "Hand-off in full" });
    expect(detail.textContent).toBe("Taskwrite <b>the</b> parser\nsecond lineReply<script>alert(1)</script> done");
    expect(detail.querySelector("b, script")).toBeNull();
    expect((screen.getByRole("button", { name: "Hide hand-off: write <b>the</b> parser" }) as HTMLButtonElement).getAttribute("aria-expanded")).toBe("true");
    press("Show hand-off: broken");
    await settle();
    expect(screen.getAllByRole("group", { name: "Hand-off in full" })).toHaveLength(1);
    expect(screen.getByRole("group", { name: "Hand-off in full" }).textContent).toBe("TaskbrokenWhy it failedthe agent ended its turn without answering");
    press("Hide hand-off: broken");
    expect(screen.queryByRole("group", { name: "Hand-off in full" })).toBeNull();
  });

  it("says why a hand-off could not be read, and why the list could not, in the store's words, and keeps the agents on screen", async () => {
    const { handoffs } = await openWith((_, h, ids) => {
      h.seed({ sender_id: ids.boss, target_id: ids.writer, task: "one" });
    });
    handoffs.failNext("read", "handoffs_unavailable", "the file is locked");
    press("Show hand-off: one");
    await settle();
    expect(within(screen.getByRole("group", { name: "Hand-off in full" })).getByRole("alert").textContent).toBe("the file is locked (handoffs_unavailable)");
    cleanup();
    await openWith((_, h) => h.failNext("list", "handoffs_unavailable", "the hand-off store could not be opened: disk"));
    expect(screen.getByRole("alert").textContent).toBe("The hand-offs could not be read: the hand-off store could not be opened: disk (handoffs_unavailable)");
    expect(screen.queryByText("No hand-off in this project yet.")).toBeNull();
    expect(screen.getByRole("list", { name: "Agents of the project" })).toBeTruthy();
  });

  it("reads again when asked and by itself every few seconds, and the hand-off that is shown open is read again with them", async () => {
    vi.useFakeTimers({ toFake: ["setInterval", "clearInterval"] });
    try {
      const { handoffs, boss, writer } = await openWith(() => {});
      expect(screen.getByText("No hand-off in this project yet.")).toBeTruthy();
      const first = handoffs.seed({ sender_id: boss.id, target_id: writer.id, task: "one", status: "delivered" });
      press("Refresh hand-offs");
      await settle();
      expect(handoffRows()).toHaveLength(1);
      press("Show hand-off: one");
      await settle();
      expect(screen.getByRole("group", { name: "Hand-off in full" }).textContent).toBe("Taskone");
      // the agent answers, and nobody presses anything
      Object.assign(handoffs.handoffs.find((h) => h.id === first.id)!, { status: "replied", reply: "all done" });
      await act(async () => {
        vi.advanceTimersByTime(5000);
      });
      await settle();
      expect(handoffRows()[0].textContent).toContain("answered");
      expect(screen.getByRole("group", { name: "Hand-off in full" }).textContent).toBe("TaskoneReplyall done");
    } finally {
      vi.useRealTimers();
    }
  });

  it("shows another folder's hand-offs after the folder changes, and none of the first", async () => {
    const client = new FakeAgentsClient();
    const handoffs = new FakeHandoffsClient();
    const a = client.seed({ name: "a1" }, "C:\one");
    const b = client.seed({ name: "b1" }, "C:\two");
    handoffs.seed({ sender_id: a.id, target_id: a.id, task: "task of one" }, "C:\one");
    handoffs.seed({ sender_id: b.id, target_id: b.id, task: "task of two" }, "C:\two");
    const view = render(<AgentsPanel client={client} handoffs={handoffs} folder={"C:\one"} onOpenChat={() => {}} />);
    await settle();
    press("Show hand-off: task of one");
    await settle();
    view.rerender(<AgentsPanel client={client} handoffs={handoffs} folder={"C:\two"} onOpenChat={() => {}} />);
    await settle();
    expect(screen.queryByText("task of one")).toBeNull();
    expect(screen.queryByRole("group", { name: "Hand-off in full" })).toBeNull();
    expect(handoffRows()[0].textContent).toContain("task of two");
  });

  it("names an agent by its id, and not as gone, while the agents have not been read or could not be", async () => {
    const client = new FakeAgentsClient();
    const handoffs = new FakeHandoffsClient();
    client.failNext("list", "agents_unavailable", "the agents file could not be used");
    handoffs.seed({ sender_id: "agent-1", target_id: "agent-2", task: "t" });
    render(<AgentsPanel client={client} handoffs={handoffs} folder={"C:\\work"} onOpenChat={() => {}} />);
    await settle();
    expect(handoffRows()[0].textContent).toContain("agent-1 → agent-2");
    expect(screen.queryByText(/no longer there/)).toBeNull();
  });

  it("does not call an agent gone because the list could not be read again after a save, and names the ones it did read", async () => {
    const { client, handoffs, boss } = await openWith(() => {});
    press("New agent");
    field("Name", "newbie");
    client.failNext("list", "agents_unavailable", "the file is locked");
    add();
    await settle();
    const newbie = client.agents.find((a) => a.name === "newbie")!;
    handoffs.seed({ sender_id: boss.id, target_id: newbie.id, task: "do it" });
    press("Refresh hand-offs");
    await settle();
    // the held list was read before newbie existed: it cannot say newbie is gone, so the id is all there is; boss it still names
    expect(handoffRows()[0].textContent).toContain(`boss → ${newbie.id}`);
    expect(screen.queryByText(/no longer there/)).toBeNull();
  });

  it("names an agent by its id, and not as gone, while the agents are still being read for the first time", async () => {
    const client = new FakeAgentsClient();
    const handoffs = new FakeHandoffsClient();
    const boss = client.seed({ name: "boss" });
    const writer = client.seed({ name: "writer" });
    handoffs.seed({ sender_id: boss.id, target_id: writer.id, task: "t" });
    const release = client.holdNext("list");
    render(<AgentsPanel client={client} handoffs={handoffs} folder={"C:\\work"} onOpenChat={() => {}} />);
    await settle();
    expect(screen.getByText("Reading the agents…")).toBeTruthy();
    expect(handoffRows()[0].textContent).toContain(`${boss.id} → ${writer.id}`);
    expect(screen.queryByText(/no longer there/)).toBeNull();
    release();
    await settle();
    expect(handoffRows()[0].textContent).toContain("boss → writer");
  });

  it("does not call a new agent gone while the list is being read again after the save, and names it once the read is back", async () => {
    const { client, handoffs, boss } = await openWith(() => {});
    press("New agent");
    field("Name", "newbie");
    const release = client.holdNext("list");
    add();
    await settle();
    const newbie = client.agents.find((a) => a.name === "newbie")!;
    handoffs.seed({ sender_id: boss.id, target_id: newbie.id, task: "do it" });
    press("Refresh hand-offs");
    await settle();
    // the list held was read before the save and the read that replaces it has not come back
    expect(handoffRows()[0].textContent).toContain(`boss → ${newbie.id}`);
    expect(screen.queryByText(/no longer there/)).toBeNull();
    release();
    await settle();
    expect(handoffRows()[0].textContent).toContain("boss → newbie");
    expect(screen.queryByText(/no longer there/)).toBeNull();
  });

  it("does not call a new agent gone while a save is still writing, before the read of the agents has started", async () => {
    const { client, handoffs, boss } = await openWith(() => {});
    press("New agent");
    field("Name", "newbie");
    field("Answers to", boss.id);
    const release = client.holdNext("setOrchestrator");
    add();
    await settle();
    // the store holds newbie, the list held was read before it, and no read has started yet
    const newbie = client.agents.find((a) => a.name === "newbie")!;
    handoffs.seed({ sender_id: boss.id, target_id: newbie.id, task: "do it" });
    press("Refresh hand-offs");
    await settle();
    expect(handoffRows()[0].textContent).toContain(`boss → ${newbie.id}`);
    expect(screen.queryByText(/no longer there/)).toBeNull();
    release();
    await settle();
    expect(handoffRows()[0].textContent).toContain("boss → newbie");
  });

  it("does not trust a read of the agents that was already on its way when a save started", async () => {
    const { client, handoffs, boss } = await openWith(() => {});
    // a first save is done and the read after it has not come back; a second save starts in that time
    press("New agent");
    field("Name", "first");
    const releaseRead = client.holdNext("list");
    add();
    await settle();
    press("New agent");
    field("Name", "newbie");
    field("Answers to", boss.id);
    const releaseSave = client.holdNext("setOrchestrator");
    add();
    await settle();
    const newbie = client.agents.find((a) => a.name === "newbie")!;
    handoffs.seed({ sender_id: boss.id, target_id: newbie.id, task: "do it" });
    // that read was asked before newbie existed; its answer comes back while the second save is still writing
    releaseRead();
    await settle();
    press("Refresh hand-offs");
    await settle();
    expect(handoffRows()[0].textContent).toContain(`boss → ${newbie.id}`);
    expect(screen.queryByText(/no longer there/)).toBeNull();
    releaseSave();
    await settle();
    expect(handoffRows()[0].textContent).toContain("boss → newbie");
  });

  it("names an agent by its id, and not as gone, while the agents of a folder just opened are being read", async () => {
    const client = new FakeAgentsClient();
    const handoffs = new FakeHandoffsClient();
    client.seed({ name: "one" }, "C:\\one");
    const two = client.seed({ name: "two" }, "C:\\two");
    handoffs.seed({ sender_id: two.id, target_id: "agent-x", task: "t" }, "C:\\two");
    const view = render(<AgentsPanel client={client} handoffs={handoffs} folder={"C:\\one"} onOpenChat={() => {}} />);
    await settle();
    const release = client.holdNext("list");
    view.rerender(<AgentsPanel client={client} handoffs={handoffs} folder={"C:\\two"} onOpenChat={() => {}} />);
    await settle();
    // the first folder's list was current; the second folder's agents have not been read, so nothing is known about the ids
    expect(handoffRows()[0].textContent).toContain(`${two.id} → agent-x`);
    expect(screen.queryByText(/no longer there/)).toBeNull();
    release();
    await settle();
    expect(handoffRows()[0].textContent).toContain("two → an agent that is no longer there");
  });

  it("says an agent is gone again once a read of the agents works after one that failed", async () => {
    const { client, handoffs, boss } = await openWith(() => {});
    handoffs.seed({ sender_id: boss.id, target_id: "agent-that-was-never-made", task: "t" });
    press("New agent");
    field("Name", "second");
    client.failNext("list", "agents_unavailable", "the file is locked");
    add();
    await settle();
    press("Refresh hand-offs");
    await settle();
    expect(handoffRows()[0].textContent).toContain("boss → agent-that-was-never-made");
    expect(screen.queryByText(/no longer there/)).toBeNull();
    // the next read works: the list can be trusted again, and it lacks that id
    press("New agent");
    field("Name", "third");
    add();
    await settle();
    press("Refresh hand-offs");
    await settle();
    expect(handoffRows()[0].textContent).toContain("boss → an agent that is no longer there");
  });

  it("says who an agent answers to as gone while the list is current, and by its id once the list held may be older than the file", async () => {
    const { client } = await open((c) => void c.seed({ name: "writer", orchestrator_id: "ghost-id" }));
    expect(rows()[0].textContent).toContain("Answers to an agent that is no longer there");
    press("New agent");
    field("Name", "extra");
    client.failNext("list", "agents_unavailable", "the file is locked");
    add();
    await settle();
    expect(rows()[0].textContent).toContain("Answers to ghost-id");
    expect(rows()[0].textContent).not.toContain("no longer there");
  });

  it("shows the first line that has something in it, and not an empty one", async () => {
    await openWith((_, h, ids) => void h.seed({ sender_id: ids.boss, target_id: ids.writer, task: "\n  \nthe real first line\nsecond" }));
    expect(handoffRows()[0].textContent).toContain("the real first line");
    expect(screen.getByRole("button", { name: "Show hand-off: the real first line" })).toBeTruthy();
  });

  it("does not let an older read of the hand-offs replace a newer one, or one of another folder replace this folder's", async () => {
    const client = new FakeAgentsClient();
    const handoffs = new FakeHandoffsClient();
    const a = client.seed({ name: "a1" }, "C:\\one");
    const b = client.seed({ name: "b1" }, "C:\\two");
    handoffs.seed({ sender_id: a.id, target_id: a.id, task: "task of one" }, "C:\\one");
    handoffs.seed({ sender_id: b.id, target_id: b.id, task: "task of two" }, "C:\\two");
    const release = handoffs.holdNext("list");
    const view = render(<AgentsPanel client={client} handoffs={handoffs} folder={"C:\\one"} onOpenChat={() => {}} />);
    await settle();
    view.rerender(<AgentsPanel client={client} handoffs={handoffs} folder={"C:\\two"} onOpenChat={() => {}} />);
    await settle();
    expect(handoffRows()[0].textContent).toContain("task of two");
    release(); // the read of the first folder arrives last
    await settle();
    expect(screen.queryByText("task of one")).toBeNull();
    expect(handoffRows()[0].textContent).toContain("task of two");
    // and in one folder: a slow read that began first does not replace the one that began after it
    const releaseOld = handoffs.holdNext("list");
    press("Refresh hand-offs");
    await settle();
    handoffs.seed({ sender_id: b.id, target_id: b.id, task: "newer task" }, "C:\\two");
    press("Refresh hand-offs");
    await settle();
    expect(handoffRows().map((r) => r.textContent)).toEqual([expect.stringContaining("newer task"), expect.stringContaining("task of two")]);
    releaseOld();
    await settle();
    expect(handoffRows()).toHaveLength(2);
  });

  it("does not show a hand-off that was read for one that is no longer open, and drops the open one when the folder changes", async () => {
    const client = new FakeAgentsClient();
    const handoffs = new FakeHandoffsClient();
    const a = client.seed({ name: "a1" }, "C:\\one");
    handoffs.seed({ sender_id: a.id, target_id: a.id, task: "first" }, "C:\\one");
    handoffs.seed({ sender_id: a.id, target_id: a.id, task: "second" }, "C:\\one");
    const view = render(<AgentsPanel client={client} handoffs={handoffs} folder={"C:\\one"} onOpenChat={() => {}} />);
    await settle();
    const release = handoffs.holdNext("read");
    press("Show hand-off: first");
    await settle();
    press("Hide hand-off: first");
    press("Show hand-off: second");
    await settle();
    release(); // the read of "first" arrives after "second" was opened
    await settle();
    expect(screen.getByRole("group", { name: "Hand-off in full" }).textContent).toBe("Tasksecond");
    view.rerender(<AgentsPanel client={client} handoffs={handoffs} folder={"C:\\two"} onOpenChat={() => {}} />);
    await settle();
    view.rerender(<AgentsPanel client={client} handoffs={handoffs} folder={"C:\\one"} onOpenChat={() => {}} />);
    await settle();
    expect(screen.queryByRole("group", { name: "Hand-off in full" })).toBeNull();
    expect((screen.getByRole("button", { name: "Show hand-off: second" }) as HTMLButtonElement).getAttribute("aria-expanded")).toBe("false");
  });

  it("does not let a slow read of the open hand-off replace the one a newer refresh brought", async () => {
    const { handoffs } = await openWith((_, h, ids) => {
      h.seed({ sender_id: ids.boss, target_id: ids.writer, task: "task v1" });
    });
    press("Show hand-off: task v1");
    await settle();
    expect(screen.getByRole("group", { name: "Hand-off in full" }).textContent).toContain("task v1");
    const releaseOld = handoffs.holdNext("read"); // the read of the next refresh, which waits
    press("Refresh hand-offs");
    await settle();
    handoffs.handoffs[0].task = "task v2";
    press("Refresh hand-offs"); // a newer refresh reads the changed hand-off
    await settle();
    expect(screen.getByRole("group", { name: "Hand-off in full" }).textContent).toContain("task v2");
    releaseOld(); // the old read, which saw v1, arrives last
    await settle();
    const shown = screen.getByRole("group", { name: "Hand-off in full" }).textContent ?? "";
    expect(shown).toContain("task v2");
    expect(shown).not.toContain("task v1");
  });

  it("does not show the failure of a slow read that a newer read has already answered", async () => {
    const { handoffs } = await openWith((_, h, ids) => {
      h.seed({ sender_id: ids.boss, target_id: ids.writer, task: "one" });
    });
    const releaseOld = handoffs.holdNext("list");
    press("Refresh hand-offs");
    await settle();
    press("Refresh hand-offs"); // a newer read, which works
    await settle();
    expect(screen.queryByRole("alert")).toBeNull();
    handoffs.failNext("list", "handoffs_unavailable", "locked");
    releaseOld(); // the old read fails after the newer one worked
    await settle();
    expect(screen.queryByRole("alert")).toBeNull();
    expect(handoffRows()).toHaveLength(1);
  });

  it("takes the error off the screen when the next read works", async () => {
    const { handoffs } = await openWith((_, h, ids) => {
      h.seed({ sender_id: ids.boss, target_id: ids.writer, task: "one" });
      h.failNext("list", "handoffs_unavailable", "locked");
    });
    expect(screen.getByRole("alert").textContent).toContain("locked");
    press("Refresh hand-offs");
    await settle();
    expect(screen.queryByRole("alert")).toBeNull();
    expect(handoffRows()).toHaveLength(1);
    expect(handoffs.calls.filter((c) => c.startsWith("list"))).toHaveLength(2);
  });

  it("reads again every five seconds and not sooner, only for the folder that is open, and stops when the panel is closed", async () => {
    vi.useFakeTimers({ toFake: ["setInterval", "clearInterval"] });
    try {
      const client = new FakeAgentsClient();
      const handoffs = new FakeHandoffsClient();
      client.seed({ name: "a1" }, "C:\\one");
      client.seed({ name: "b1" }, "C:\\two");
      const lists = () => handoffs.calls.filter((c) => c.startsWith("list")).length;
      const view = render(<AgentsPanel client={client} handoffs={handoffs} folder={"C:\\one"} onOpenChat={() => {}} />);
      await settle();
      expect(lists()).toBe(1);
      await act(async () => void vi.advanceTimersByTime(4900));
      expect(lists()).toBe(1);
      await act(async () => void vi.advanceTimersByTime(100));
      expect(lists()).toBe(2);
      view.rerender(<AgentsPanel client={client} handoffs={handoffs} folder={"C:\\two"} onOpenChat={() => {}} />);
      await settle();
      const before = lists();
      await act(async () => void vi.advanceTimersByTime(5000));
      // one timer: the folder's own, not one of the folder that was left as well
      expect(lists()).toBe(before + 1);
      expect(handoffs.calls.at(-1)).toBe("list C:\\two");
      view.unmount();
      const after = lists();
      await act(async () => void vi.advanceTimersByTime(20000));
      expect(lists()).toBe(after);
    } finally {
      vi.useRealTimers();
    }
  });

  it("shows nothing of the folder that was left while the other folder's hand-offs are being read", async () => {
    const client = new FakeAgentsClient();
    const handoffs = new FakeHandoffsClient();
    const a = client.seed({ name: "a1" }, "C:\\one");
    handoffs.seed({ sender_id: a.id, target_id: a.id, task: "task of one" }, "C:\\one");
    const view = render(<AgentsPanel client={client} handoffs={handoffs} folder={"C:\\one"} onOpenChat={() => {}} />);
    await settle();
    expect(handoffRows()).toHaveLength(1);
    const release = handoffs.holdNext("list");
    view.rerender(<AgentsPanel client={client} handoffs={handoffs} folder={"C:\\two"} onOpenChat={() => {}} />);
    await settle();
    expect(screen.queryByText("task of one")).toBeNull();
    expect(screen.getByText("Reading the hand-offs…")).toBeTruthy();
    release();
    await settle();
    expect(screen.getByText("No hand-off in this project yet.")).toBeTruthy();
  });
});

describe("AgentsPanel imported skills", () => {
  it("shows an imported skill, equips it on the selected agent, and sends it only for that start", async () => {
    const store = new MemorySkillStore();
    const library: FolderLibrary = {
      skills: [{ id: "review", name: "Review", description: "Looks at a diff", body: "Name the risk." }],
      templates: [{ id: "tpl", name: "Reader", backend: "claude", model: null, role: "Reads.", profile: null }],
      packages: [],
      equipped: {}
    };
    store.library = library;
    const client = new FakeAgentsClient();
    const writer = client.seed({ name: "writer", role: "Drafts." });
    const onOpenChat = vi.fn();
    render(<AgentsPanel client={client} handoffs={none} folder={writer.project} onOpenChat={onOpenChat} skills={store} />);
    expect(await screen.findByRole("button", { name: "Chat with writer" })).toBeTruthy();
    expect(screen.queryByRole("region", { name: "Agent templates" })).toBeNull();
    expect(screen.queryByRole("heading", { name: "Bring in" })).toBeNull();
    press("Edit writer");
    toStep("Skills");
    const review = screen.getByRole("checkbox", { name: "Attach Review" });
    expect(review.closest("label")?.querySelector("strong")?.textContent).toBe("Review");
    expect(review.closest("label")?.querySelector("small")?.textContent).toBe("Looks at a diff");
    fireEvent.click(review);
    expect(store.library.equipped[writer.id]).toEqual(["review"]);
    press("Chat with writer");
    await settle();
    expect(onOpenChat).toHaveBeenCalledWith(`session-of-${writer.id}`);
    expect(client.agents[0].role).toBe("Drafts.");
    expect(client.calls.filter((call) => call.startsWith("update"))).toHaveLength(2);
  });

  it("keeps the template chosen in Start from until the agent is created", async () => {
    const store = new MemorySkillStore();
    store.library = {
      skills: [],
      templates: [{ id: "tpl", name: "Reader", backend: "claude", model: null, role: "Reads.", profile: null }],
      packages: [],
      equipped: {}
    };
    const client = new FakeAgentsClient();
    client.seed({ name: "writer" });
    render(<AgentsPanel client={client} handoffs={none} folder="C:\\work" onOpenChat={() => {}} skills={store} />);
    press("New agent");
    const start = await screen.findByRole("combobox", { name: "Start from" }) as HTMLSelectElement;
    fireEvent.change(start, { target: { value: "tpl" } });
    expect(start.value).toBe("tpl");
    expect((screen.getByRole("textbox", { name: "Name", hidden: true }) as HTMLInputElement).value).toBe("Reader");
    fireEvent.change(screen.getByRole("textbox", { name: "Name", hidden: true }), { target: { value: "Reader two" } });
    expect((screen.getByRole("combobox", { name: "Start from" }) as HTMLSelectElement).value).toBe("tpl");
  });

  it("pins model box spellcheck, autocomplete, placeholders, and unlisted provider in Edit", async () => {
    const client = new FakeAgentsClient();
    const custom = client.seed({ name: "custom", backend: "ollama", role: "Local." });
    render(<AgentsPanel client={client} handoffs={none} folder={custom.project} onOpenChat={() => {}} />);
    fireEvent.click(await screen.findByRole("button", { name: "Edit custom" }));
    toStep("Provider");
    const provider = (await screen.findByRole("combobox", { name: "Provider" })) as HTMLSelectElement;
    expect(provider.value).toBe("ollama");
    const model = screen.getByRole("combobox", { name: "Model" }) as HTMLInputElement;
    expect(model.getAttribute("spellcheck")).toBe("false");
    expect(model.getAttribute("autocomplete")).toBe("off");
    expect(model.getAttribute("placeholder")).toBe("the provider's default: pick one or type a name");
  });
});

