import { SessionCallError, type StartedSession } from "../SessionsPanel/sessions";
import type { Agent, AgentFields, AgentsClient } from "./agents";

type Call = "list" | "backends" | "create" | "update" | "setOrchestrator" | "remove" | "start";

/** A stand-in for the Rust commands, with the rules the store holds: a name is used once in a project, an agent does not answer to itself or in a cycle, and one that others answer to is not removed. */
export class FakeAgentsClient implements AgentsClient {
  agents: Agent[] = [];
  names = ["claude"];
  readonly calls: string[] = [];
  /** Set by a test that wants the Grok sign-in mark. Left unset, the panel shows none. */
  signedIn?: (backend: string) => Promise<boolean | null>;
  private failures = new Map<Call, SessionCallError>();
  private next = 1;

  seed(fields: Partial<Agent> & { name: string }, project = "C:\\work"): Agent {
    const agent: Agent = { id: `agent-${this.next++}`, backend: "claude", model: null, role: "", orchestrator_id: null, profile: fields.profile ?? null, ...fields, project };
    this.agents.push(agent);
    return agent;
  }

  failNext(call: Call, code: string, message: string) {
    this.failures.set(call, new SessionCallError(code, message));
  }

  /** The next call of this kind waits until the returned function is called. */
  holdNext(call: Call): () => void {
    let release = () => {};
    const gate = new Promise<void>((resolve) => (release = resolve));
    this.holds.set(call, gate);
    return release;
  }
  private holds = new Map<Call, Promise<void>>();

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

  async list(project: string) {
    // what the store holds when the call arrives: a held call answers with that, not with what changed while it waited
    const held = this.agents.filter((a) => a.project === project).map((a) => ({ ...a }));
    await this.enter("list", project);
    return held;
  }

  async backends() {
    await this.enter("backends");
    return [...this.names];
  }

  async create(project: string, fields: AgentFields) {
    await this.enter("create", fields.name);
    if (this.agents.some((a) => a.project === project && a.name === fields.name)) throw new SessionCallError("name_taken", `there is already an agent named ${JSON.stringify(fields.name)}`);
    return { ...this.seed({ ...fields }, project) };
  }

  async update(id: string, fields: AgentFields) {
    await this.enter("update", id);
    const agent = this.agents.find((a) => a.id === id);
    if (!agent) throw new SessionCallError("unknown_agent", `there is no agent ${JSON.stringify(id)}`);
    if (this.agents.some((a) => a.id !== id && a.project === agent.project && a.name === fields.name)) throw new SessionCallError("name_taken", `there is already an agent named ${JSON.stringify(fields.name)}`);
    Object.assign(agent, fields);
    return { ...agent };
  }

  async setOrchestrator(id: string, orchestrator: string | null) {
    await this.enter("setOrchestrator", `${id} -> ${orchestrator}`);
    const agent = this.agents.find((a) => a.id === id);
    if (!agent) throw new SessionCallError("unknown_agent", `there is no agent ${JSON.stringify(id)}`);
    for (let at = orchestrator; at !== null; at = this.agents.find((a) => a.id === at)?.orchestrator_id ?? null) {
      if (at === id) throw new SessionCallError("orchestrator_refused", "an agent cannot answer to itself or to one that answers to it");
    }
    agent.orchestrator_id = orchestrator;
    return { ...agent };
  }

  async remove(id: string) {
    await this.enter("remove", id);
    if (!this.agents.some((a) => a.id === id)) throw new SessionCallError("unknown_agent", `there is no agent ${JSON.stringify(id)}`);
    if (this.agents.some((a) => a.orchestrator_id === id)) throw new SessionCallError("orchestrator_refused", "other agents answer to this one; change them first");
    this.agents = this.agents.filter((a) => a.id !== id);
  }

  async start(id: string): Promise<StartedSession> {
    await this.enter("start", id);
    const agent = this.agents.find((a) => a.id === id);
    if (!agent) throw new SessionCallError("unknown_agent", `there is no agent ${JSON.stringify(id)}`);
    if (!this.names.includes(agent.backend)) throw new SessionCallError("provider_unavailable", `agent ${JSON.stringify(agent.name)} runs on ${JSON.stringify(agent.backend)}, which this app cannot start yet`);
    return { session_id: `session-of-${id}`, cwd: agent.project, events: [] };
  }
}
