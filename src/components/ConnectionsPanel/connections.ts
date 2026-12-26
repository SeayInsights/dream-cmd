// What the connections panel needs from the owner's connections (ADR 0023), in plain types. The Rust commands (`connection_*`, through
// Tauri) implement it for the app; tests implement it with a stand-in. The components never see Tauri. The shapes are the ones Rust
// writes: src-tauri/src/connections/mod.rs. A secret is never in any of them: a connection holds where a secret is (a reference such as
// `keychain:notion`, `bitwarden:SECRET_ID`, or `op:vault/item/field`), and the value goes to `secretSet` once and nowhere else.

/** How Rust writes the kind of a connection back. `add` takes the other spelling (`AddKind`). */
export type ConnectionKind = "McpStdio" | "McpHttp" | "HttpApi";
export type AddKind = "mcp-stdio" | "mcp-http" | "http-api";

/** Where one secret goes (an environment variable of a server the app starts, or an HTTP header) and the reference to it. */
export interface SecretPlace {
  name: string;
  reference: string;
}

export interface Connection {
  id: string;
  /** Letters, digits and `-`: it is the front of every tool id (`notion__search`). */
  name: string;
  kind: ConnectionKind;
  /** The command and its arguments for a server the app starts; one URL for one it calls. */
  address: string[];
  secrets: SecretPlace[];
}

/** A tool as the connection gave it. */
export interface Tool {
  name: string;
  description: string;
  input_schema: unknown;
}

export interface StoredTool {
  tool: Tool;
  hash: string;
}

/** `New`: not allowed to this agent. `Allowed`: allowed, and still the tool that was allowed. `Changed`: allowed once, and its description or schema is not what it was, so it is not offered until allowed again. */
export type ToolStatus = "New" | "Allowed" | "Changed";

export interface ToolState {
  tool: Tool;
  hash: string;
  status: ToolStatus;
}

/** The owner's connections. A refusal rejects with a `SessionCallError`: its `code` is for acting on, its message for showing. */
export interface ConnectionsClient {
  list(): Promise<Connection[]>;
  add(name: string, kind: AddKind, address: string[], secrets: SecretPlace[]): Promise<Connection>;
  remove(id: string): Promise<void>;
  /** Asks the connection for its tools (it may take a while) and keeps what it says. */
  refresh(id: string): Promise<StoredTool[]>;
  /** Each tool of a connection as it stands for this agent. */
  tools(agent: string, connection: string): Promise<ToolState[]>;
  allow(agent: string, connection: string, tool: string): Promise<void>;
  disallow(agent: string, connection: string, tool: string): Promise<void>;
  /** Whether the agent is started with the gateway as the only MCP server it sees. */
  strict(agent: string): Promise<boolean>;
  setStrict(agent: string, on: boolean): Promise<void>;
  /** Puts a secret under `entry`. A connection secret goes to the operating system's store. A vault token stays in this process. The value goes nowhere else. */
  secretSet(entry: string, value: string): Promise<void>;
  secretRemove(entry: string): Promise<void>;
  /** Whether the reference names something that is there. The value is never handed back. */
  secretExists(reference: string): Promise<boolean>;
  /** Opens keychain reads for this process. The value of a secret is not involved. */
  secretUnlock(): Promise<void>;
}
