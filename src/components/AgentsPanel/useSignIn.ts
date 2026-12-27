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
  const [pending, setPending] = useState<string | null>(null);
  const alive = useRef(true);
  const toolKey = tools.join(",");

  useEffect(() => {
    alive.current = true;
    return () => { alive.current = false; };
  }, []);

  const refresh = useCallback(() => {
    const read = reader === "read" ? api?.signInRead ?? api?.toolStatus : api?.toolStatus ?? api?.signInRead;
    if (!read) return;
    void Promise.all(toolKey.split(",").filter(Boolean).map(async (id) => [id, await read(id)] as const)).then(
      (rows) => { if (alive.current) setStatus(Object.fromEntries(rows)); },
      () => { /* a missing status leaves the last mark */ }
    );
  }, [api, toolKey, reader]);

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
      void read(tool).then((report) => {
        if (!active || !alive.current) return;
        setNote(report.message);
        setStatus((held) => ({ ...held, [tool]: report }));
        if (!report.pending || polls >= 120) {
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
    const report = await api?.signIn(id);
    if (!alive.current) return;
    if (isSignInReport(report)) {
      setNote(report.message);
      setStatus((held) => ({ ...held, [id]: report }));
      setPending(report.pending ? id : null);
    } else {
      setNote(`${label} sign-in ran inside Dream Command.`);
    }
  }, [api]);

  const clearNote = useCallback(() => setNote(null), []);
  return { status, note, pending, signIn, refresh, clearNote };
}
