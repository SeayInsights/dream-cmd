import { useEffect, useState } from "react";
import { signInState, tauriProfilesClient, type ProfilesClient, type SignInReport } from "../AgentsPanel/tauriProfiles";
import "./OnboardingDialog.css";

export const ONBOARDED_KEY = "dream-command.onboarded";

export interface OnboardingDialogProps {
  profiles?: ProfilesClient;
  onOpenAgents?: () => void;
  onDismiss: () => void;
}

const PROVIDERS = ["claude", "codex", "grok", "antigravity"] as const;

export function OnboardingDialog({
  profiles = tauriProfilesClient,
  onOpenAgents,
  onDismiss,
}: OnboardingDialogProps) {
  const [reports, setReports] = useState<Record<string, SignInReport> | null>(null);
  const [error, setError] = useState<string | null>(null);

  useEffect(() => {
    let alive = true;
    const read = profiles.signInRead;
    if (!read) {
      setReports({});
      return;
    }
    Promise.all(PROVIDERS.map(async (id) => [id, await read(id)] as const)).then(
      (entries) => {
        if (alive) setReports(Object.fromEntries(entries));
      },
      (err) => {
        if (alive) setError(err instanceof Error ? err.message : String(err));
      }
    );
    return () => {
      alive = false;
    };
  }, [profiles]);

  const finish = () => {
    try {
      window.localStorage?.setItem(ONBOARDED_KEY, "1");
    } catch {
      // ignore storage errors
    }
    onDismiss();
  };

  return (
    <div className="onboarding-backdrop" role="dialog" aria-modal="true" aria-labelledby="onboarding-title">
      <div className="onboarding-dialog">
        <h2 id="onboarding-title">Welcome to Dream Command</h2>
        <p className="ob-lead">
          Dream Command runs local coding agents on your computer. Detected CLI providers for your active profile:
        </p>

        {error ? <p className="ob-error" role="alert">Could not detect providers: {error}</p> : null}
        {!reports && !error ? <p className="ob-muted">Detecting installed CLI tools…</p> : null}

        {reports ? (
          <ul className="ob-list">
            {PROVIDERS.map((id) => (
              <li key={id} className="ob-item">
                <strong>{id}</strong>
                <span>{signInState(reports[id])}</span>
              </li>
            ))}
          </ul>
        ) : null}

        <div className="ob-actions">
          {onOpenAgents ? (
            <button
              type="button"
              onClick={() => {
                finish();
                onOpenAgents();
              }}
            >
              Configure agents
            </button>
          ) : null}
          <button type="button" className="ob-primary" onClick={finish}>
            Get started
          </button>
        </div>
      </div>
    </div>
  );
}
