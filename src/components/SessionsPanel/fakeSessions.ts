import { SessionCallError, type DispatchedCommand, type EventKind, type SessionEvent, type SessionState, type SessionsClient, type SessionSummary, type StartedSession } from "./sessions";

// A stand-in for the Rust commands, used by the panel's tests. It keeps sessions and their logs in memory and refuses what the
// supervisor refuses (a message to a session that is not idle, a resume of one that is not suspended), records what the
// panel asked for, hands events to whoever subscribed (as the window's event feed does), and lets a test hold a call open.
export class FakeSessionsClient implements SessionsClient {
  readonly calls: string[] = [];
  availableBackends = ["claude"];
  private logs = new Map<string, SessionEvent[]>();
  private states = new Map<string, SessionState>();
  private backends = new Map<string, string>();
  private cwds = new Map<string, string>();
  private order: string[] = [];
  private listeners = new Set<(event: SessionEvent) => void>();
  private failures = new Map<string, SessionCallError>();
  private holds = new Map<string, Array<Promise<void>>>();
  private next = 1;
  failNextDispatchSend = false;
  /** How many listeners are subscribed now. */
  get listening(): number {
    return this.listeners.size;
  }
  private duringStart: Array<[EventKind, SessionState | undefined]> = [];
  /** An event the next started session gets on the live feed after its first one and before the start call is answered: the answer does not hold it. */
  duringNextStart(kind: EventKind, state?: SessionState): void {
    this.duringStart.push([kind, state]);
  }

  /** Whether the events a call appends are also handed to the listeners, as the app's event feed does. */
  echoCallEvents = true;

  /** Puts a session in the log as it was before the panel opened. `events` are kinds, numbered from 2 after the start. */
  seed(sessionId: string, state: SessionState, kinds: EventKind[] = [], over: { backend?: string; cwd?: string } = {}): void {
    this.order.push(sessionId);
    this.states.set(sessionId, state);
    this.backends.set(sessionId, over.backend ?? "claude");
    this.cwds.set(sessionId, over.cwd ?? "C:\\work");
    this.logs.set(sessionId, []);
    this.append(sessionId, { type: "session_started", backend: this.backends.get(sessionId)!, cwd: this.cwds.get(sessionId)! }, false);
    for (const kind of kinds) this.append(sessionId, kind, false);
  }

  /** The next call of this method (`list`, `start`, `send` ...) rejects with this. */
  failNext(method: string, code: string, message: string): void {
    this.failures.set(method, new SessionCallError(code, message));
  }

  /** The next call of this method waits until the returned function is called. */
  holdNext(method: string): () => void {
    let release: () => void = () => {};
    const held = new Promise<void>((resolve) => (release = resolve));
    this.holds.set(method, [...(this.holds.get(method) ?? []), held]);
    return release;
  }

  /** The session moves to `state` and the event is handed to the listeners (`live`) or only put in the log. */
  push(sessionId: string, kind: EventKind, state?: SessionState, live = true): SessionEvent {
    if (state !== undefined) this.states.set(sessionId, state);
    return this.append(sessionId, kind, live);
  }

  /** What the log holds for a session. */
  log(sessionId: string): SessionEvent[] {
    return [...(this.logs.get(sessionId) ?? [])];
  }

  /** Puts an event in the log as the next number, without telling the listeners: for a test of what happens when one is lost. */
  skip(sessionId: string, kind: EventKind): SessionEvent {
    return this.append(sessionId, kind, false);
  }

  /** Hands an event that is already in the log to the listeners. */
  deliver(event: SessionEvent): void {
    for (const listener of [...this.listeners]) listener(event);
  }

  private append(sessionId: string, kind: EventKind, live: boolean): SessionEvent {
    const log = this.logs.get(sessionId)!;
    const event: SessionEvent = { v: 1, session_id: sessionId, seq: log.length + 1, at_ms: 1_700_000_000_000 + log.length * 1000, kind };
    log.push(event);
    if (live) this.deliver(event);
    return event;
  }

  private async enter(method: string): Promise<void> {
    this.calls.push(method);
    const hold = this.holds.get(method)?.shift();
    if (hold) await hold;
    const failure = this.failures.get(method);
    if (failure) {
      this.failures.delete(method);
      throw failure;
    }
  }

  private summary(sessionId: string): SessionSummary {
    return { session_id: sessionId, backend: this.backends.get(sessionId)!, cwd: this.cwds.get(sessionId)!, state: this.states.get(sessionId)!, last_seq: this.logs.get(sessionId)!.length };
  }

  private require(sessionId: string, allowedIn: SessionState[], verb: string): void {
    const state = this.states.get(sessionId);
    if (state === undefined) throw new SessionCallError("unknown_session", `there is no session ${sessionId}`);
    if (!allowedIn.includes(state)) throw new SessionCallError("wrong_state", `a session that is ${state} cannot be ${verb}`);
  }

