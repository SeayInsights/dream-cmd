import { describe, expect, it } from "vitest";
import { suggestAgents, suggestSkills } from "./suggestions";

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
