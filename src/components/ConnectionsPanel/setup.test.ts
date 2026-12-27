import { describe, expect, it } from "vitest";
import { classifyConnectionError, connectionName, parseMcpJson, PRESETS } from "./setup";

describe("connection setup helpers", () => {
  it("reads the servers of a .mcp.json, keeps the names of secrets and never their values", () => {
    const text = JSON.stringify({ mcpServers: {
      "github server": { command: "docker", args: ["run", "-i", "ghcr.io/x"], env: { GITHUB_TOKEN: "ghp_SECRETVALUE" } },
      remote: { url: "https://example.com/mcp", headers: { Authorization: "Bearer SECRETVALUE" } },
      broken: { note: "nothing to run" }
    } });
    const result = parseMcpJson(text);
    expect(result).toEqual({
      servers: [
        { name: "github-server", kind: "mcp-stdio", command: "docker", args: ["run", "-i", "ghcr.io/x"], url: "", secretNames: ["GITHUB_TOKEN"] },
        { name: "remote", kind: "mcp-http", command: "", args: [], url: "https://example.com/mcp", secretNames: ["Authorization"] }
      ],
      skipped: 1
    });
    expect(JSON.stringify(result)).not.toContain("SECRETVALUE");
  });

  it("says what is wrong with a file that is not one", () => {
    expect(parseMcpJson("{nope")).toEqual({ error: "That file is not valid JSON." });
    expect(parseMcpJson("{}")).toEqual({ error: 'That file has no "mcpServers" list.' });
    expect(connectionName("  My Server!! ")).toBe("My-Server");
  });

  it("sorts a failure into a kind with a hint, and keeps every preset a valid connection to start from", () => {
    expect(classifyConnectionError("program not found: npx").kind).toBe("missing-program");
    expect(classifyConnectionError("the server did not answer in 30 seconds").kind).toBe("timeout");
    expect(classifyConnectionError("HTTP 401 Unauthorized").kind).toBe("unauthorized");
    expect(classifyConnectionError("something odd")).toEqual({ kind: "other", hint: "" });
    for (const preset of PRESETS) expect(connectionName(preset.name)).toBe(preset.name);
  });
});
