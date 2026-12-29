import { describe, expect, it } from "vitest";
import { suggestAgents, suggestSkills, suggestStarts } from "./suggestions";

describe("suggestions", () => {
  it("suggests a builder first when there are no agents, and says why", () => {
    const [first] = suggestAgents([]);
    expect(first!.preset.id).toBe("builder");
    expect(first!.reason).toMatch(/no agents yet/);
  });

  it("suggests a reviewer first once a builder exists, and nothing for a role already covered", () => {
    const list = suggestAgents([{ name: "Maker", role: "", profile: "builder" }, { name: "Scout", role: "You are the researcher." }]);
    expect(list.map((item) => item.preset.id)).toEqual(["reviewer", "planner"]);
    expect(list[0]!.reason).toMatch(/nothing checks/);
  });

  it("suggests only the example skills nothing is about yet", () => {
    expect(suggestSkills([]).map((item) => item.example.id)).toEqual(["review", "changelog", "explain"]);
    expect(suggestSkills(["Code review checklist"]).map((item) => item.example.id)).toEqual(["changelog", "explain"]);
  });
});

describe("suggestStarts", () => {
  const agents = [{ id: "a1", name: "boss", role: "" }, { id: "a2", name: "writer", role: "" }, { id: "a3", name: "Reviewer", role: "", profile: "reviewer" }];
  const sent = { id: "h1", project: "p", sender_id: "a1", target_id: "a2", task: "t", status: "sent" as const, reply: null, failure: null, created_ms: 0, updated_ms: 0, thread_id: null };
  const input = { agents, handoffs: [sent], nameOf: (id: string) => agents.find((agent) => agent.id === id)!.name, canStart: () => true, now: 5 * 60_000 };

  it("works with no Dream Studio: a hand-off waiting for its agent suggests starting that agent", () => {
    const list = suggestStarts(input);
    expect(list).toEqual([{ agentId: "a2", source: "local", reason: "A task from boss has been waiting for it for 5 min." }]);
  });

  it("adds a reviewer from Dream Studio only when it says work is in review, and labels it", () => {
    expect(suggestStarts({ ...input, reviewWaiting: null }).map((item) => item.source)).toEqual(["local"]);
    expect(suggestStarts({ ...input, reviewWaiting: 0 }).map((item) => item.source)).toEqual(["local"]);
    const list = suggestStarts({ ...input, reviewWaiting: 2 });
    expect(list.map((item) => [item.agentId, item.source])).toEqual([["a2", "local"], ["a3", "dream-studio"]]);
    expect(list[1]!.reason).toBe("2 work orders are in review.");
  });

  it("never suggests an agent this app cannot start", () => {
    expect(suggestStarts({ ...input, canStart: (id) => id !== "a2" })).toEqual([]);
  });
});
