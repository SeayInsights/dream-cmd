import { beforeEach, describe, expect, it, vi } from "vitest";
import agentsCommandsRaw from "../../../src-tauri/src/commands/agents.rs?raw";

const { invoke } = vi.hoisted(() => ({ invoke: vi.fn() }));
vi.mock("@tauri-apps/api/core", () => ({ invoke }));

import { SessionCallError } from "../SessionsPanel/sessions";
import { tauriAgentsClient } from "./tauriAgents";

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

const camel = (name: string) => name.replace(/_([a-z])/g, (_, letter: string) => letter.toUpperCase());

/** The arguments each Rust command takes, as the page must name them: Tauri turns `on_event` into `onEvent`. */
function rustArguments(): Record<string, string[]> {
  const found: Record<string, string[]> = {};
  for (const match of agentsCommandsRaw.matchAll(/#\[tauri::command\]\s*pub async fn (agent_[a-z_]+)\(([^)]*)\)/g)) {
    const params = match[2].split(/,\s*(?=[a-z_]+:)/).map((p) => p.trim()).filter((p) => p !== "" && !p.startsWith("state:"));
    found[match[1]] = params.map((p) => camel(p.split(":")[0].trim()));
  }
  return found;
}

describe("tauriAgentsClient", () => {
  beforeEach(() => invoke.mockReset());

  it("asks each command for what it is named for, with the arguments Rust takes and nothing else, and passes the answer on unchanged", async () => {
    const answer = [{ id: "a1" }];
    invoke.mockResolvedValue(answer);
    await expect(tauriAgentsClient.list("C:\\work")).resolves.toBe(answer);
    await tauriAgentsClient.backends();
    await tauriAgentsClient.create("C:\\work", { name: "writer", backend: "claude", model: "claude-opus-5-5", role: "writes" });
    await tauriAgentsClient.create("C:\\work", { name: "plain", backend: "claude", model: null, role: "" });
    await tauriAgentsClient.update("a1", { name: "builder", backend: "codex", model: null, role: "builds" });
    await tauriAgentsClient.setOrchestrator("a1", "a2");
    await tauriAgentsClient.setOrchestrator("a1", null);
    await tauriAgentsClient.remove("a1");
    await tauriAgentsClient.start("a1");
    expect(invoke.mock.calls).toEqual([
      ["agent_list", { project: "C:\\work" }],
      ["agent_backends"],
      ["agent_create", { project: "C:\\work", name: "writer", backend: "claude", model: "claude-opus-5-5", role: "writes", profile: null, toolRules: null }],
      ["agent_create", { project: "C:\\work", name: "plain", backend: "claude", model: null, role: "", profile: null, toolRules: null }],
      ["agent_update", { id: "a1", name: "builder", backend: "codex", model: null, role: "builds", profile: null, toolRules: null }],
      ["agent_set_orchestrator", { id: "a1", orchestrator: "a2" }],
      ["agent_set_orchestrator", { id: "a1", orchestrator: null }],
      ["agent_remove", { id: "a1" }],
      ["agent_start", { id: "a1" }]
    ]);
  });

  it("hands the instructions to the command as they were given: the longest text, over several lines, with blanks at both ends", async () => {
    const head = "\n  first line, spaces at both ends  \n\n\t- a tabbed line that starts with a dash\n";
    const tail = "\nlast line \n";
    const role = head + "a long line of text, ".repeat(400).slice(0, 8000 - head.length - tail.length) + tail;
    expect(role.length).toBe(8000);
    invoke.mockResolvedValue({});
    await tauriAgentsClient.create("p", { name: "n", backend: "claude", model: null, role });
    await tauriAgentsClient.update("i", { name: "n", backend: "claude", model: null, role });
    await tauriAgentsClient.create("p", { name: "n", backend: "claude", model: null, role: EVERY });
    await tauriAgentsClient.update("i", { name: "n", backend: "claude", model: null, role: EVERY });
    expect(invoke.mock.calls.map((call) => (call[1] as { role: string }).role)).toEqual([role, role, EVERY, EVERY]);
  });

  it("names every argument the way the Rust command does, so that a rename on one side is caught here", async () => {
    const rust = rustArguments();
    expect(Object.keys(rust).sort()).toEqual(["agent_backends", "agent_create", "agent_list", "agent_models", "agent_remove", "agent_set_orchestrator", "agent_signed_in", "agent_start", "agent_update"]);
    invoke.mockResolvedValue(null);
    await tauriAgentsClient.list("p");
    await tauriAgentsClient.backends();
    await tauriAgentsClient.create("p", { name: "n", backend: "b", model: "m", role: "r" });
    await tauriAgentsClient.update("i", { name: "n", backend: "b", model: "m", role: "r" });
    await tauriAgentsClient.setOrchestrator("i", "o");
    await tauriAgentsClient.remove("i");
    await tauriAgentsClient.start("i");
    await tauriAgentsClient.models?.("grok");
    await tauriAgentsClient.signedIn?.("grok");
    for (const [command, args] of invoke.mock.calls as [string, Record<string, unknown> | undefined][]) {
      expect(Object.keys(args ?? {}).sort(), command).toEqual([...rust[command]].sort());
    }
  });

  it("turns a refusal into a SessionCallError with its code and its words, and anything else into an unexpected one", async () => {
    invoke.mockRejectedValueOnce({ code: "name_taken", message: "there is already an agent named \"a\"" });
    const refused = await tauriAgentsClient.create("p", { name: "a", backend: "claude", model: null, role: "" }).catch((e) => e);
    expect(refused).toBeInstanceOf(SessionCallError);
    expect(refused).toMatchObject({ code: "name_taken", message: "there is already an agent named \"a\"" });
    invoke.mockRejectedValueOnce("the call was refused");
    const error = await tauriAgentsClient.remove("a").catch((e) => e);
    expect(error).toBeInstanceOf(SessionCallError);
    expect(error).toMatchObject({ code: "unexpected", message: "the call was refused" });
  });
});