  private appended(sessionId: string, kinds: Array<[EventKind, SessionState | undefined]>): SessionEvent[] {
    return kinds.map(([kind, state]) => {
      if (state !== undefined) this.states.set(sessionId, state);
      return this.append(sessionId, kind, this.echoCallEvents);
    });
  }

  async list(): Promise<SessionSummary[]> {
    await this.enter("list");
    return this.order.map((id) => this.summary(id));
  }

  async start(cwd: string, backend = "claude"): Promise<StartedSession> {
    await this.enter("start");
    if (cwd.trim() === "") throw new SessionCallError("bad_folder", "a session needs a folder to run in");
    if (!this.availableBackends.includes(backend)) throw new SessionCallError("provider_unavailable", `${backend} is unavailable`);
    const id = `s${this.next++}`;
    this.order.push(id);
    this.states.set(id, "idle");
    this.backends.set(id, backend);
    this.cwds.set(id, cwd);
    this.logs.set(id, []);
    const events = this.appended(id, [[{ type: "session_started", backend, cwd }, undefined]]);
    for (const [kind, state] of this.duringStart.splice(0)) this.push(id, kind, state);
    return { session_id: id, cwd, events };
  }

  async registeredBackends(): Promise<string[]> {
    await this.enter("backends");
    return [...this.availableBackends];
  }

  async dispatch(cwd: string, text: string, backend: string, agentId: string | null = null): Promise<DispatchedCommand> {
    await this.enter("dispatch");
    if (cwd.trim() === "") throw new SessionCallError("bad_folder", "a session needs a folder to run in");
    if (!text.trim()) throw new SessionCallError("empty_command", "write a command before sending");
    if (!this.availableBackends.includes(backend)) throw new SessionCallError("provider_unavailable", `${backend} is unavailable`);
    const id = `s${this.next++}`;
    this.order.push(id);
    this.states.set(id, "idle");
    this.backends.set(id, backend);
    this.cwds.set(id, cwd);
    this.logs.set(id, []);
    if (this.failNextDispatchSend) {
      this.failNextDispatchSend = false;
      this.append(id, { type: "session_started", backend, cwd, agent_id: agentId }, false);
      throw new SessionCallError("dispatch_send_failed", `session ${id} started, but the message was refused`, id);
    }
    const events = this.appended(id, [
      [{ type: "session_started", backend, cwd, agent_id: agentId }, undefined],
      [{ type: "message_sent", from: "owner", text }, "running"]
    ]);
    return { session_id: id, cwd, backend, agent_id: agentId, events };
  }

  async send(sessionId: string, text: string): Promise<SessionEvent[]> {
    await this.enter("send");
    this.require(sessionId, ["idle"], "sent a message");
    return this.appended(sessionId, [[{ type: "message_sent", from: "owner", text }, "running"]]);
  }

  async interrupt(sessionId: string): Promise<SessionEvent[]> {
    await this.enter("interrupt");
    this.require(sessionId, ["running", "waiting_approval"], "interrupted");
    return this.appended(sessionId, [[{ type: "interrupted" }, undefined]]);
  }

  async end(sessionId: string): Promise<SessionEvent[]> {
    await this.enter("end");
    this.require(sessionId, ["idle", "running", "waiting_approval", "suspended"], "ended");
    return this.appended(sessionId, [[{ type: "session_ended", reason: "ended by the owner" }, "ended"]]);
  }

  async resume(sessionId: string): Promise<SessionEvent[]> {
    await this.enter("resume");
    this.require(sessionId, ["suspended"], "resumed");
    return this.appended(sessionId, [[{ type: "resumed" }, "idle"]]);
  }

  /** What the supervisor does with an answer: it takes one for the request the session waits on, and refuses any other. */
  async answer(sessionId: string, requestId: string, allow: boolean): Promise<SessionEvent[]> {
    await this.enter("answer");
    this.require(sessionId, ["waiting_approval"], "answered");
    const waiting = [...this.logs.get(sessionId)!].reverse().find((event) => event.kind.type === "approval_requested")?.kind;
    if (waiting?.type !== "approval_requested" || waiting.request_id !== requestId) {
      throw new SessionCallError("wrong_state", `no approval is waiting with the id ${requestId}`);
    }
    return this.appended(sessionId, [[{ type: "approval_answered", request_id: requestId, allow }, "running"]]);
  }

  async replay(sessionId: string, afterSeq: number): Promise<SessionEvent[]> {
    await this.enter("replay");
    if (!this.logs.has(sessionId)) throw new SessionCallError("unknown_session", `there is no session ${sessionId}`);
    return this.logs.get(sessionId)!.filter((event) => event.seq > afterSeq);
  }

  async subscribe(onEvent: (event: SessionEvent) => void): Promise<() => void> {
    await this.enter("subscribe");
    this.listeners.add(onEvent);
    return () => void this.listeners.delete(onEvent);
  }
}
