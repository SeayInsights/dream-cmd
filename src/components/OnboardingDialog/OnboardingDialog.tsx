import { useEffect, useRef } from "react";
import { defaultProfilesClient, type ProfilesClient } from "../AgentsPanel/tauriProfiles";
import { ProviderHealth } from "../AgentsPanel/ProviderHealth";
import { useSignIn } from "../AgentsPanel/useSignIn";
import "./OnboardingDialog.css";

export const ONBOARDED_KEY = "dream-command.onboarded";

export interface OnboardingDialogProps {
  profiles?: ProfilesClient;
  /** The folder that is open, if any: the second step is done when there is one. */
  folder?: string;
  onOpenAgents?: () => void;
  /** Show the Files page, where a folder is chosen with Browse. */
  onOpenFiles?: () => void;
  /** Show the chat. */
  onOpenChat?: () => void;
  onDismiss: () => void;
}

const PROVIDERS = [["claude", "Claude"], ["codex", "Codex"], ["grok", "Grok"], ["antigravity", "Antigravity"]] as const;

/** The three things an agent needs before it can work, each marked done when it is, with the button that does it. */
export function OnboardingDialog({ profiles, folder = "", onOpenAgents, onOpenFiles, onOpenChat, onDismiss }: OnboardingDialogProps) {
  const holder = useRef<ProfilesClient | null>(profiles ?? null);
  if (profiles) holder.current = profiles;
  else holder.current ??= defaultProfilesClient();
  const dialogRef = useRef<HTMLDivElement>(null);
  const signIn = useSignIn(holder.current, PROVIDERS.map(([id]) => id), "read");
  const checked = PROVIDERS.some(([id]) => signIn.status[id] !== undefined);
  const signedIn = PROVIDERS.some(([id]) => signIn.status[id]?.signed_in);
  const hasFolder = folder.trim() !== "";

  const finish = () => {
    try {
      window.localStorage?.setItem(ONBOARDED_KEY, "1");
    } catch {
      // ignore storage errors
    }
    onDismiss();
  };
  const finishWith = (then?: () => void) => () => { finish(); then?.(); };

  useEffect(() => {
    dialogRef.current?.focus();
    const onKey = (event: KeyboardEvent) => { if (event.key === "Escape") finish(); };
    window.addEventListener("keydown", onKey);
    return () => window.removeEventListener("keydown", onKey);
  });

  const mark = (done: boolean) => <span className={`ob-mark ${done ? "ob-done" : ""}`} aria-hidden="true">{done ? "✓" : "○"}</span>;

  return (
    <div className="onboarding-backdrop" role="dialog" aria-modal="true" aria-labelledby="onboarding-title">
      <div className="onboarding-dialog" ref={dialogRef} tabIndex={-1}>
        <h2 id="onboarding-title">Welcome to Dream Command</h2>
        <p className="ob-lead">Dream Command runs coding agents on your computer. Three steps, in any order:</p>
        <ol className="ob-steps">
          <li>
            <h3>{mark(signedIn)} Sign in to one provider {signedIn ? <span className="ob-sr">(done)</span> : null}</h3>
            {!checked ? <p className="ob-muted">Detecting installed CLI tools…</p> : null}
            <ul className="ob-list">
              {PROVIDERS.map(([id, label]) => (
                <li key={id} className="ob-item">
                  <ProviderHealth id={id} label={label} report={signIn.status[id]} pending={signIn.pending === id} onSignIn={() => { void signIn.signIn(id, label).catch(() => undefined); }} />
                </li>
              ))}
            </ul>
            {signIn.note ? <p className="ob-muted" role="status">{signIn.note}</p> : null}
          </li>
          <li>
            <h3>{mark(hasFolder)} Choose a project folder {hasFolder ? <span className="ob-sr">(done)</span> : null}</h3>
            <p className="ob-muted">{hasFolder ? folder : "Agents work in a folder. Use Browse on the Files page."}</p>
            {onOpenFiles && !hasFolder ? <button type="button" onClick={finishWith(onOpenFiles)}>Choose a folder</button> : null}
          </li>
          <li>
            <h3>{mark(false)} Start a chat or create an agent</h3>
            <div className="ob-actions">
              {onOpenChat ? <button type="button" onClick={finishWith(onOpenChat)}>Start a chat</button> : null}
              {onOpenAgents ? <button type="button" onClick={finishWith(onOpenAgents)}>Create an agent</button> : null}
            </div>
          </li>
        </ol>
        <p className="ob-muted">You can open this again from Setup guide in the top bar.</p>
        <div className="ob-actions">
          <button type="button" className="ob-primary" onClick={finish}>{signedIn ? "Get started" : "Skip for now"}</button>
        </div>
      </div>
    </div>
  );
}
