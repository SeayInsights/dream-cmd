import { useCallback, useEffect, useRef, useState } from "react";
import { isSignInReport, type ProfilesClient, type SignInReport } from "./tauriProfiles";

/**
 * The sign-in state of provider CLIs and the Sign in action, in one place: the account dialog, the connections page, the
 * welcome checklist and the agent form all show it, and used to keep a copy each. Reads the state when it mounts and when the
 * active profile changes, and while a sign-in is pending polls until the CLI says it is done.
 */
export function useSignIn(api: ProfilesClient | null | undefined, tools: readonly string[], reader: "status" | "read" = "status") {
  const [status, setStatus] = useState<Record<string, SignInReport>>({});
  const [note, setNote] = useState<string | null>(null);
  /** Whose text `note` is: the link and the code box belong to this tool's sign-in. */
  const [noteTool, setNoteTool] = useState<string | null>(null);
  const [pending, setPending] = useState<string | null>(null);
  const alive = useRef(true);
  /** Counts the sign-in actions, so a read that was already on its way when one finished does not overwrite its result. */
  const turn = useRef(0);
  const toolKey = tools.join(",");
  const refreshAgain = useRef<() => void>(() => {});

  useEffect(() => {
    alive.current = true;
    return () => { alive.current = false; };
  }, []);

  const refresh = useCallback(() => {
    const read = reader === "read" ? api?.signInRead ?? api?.toolStatus : api?.toolStatus ?? api?.signInRead;
    if (!read) return;
    const asked = turn.current;
    void Promise.all(toolKey.split(",").filter(Boolean).map(async (id) => [id, await read(id)] as const)).then(
      // a read that began before a sign-in action finished is older than that action's result (the slow checks, such as the
      // GitHub CLI's, can end after a quick sign-in): it is dropped and the read is made again
      (rows) => {
        if (!alive.current) return;
        if (asked === turn.current) setStatus(Object.fromEntries(rows));
        else refreshAgain.current();
      },
      () => { /* a missing status leaves the last mark */ }
    );
  }, [api, toolKey, reader]);

  refreshAgain.current = refresh;
  useEffect(() => {
    refresh();
    window.addEventListener("dream-command-profile", refresh);
    return () => window.removeEventListener("dream-command-profile", refresh);
  }, [refresh]);

  useEffect(() => {
    if (!pending || !api?.signInRead) return;
    const tool = pending;
    const read = api.signInRead;
    let active = true;
    let polls = 0;
    let timer = 0;
    const tick = () => {
      const asked = turn.current;
      void read(tool).then((report) => {
        if (!active || !alive.current) return;
        if (asked !== turn.current) { timer = window.setTimeout(tick, 1000); return; } // an action finished meanwhile: ask again
        setNote(report.message);
        setNoteTool(tool);
        setStatus((held) => ({ ...held, [tool]: report }));
        if (!report.pending || polls >= 300) {
          setPending(null);
          return;
        }
        polls += 1;
        timer = window.setTimeout(tick, 1000);
      }, () => { if (active) setPending(null); });
    };
    timer = window.setTimeout(tick, 1000);
    return () => { active = false; window.clearTimeout(timer); };
  }, [api, pending]);

  /** Starts the CLI's own sign-in for `id`. Errors reach the caller, who owns busy and error state. */
  const signIn = useCallback(async (id: string, label: string) => {
    turn.current += 1;
    const report = await api?.signIn(id);
    if (!alive.current) return;
    if (isSignInReport(report)) {
      setNote(report.message);
      setNoteTool(id);
      setStatus((held) => ({ ...held, [id]: report }));
      setPending(report.pending ? id : null);
    } else {
      setNote(`${label} sign-in ran inside Dream Command.`);
    }
  }, [api]);

  const clearNote = useCallback(() => setNote(null), []);

  /** Opens the link the running sign-in printed. Errors reach the caller. */
  const openLink = useCallback(async (id: string) => { await api?.signInOpen?.(id); }, [api]);

  /** Gives the running sign-in the code the browser showed, and shows what it printed next. */
  const submitCode = useCallback(async (id: string, code: string) => {
    turn.current += 1;
    const report = await api?.signInSubmit?.(id, code);
    turn.current += 1;
    if (!alive.current || !report) return;
    setNote(report.message);
    setNoteTool(id);
    setStatus((held) => ({ ...held, [id]: report }));
    setPending(report.pending ? id : null);
  }, [api]);

  const canOpenLink = Boolean(api?.signInOpen);
  const canSubmitCode = Boolean(api?.signInSubmit);
  return { status, note, noteTool, pending, signIn, refresh, clearNote, openLink, submitCode, canOpenLink, canSubmitCode };
}
