import { useCallback, useEffect, useRef, useState, type FormEvent, type KeyboardEvent } from "react";
import { LayoutDashboard, MessagesSquare, Users } from "lucide-react";
import "./SessionsPanel.css";
import { Markdown } from "./Markdown";
import { SessionCallError, type SessionEvent, type SessionsClient, type SessionSummary } from "./sessions";
import { tauriSessionsClient } from "./tauriSessions";
import type { ThreadsClient } from "./threads";
import type { AgentsClient } from "../AgentsPanel/agents";
import type { HandoffsClient } from "../AgentsPanel/handoffs";
import { ConversationsPanel } from "./ConversationsPanel";
import { contiguousThrough, mergeEvents, pendingApproval, STATE_WORDS, transcript } from "./transcript";
import { Skeleton } from "../../shell/Skeleton";


/** The connection a tool of the gateway belongs to (`mcp__dream-command__<connection>__<tool>`), or none: hand-off tools and the CLI's own have no second `__`. */
const connectionOf = (tool: string): string | null => /^mcp__dream-command__([A-Za-z0-9-]+)__./.exec(tool)?.[1] ?? null;

export interface SessionsPanelProps {
  /** Defaults to the Rust commands. Tests pass a stand-in. */
  client?: SessionsClient;
  /** The folder open in the workspace, where a new session starts. Empty: none is open. */
  folder: string;
  /** A session the caller started (as an agent) and wants shown: its chat is selected and its log read. Asking again for the same session selects it again. */
  show?: { sessionId: string; ask: number } | null;
  /** A draft handed from another workspace. It is placed in this existing composer and never sent automatically. */
  prefill?: { text: string; ask: number } | null;
  threadsClient?: ThreadsClient;
  agentsClient?: AgentsClient;
  handoffsClient?: HandoffsClient;
  onOverview?: () => void;
  /** Opens Templates so an empty folder can bring in agents without a separate setup step. */
  onBringIn?: () => void;
  projects?: { id: string; name: string }[];
  selectedProjectId?: string;
  onSelectProject?: (id: string) => void;
  /** Command and Zen share the conversation, with different chrome. */
  layout?: "command" | "zen" | "workspace";
  prompt?: string;
  /** A conversation the owner picked from search. */
  requestedThread?: { id: string; nonce: number } | null;
  /** Advances when an agent is saved, so the conversation reads the provider again. */
  agentsVersion?: number;
  /** Show a file the agents changed. Absent leaves the changed-files strip as names only. */
  onOpenFile?: (path: string) => void;
}

/** The last two folders of a path, so the name that tells projects apart stays visible in a narrow row. The full path is the tooltip. */
export function shortPath(path: string): string {
  const parts = path.split(/[\\/]+/).filter(Boolean);
  return parts.length > 2 ? `…\\${parts.slice(-2).join("\\")}` : path;
}

export function SessionsPanel({ threadsClient, agentsClient, handoffsClient, onOverview, onBringIn, projects, selectedProjectId, onSelectProject, layout = "workspace", prompt = "Message Dream Command...", requestedThread = null, agentsVersion = 0, onOpenFile, ...props }: SessionsPanelProps) {
  const [view, setView] = useState<"conversation" | "individual">(props.show || props.prefill ? "individual" : "conversation");
  useEffect(() => { if (props.show || props.prefill) setView("individual"); }, [props.show, props.prefill]);
  useEffect(() => { if (requestedThread) setView("conversation"); }, [requestedThread?.nonce]);
  return <div className="sp-workspace">
    <nav className="sp-view-tabs" aria-label="Session views">
      <button type="button" className="icon-button" aria-label="Workspace conversations" title="Workspace conversations" aria-pressed={view === "conversation"} onClick={() => setView("conversation")}><MessagesSquare size={15} aria-hidden="true" /></button>
      <button type="button" className="icon-button" aria-label="Individual sessions" title="Individual sessions" aria-pressed={view === "individual"} onClick={() => setView("individual")}><Users size={15} aria-hidden="true" /></button>
      <span className="sp-path" title={props.folder || undefined}>{props.folder ? shortPath(props.folder) : "No folder open"}</span>
      {onOverview ? <button type="button" className="sp-overview icon-button" aria-label="Overview" title="Overview" onClick={onOverview}><LayoutDashboard size={15} aria-hidden="true" /></button> : null}
    </nav>
    {view === "conversation" ? <ConversationsPanel folder={props.folder} client={threadsClient} agentsClient={agentsClient} sessionsClient={props.client} handoffsClient={handoffsClient} projects={projects} selectedProjectId={selectedProjectId} onSelectProject={onSelectProject} layout={layout} prompt={prompt} onBringIn={onBringIn} requestedThread={requestedThread} agentsVersion={agentsVersion} onOpenFile={onOpenFile} /> : <IndividualSessionsPanel {...props} />}
  </div>;
}

