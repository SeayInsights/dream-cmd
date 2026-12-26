import { SessionCallError } from "../SessionsPanel/sessions";
import type { AddKind, Connection, ConnectionsClient, SecretPlace, StoredTool, Tool, ToolState } from "./connections";

type Call = "list" | "add" | "remove" | "refresh" | "tools" | "allow" | "disallow" | "strict" | "setStrict" | "secretSet" | "secretRemove" | "secretExists" | "secretUnlock";

const hashOf = (tool: Tool) => `${tool.description}|${JSON.stringify(tool.input_schema)}`;

/** A stand-in for the Rust commands, with the rules the store holds: a name is used once (in any case), a tool is allowed only if the connection listed it, and a tool that changed since it was allowed is `Changed`. */
export class FakeConnectionsClient implements ConnectionsClient {
  connections: Connection[] = [];
  /** What each connection will say when asked, by connection name. */
  served = new Map<string, Tool[]>();
  readonly calls: string[] = [];
  /** The values given to `secretSet`, by entry: what a test looks at to see where a value went. Nothing else holds them. */
  readonly secrets = new Map<string, string>();
  private stored = new Map<string, StoredTool[]>();
  private allowed = new Map<string, string>(); // `${agent}|${connection}|${tool}` -> the hash when it was allowed
  private strictAgents = new Set<string>();
  private failures = new Map<Call, SessionCallError>();
  private holds = new Map<Call, Promise<void>>();
  private next = 1;

  seed(fields: Partial<Connection> & { name: string }, tools: Tool[] = []): Connection {
    const connection: Connection = { id: `conn-${this.next++}`, kind: "McpStdio", address: ["server"], secrets: [], ...fields };
    this.connections.push(connection);
    this.served.set(connection.name, tools);
    return connection;
  }

  /** The tools were read and stored, as `refresh` would. */
  seedStored(connection: Connection): void {
    this.stored.set(connection.id, (this.served.get(connection.name) ?? []).map((tool) => ({ tool, hash: hashOf(tool) })));
  }

  seedAllowed(agent: string, connection: Connection, tool: string): void {
    const stored = this.stored.get(connection.id)?.find((s) => s.tool.name === tool);
    this.allowed.set(`${agent}|${connection.id}|${tool}`, stored?.hash ?? "");
  }

  failNext(call: Call, code: string, message: string) {
    this.failures.set(call, new SessionCallError(code, message));
  }

  holdNext(call: Call): () => void {
    let release = () => {};
    this.holds.set(call, new Promise<void>((resolve) => (release = resolve)));
    return release;
  }

  private async enter(call: Call, what = ""): Promise<void> {
    this.calls.push(what === "" ? call : `${call} ${what}`);
    const gate = this.holds.get(call);
    if (gate) {
      this.holds.delete(call);
      await gate;
    }
    const failure = this.failures.get(call);
    if (failure) {
      this.failures.delete(call);
      throw failure;
    }
  }

  private find(id: string): Connection {
    const found = this.connections.find((c) => c.id === id);
    if (!found) throw new SessionCallError("not_found", `there is no ${JSON.stringify(id)}`);
    return found;
  }

  async list() {
    await this.enter("list");
    return this.connections.map((c) => ({ ...c, address: [...c.address], secrets: c.secrets.map((s) => ({ ...s })) }));
  }

  async add(name: string, kind: AddKind, address: string[], secrets: SecretPlace[]) {
    await this.enter("add", `${name} ${kind}`);
    if (this.connections.some((c) => c.name.toLowerCase() === name.toLowerCase())) throw new SessionCallError("name_taken", `there is already a connection named ${JSON.stringify(name)}`);
    if (!/^[A-Za-z0-9-]{1,32}$/.test(name)) throw new SessionCallError("invalid", "a connection's name is letters, digits and - (32 at most)");
    const mappedKind = kind === "mcp-stdio" ? "McpStdio" : kind === "http-api" ? "HttpApi" : "McpHttp";
    return { ...this.seed({ name, kind: mappedKind, address, secrets }) };
  }

  async remove(id: string) {
    await this.enter("remove", id);
    this.find(id);
    this.connections = this.connections.filter((c) => c.id !== id);
    this.stored.delete(id);
  }

  async refresh(id: string) {
    await this.enter("refresh", id);
    const connection = this.find(id);
    this.seedStored(connection);
    return [...(this.stored.get(id) ?? [])];
  }

  async tools(agent: string, connection: string): Promise<ToolState[]> {
    await this.enter("tools", `${agent} ${connection}`);
    this.find(connection);
    return (this.stored.get(connection) ?? []).map((s) => {
      const was = this.allowed.get(`${agent}|${connection}|${s.tool.name}`);
      return { tool: s.tool, hash: s.hash, status: was === undefined ? "New" : was === s.hash ? "Allowed" : "Changed" };
    });
  }

  async allow(agent: string, connection: string, tool: string) {
    await this.enter("allow", `${agent} ${connection} ${tool}`);
    const stored = this.stored.get(connection)?.find((s) => s.tool.name === tool);
    if (!stored) throw new SessionCallError("not_found", `there is no ${JSON.stringify(tool)}`);
    this.allowed.set(`${agent}|${connection}|${tool}`, stored.hash);
  }

  async disallow(agent: string, connection: string, tool: string) {
    await this.enter("disallow", `${agent} ${connection} ${tool}`);
    this.allowed.delete(`${agent}|${connection}|${tool}`);
  }

  async strict(agent: string) {
    await this.enter("strict", agent);
    return this.strictAgents.has(agent);
  }

  async setStrict(agent: string, on: boolean) {
    await this.enter("setStrict", `${agent} ${on}`);
    if (on) this.strictAgents.add(agent);
    else this.strictAgents.delete(agent);
  }

  async secretSet(entry: string, value: string) {
    // the call is recorded by its entry only: the value is not in `calls`
    await this.enter("secretSet", entry);
    this.secrets.set(entry, value);
  }

  async secretRemove(entry: string) {
    await this.enter("secretRemove", entry);
    this.secrets.delete(entry);
  }

  async secretExists(reference: string) {
    await this.enter("secretExists", reference);
    const [scheme, locator] = reference.split(/:(.*)/s);
    return scheme === "keychain" ? this.secrets.has(locator) : false;
  }

  unlocked = false;

  async secretUnlock() {
    await this.enter("secretUnlock");
    this.unlocked = true;
  }
}
