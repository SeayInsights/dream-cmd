import { useCallback, useEffect, useRef, useState, type FormEvent } from "react";
import "./ConnectionsPanel.css";
import type { Agent, AgentsClient } from "../AgentsPanel/agents";
import { tauriAgentsClient } from "../AgentsPanel/tauriAgents";
import { defaultProfilesClient, signInState, type ProfilesClient } from "../AgentsPanel/tauriProfiles";
import { useSignIn } from "../AgentsPanel/useSignIn";
import { SignInNote } from "../AgentsPanel/SignInNote";
import { SessionCallError } from "../SessionsPanel/sessions";
import type { AddKind, Connection, ConnectionsClient, ToolState } from "./connections";
import { tauriConnectionsClient } from "./tauriConnections";
import type { FsClient } from "../../fs/fsClient";
import { tauriFsClient } from "../../fs/tauriFs";
import { classifyConnectionError, parseMcpJson, PRESETS, type Imported } from "./setup";
import { Skeleton } from "../../shell/Skeleton";
import { Wizard } from "../Wizard/Wizard";

export interface AgentToolTarget { id: string; folder: string; sequence: number }

export interface ConnectionsPanelProps {
  /** Defaults to the Rust commands. Tests pass a stand-in. */
  client?: ConnectionsClient;
  /** The agents of the open project, to choose which tools each may use. Defaults to the Rust commands. */
  agents?: AgentsClient;
  /** The folder open in the workspace: the project whose agents are offered. Empty: none is open. */
  folder: string;
  /** A navigation request from an agent card; the project folder guards against stale selections. */
  requestedAgent?: AgentToolTarget | null;
  onOpenAgents?: () => void;
  /** Incremented when agents change so the dropdown stays current while mounted. */
  agentsVersion?: number;
  /** Account sign-in. Tests pass a stand-in. The desktop app is used when this is omitted. */
  profiles?: ProfilesClient;
  /** Reads the open folder's `.mcp.json` for the import. Tests pass a stand-in. */
  fs?: FsClient;
}

const words = (error: unknown) => (error instanceof SessionCallError ? `${error.message} (${error.code})` : error instanceof Error ? error.message : String(error));

const KEYCHAIN = "keychain:";

type SecretSource = "keychain" | "bitwarden" | "op";

const sourceOf = (reference: string): SecretSource => {
  const trimmed = reference.trim().toLowerCase();
  if (trimmed.startsWith("bitwarden:")) return "bitwarden";
  if (trimmed.startsWith("op:")) return "op";
  return "keychain";
};

const opParts = (reference: string) => {
  const body = reference.trim().replace(/^op:/i, "");
  const [vault = "", item = "", field = ""] = body.split("/");
  return { vault, item, field };
};

interface Place {
  name: string;
  reference: string;
  /** A value to keep in the operating system's store under the reference. Held only while the form is open. */
  value: string;
}

interface Draft {
  name: string;
  kind: AddKind;
  command: string;
  args: string;
  url: string;
  places: Place[];
}

const blank = (): Draft => ({ name: "", kind: "mcp-stdio", command: "", args: "", url: "", places: [] });

const SIGN_IN_APPS = [
  { id: "grok", label: "Grok" },
  { id: "codex", label: "Codex" },
  { id: "claude", label: "Claude" },
  { id: "github", label: "GitHub" },
  { id: "1password", label: "1Password" },
  { id: "antigravity", label: "Antigravity" }
] as const;

const addressOf = (c: Connection) => c.address.join(" ");

/**
 * The owner's connections (ADR 0023): the MCP servers an agent can be given tools from. Each is shown with what it runs and where its
 * secrets are kept, never a secret itself; the owner reads a connection's tools and, for the agent chosen above, ticks the ones that
 * agent may use. A tool that changed since it was ticked is shown off until it is ticked again. The agent's strict switch is here too:
 * on, that agent sees no MCP server but the gateway. Everything on screen is what the store holds, read back after each change, and a
 * refusal is shown in the store's own words.
 */
