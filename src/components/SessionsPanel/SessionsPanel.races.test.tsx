// @vitest-environment jsdom
// Written for work order d6ab2673 from what the first review round showed the first tests did not hold: an action goes to the session
// that was chosen (every earlier test had one session), a live event shows at once, the feed is the same count under React's
// StrictMode (the way main.tsx renders) and none after the panel goes, a late answer does not replace a newer one, and the panel does
// not depend on the live feed echoing what a call returned.
import { StrictMode } from "react";
import { act, cleanup, fireEvent, render, screen, within } from "@testing-library/react";
import { afterEach, describe, expect, it } from "vitest";
import { FakeSessionsClient } from "./fakeSessions";
import { IndividualSessionsPanel } from "./SessionsPanel";
import type { SessionSummary } from "./sessions";

afterEach(() => cleanup());

const settle = () => act(async () => void (await new Promise<void>((resolve) => setTimeout(resolve, 0))));
const press = (name: RegExp | string) => fireEvent.click(screen.getByRole("button", { name }));
const chat = () => within(screen.getByRole("log", { name: "Chat" }));
const rows = () => within(screen.getByRole("list", { name: "Sessions" })).getAllByRole("button");

async function open(setup: (client: FakeSessionsClient) => void = () => {}, folder = "C:\\work") {
  const client = new FakeSessionsClient();
  setup(client);
  const view = render(<IndividualSessionsPanel client={client} folder={folder} />);
  await settle();
  return { client, view };
}

