// @vitest-environment jsdom
import { act, cleanup, fireEvent, render, screen, within } from "@testing-library/react";
import { afterEach, describe, expect, it, vi } from "vitest";
import { FakeAgentsClient } from "../AgentsPanel/fakeAgents";
import { ConnectionsPanel } from "./ConnectionsPanel";
import { FakeConnectionsClient } from "./fakeConnections";
import { FakeFsClient } from "../../fs/fakeFs";

afterEach(() => cleanup());

const settle = () => act(async () => void (await new Promise<void>((resolve) => setTimeout(resolve, 0))));
const press = (name: RegExp | string) => fireEvent.click(screen.getByRole("button", { name }));
/** Walks the New connection wizard to its Review step and saves. */
const save = () => {
  while (!screen.queryByRole("button", { name: "Save" })) press("Next");
  press("Save");
};
const field = (name: string | RegExp, value: string) => fireEvent.change(screen.getByLabelText(name), { target: { value } });
const SEARCH = { name: "search", description: "Finds pages.", input_schema: { type: "object" } };
const DELETE = { name: "delete", description: "Deletes a page.", input_schema: { type: "object" } };

async function open(setup: (c: FakeConnectionsClient, agents: FakeAgentsClient) => void = () => {}, folder = "C:\\work") {
  const client = new FakeConnectionsClient();
  const agents = new FakeAgentsClient();
  setup(client, agents);
  render(<ConnectionsPanel client={client} agents={agents} folder={folder} />);
  await settle();
  return { client, agents };
}

