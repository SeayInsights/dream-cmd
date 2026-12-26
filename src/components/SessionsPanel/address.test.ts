import { expect, it } from "vitest";
import type { Agent } from "../AgentsPanel/agents";
import { addressDraft, findMention, mentionMatches, messageTarget, orchestratorOf } from "./address";

const agent = (id: string, name: string, orchestrator_id: string | null = null): Agent => ({
  id, project: "C:/work", name, backend: "claude", model: null, role: "", orchestrator_id,
});

const lead = agent("lead", "Orchestrator");
const writer = agent("writer", "Writer", "lead");
const reviewer = agent("reviewer", "Code Reviewer", "lead");

it("sends a message with no @ to the orchestrator", () => {
  expect(messageTarget("how is it going", [writer, lead, reviewer]).agent?.id).toBe("lead");
  expect(messageTarget("how is it going", [writer, lead, reviewer]).block).toBeNull();
});

it("uses the agent others answer to when none is named Orchestrator", () => {
  const boss = agent("boss", "Ada");
  const hand = agent("hand", "Bea", "boss");
  expect(orchestratorOf([hand, boss])?.id).toBe("boss");
});

it("addresses the agent named after @ and keeps a longer name ahead of a shorter one", () => {
  const short = agent("short", "Code", "lead");
  expect(findMention("@Code Reviewer please", [lead, short, reviewer])).toMatchObject({ kind: "agent", agent: { id: "reviewer" } });
  expect(findMention("@Code", [lead, short, reviewer])).toMatchObject({ kind: "pick", query: "Code" });
  expect(findMention("@Code please", [lead, short, reviewer])).toMatchObject({ kind: "agent", agent: { id: "short" } });
  expect(findMention("hello @writer", [lead, writer])).toMatchObject({ kind: "agent", agent: { id: "writer" } });
  expect(messageTarget("note me@home then @Writer go", [lead, writer]).agent?.id).toBe("writer");
});

it("opens the workspace list while an @ is unfinished and refuses an unknown name", () => {
  expect(findMention("@", [lead, writer])).toMatchObject({ kind: "pick", query: "" });
  expect(findMention("@Wr", [lead, writer])).toMatchObject({ kind: "pick", query: "Wr" });
  expect(mentionMatches([lead, writer, reviewer], "Wr").map((item) => item.id)).toEqual(["writer"]);
  expect(messageTarget("@nope", [lead, writer]).block).toBe("No agent is named nope.");
  expect(messageTarget("@", [lead]).block).toBe("Pick an agent.");
});

it("puts the picked agent on the draft without dropping the rest", () => {
  expect(addressDraft("Please fix it", "Writer", [lead, writer])).toBe("@Writer Please fix it");
  expect(addressDraft("@Wr Please fix it", "Writer", [lead, writer])).toBe("@Writer Please fix it");
  expect(addressDraft("@Writer Please fix it", "Code Reviewer", [lead, writer, reviewer])).toBe("@Code Reviewer Please fix it");
});