describe("SessionsPanel: the right session, the live feed and the races", () => {
  it("a live event shows at once, not only when the next one arrives", async () => {
    const { client } = await open((c) => c.seed("a", "running", [{ type: "message_sent", from: "owner", text: "hi" }]));
    fireEvent.click(rows()[0]);
    await settle();
    act(() => void client.push("a", { type: "agent_text", text: "first words" }));
    await settle();
    expect(chat().getByText("first words")).toBeTruthy();
  });

  it("interrupt goes to the chosen session, not the first in the list", async () => {
    const { client } = await open((c) => {
      c.seed("a", "running");
      c.seed("b", "running");
    });
    fireEvent.click(rows()[1]);
    await settle();
    press("Interrupt");
    await settle();
    expect(client.log("b").some((e) => e.kind.type === "interrupted")).toBe(true);
    expect(client.log("a").some((e) => e.kind.type === "interrupted")).toBe(false);
  });

  it("a message goes to the chosen session, not the first in the list", async () => {
    const { client } = await open((c) => {
      c.seed("a", "idle");
      c.seed("b", "idle");
    });
    fireEvent.click(rows()[1]);
    await settle();
    fireEvent.change(screen.getByRole("textbox", { name: "Message" }), { target: { value: "to b" } });
    press("Send");
    await settle();
    expect(client.log("b").some((e) => e.kind.type === "message_sent")).toBe(true);
    expect(client.log("a").some((e) => e.kind.type === "message_sent")).toBe(false);
  });

  it("an event of another loaded session is not shown in this chat", async () => {
    const { client } = await open((c) => {
      c.seed("a", "idle", [{ type: "agent_text", text: "A1" }]);
      c.seed("b", "idle", [{ type: "agent_text", text: "B1" }, { type: "agent_text", text: "B2" }, { type: "agent_text", text: "B3" }, { type: "agent_text", text: "B4" }]);
    });
    fireEvent.click(rows()[1]);
    await settle();
    fireEvent.click(rows()[0]);
    await settle();
    act(() => void client.push("b", { type: "agent_text", text: "SECRET-OF-B" }));
    await settle();
    expect(screen.queryByText(/SECRET-OF-B/)).toBeNull();
  });

  it("the note names the tool of the request that waits now, not an earlier one", async () => {
    await open((c) =>
      c.seed("a", "waiting_approval", [
        { type: "approval_requested", request_id: "r1", tool: "Read" },
        { type: "approval_answered", request_id: "r1", allow: true },
        { type: "approval_requested", request_id: "r2", tool: "Bash" }
      ])
    );
    fireEvent.click(rows()[0]);
    await settle();
    const group = within(screen.getByRole("group", { name: "Approval" }));
    expect(group.getByText("Bash")).toBeTruthy();
    expect(group.queryByText("Read")).toBeNull();
  });

  it("a log that could not be read is read again when the session is chosen again", async () => {
    const { client } = await open((c) => c.seed("a", "idle", [{ type: "agent_text", text: "hello there" }]));
    client.failNext("replay", "log_unavailable", "busy");
    fireEvent.click(rows()[0]);
    await settle();
    expect(screen.getByRole("alert").textContent).toContain("could not be read");
    fireEvent.click(rows()[0]);
    await settle();
    expect(chat().getByText("hello there")).toBeTruthy();
  });

  it("a failed read of what was missed is said", async () => {
    const { client } = await open((c) => c.seed("a", "idle", [{ type: "agent_text", text: "x" }]));
    fireEvent.click(rows()[0]);
    await settle();
    client.skip("a", { type: "agent_text", text: "lost" });
    client.failNext("replay", "log_unavailable", "cannot read the gap");
    act(() => void client.push("a", { type: "agent_text", text: "seen" }, "running"));
    await settle();
    expect(screen.getByRole("alert").textContent).toContain("cannot read the gap");
  });

  it("the state in the list is right after a successful action even when the live feed could not start", async () => {
    const { client } = await open((c) => {
      c.seed("a", "suspended");
      c.failNext("subscribe", "unexpected", "no feed");
    });
    fireEvent.click(rows()[0]);
    await settle();
    press("Resume");
    await settle();
    expect(screen.getByText(/Idle · claude/)).toBeTruthy();
    expect(chat().getByText("Resumed.")).toBeTruthy();
  });

  it("a feed that subscribes after the panel went away is stopped", async () => {
    const client = new FakeSessionsClient();
    const release = client.holdNext("subscribe");
    const view = render(<IndividualSessionsPanel client={client} folder="C:\\work" />);
    await settle();
    view.unmount();
    release();
    await settle();
    expect(client.listening).toBe(0);
  });

  it("a list answer that arrives late does not replace a newer one", async () => {
    class Stale extends FakeSessionsClient {
      snapshots: SessionSummary[][] = [];
      gate: Array<() => void> = [];
      override async list(): Promise<SessionSummary[]> {
        const snapshot = await super.list();
        if (this.holdFirst) {
          this.holdFirst = false;
          await new Promise<void>((resolve) => this.gate.push(resolve));
        }
        return snapshot;
      }
      holdFirst = false;
    }
    const client = new Stale();
    client.seed("a", "idle");
    render(<IndividualSessionsPanel client={client} folder="C:\\work" />);
    await settle();
    client.holdFirst = true;
    // first refresh (old state: idle) is held; a later refresh sees running
    act(() => void client.push("a", { type: "agent_text", text: "x" }));
    await settle();
    // push changes state to running, second refresh answers at once
    act(() => void client.push("a", { type: "agent_text", text: "y" }, "running"));
    await settle();
    expect(screen.getByText("Working")).toBeTruthy();
    client.gate.forEach((release) => release());
    await settle();
    expect(screen.getByText("Working")).toBeTruthy();
  });

  it("under StrictMode (as main.tsx renders) one panel holds one feed, and none after unmount", async () => {
    const client = new FakeSessionsClient();
    const view = render(
      <StrictMode>
        <IndividualSessionsPanel client={client} folder="C:\\work" />
      </StrictMode>
    );
    await settle();
    const whileOpen = client.listening;
    view.unmount();
    await settle();
    expect({ whileOpen, afterUnmount: client.listening }).toEqual({ whileOpen: 1, afterUnmount: 0 });
  });
});