describe("ConnectionsPanel", () => {
  it("grants tools to the requested agent and never falls back to another agent when that target disappears", async () => {
    const client = new FakeConnectionsClient();
    const agents = new FakeAgentsClient();
    agents.seed({ name: "writer" });
    const reviewer = agents.seed({ name: "reviewer" });
    const connection = client.seed({ name: "notion" }, [SEARCH]);
    client.seedStored(connection);
    const onOpenAgents = vi.fn();
    const view = render(<ConnectionsPanel client={client} agents={agents} folder={"C:\\work"} requestedAgent={{ id: reviewer.id, folder: "C:\\work", sequence: 1 }} onOpenAgents={onOpenAgents} />);
    await settle();
    expect((screen.getByRole("combobox", { name: "Agent" }) as HTMLSelectElement).value).toBe(reviewer.id);
    fireEvent.click(screen.getByRole("checkbox", { name: "Allow search of notion" }));
    await settle();
    expect(client.calls).toContain(`allow ${reviewer.id} ${connection.id} search`);
    press("Back to agents");
    expect(onOpenAgents).toHaveBeenCalledOnce();

    view.rerender(<ConnectionsPanel client={client} agents={agents} folder={"C:\\work"} requestedAgent={{ id: "removed-agent", folder: "C:\\work", sequence: 2 }} onOpenAgents={onOpenAgents} />);
    await settle();
    expect((screen.getByRole("combobox", { name: "Agent" }) as HTMLSelectElement).value).toBe("");
    expect(screen.getByText(/The requested agent is no longer in this project/)).toBeTruthy();
    expect(screen.queryByRole("checkbox", { name: "Allow search of notion" })).toBeNull();
  });

  it("opens agent creation from the empty tool setup state", async () => {
    const onOpenAgents = vi.fn();
    render(<ConnectionsPanel client={new FakeConnectionsClient()} agents={new FakeAgentsClient()} folder={"C:\\work"} onOpenAgents={onOpenAgents} />);
    await settle();
    press("Create an agent");
    expect(onOpenAgents).toHaveBeenCalledOnce();
  });

  it("does not offer a grant that the Codex backend cannot carry into a session", async () => {
    const client = new FakeConnectionsClient();
    const agents = new FakeAgentsClient();
    const codex = agents.seed({ name: "reviewer", backend: "codex" });
    const connection = client.seed({ name: "notion" }, [SEARCH]);
    client.seedStored(connection);
    render(<ConnectionsPanel client={client} agents={agents} folder={"C:\\work"} requestedAgent={{ id: codex.id, folder: "C:\\work", sequence: 1 }} />);
    await settle();
    expect(screen.getByText("Dream Command connection tools do not reach codex sessions yet. This agent can still chat.")).toBeTruthy();
    expect((screen.getByRole("checkbox", { name: "Allow search of notion" }) as HTMLInputElement).disabled).toBe(true);
    expect(screen.queryByRole("checkbox", { name: /Only the gateway/ })).toBeNull();
    expect(client.calls.some((call) => call.startsWith("allow "))).toBe(false);
  });

  it("lists each connection with what it runs and where its secrets are kept, and says whether each secret is found, without ever holding a value", async () => {
    await open((c) => {
      c.seed({ name: "notion", address: ["npx", "-y", "notion-server"], secrets: [{ name: "NOTION_TOKEN", reference: "keychain:notion" }, { name: "OTHER", reference: "env:OTHER_TOKEN" }] });
      c.secrets.set("notion", "a-value-that-must-not-be-shown");
    });
    const row = within(screen.getByRole("list", { name: "Connections" })).getByRole("listitem");
    expect(within(row).getByText("notion")).toBeTruthy();
    expect(row.textContent).toContain("npx -y notion-server");
    expect(row.textContent).toMatch(/NOTION_TOKEN.*keychain:notion.*found/s);
    expect(row.textContent).toMatch(/OTHER.*env:OTHER_TOKEN.*not found/s);
    expect(document.body.textContent).not.toContain("a-value-that-must-not-be-shown");
  });

  it("fills the wizard from a pasted server config without copying its secret values, and clears the pasted text", async () => {
    const { client } = await open();
    press("Add a custom server");
    field("Paste a server config", '{"mcpServers":{"files":{"command":"npx","args":["-y","files-server"],"env":{"FILES_TOKEN":"pasted-secret-value"}}}}');
    press("Read it");
    press("Use files");
    expect(document.body.textContent).not.toContain("pasted-secret-value");
    expect((screen.getByLabelText("Paste a server config") as HTMLTextAreaElement).value).toBe("");
    expect((screen.getByLabelText("Name") as HTMLInputElement).value).toBe("files");
    expect((screen.getByLabelText("Command") as HTMLInputElement).value).toBe("npx");
    expect((screen.getByLabelText("Secret place name") as HTMLInputElement).value).toBe("FILES_TOKEN");
    expect((screen.getByLabelText("Secret reference") as HTMLInputElement).value).toBe("");
    press("Secrets");
    field("Secret reference", "keychain:files");
    save();
    await settle();
    expect(client.connections[0]).toMatchObject({ name: "files", address: ["npx", "-y", "files-server"], secrets: [{ name: "FILES_TOKEN", reference: "keychain:files" }] });
    expect(JSON.stringify(client.connections)).not.toContain("pasted-secret-value");
  });

  it("adds a connection: a value for the keychain is stored first and then forgotten, the connection holds only the reference, and a refusal keeps the form as it was typed", async () => {
    const { client } = await open();
    press("Add a custom server");
    field("Name", "notion");
    field("Command", "npx");
    field("Arguments (one per line)", "-y\nnotion-server");
    press("Secrets"); press("Add a secret place");
    field("Secret place name", "NOTION_TOKEN");
    field("Secret reference", "keychain:notion");
    field(/^Secret value/, "typed-secret-value");
    client.failNext("add", "name_taken", 'there is already a connection named "notion"');
    save();
    await settle();
    expect(screen.getByRole("alert").textContent).toContain("already a connection named");
    expect((screen.getByLabelText("Name") as HTMLInputElement).value).toBe("notion");
    expect((screen.getByLabelText(/^Secret value/) as HTMLInputElement).value).toBe("");
    expect(client.connections).toHaveLength(0);
    save();
    await settle();
    expect(client.calls.filter((c) => c.startsWith("secretSet") || c.startsWith("add"))).toEqual(["secretSet notion", "add notion mcp-stdio", "add notion mcp-stdio"]);
    expect(client.connections[0]).toMatchObject({ name: "notion", kind: "McpStdio", address: ["npx", "-y", "notion-server"], secrets: [{ name: "NOTION_TOKEN", reference: "keychain:notion" }] });
    expect(client.secrets.get("notion")).toBe("typed-secret-value");
    expect(screen.queryByRole("textbox", { name: "Name" })).toBeNull();
    expect(document.body.textContent).not.toContain("typed-secret-value");
    expect(JSON.stringify(client.connections)).not.toContain("typed-secret-value");
  });

  it("never writes over a secret another connection uses, and writes nothing for a name that is taken (review finding 1 of PR 55)", async () => {
    const { client } = await open((c) => {
      c.seed({ name: "notion", secrets: [{ name: "NOTION_TOKEN", reference: "keychain:notion" }] });
      c.secrets.set("notion", "the-working-token");
    });
    const fill = (name: string, reference: string) => {
      press("Add a custom server");
      field("Name", name);
      field("Command", "npx");
      press("Secrets"); press("Add a secret place");
      field("Secret place name", "TOKEN");
      field("Secret reference", reference);
      field(/^Secret value/, "a-different-token");
      save();
    };
    // a reference the notion connection already holds
    fill("other", "keychain:notion");
    await settle();
    expect(screen.getByRole("alert").textContent).toContain("keychain:notion");
    expect(screen.getByRole("alert").textContent).toContain("notion");
    expect(client.calls.some((c) => c.startsWith("secretSet") || c.startsWith("add"))).toBe(false);
    expect(client.secrets.get("notion")).toBe("the-working-token");
    press("Cancel");
    // a name that is taken (names are unique in any case), with a reference of its own
    fill("Notion", "keychain:fresh");
    await settle();
    expect(screen.getByRole("alert").textContent).toContain("already a connection");
    expect(client.calls.some((c) => c.startsWith("secretSet") || c.startsWith("add"))).toBe(false);
    expect(client.secrets.has("fresh")).toBe(false);
  });

  it("does not add the connection when its secret could not be stored, and says why without the value", async () => {
    const { client } = await open();
    press("Add a custom server");
    field("Name", "mail");
    field("Command", "mail-server");
    press("Secrets"); press("Add a secret place");
    field("Secret place name", "TOKEN");
    field("Secret reference", "keychain:mail");
    field(/^Secret value/, "never-shown-value");
    client.failNext("secretSet", "credential_unavailable", "the operating system's store is not available");
    save();
    await settle();
    expect(screen.getByRole("alert").textContent).toContain("store is not available");
    expect(client.calls.some((c) => c.startsWith("add"))).toBe(false);
    expect(document.body.textContent).not.toContain("never-shown-value");
  });

  it("shows each tool of a connection for the chosen agent: ticking allows it, unticking stops it, and a tool that changed since it was allowed is shown as changed and off until it is allowed again", async () => {
    const { client } = await open((c, agents) => {
      agents.seed({ name: "writer" });
      const notion = c.seed({ name: "notion" }, [SEARCH, DELETE]);
      c.seedStored(notion);
      c.seedAllowed("agent-1", notion, "delete");
      // the connection now describes `delete` differently
      c.served.set("notion", [SEARCH, { ...DELETE, description: "Deletes a page for good." }]);
      c.seedStored(notion);
    });
    const search = () => screen.getByRole("checkbox", { name: "Allow search of notion" }) as HTMLInputElement;
    const del = () => screen.getByRole("checkbox", { name: "Allow delete of notion" }) as HTMLInputElement;
    expect(search().checked).toBe(false);
    expect(del().checked).toBe(false);
    expect(screen.getByText(/changed since you allowed it/i)).toBeTruthy();
    fireEvent.click(search());
    await settle();
    expect(client.calls).toContain("allow agent-1 conn-1 search");
    expect(search().checked).toBe(true);
    fireEvent.click(search());
    await settle();
    expect(client.calls).toContain("disallow agent-1 conn-1 search");
    expect(search().checked).toBe(false);
    fireEvent.click(del());
    await settle();
    expect(client.calls).toContain("allow agent-1 conn-1 delete");
    expect(del().checked).toBe(true);
    expect(screen.queryByText(/changed since you allowed it/i)).toBeNull();
  });

  it("reads a connection's tools on request, and a read that fails says why and leaves the tools already shown", async () => {
    const { client } = await open((c, agents) => {
      agents.seed({ name: "writer" });
      c.seed({ name: "notion" }, [SEARCH]);
    });
    expect(screen.getByText(/tools have not been read yet/i)).toBeTruthy();
    press("Read tools of notion");
    await settle();
    expect(screen.getByRole("checkbox", { name: "Allow search of notion" })).toBeTruthy();
    client.failNext("refresh", "connection_unavailable", "the server did not start");
    press("Read tools of notion");
    await settle();
    expect(screen.getByRole("alert").textContent).toContain("the server did not start");
    expect(screen.getByRole("checkbox", { name: "Allow search of notion" })).toBeTruthy();
  });

  it("shows the agent's strict switch, turns it on and off, and puts it back when the change was refused", async () => {
    const { client } = await open((_, agents) => void agents.seed({ name: "writer" }));
    const strict = () => screen.getByRole("checkbox", { name: /strict/i }) as HTMLInputElement;
    expect(strict().checked).toBe(false);
    expect(screen.getByText(/claude\.ai connectors/i)).toBeTruthy();
    fireEvent.click(strict());
    await settle();
    expect(client.calls).toContain("setStrict agent-1 true");
    expect(strict().checked).toBe(true);
    client.failNext("setStrict", "unknown_agent", "there is no agent");
    fireEvent.click(strict());
    await settle();
    expect(screen.getByRole("alert").textContent).toContain("there is no agent");
    expect(strict().checked).toBe(true);
  });

  it("asks before it removes a connection and says what the store said when it refuses", async () => {
    const { client } = await open((c) => void c.seed({ name: "notion" }));
    press("Remove notion");
    expect(screen.getByText(/Remove notion\?/)).toBeTruthy();
    press("Keep");
    expect(client.calls.some((c) => c.startsWith("remove"))).toBe(false);
    press("Remove notion");
    client.failNext("remove", "connections_unavailable", "the connections file could not be reached");
    press("Yes, remove");
    await settle();
    expect(screen.getByRole("alert").textContent).toContain("could not be reached");
    expect(screen.getByText("notion")).toBeTruthy();
    press("Remove notion");
    press("Yes, remove");
    await settle();
    expect(screen.queryByText("notion")).toBeNull();
    expect(screen.getByText(/No connection yet/)).toBeTruthy();
  });

  // follow-ups of the review of PR 55 (work order 4fe30c2e)
  it("offers to delete the keychain entries of a removed connection that no other connection uses, and deletes only the ones the owner picks", async () => {
    const { client } = await open((c) => {
      c.seed({ name: "alpha", secrets: [{ name: "A", reference: "keychain:alpha" }, { name: "S", reference: "keychain:shared" }, { name: "E", reference: "env:HOME_TOKEN" }] });
      c.seed({ name: "beta", secrets: [{ name: "S", reference: "keychain:shared" }] });
      c.secrets.set("alpha", "a");
      c.secrets.set("shared", "s");
    });
    press("Remove alpha");
    press("Yes, remove");
    await settle();
    // shared is still used by beta and env: is not ours to delete: only keychain:alpha is offered
    expect(screen.getByRole("button", { name: "Delete keychain:alpha" })).toBeTruthy();
    expect(screen.queryByRole("button", { name: /Delete keychain:shared/ })).toBeNull();
    expect(screen.queryByRole("button", { name: /env:/ })).toBeNull();
    expect(client.secrets.has("alpha")).toBe(true);
    press("Delete keychain:alpha");
    await settle();
    expect(client.calls.filter((c) => c.startsWith("secretRemove"))).toEqual(["secretRemove alpha"]);
    expect(client.secrets.has("alpha")).toBe(false);
    expect(client.secrets.has("shared")).toBe(true);
    expect(screen.queryByRole("button", { name: "Delete keychain:alpha" })).toBeNull();
  });

  it("does not save a keychain reference with no entry name", async () => {
    const { client } = await open();
    press("Add a custom server");
    field("Name", "mail");
    field("Command", "mail-server");
    press("Secrets"); press("Add a secret place");
    field("Secret place name", "TOKEN");
    field("Secret reference", "keychain:  ");
    field(/^Secret value/, "a-value");
    save();
    await settle();
    expect(screen.getByRole("alert").textContent).toMatch(/name after keychain:/);
    expect(client.calls.some((c) => c.startsWith("secretSet") || c.startsWith("add"))).toBe(false);
  });

  it("keeps saying the agents could not be read after the connections were read", async () => {
    const client = new FakeConnectionsClient();
    const agents = new FakeAgentsClient();
    agents.failNext("list", "agents_unavailable", "the agents file could not be reached");
    client.seed({ name: "notion" });
    render(<ConnectionsPanel client={client} agents={agents} folder="C:\\work" />);
    await settle();
    await settle();
    expect(screen.getByText("notion")).toBeTruthy();
    expect(screen.getByRole("alert").textContent).toContain("agents could not be read");
  });

  // review of work order B, round 1 (frontend-behavior-and-payload)
  it("does not delete a keychain entry a connection uses by the time the owner presses Delete", async () => {
    const { client } = await open((c) => {
      c.seed({ name: "notion", secrets: [{ name: "T", reference: "keychain:notion" }] });
      c.secrets.set("notion", "the-token");
    });
    press("Remove notion");
    press("Yes, remove");
    await settle();
    expect(screen.getByRole("button", { name: "Delete keychain:notion" })).toBeTruthy();
    // a new connection takes the entry over (no value: it uses what is there), while the offer is still on screen
    press("Add a custom server");
    field("Name", "second");
    field("Command", "npx");
    press("Secrets"); press("Add a secret place");
    field("Secret place name", "T");
    field("Secret reference", "keychain:notion");
    save();
    await settle();
    expect(client.connections.map((c) => c.name)).toEqual(["second"]);
    const offer = screen.queryByRole("button", { name: "Delete keychain:notion" });
    if (offer !== null) fireEvent.click(offer);
    await settle();
    expect(client.calls.some((c) => c.startsWith("secretRemove"))).toBe(false);
    expect(client.secrets.get("notion")).toBe("the-token");
  });

  it("writes nothing to the keychain while the connections have not been read, because it cannot tell which entries they use", async () => {
    const client = new FakeConnectionsClient();
    const agents = new FakeAgentsClient();
    client.seed({ name: "notion", secrets: [{ name: "T", reference: "keychain:notion" }] });
    client.secrets.set("notion", "the-working-token");
    client.failNext("list", "connections_unavailable", "the connections file could not be reached");
    render(<ConnectionsPanel client={client} agents={agents} folder="C:\\work" />);
    await settle();
    press("Add a custom server");
    field("Name", "other");
    field("Command", "npx");
    press("Secrets"); press("Add a secret place");
    field("Secret place name", "T");
    field("Secret reference", "keychain:notion");
    field(/^Secret value/, "a-different-token");
    save();
    await settle();
    expect(client.calls.some((c) => c.startsWith("secretSet") || c.startsWith("add"))).toBe(false);
    expect(client.secrets.get("notion")).toBe("the-working-token");
    expect(screen.getAllByRole("alert").map((a) => a.textContent).join(" ")).toMatch(/not been read/);
  });

  it("points a secret place at a Bitwarden id or a 1Password field without storing a value", async () => {
    const { client } = await open();
    press("Add a custom server");
    field("Name", "db");
    field("Command", "db-server");
    press("Secrets"); press("Add a secret place");
    field("Secret place name", "PASSWORD");
    fireEvent.change(screen.getByLabelText("Secret source"), { target: { value: "bitwarden" } });
    field("Bitwarden secret id", "fc3a93f4-2a16-445b-b0c4-aeaf0102f0ff");
    expect(screen.queryByLabelText(/^Secret value/)).toBeNull();
    expect((screen.getByLabelText("Secret reference") as HTMLInputElement).value).toBe("bitwarden:fc3a93f4-2a16-445b-b0c4-aeaf0102f0ff");
    save();
    await settle();
    expect(client.connections[0].secrets).toEqual([{ name: "PASSWORD", reference: "bitwarden:fc3a93f4-2a16-445b-b0c4-aeaf0102f0ff" }]);
    expect(client.calls.some((call) => call.startsWith("secretSet"))).toBe(false);

    press("Add a custom server");
    field("Name", "mail");
    field("Command", "mail-server");
    press("Secrets"); press("Add a secret place");
    field("Secret place name", "TOKEN");
    fireEvent.change(screen.getByLabelText("Secret source"), { target: { value: "op" } });
    field("1Password vault", "Work");
    field("1Password item", "Database");
    field("1Password field", "password");
    expect((screen.getByLabelText("Secret reference") as HTMLInputElement).value).toBe("op:Work/Database/password");
    save();
    await settle();
    expect(client.connections.map((connection) => connection.secrets[0]?.reference)).toContain("op:Work/Database/password");
  });

  describe("setting up a connection", () => {
    it("says up front that connection tools reach Claude agents only", async () => {
      await open();
      expect(screen.getByRole("note", { name: "" }).textContent).toContain("reach Claude agents only");
    });

    it("fills the form from a well-known server and shows what to change before adding", async () => {
      await open();
      press("Add a custom server");
      field("Start from", "filesystem");
      expect((screen.getByLabelText("Name") as HTMLInputElement).value).toBe("files");
      expect((screen.getByLabelText("Command") as HTMLInputElement).value).toBe("npx");
      expect((screen.getByLabelText(/Arguments/) as HTMLTextAreaElement).value).toBe("-y\n@modelcontextprotocol/server-filesystem\nC:/path/to/folder");
      expect(screen.getByText(/Replace the last argument/)).toBeTruthy();
    });

    it("imports the servers of the open folder's .mcp.json, offers each, and copies no secret value", async () => {
      const client = new FakeConnectionsClient();
      const fs = new FakeFsClient({ ".mcp.json": JSON.stringify({ mcpServers: { notion: { command: "npx", args: ["-y", "notion-mcp"], env: { NOTION_TOKEN: "secret_VALUE" } } } }) });
      render(<ConnectionsPanel client={client} agents={new FakeAgentsClient()} folder={"C:\\work"} fs={fs} />);
      await settle();
      press("Import from .mcp.json");
      await settle();
      expect(screen.getByRole("group", { name: "Servers in .mcp.json" }).textContent).not.toContain("secret_VALUE");
      press("Use notion");
      expect((screen.getByLabelText("Name") as HTMLInputElement).value).toBe("notion");
      expect((screen.getByLabelText("Command") as HTMLInputElement).value).toBe("npx");
      expect((screen.getByLabelText("Secret place name") as HTMLInputElement).value).toBe("NOTION_TOKEN");
      expect(document.body.innerHTML).not.toContain("secret_VALUE");
    });

    it("says what to try when reading a connection's tools fails, and still shows what the server said", async () => {
      const client = new FakeConnectionsClient();
      client.seed({ name: "notion" }, []);
      client.failNext("refresh", "connection_failed", "program not found: npx");
      render(<ConnectionsPanel client={client} agents={new FakeAgentsClient()} folder={"C:\\work"} />);
      await settle();
      fireEvent.click(screen.getByRole("button", { name: "Read tools of notion" }));
      await settle();
      const said = screen.getByRole("alert").textContent ?? "";
      expect(said).toContain("npx needs Node.js");
      expect(said).toContain("program not found: npx");
    });
  });
});
