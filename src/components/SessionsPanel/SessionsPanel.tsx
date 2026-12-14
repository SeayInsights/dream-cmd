import { useCallback, useEffect, useRef, useState, type FormEvent } from "react";
import "./SessionsPanel.css";
import { SessionCallError, type SessionEvent, type SessionsClient, type SessionSummary } from "./sessions";
import { tauriSessionsClient } from "./tauriSessions";
import { contiguousThrough, mergeEvents, STATE_WORDS, transcript } from "./transcript";

export interface SessionsPanelProps {
  /** Defaults to the Rust commands. Tests pass a stand-in. */
  client?: SessionsClient;
  /** The folder open in the workspace, where a new session starts. Empty: none is open. */
  folder: string;
}

const words = (error: unknown) => (error instanceof SessionCallError ? `${error.message} (${error.code})` : error instanceof Error ? error.message : String(error));

/**
 * The agent sessions of the supervisor: the list, a button that starts a Claude session in the open folder, and the chat of the
 * one that is selected, with the reply as it arrives. Everything on screen is what the supervisor's log holds: the state is the
 * one the list call returns, the chat is the events, and a refusal is shown in the supervisor's own words. Answering a request
 * for an approval is not here yet (work order 8aeb4465): a session that waits for one says so, and can be interrupted.
 */
export function SessionsPanel({ client = tauriSessionsClient, folder }: SessionsPanelProps) {
  const [sessions, setSessions] = useState<SessionSummary[] | null>(null);
  const [listError, setListError] = useState<string | null>(null);
  // kept apart from the list's: a list that was read well does not mean the feed works
  const [feedError, setFeedError] = useState<string | null>(null);
  const [events, setEvents] = useState<Record<string, SessionEvent[]>>({});
  const [selected, setSelected] = useState<string | null>(null);
  const [draft, setDraft] = useState("");
  const [busy, setBusy] = useState<string | null>(null);
  const [actionError, setActionError] = useState<string | null>(null);

  // What the live feed handler needs to read without being made again each time.
  const eventsRef = useRef(events);
  eventsRef.current = events;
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
      refresh();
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

  const run = <R,>(what: string, call: () => Promise<R>, then: (result: R) => void) => {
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
        refresh();
      }
    );
  };

  const start = () =>
    run(
      "start",
      () => client.start(folder),
      (result) => {
        take(result.session_id, result.events);
        setSelected(result.session_id);
        // what the feed brought while the start was being answered was not kept (the session was not known yet): the log has it
        load(result.session_id);
      }
    );

  const current = sessions?.find((session) => session.session_id === selected) ?? null;
  const items = selected === null ? [] : transcript(events[selected] ?? []);
  const pending = selected === null ? null : [...(events[selected] ?? [])].reverse().find((event) => event.kind.type === "approval_requested")?.kind;

  const send = (event: FormEvent) => {
    event.preventDefault();
    const text = draft.trim();
    if (selected === null || text === "" || current?.state !== "idle") return;
    const id = selected;
    run(
      "send",
      () => client.send(id, text),
      (result) => {
        take(id, result);
        setDraft("");
      }
    );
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
        <button type="button" onClick={start} disabled={folder === "" || busy !== null} aria-describedby="sp-folder-note">
          {busy === "start" ? "Starting…" : "Start a Claude session"}
        </button>
      </div>
      <p id="sp-folder-note" className="sp-note">
        {folder === "" ? "Open a folder in Files first: a session starts in the folder that is open." : <>Starts in <code>{folder}</code></>}
      </p>

      {feedError !== null ? (
        <p className="sp-error" role="alert">
          {feedError}
        </p>
      ) : null}
      {listError !== null ? (
        <p className="sp-error" role="alert">
          {listError}
        </p>
      ) : null}

      {sessions === null ? (
        listError === null ? (
          <p className="sp-note" role="status">Reading the sessions…</p>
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
                <span className="sp-backend">{session.backend}</span>
              </button>
            </li>
          ))}
        </ul>
      )}

      {actionError !== null ? (
        <p className="sp-error" role="alert">
          {actionError}
        </p>
      ) : null}

      {current === null ? (
        selected === null && sessions !== null && sessions.length > 0 ? <p className="sp-note">Choose a session to read its chat.</p> : null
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
            <p className="sp-waiting" role="status">
              The agent asks to use {pending?.type === "approval_requested" ? pending.tool : "a tool"} and waits. Answering is not in this panel yet; interrupting ends the turn.
            </p>
          ) : null}
          <div className="sp-log" role="log" aria-label="Chat" aria-live="polite" tabIndex={0}>
            {items.length === 0 ? <p className="sp-note">Nothing yet.</p> : null}
            {items.map((item) =>
              item.kind === "notice" ? (
                <p key={item.seq} className={`sp-notice sp-notice-${item.tone}`}>
                  {item.text}
                </p>
              ) : (
                <div key={item.seq} className={`sp-bubble ${item.kind === "agent" ? "sp-agent" : "sp-owner"}`}>
                  <span className="sp-who">{item.kind === "agent" ? "Agent" : item.who === "owner" ? "You" : item.who}</span>
                  <p>{item.text}</p>
                </div>
              )
            )}
          </div>
          <form className="sp-compose" onSubmit={send}>
            <label htmlFor="sp-message">Message</label>
            <textarea id="sp-message" value={draft} rows={3} onChange={(e) => setDraft(e.target.value)} disabled={current.state !== "idle"} />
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