const words = (error: unknown) => (error instanceof SessionCallError ? `${error.message} (${error.code})` : error instanceof Error ? error.message : String(error));

/**
 * The agent sessions of the supervisor: the list, a button that starts a Claude session in the open folder, and the chat of the
 * one that is selected, with the reply as it arrives. Everything on screen is what the supervisor's log holds: the state is the
 * one the list call returns, the chat is the events, and a refusal is shown in the supervisor's own words. A session that waits
 * for an approval shows the tool and two buttons, Allow and Deny, for that one request (work order 8aeb4465); a refused allow leaves
 * the request waiting, and the refusal says why. There is no "allow always" here: a rule that outlives the request is the agent panel's.
 */
export function IndividualSessionsPanel({ client = tauriSessionsClient, folder, show = null, prefill = null }: SessionsPanelProps) {
  const [sessions, setSessions] = useState<SessionSummary[] | null>(null);
  const [listError, setListError] = useState<string | null>(null);
  // kept apart from the list's: a list that was read well does not mean the feed works
  const [feedError, setFeedError] = useState<string | null>(null);
  const [events, setEvents] = useState<Record<string, SessionEvent[]>>({});
  const [selected, setSelected] = useState<string | null>(null);
  const [draft, setDraft] = useState("");
  const [availableBackends, setAvailableBackends] = useState<string[] | null>(null);
  const [backendChoice, setBackendChoice] = useState("");
  const [backendError, setBackendError] = useState<string | null>(null);
  const [dispatchUncertain, setDispatchUncertain] = useState(false);
  const [busy, setBusy] = useState<string | null>(null);
  const [actionError, setActionError] = useState<string | null>(null);
  const [backendTry, setBackendTry] = useState(0);

  useEffect(() => {
    if (prefill !== null) setDraft((current) => current.trim() ? `${current}\n\n${prefill.text}` : prefill.text);
  }, [prefill]);

  useEffect(() => {
    let active = true;
    client.registeredBackends().then(
      (backends) => {
        if (!active) return;
        setAvailableBackends(backends);
        setBackendChoice((choice) => backends.includes(choice) ? choice : backends.length === 1 ? backends[0] : "");
        setBackendError(null);
      },
      (error) => { if (active) { setAvailableBackends(null); setBackendError(words(error)); } }
    );
    return () => { active = false; };
  }, [client, backendTry]);

  // What the live feed handler needs to read without being made again each time.
  const eventsRef = useRef(events);
  eventsRef.current = events;
  const sessionsRef = useRef(sessions);
  sessionsRef.current = sessions;
  const logRef = useRef<HTMLDivElement>(null);
  const pinnedToBottom = useRef(true);
  const loaded = useRef(new Set<string>());
  const loading = useRef(new Set<string>());
  const listRound = useRef(0);
  const alive = useRef(true);

  const refresh = useCallback(() => {
    const round = ++listRound.current;
    client.list().then(
      (list) => {
        if (!alive.current || round !== listRound.current) return;
        setSessions(list);
        setListError(null);
      },
      (error) => {
        if (!alive.current || round !== listRound.current) return;
        setListError(words(error));
      }
    );
  }, [client]);

  const take = useCallback((sessionId: string, incoming: SessionEvent[]) => {
    setEvents((held) => {
      const next = mergeEvents(held[sessionId] ?? [], incoming);
      return next === held[sessionId] ? held : { ...held, [sessionId]: next };
    });
  }, []);

  // Reads a session's whole log. The live feed is already collected while this runs, and the two are put together by number.
  const load = useCallback(
    (sessionId: string) => {
      loading.current.add(sessionId);
      loaded.current.add(sessionId);
      client.replay(sessionId, 0).then(
        (log) => {
          loading.current.delete(sessionId);
          if (alive.current) take(sessionId, log);
        },
        (error) => {
          loading.current.delete(sessionId);
          loaded.current.delete(sessionId);
          if (alive.current) setActionError(`The session's log could not be read: ${words(error)}`);
        }
      );
    },
    [client, take]
  );

  useEffect(() => {
    alive.current = true;
    // This run's own: under React's StrictMode an effect runs, is cleaned up and runs again, and `alive` is one ref for all runs,
    // so it cannot say that THIS run's subscription is no longer wanted.
    let stopped = false;
    let unsubscribe: (() => void) | null = null;
    const onEvent = (event: SessionEvent) => {
      if (stopped) return;
      const id = event.session_id;
      if (loaded.current.has(id)) {
        const held = eventsRef.current[id] ?? [];
        take(id, [event]);
        // a number was lost on the way: the log has it, so ask for what comes after the last unbroken one
        if (!loading.current.has(id) && event.seq > contiguousThrough(held) + 1) {
          client.replay(id, contiguousThrough(held)).then(
            (log) => alive.current && take(id, log),
            (error) => alive.current && setActionError(`The session's log could not be read: ${words(error)}`)
          );
        }
      }
      // Avoid polling session_list on every streaming text chunk when the session is already running.
      const known = sessionsRef.current?.find((s) => s.session_id === id);
      if (event.kind.type !== "agent_text" || known?.state !== "running") {
        refresh();
      }
    };
    // listen first, then ask: an event that comes between the two is not lost
    client.subscribe(onEvent).then(
      (stop) => {
        if (stopped) {
          stop();
          return;
        }
        unsubscribe = stop;
        refresh();
      },
      (error) => {
        if (stopped) return;
        setFeedError(`The live feed could not be started, so replies do not appear as they arrive: ${words(error)}`);
        refresh();
      }
    );
    return () => {
      stopped = true;
      alive.current = false;
      unsubscribe?.();
    };
  }, [client, refresh, take]);

  const select = (sessionId: string) => {
    setSelected(sessionId);
    setActionError(null);
    if (!loaded.current.has(sessionId)) load(sessionId);
  };

  // the caller started a session of its own (an agent's): choose it, read its log, and list it
  useEffect(() => {
    if (show === null) return;
    setSelected(show.sessionId);
    setActionError(null);
    if (!loaded.current.has(show.sessionId)) load(show.sessionId);
    refresh();
  }, [show, load, refresh]);

  const run = <R,>(what: string, call: () => Promise<R>, then: (result: R) => void, onError?: (error: unknown) => void) => {
    if (busy !== null) return;
    setBusy(what);
    setActionError(null);
    call().then(
      (result) => {
        if (!alive.current) return;
        setBusy(null);
        then(result);
        refresh();
      },
      (error) => {
        if (!alive.current) return;
        setBusy(null);
        setActionError(words(error));
        onError?.(error);
        refresh();
      }
    );
  };

  const start = () => {
    if (!availableBackends?.includes(backendChoice)) return;
    run(
      "start",
      () => client.start(folder, backendChoice),
      (result) => {
        take(result.session_id, result.events);
        setSelected(result.session_id);
        // what the feed brought while the start was being answered was not kept (the session was not known yet): the log has it
        load(result.session_id);
      }
    );
  };

  const current = sessions?.find((session) => session.session_id === selected) ?? null;
  const items = selected === null ? [] : transcript(events[selected] ?? []);
  const request = selected === null || current?.state !== "waiting_approval" ? null : pendingApproval(events[selected] ?? []);

  const lastSeq = items.at(-1)?.seq ?? 0;
  const lastTextLen = (() => {
    const last = items.at(-1);
    return last && "text" in last ? last.text.length : 0;
  })();

  useEffect(() => {
    const el = logRef.current;
    if (el && pinnedToBottom.current) {
      el.scrollTop = el.scrollHeight;
    }
  }, [selected, lastSeq, lastTextLen]);

  const submitMessage = () => {
    const text = draft.trim();
    if (selected === null || text === "" || current?.state !== "idle" || busy !== null) return;
    const id = selected;
    run(
      "send",
      () => client.send(id, text),
      (result) => {
        take(id, result);
        setDraft("");
        pinnedToBottom.current = true;
      }
    );
  };

  const send = (event: FormEvent) => {
    event.preventDefault();
    submitMessage();
  };

  const onComposeKeyDown = (event: KeyboardEvent<HTMLTextAreaElement>) => {
    if (event.key !== "Enter") return;
    if (event.shiftKey && !event.ctrlKey && !event.metaKey) return;
    if (event.nativeEvent.isComposing) return;
    event.preventDefault();
    submitMessage();
  };

  const dispatch = (event: FormEvent) => {
    event.preventDefault();
    const text = draft.trim();
    if (!text || !folder || !availableBackends?.includes(backendChoice) || busy !== null) return;
    run("dispatch", () => client.dispatch(folder, text, backendChoice), (result) => {
      take(result.session_id, result.events);
      setSelected(result.session_id);
      setDraft("");
      load(result.session_id);
    }, (error) => {
      if (error instanceof SessionCallError && error.code === "dispatch_send_failed") {
        setDispatchUncertain(true);
        if (error.sessionId) {
          setSelected(error.sessionId);
          load(error.sessionId);
        }
      }
    });
  };

  const act = (what: "interrupt" | "end" | "resume") => {
    if (selected === null) return;
    const id = selected;
    run(
      what,
      () => client[what](id),
      (result) => take(id, result)
    );
  };

  const resumeSession = (id: string) => run("resume", () => client.resume(id), (result) => take(id, result));
  const suspended = sessions?.filter((session) => session.state === "suspended") ?? [];

  // one answer for one press: the buttons are off while any call is in flight, and a second answer is refused by the supervisor as well
  const answer = (allow: boolean) => {
    if (selected === null || request === null) return;
    const id = selected;
    const requestId = request.requestId;
    run(
      allow ? "allow" : "deny",
      () => client.answer(id, requestId, allow),
      (result) => take(id, result)
    );
  };

  const canSend = current?.state === "idle" && busy === null && draft.trim() !== "";
  const whyNoSend =
    current === null
      ? null
      : current.state === "idle"
        ? null
        : current.state === "running"
          ? "The agent is working: a message can be sent when its reply is finished."
          : current.state === "waiting_approval"
            ? "The agent waits for an approval."
            : current.state === "suspended"
              ? "The session is suspended: resume it to send a message."
              : "The session has ended.";

  return (
    <section className="sessions-panel" aria-label="Agent sessions">
      <div className="sp-head">
        <h2>Sessions</h2>
        <label className="sp-provider" htmlFor="sp-start-backend">Provider
          <select id="sp-start-backend" aria-label="Session provider" value={backendChoice} onChange={(event) => setBackendChoice(event.target.value)} disabled={availableBackends === null || availableBackends.length === 0 || busy !== null}>
            <option value="">Choose provider</option>
            {availableBackends?.map((backend) => <option key={backend} value={backend}>{backend}</option>)}
          </select>
        </label>
        <button type="button" onClick={start} disabled={folder === "" || busy !== null || !availableBackends?.includes(backendChoice)} aria-describedby="sp-folder-note">
          {busy === "start" ? "Starting…" : "Start session"}
        </button>
      </div>
      {backendError ? <p className="sp-error" role="alert">Could not load providers: {backendError} <button type="button" onClick={() => setBackendTry((count) => count + 1)}>Retry</button></p> : null}
      <p id="sp-folder-note" className="sp-note">
        {folder === "" ? "Open a folder in Files first: a session starts in the folder that is open." : <>Starts {backendChoice || "the provider you choose"} in <code>{folder}</code></>}
      </p>

      {feedError !== null ? (
        <p className="sp-error" role="alert">
          {feedError}
        </p>
      ) : null}
      {listError !== null ? (
        <div className="sp-error-row">
          <p className="sp-error" role="alert">
            {listError}
          </p>
          <button type="button" onClick={refresh}>Retry</button>
        </div>
      ) : null}
      {suspended.length > 0 ? (
        <div className="sp-restart-banner" role="status" aria-label="Sessions to resume">
          <strong>{suspended.length === 1 ? "1 session was stopped when the app last closed." : `${suspended.length} sessions were stopped when the app last closed.`}</strong>
          <ul>
            {suspended.map((session) => (
              <li key={session.session_id}>
                <span title={session.cwd}>{session.backend} in {session.cwd}</span>
                <button type="button" onClick={() => resumeSession(session.session_id)} disabled={busy !== null} aria-label={`Resume ${session.backend} in ${session.cwd}`}>Resume</button>
              </li>
            ))}
          </ul>
        </div>
      ) : null}

      {sessions === null ? (
        listError === null ? (
          <Skeleton label="Reading the sessions…" />
        ) : null
      ) : sessions.length === 0 ? (
        <p className="sp-note" role="status">No session yet.</p>
      ) : (
        <ul className="sp-list" aria-label="Sessions">
          {sessions.map((session) => (
            <li key={session.session_id}>
              <button type="button" className="sp-session" aria-pressed={session.session_id === selected} onClick={() => select(session.session_id)}>
                <span className={`sp-state sp-state-${session.state}`}>{STATE_WORDS[session.state]}</span>
                <span className="sp-folder" title={session.cwd}>{session.cwd}</span>
                <span className="sp-backend" title={session.model ?? undefined}>{session.backend}</span>
              </button>
            </li>
          ))}
        </ul>
      )}

      {actionError !== null ? (
        <p className="sp-error" role="alert">
          {actionError}
          {/not signed in|sign in with/i.test(actionError) ? <span className="sp-error-hint"> Sign in, then start the session again.</span> : null}
        </p>
      ) : null}

      {current === null ? (
        <>
          {selected === null && sessions !== null && sessions.length > 0 ? <p className="sp-note">Choose a session to read its chat.</p> : null}
          {draft ? <p className="sp-note" role="status">Your draft is saved here. Start or choose a session to review and send it.</p> : null}
          {draft && selected === null ? <form className="sp-compose" onSubmit={dispatch}>
            <label htmlFor="sp-new-message">Review message</label>
            <textarea id="sp-new-message" value={draft} rows={3} onChange={(event) => setDraft(event.target.value)} />
            <label htmlFor="sp-new-backend">Provider</label>
            <select id="sp-new-backend" value={backendChoice} onChange={(event) => setBackendChoice(event.target.value)} disabled={availableBackends === null || availableBackends.length === 0}>
              <option value="">Choose provider</option>
              {availableBackends?.map((backend) => <option key={backend} value={backend}>{backend}</option>)}
            </select>
            {backendError ? <p className="sp-error" role="alert">Could not load providers: {backendError} <button type="button" onClick={() => setBackendTry((count) => count + 1)}>Retry</button></p> : null}
            {availableBackends?.length === 0 ? <p className="sp-note">No session provider is available.</p> : null}
            {dispatchUncertain ? <p className="sp-note">A session may have started. Choose it from the session list before sending again.</p> : null}
            <div className="sp-compose-foot">
              <span className="sp-note">Starts a new session and sends this message when you press the button.</span>
              <button type="submit" disabled={!draft.trim() || !folder || !availableBackends?.includes(backendChoice) || busy !== null || dispatchUncertain}>{busy === "dispatch" ? "Starting…" : "Start and send"}</button>
            </div>
          </form> : null}
        </>
      ) : (
        <div className="sp-chat">
          <div className="sp-chat-head">
            <strong>
              {STATE_WORDS[current.state]} · {current.backend}
            </strong>
            <span className="sp-actions">
              <button type="button" onClick={() => act("interrupt")} disabled={busy !== null || (current.state !== "running" && current.state !== "waiting_approval")}>
                Interrupt
              </button>
              <button type="button" onClick={() => act("resume")} disabled={busy !== null || current.state !== "suspended"}>
                Resume
              </button>
              <button type="button" onClick={() => act("end")} disabled={busy !== null || current.state === "ended"}>
                End
              </button>
            </span>
          </div>
          {current.state === "waiting_approval" ? (
            request !== null ? (
              <div className="sp-approval" role="group" aria-label="Approval">
                <div className="sp-approval-body">
                  <p className="sp-approval-text">
                    The agent asks to use <code>{request.tool}</code> and waits for your answer.{" "}
                    {connectionOf(request.tool) === null
                      ? "It counts for this request only."
                      : `If this is the agent's first call to ${connectionOf(request.tool)}, your Allow is remembered for this agent and ${connectionOf(request.tool)}: the first-call question is not asked again for any of its tools.`}
                  </p>
                  {request.detail ? (
                    <pre className="sp-approval-detail" aria-label="Tool arguments">
                      {request.detail}
                    </pre>
                  ) : null}
                </div>
                <span className="sp-actions">
                  <button type="button" className="sp-allow" onClick={() => answer(true)} disabled={busy !== null}>
                    Allow
                  </button>
                  <button type="button" onClick={() => answer(false)} disabled={busy !== null}>
                    Deny
                  </button>
                </span>
              </div>
            ) : (
              <p className="sp-waiting" role="status">
                The agent waits for an approval, but no open request has been read from its log yet. Interrupting ends the turn.
              </p>
            )
          ) : null}
          <div
            className="sp-log"
            ref={logRef}
            role="log"
            aria-label="Chat"
            aria-live="polite"
            tabIndex={0}
            onScroll={(event) => {
              const el = event.currentTarget;
              pinnedToBottom.current = el.scrollHeight - el.scrollTop - el.clientHeight < 48;
            }}
          >
            {items.length === 0 ? <p className="sp-note">Nothing yet.</p> : null}
            {items.map((item) =>
              item.kind === "notice" ? (
                <p key={item.seq} className={`sp-notice sp-notice-${item.tone}`}>
                  {item.text}
                </p>
              ) : (
                <div key={item.seq} className={`sp-bubble ${item.kind === "agent" ? "sp-agent" : "sp-owner"}`}>
                  <span className="sp-who">{item.kind === "agent" ? "Agent" : item.who === "owner" ? "You" : item.who}</span>
                  {item.kind === "agent" ? <Markdown text={item.text} /> : <p>{item.text}</p>}
                </div>
              )
            )}
          </div>
          <form className="sp-compose" onSubmit={send}>
            <label htmlFor="sp-message">Message</label>
            <textarea
              id="sp-message"
              value={draft}
              rows={3}
              placeholder="Enter to send · Shift+Enter for new line"
              onChange={(e) => setDraft(e.target.value)}
              onKeyDown={onComposeKeyDown}
              disabled={current.state !== "idle"}
            />
            <div className="sp-compose-foot">
              <span className="sp-note">{whyNoSend}</span>
              <button type="submit" disabled={!canSend}>
                {busy === "send" ? "Sending…" : "Send"}
              </button>
            </div>
          </form>
        </div>
      )}
    </section>
  );
}