export function ConnectionsPanel({ client = tauriConnectionsClient, agents: agentsClient = tauriAgentsClient, folder, requestedAgent = null, onOpenAgents, agentsVersion = 0, profiles, fs = tauriFsClient }: ConnectionsPanelProps) {
  const [presetNote, setPresetNote] = useState("");
  const [imported, setImported] = useState<{ servers: Imported[]; skipped: number } | { error: string } | null>(null);
  const [connections, setConnections] = useState<Connection[] | null>(null);
  const [found, setFound] = useState<Record<string, boolean | null>>({});
  const [secretsUnlocked, setSecretsUnlocked] = useState(false);
  const [agents, setAgents] = useState<Agent[] | null>(null);
  const [agentId, setAgentId] = useState("");
  const [targetMissing, setTargetMissing] = useState(false);
  const [states, setStates] = useState<Record<string, ToolState[]>>({});
  const [strict, setStrict] = useState<boolean | null>(null);
  const [loadError, setLoadError] = useState<string | null>(null);
  const [actionError, setActionError] = useState<string | null>(null);
  // its own state: a good read of the connections must not hide that the agents could not be read
  const [agentsError, setAgentsError] = useState<string | null>(null);
  // keychain references of a connection just removed that no other connection uses: the owner decides whether they are deleted
  const [leftover, setLeftover] = useState<string[]>([]);
  const [draft, setDraft] = useState<Draft | null>(null);
  const [pasted, setPasted] = useState("");
  const [pastedRead, setPastedRead] = useState<{ servers: Imported[]; skipped: number } | { error: string } | null>(null);
  const [confirming, setConfirming] = useState<string | null>(null);
  const [busy, setBusy] = useState<{ kind: string; id?: string } | null>(null);
  const profilesRef = useRef<ProfilesClient | null>(profiles ?? null);
  if (profiles) profilesRef.current = profiles;
  else profilesRef.current ??= defaultProfilesClient();

  const signInHook = useSignIn(profilesRef.current, SIGN_IN_APPS.map((app) => app.id));
  const { status: signInStatus, note: signInNote, pending: pendingSignIn } = signInHook;

  const alive = useRef(true);
  const readRound = useRef(0);
  const agentRef = useRef(agentId);
  agentRef.current = agentId;

  useEffect(() => {
    alive.current = true;
    return () => {
      alive.current = false;
    };
  }, []);

  // The connections, whether each secret place's reference names something that is there, and (for the agent chosen) each connection's
  // tools and the strict switch. A read that finishes after a newer one started is dropped.
  const read = useCallback(async () => {
    const mine = ++readRound.current;
    const current = () => alive.current && mine === readRound.current;
    let list: Connection[];
    try {
      list = await client.list();
    } catch (error) {
      if (current()) setLoadError(`The connections could not be read: ${words(error)}`);
      return;
    }
    if (!current()) return;
    setConnections(list);
    setLoadError(null);
    const agent = agentRef.current;
    const references = [...new Set(list.flatMap((c) => c.secrets.map((s) => s.reference)))];
    const [exists, toolStates, strictNow] = await Promise.all([
      Promise.all(references.map((r) => client.secretExists(r).then((ok) => [r, ok] as const, () => [r, null] as const))),
      Promise.all(list.map((c) => (agent === "" ? Promise.resolve(null) : client.tools(agent, c.id).then((t) => [c.id, t] as const, (error) => [c.id, error] as const)))),
      agent === "" ? Promise.resolve(null) : client.strict(agent).then((on) => on, () => null)
    ]);
    if (!current()) return;
    setFound(Object.fromEntries(exists));
    const next: Record<string, ToolState[]> = {};
    let failure: string | null = null;
    for (const entry of toolStates) {
      if (entry === null) continue;
      if (Array.isArray(entry[1])) next[entry[0]] = entry[1];
      else failure = `The tools could not be read: ${words(entry[1])}`;
    }
    setStates(next);
    setStrict(strictNow);
    if (failure !== null) setLoadError(failure);
  }, [client]);

  // another project's agents are not this one's
  useEffect(() => {
    setAgents(null);
    setAgentId("");
    setAgentsError(null);
    setTargetMissing(false);
    agentRef.current = "";
  }, [folder]);

  // the agents of the project that is open; refreshes when agentsVersion advances while preserving selection if still present
  useEffect(() => {
    if (folder === "") return;
    let stale = false;
    agentsClient.list(folder).then(
      (list) => {
        if (stale) return;
        setAgents(list);
        setAgentsError(null);
        const target = requestedAgent?.folder === folder ? requestedAgent.id : null;
        const missing = target !== null && !list.some((agent) => agent.id === target);
        const kept = agentRef.current !== "" && list.some((agent) => agent.id === agentRef.current) ? agentRef.current : null;
        const selected = missing ? "" : target ?? kept ?? list[0]?.id ?? "";
        agentRef.current = selected;
        setAgentId(selected);
        setTargetMissing(missing);
      },
      (error) => !stale && setAgentsError(`The agents could not be read: ${words(error)}`)
    );
    return () => {
      stale = true;
    };
  }, [agentsClient, folder, requestedAgent?.id, requestedAgent?.folder, requestedAgent?.sequence, agentsVersion]);

  useEffect(() => {
    void read();
  }, [read, agentId]);

  const run = async (what: string, work: () => Promise<void>, id?: string) => {
    if (busy !== null) return;
    setBusy({ kind: what, id });
    setActionError(null);
    try {
      await work();
    } catch (error) {
      if (alive.current) {
        const hint = what === "refresh" ? classifyConnectionError(words(error)).hint : "";
        setActionError(hint === "" ? words(error) : `${hint} The server said: ${words(error)}`);
      }
    }
    if (!alive.current) return;
    setBusy(null);
    await read();
  };

  const fillFrom = (found: { name: string; kind: AddKind; command: string; args: string[]; url: string; secretNames?: string[] }) =>
    setDraft({ name: found.name, kind: found.kind, command: found.command, args: found.args.join("\n"), url: found.url, places: (found.secretNames ?? []).map((name) => ({ name, reference: "", value: "" })) });
  const importFromFolder = () => {
    setImported(null);
    fs.read(folder, ".mcp.json").then(
      (file) => setImported(parseMcpJson(file.text)),
      () => setImported({ error: "There is no .mcp.json in the open folder." })
    );
  };

  const choose = (id: string) => {
    agentRef.current = id;
    setAgentId(id);
    setTargetMissing(false);
    setStates({});
    setStrict(null);
  };

  const save = (event: FormEvent) => {
    event.preventDefault();
    if (draft === null) return;
    const form = draft;
    const name = form.name.trim();
    const address = form.kind === "mcp-stdio" ? [form.command.trim(), ...form.args.split(/\r?\n/).filter((line) => line !== "")] : [form.url.trim()];
    if (name === "" || address[0] === "") return;
    const places = form.places.filter((p) => p.name.trim() !== "" || p.reference.trim() !== "" || p.value !== "");
    if (places.some((p) => p.reference.trim().startsWith(KEYCHAIN) && p.reference.trim().slice(KEYCHAIN.length).trim() === "")) {
      setActionError(`A ${KEYCHAIN} reference needs a name after ${KEYCHAIN} (for example ${KEYCHAIN}notion).`);
      return;
    }
    if (places.some((p) => p.value !== "" && !p.reference.trim().startsWith(KEYCHAIN))) {
      setActionError(`A value can be kept only under a ${KEYCHAIN} reference: the other places are read from where they already are.`);
      return;
    }
    if (places.some((p) => p.reference.trim().toLowerCase().startsWith("env:"))) {
      setActionError("An environment variable is visible to other programs running as you. Use the keychain, Bitwarden, or 1Password.");
      return;
    }
    // The names and references already in use are known only from a read of the connections: without one nothing is written.
    if (connections === null) {
      setActionError("The connections have not been read yet, so nothing was written: wait for the list, or press Add a custom server again once it is there.");
      return;
    }
    // Nothing is written to the keychain until the connection can be made: a name that is taken, or a place a connection already uses,
    // would otherwise be written over before the add was refused (review of PR 55).
    const held = connections ?? [];
    if (held.some((c) => c.name.toLowerCase() === name.toLowerCase())) {
      setActionError(`There is already a connection named "${name}": nothing was written.`);
      return;
    }
    for (const place of places) {
      if (place.value === "") continue;
      const user = held.find((c) => c.secrets.some((x) => x.reference.toLowerCase() === place.reference.trim().toLowerCase()));
      if (user !== undefined) {
        setActionError(`${place.reference.trim()} is already used by the connection ${user.name}: a value stored there would replace its secret. Use another reference, or leave the value empty to use what is there.`);
        return;
      }
    }
    void run("save", async () => {
      // the value goes to the keychain first, and the connection is made only if it got there
      for (const place of places) {
        if (place.value !== "") {
          const reference = place.reference.trim();
          await client.secretSet(reference.slice(KEYCHAIN.length), place.value);
          // The store accepted it. The typed value does not stay in the form, including when the connection itself is refused.
          if (alive.current) setDraft((current) => (current === null ? current : { ...current, places: current.places.map((held) => (held.reference.trim() === reference ? { ...held, value: "" } : held)) }));
        }
      }
      await client.add(name, form.kind, address, places.map((p) => ({ name: p.name.trim(), reference: p.reference.trim() })));
      if (alive.current) { setDraft(null); setPasted(""); setPastedRead(null); }
    });
  };

  const setPlace = (index: number, change: Partial<Place>) => setDraft((d) => (d === null ? d : { ...d, places: d.places.map((p, i) => (i === index ? { ...p, ...change } : p)) }));

  const toggleTool = (connection: Connection, state: ToolState) =>
    void run("tool", async () => {
      if (state.status === "Allowed") await client.disallow(agentId, connection.id, state.tool.name);
      else await client.allow(agentId, connection.id, state.tool.name);
    });

  // The keychain entries of a connection that go with it unless another connection uses them: offered after the removal, never deleted unasked.
  const removeConnection = (c: Connection) => {
    setConfirming(null);
    setLeftover([]);
    const others = (connections ?? []).filter((x) => x.id !== c.id).flatMap((x) => x.secrets.map((s) => s.reference.trim().toLowerCase()));
    const offered = [...new Set(c.secrets.map((s) => s.reference.trim()).filter((r) => r.startsWith(KEYCHAIN) && r.slice(KEYCHAIN.length).trim() !== "" && !others.includes(r.toLowerCase())))];
    void run("remove", async () => {
      await client.remove(c.id);
      if (alive.current) setLeftover(offered);
    });
  };

  // an entry some connection uses now is not offered, however it came to be used since the offer was made
  const inUse = (reference: string) => (connections ?? []).some((x) => x.secrets.some((s) => s.reference.trim().toLowerCase() === reference.toLowerCase()));
  const offered = leftover.filter((reference) => !inUse(reference));

  const deleteEntry = (reference: string) =>
    void run("keychain", async () => {
      if (inUse(reference)) throw new Error(`${reference} is used by a connection now: nothing was deleted.`);
      await client.secretRemove(reference.slice(KEYCHAIN.length).trim());
      if (alive.current) setLeftover((held) => held.filter((r) => r !== reference));
    });

  const flipStrict = () => void run("strict", () => client.setStrict(agentId, strict !== true));

  const kindWords = (kind: Connection["kind"]) => (kind === "McpStdio" ? "a server this app starts" : "a server at a web address");
  const agent = agents?.find((a) => a.id === agentId) ?? null;
  const grantsReachAgent = agent?.backend === "claude";

  const renderDraftForm = () => {
    if (draft === null) return null;
    const startFrom = (
      <>
          <label>
            Start from
            <select value="" onChange={(e) => { const preset = PRESETS.find((p) => p.id === e.target.value); if (preset) { fillFrom({ ...preset, url: "" }); setPresetNote(preset.note); } }}>
              <option value="">Choose a well-known server (optional)</option>
              {PRESETS.map((preset) => <option key={preset.id} value={preset.id}>{preset.label}</option>)}
            </select>
          </label>
          {presetNote !== "" ? <p className="cp-note" role="note">{presetNote}</p> : null}
          <p className="cp-note">Use this when the tool is a program on this computer or a web address, rather than one of the apps above.</p>
      </>
    );
    const pasteConfig = (
      <>
        <label>
          Paste a server config
          <textarea value={pasted} rows={5} spellCheck={false} placeholder='{"mcpServers": {"files": {"command": "npx", "args": ["-y", "some-server"]}}}' onChange={(e) => { setPasted(e.target.value); setPastedRead(null); }} autoComplete="off" />
        </label>
        <div className="cp-actions">
          <button type="button" disabled={pasted.trim() === ""} onClick={() => setPastedRead(parseMcpJson(pasted))}>Read it</button>
        </div>
        {pastedRead !== null && "error" in pastedRead ? <p className="cp-note" role="alert">{pastedRead.error}</p> : null}
        {pastedRead !== null && "servers" in pastedRead ? (
          pastedRead.servers.length === 0 ? <p className="cp-note">No usable server was found in that text.</p> : (
            <>
              <p className="cp-note">Values of secrets are not copied: you choose where each one is kept on the Secrets step.{pastedRead.skipped > 0 ? ` ${pastedRead.skipped} entr${pastedRead.skipped === 1 ? "y was" : "ies were"} skipped.` : ""}</p>
              <ul className="cp-pasted">
                {pastedRead.servers.map((server) => (
                  <li key={server.name}>
                    <strong>{server.name}</strong> <code>{server.kind === "mcp-stdio" ? [server.command, ...server.args].join(" ") : server.url}</code>
                    <button type="button" onClick={() => { setPresetNote(""); fillFrom(server); setPasted(""); setPastedRead(null); }}>Use {server.name}</button>
                  </li>
                ))}
              </ul>
            </>
          )
        ) : null}
      </>
    );
    const nameField = (
      <>
          <label>
            Name
            <input value={draft.name} onChange={(e) => setDraft({ ...draft, name: e.target.value })} maxLength={32} autoComplete="off" />
          </label>
      </>
    );
    const kindField = (
      <>
          <label>
            Kind
            <select value={draft.kind} onChange={(e) => setDraft({ ...draft, kind: e.target.value as AddKind })}>
              <option value="mcp-stdio">A program on this computer</option>
              <option value="mcp-http">A web address</option>
              <option value="http-api">A direct API (OpenAPI)</option>
            </select>
          </label>
      </>
    );
    const whereFields = (
      <>
          {draft.kind === "mcp-stdio" ? (
            <>
              <label>
                Command
                <input value={draft.command} onChange={(e) => setDraft({ ...draft, command: e.target.value })} autoComplete="off" />
              </label>
              <label>
                Arguments (one per line)
                <textarea value={draft.args} onChange={(e) => setDraft({ ...draft, args: e.target.value })} rows={3} />
              </label>
            </>
          ) : (
            <label>
              Address
              <input value={draft.url} onChange={(e) => setDraft({ ...draft, url: e.target.value })} autoComplete="off" />
            </label>
          )}
      </>
    );
    const secretPlaces = (
      <>
          {draft.places.map((place, index) => {
            const source = sourceOf(place.reference);
            const op = opParts(place.reference);
            return (
            <fieldset key={index} className="cp-place">
              <div className="cp-place-line">
                <input aria-label="Secret place name" placeholder={draft.kind === "mcp-stdio" ? "Environment variable" : "Header"} value={place.name} onChange={(e) => setPlace(index, { name: e.target.value })} autoComplete="off" />
                <label>
                  Secret source
                  <select
                    aria-label="Secret source"
                    value={source}
                    onChange={(e) => {
                      const next = e.target.value as SecretSource;
                      setPlace(index, { reference: next === "keychain" ? "" : `${next}:`, value: next === "keychain" ? place.value : "" });
                    }}
                  >
                    <option value="keychain">Keychain on this profile</option>
                    <option value="bitwarden">Bitwarden secret</option>
                    <option value="op">1Password field</option>
                  </select>
                </label>
                <button type="button" onClick={() => setDraft({ ...draft, places: draft.places.filter((_, i) => i !== index) })} aria-label="Remove this secret place">
                  ×
                </button>
              </div>
              {source === "bitwarden" ? (
                <label>
                  Bitwarden secret id
                  <input aria-label="Bitwarden secret id" value={place.reference.trim().replace(/^bitwarden:/i, "")} onChange={(e) => setPlace(index, { reference: `bitwarden:${e.target.value}` })} autoComplete="off" />
                </label>
              ) : null}
              {source === "op" ? (
                <div className="cp-place-line">
                  <label>
                    1Password vault
                    <input aria-label="1Password vault" value={op.vault} onChange={(e) => setPlace(index, { reference: `op:${e.target.value}/${op.item}/${op.field}` })} autoComplete="off" />
                  </label>
                  <label>
                    1Password item
                    <input aria-label="1Password item" value={op.item} onChange={(e) => setPlace(index, { reference: `op:${op.vault}/${e.target.value}/${op.field}` })} autoComplete="off" />
                  </label>
                  <label>
                    1Password field
                    <input aria-label="1Password field" value={op.field} onChange={(e) => setPlace(index, { reference: `op:${op.vault}/${op.item}/${e.target.value}` })} autoComplete="off" />
                  </label>
                </div>
              ) : null}
              <input aria-label="Secret reference" placeholder="keychain:notion, bitwarden:SECRET_ID, or op:vault/item/field" value={place.reference} onChange={(e) => setPlace(index, { reference: e.target.value, value: sourceOf(e.target.value) === "keychain" ? place.value : "" })} autoComplete="off" />
              {source === "keychain" ? (
                <input aria-label="Secret value (kept in the keychain)" type="password" placeholder="Value to keep in the keychain (optional)" value={place.value} onChange={(e) => setPlace(index, { value: e.target.value })} autoComplete="new-password" />
              ) : null}
            </fieldset>
            );
          })}
            <button type="button" onClick={() => setDraft({ ...draft, places: [...draft.places, { name: "", reference: "", value: "" }] })}>
              Add a secret place
            </button>
      </>
    );
    const address = draft.kind === "mcp-stdio" ? draft.command.trim() : draft.url.trim();
    const kindName = draft.kind === "mcp-stdio" ? "A program on this computer" : draft.kind === "mcp-http" ? "A web address" : "A direct API (OpenAPI)";
    const where = draft.kind === "mcp-stdio" ? [draft.command.trim(), ...draft.args.split(/\r?\n/).filter((line) => line !== "")].join(" ") : draft.url.trim();
    return (
      <Wizard
        label="New connection"
        submitLabel="Save"
        busy={busy !== null}
        canSubmit={draft.name.trim() !== "" && address !== ""}
        onSubmit={save}
        onCancel={() => { setDraft(null); setPasted(""); setPastedRead(null); }}
        steps={[
          {
            id: "start", title: "Start", hint: "Paste a server config to fill the next steps in, or leave this and fill them in yourself.",
            content: <>{pasteConfig}{startFrom}</>,
            summary: []
          },
          {
            id: "name", title: "Name", hint: "A short name (letters, digits and dashes) and what kind of thing this connects to.",
            ready: draft.name.trim() !== "",
            content: <>{nameField}{kindField}</>,
            summary: [{ label: "Name", value: draft.name.trim() || "None yet" }, { label: "Kind", value: kindName }]
          },
          {
            id: "where", title: "Where", hint: draft.kind === "mcp-stdio" ? "The program to start, and its arguments." : "The web address.",
            ready: address !== "",
            content: whereFields,
            summary: [{ label: draft.kind === "mcp-stdio" ? "Starts" : "Address", value: where || "None yet" }]
          },
          {
            id: "secrets", title: "Secrets", hint: "Keys or tokens it needs. Each is read from where you keep it; the value is never shown again.",
            content: secretPlaces,
            summary: [{ label: "Secrets", value: draft.places.filter((place) => place.name.trim() !== "").map((place) => place.name.trim()).join(", ") || "None" }]
          }
        ]}
      />
    );
  };

  return (
    <section className="connections-panel" aria-label="Connections">
      <div className="cp-head">
        <h2>Connections</h2>
        <button type="button" onClick={() => { setPresetNote(""); setDraft(blank()); }} disabled={busy !== null || draft !== null}>
          Add a custom server
        </button>
        <button type="button" onClick={importFromFolder} disabled={busy !== null || folder === ""} title="Read the servers listed in .mcp.json in the open folder">
          Import from .mcp.json
        </button>
        <button
          type="button"
          aria-label="Unlock secrets for this session"
          title="Unlock secrets for this session"
          disabled={busy !== null || secretsUnlocked}
          onClick={() => void run("unlock", async () => {
            await client.secretUnlock();
            if (alive.current) setSecretsUnlocked(true);
          })}
        >
          {secretsUnlocked ? "Secrets unlocked" : "Unlock secrets"}
        </button>
      </div>
      <p className="cp-note" role="note">Connection tools reach Claude agents only for now: an agent on another provider can chat but is not given them.</p>
      <p className="cp-note">Sign in to the apps you already use. A custom server is only for a tool that is not in that list. Keychain reads stay closed until you unlock them for this session. Another program running as you can still read Windows Credential Manager after that. Bitwarden and 1Password tokens are held in memory for this session and are not written to the keychain.</p>
      <section className="cp-apps" aria-label="Sign in to an app">
        <span className="cp-step">Sign in</span>
        <p className="cp-note">Each button shows whether that app is already signed in. Sign-in stays in this window: a code, a link, or an error from the app is shown here. Dream Command does not copy the token. Antigravity writes its login into this profile&apos;s folder and does not use the Gemini login already on this computer.</p>
        <ul className="cp-app-list">
          {SIGN_IN_APPS.map((app) => (
            <li key={app.id} className="cp-app">
              <strong>{app.label}</strong>
              <span>{signInState(signInStatus[app.id])}</span>
              <button type="button" disabled={busy !== null || pendingSignIn === app.id} onClick={() => void run("signin", async () => {
                await signInHook.signIn(app.id, app.label);
              })}>Sign in to {app.label}</button>
            </li>
          ))}
        </ul>
        {signInNote !== null ? <SignInNote className="cp-note cp-signin-output" role="status" text={signInNote} tool={signInHook.noteTool} signIn={signInHook} /> : null}
      </section>

      <div className="cp-setup" role="group" aria-label="Agent tool setup">
        <div>
          <span className="cp-step">Agent setup</span>
          <strong>{agent?.name ?? (targetMissing ? "Agent no longer available" : "Choose an agent")}</strong>
          <p className="cp-note">{targetMissing ? "The requested agent is no longer in this project. Choose another agent explicitly before granting tools." : agent !== null && !grantsReachAgent ? `Dream Command connection tools do not reach ${agent.backend} sessions yet. This agent can still chat.` : "Add a connection, read its tools, then allow only the tools this agent needs."}</p>
        </div>
        {onOpenAgents ? <button type="button" onClick={onOpenAgents}>Back to agents</button> : null}
      </div>

      {loadError !== null ? (
        <p className="cp-error" role="alert">
          {loadError} <button type="button" onClick={() => void read()}>Retry</button>
        </p>
      ) : null}
      {agentsError !== null ? (
        <p className="cp-error" role="alert">
          {agentsError}
        </p>
      ) : null}
      {actionError !== null ? (
        <p className="cp-error" role="alert">
          {actionError}
        </p>
      ) : null}

      {offered.length > 0 ? (
        <div className="cp-leftover" role="status">
          <p className="cp-note">The removed connection left these in the keychain. Nothing else here uses them.</p>
          <span className="cp-actions">
            {offered.map((reference) => (
              <button key={reference} type="button" onClick={() => deleteEntry(reference)} disabled={busy !== null}>
                Delete {reference}
              </button>
            ))}
            <button type="button" onClick={() => setLeftover([])} disabled={busy !== null}>
              Keep them
            </button>
          </span>
        </div>
      ) : null}

      {imported !== null ? (
        <div className="cp-import" role="group" aria-label="Servers in .mcp.json">
          {"error" in imported ? <p className="cp-note" role="alert">{imported.error}</p> : imported.servers.length === 0 ? <p className="cp-note">No usable server was found in .mcp.json.</p> : (
            <>
              <p className="cp-note">Found in .mcp.json. Values of secrets are not copied: choose where each one is kept after you pick a server.{imported.skipped > 0 ? ` ${imported.skipped} entr${imported.skipped === 1 ? "y was" : "ies were"} skipped (neither a command nor an address).` : ""}</p>
              <ul>
                {imported.servers.map((server) => (
                  <li key={server.name}>
                    <strong>{server.name}</strong> <code>{server.kind === "mcp-stdio" ? [server.command, ...server.args].join(" ") : server.url}</code>
                    <button type="button" disabled={draft !== null} onClick={() => { setPresetNote(""); fillFrom(server); setImported(null); }}>Use {server.name}</button>
                  </li>
                ))}
              </ul>
            </>
          )}
          <button type="button" onClick={() => setImported(null)}>Close</button>
        </div>
      ) : null}

      {renderDraftForm()}

      {folder !== "" && agents !== null ? (
        agents.length === 0 ? (
          <div className="cp-empty-agent">
            <p className="cp-note">Create an agent for this project before granting it tools.</p>
            {onOpenAgents ? <button type="button" onClick={onOpenAgents}>Create an agent</button> : null}
          </div>
        ) : (
          <div className="cp-agent">
            <label>
              Agent
              <select value={agentId} onChange={(e) => choose(e.target.value)} disabled={busy !== null}>
                {agentId === "" ? <option value="">Choose an agent</option> : null}
                {agents.map((a) => (
                  <option key={a.id} value={a.id}>
                    {a.name}
                  </option>
                ))}
              </select>
            </label>
            {agentId !== "" && grantsReachAgent ? <><label className="cp-strict">
              <input type="checkbox" checked={strict === true} disabled={busy !== null || strict === null} onChange={flipStrict} />
              Only the gateway (strict mode)
            </label>
            <p className="cp-note">
              Off: {agent?.name ?? "the agent"} also sees the MCP servers in your Claude settings, a folder's own, and your claude.ai connectors, and the tools ticked below do not govern those. On: it sees no MCP server but this app's gateway. It takes effect the next time its session starts.
            </p></> : null}
          </div>
        )
      ) : folder === "" ? (
        <p className="cp-note">Open a folder in Files to choose the tools an agent of its project may use.</p>
      ) : null}

      {connections === null ? (
        loadError === null ? (
          <Skeleton label="Reading the connections…" />
        ) : null
      ) : connections.length === 0 ? (
        <p className="cp-note" role="status">No connection yet.</p>
      ) : (
        <ul className="cp-list" aria-label="Connections">
          {connections.map((c) => {
            const tools = states[c.id];
            return (
              <li key={c.id} className="cp-connection">
                <div className="cp-connection-head">
                  <strong className="cp-name">{c.name}</strong>
                  <span className="cp-kind">{kindWords(c.kind)}</span>
                </div>
                <code className="cp-address">{addressOf(c)}</code>
                {c.secrets.length > 0 ? (
                  <div className="cp-secrets" role="group" aria-label={`Secrets of ${c.name}`}>
                    {c.secrets.map((s, i) => (
                      <p key={i}>
                        {s.name} ← <code>{s.reference}</code> · {found[s.reference] === true ? "found" : found[s.reference] === false ? "not found" : "could not be checked"}
                      </p>
                    ))}
                  </div>
                ) : null}
                <span className="cp-actions">
                  <button type="button" onClick={() => void run("refresh", async () => void (await client.refresh(c.id)), c.id)} disabled={busy !== null} aria-label={`Read tools of ${c.name}`}>
                    {busy?.kind === "refresh" && busy.id === c.id ? "Reading…" : "Read tools"}
                  </button>
                  {confirming === c.id ? (
                    <>
                      <span>Remove {c.name}?</span>
                      <button type="button" onClick={() => removeConnection(c)} disabled={busy !== null}>
                        Yes, remove
                      </button>
                      <button type="button" onClick={() => setConfirming(null)}>
                        Keep
                      </button>
                    </>
                  ) : (
                    <button type="button" onClick={() => setConfirming(c.id)} disabled={busy !== null} aria-label={`Remove ${c.name}`}>
                      Remove
                    </button>
                  )}
                </span>
                {agentId !== "" && tools !== undefined ? (
                  tools.length === 0 ? (
                    <p className="cp-note">Its tools have not been read yet, or it has none.</p>
                  ) : (
                    <div className="cp-tools" role="group" aria-label={`Tools of ${c.name}`}>
                      {tools.map((state) => (
                        <div key={state.tool.name} className={`cp-tool cp-${state.status.toLowerCase()}`}>
                          <label>
                            <input type="checkbox" checked={state.status === "Allowed"} disabled={busy !== null || !grantsReachAgent} onChange={() => toggleTool(c, state)} aria-label={`Allow ${state.tool.name} of ${c.name}`} />
                            <span className="cp-tool-name">{state.tool.name}</span>
                          </label>
                          {state.status === "Changed" ? <span className="cp-changed">changed since you allowed it{grantsReachAgent ? ": tick it to allow the new version" : ""}</span> : null}
                          <span className="cp-tool-description">{state.tool.description}</span>
                        </div>
                      ))}
                    </div>
                  )
                ) : null}
              </li>
            );
          })}
        </ul>
      )}
    </section>
  );
}
