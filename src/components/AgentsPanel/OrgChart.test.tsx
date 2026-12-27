// @vitest-environment jsdom
import { act, cleanup, fireEvent, render, screen, within } from "@testing-library/react";
import { afterEach, describe, expect, it } from "vitest";
import { AgentsPanel } from "./AgentsPanel";
import { FakeAgentsClient } from "./fakeAgents";
import { FakeHandoffsClient } from "./fakeHandoffs";
import { buildForest, edgesOf, withDescendants } from "./OrgChart";

afterEach(() => cleanup());
const settle = () => act(async () => void (await new Promise<void>((resolve) => setTimeout(resolve, 0))));

async function open() {
  const agents = new FakeAgentsClient();
  const lead = agents.seed({ name: "lead" });
  const builder = agents.seed({ name: "builder", orchestrator_id: lead.id });
  const checker = agents.seed({ name: "checker", orchestrator_id: builder.id });
  const solo = agents.seed({ name: "solo" });
  const handoffs = new FakeHandoffsClient();
  handoffs.seed({ sender_id: lead.id, target_id: builder.id, status: "sent" });
  handoffs.seed({ sender_id: lead.id, target_id: builder.id, status: "replied" });
  render(<AgentsPanel client={agents} handoffs={handoffs} folder={"C:\\work"} onOpenChat={() => {}} />);
  await settle();
  return { agents, lead, builder, checker, solo };
}
const card = (name: string) => document.querySelector(`.oc-card[data-agent="${name}"]`) as HTMLElement;
const drag = async (from: string, to: HTMLElement) => {
  const data = { setData: () => {}, getData: () => "" };
  fireEvent.dragStart(card(from), { dataTransfer: data });
  fireEvent.dragOver(to, { dataTransfer: data });
  fireEvent.drop(to, { dataTransfer: data });
  await settle();
};

describe("Org chart", () => {
  it("shows who answers to whom as a tree, and the hand-offs between agents on the sender's card", async () => {
    await open();
    const tree = within(screen.getByRole("tree", { name: "Who answers to whom" }));
    const lead = card("lead").closest("li")!;
    expect(within(lead).getByText("builder", { selector: ".oc-card strong" })).toBeTruthy();
    expect(card("checker").closest("ul")!.closest("li")!.querySelector(".oc-card strong")!.textContent).toBe("builder");
    expect(tree.getAllByRole("listitem").length).toBeGreaterThan(3);
    expect(within(card("lead")).getByLabelText("Hand-offs from lead").textContent).toBe("to builder: 2, 1 open");
  });

  it("moves an agent under the one it is dropped on, takes it to the top on 'Nobody', and refuses a drop on its own report", async () => {
    const { agents, lead, builder, solo } = await open();
    await drag("solo", card("builder"));
    expect(agents.calls.filter((c) => c.startsWith("setOrchestrator"))).toEqual([`setOrchestrator ${solo.id} -> ${builder.id}`]);
    await drag("lead", card("checker"));
    expect(agents.calls.filter((c) => c.startsWith("setOrchestrator")), "an agent cannot answer to its own report").toHaveLength(1);
    expect(agents.agents.find((a) => a.id === lead.id)!.orchestrator_id).toBeNull();
    await drag("builder", document.querySelector(".oc-top") as HTMLElement);
    expect(agents.agents.find((a) => a.id === builder.id)!.orchestrator_id).toBeNull();
  });

  it("does the same with the choice on the card, which lists neither the agent itself nor anyone under it", async () => {
    const { agents, builder, lead } = await open();
    const select = screen.getByLabelText("Move builder under") as HTMLSelectElement;
    expect([...select.options].map((o) => o.text)).toEqual(["Nobody", "lead", "solo"]);
    fireEvent.change(select, { target: { value: "" } });
    await settle();
    expect(agents.agents.find((a) => a.id === builder.id)!.orchestrator_id).toBeNull();
    expect(lead.id).toBeTruthy();
  });

  it("builds the tree and counts the hand-offs without the panel", () => {
    const a = { id: "a", orchestrator_id: null } as never;
    const b = { id: "b", orchestrator_id: "a" } as never;
    const c = { id: "c", orchestrator_id: "b" } as never;
    expect(buildForest([a, b, c]).map((n) => n.children.map((x) => x.children.length))).toEqual([[1]]);
    expect([...withDescendants([a, b, c], "b")].sort()).toEqual(["b", "c"]);
    expect(edgesOf([{ sender_id: "a", target_id: "b", status: "failed" }] as never)).toEqual([{ from: "a", to: "b", total: 1, open: 0 }]);
  });
});
