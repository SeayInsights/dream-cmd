import { signInState, type SignInReport } from "./tauriProfiles";
import { Button } from "../../ui";

export interface ProviderHealthProps {
  id: string;
  label?: string;
  /** What the provider's CLI last reported. Absent while it is being read, or when nothing can read it. */
  report?: SignInReport;
  pending?: boolean;
  /** Absent: no Sign in button. */
  onSignIn?: () => void;
  /** Where the agent form and the connections page send a sign-in: the profile dialog, the one place that does it. */
  onOpenProfile?: () => void;
  disabled?: boolean;
}

/** One word for the chip: ready, not signed in, not installed, or checking. Never a colour alone. */
export const healthWord = (report: SignInReport | undefined): "ready" | "not signed in" | "not installed" | "checking" =>
  !report ? "checking" : !report.installed ? "not installed" : report.signed_in ? "ready" : "not signed in";

/** The one place a provider's state and its Sign in button are drawn: the welcome checklist and the agent form both use it. */
export function ProviderHealth({ id, label = id, report, pending, onSignIn, onOpenProfile, disabled }: ProviderHealthProps) {
  const word = healthWord(report);
  return (
    <span className="provider-health">
      <strong>{label}</strong>
      <span className={`ph-chip ph-${word.replace(" ", "-")}`} title={signInState(report)}>{word}</span>
      {onSignIn && word !== "ready" && word !== "not installed" ? <Button disabled={disabled || pending} onClick={onSignIn}>{pending ? "Waiting for sign-in…" : `Sign in to ${label}`}</Button> : null}
      {onOpenProfile && word === "not signed in" ? <Button onClick={onOpenProfile}>Sign in from your profile</Button> : null}
      {word === "not installed" ? <span className="ph-hint">Install the {label} CLI, then reopen this.</span> : null}
    </span>
  );
}
