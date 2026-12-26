import { useEffect, useRef, useState, type FormEvent } from "react";
import { createPortal } from "react-dom";
import { defaultProfilesClient, isSignInReport, signInState, type AccountProfileList, type ProfilesClient, type SignInReport, type ToolStatus } from "../AgentsPanel/tauriProfiles";
import { SessionCallError } from "../SessionsPanel/sessions";
import "./AccountDialog.css";

export interface AccountDialogProps {
  /** Tests pass a stand-in. The desktop app is used when this is omitted. */
  profiles?: ProfilesClient;
  onClose: () => void;
}

type Page = "profile" | "signin" | "vaults";

const SIGN_IN = [
  ["grok", "Grok"],
  ["codex", "Codex"],
  ["claude", "Claude"],
  ["github", "GitHub"],
  ["1password", "1Password"],
  ["antigravity", "Antigravity"]
] as const;

const words = (error: unknown) => (error instanceof SessionCallError ? `${error.message} (${error.code})` : error instanceof Error ? error.message : String(error));

/** The account window: one profile's CLI logins and the vault tokens those connections can point at. */
export function AccountDialog({ profiles, onClose }: AccountDialogProps) {
  const holder = useRef<ProfilesClient | null>(profiles ?? null);
  if (profiles) holder.current = profiles;
  else holder.current ??= defaultProfilesClient();
  const api = holder.current;

  const dialogRef = useRef<HTMLDivElement>(null);
  const [page, setPage] = useState<Page>("profile");
  const [accounts, setAccounts] = useState<AccountProfileList | null>(null);
  const [accountError, setAccountError] = useState<string | null>(null);
  const [profileName, setProfileName] = useState("");
  const [github, setGithub] = useState<ToolStatus | null>(null);
  const [signInNote, setSignInNote] = useState<string | null>(null);
  const [signInStatus, setSignInStatus] = useState<Record<string, SignInReport>>({});
  const [pendingSignIn, setPendingSignIn] = useState<string | null>(null);
  const [version, setVersion] = useState(0);
  const [bwsToken, setBwsToken] = useState("");
  const [opToken, setOpToken] = useState("");
  const [vaultNote, setVaultNote] = useState<string | null>(null);

  useEffect(() => {
    dialogRef.current?.focus();
    const onKey = (event: KeyboardEvent) => {
      if (event.key === "Escape") onClose();
    };
    window.addEventListener("keydown", onKey);
    return () => window.removeEventListener("keydown", onKey);
  }, [onClose]);

  useEffect(() => {
    let stale = false;
    api.list().then(
      (list) => {
        if (!stale) setAccounts(list);
      },
      (error) => {
        if (!stale) setAccountError(words(error));
      }
    );
    if (api.toolStatus) {
      const status = api.toolStatus;
      void Promise.all(SIGN_IN.map(async ([id]) => [id, await status(id)] as const)).then(
        (rows) => { if (!stale) setSignInStatus(Object.fromEntries(rows)); },
        () => { /* the buttons keep the last mark */ }
      );
    }
    api.githubStatus().then(
      (status) => {
        if (!stale) setGithub(status);
      },
      (error) => {
        if (!stale) {
          setGithub(null);
          setAccountError(words(error));
        }
      }
    );
    return () => {
      stale = true;
    };
  }, [api, version]);

  useEffect(() => {
    if (!pendingSignIn || !api.signInRead) return;
    const tool = pendingSignIn;
    const read = api.signInRead;
    let active = true;
    let polls = 0;
    let timer = 0;
    const tick = () => {
      void read(tool).then((report) => {
        if (!active) return;
        setSignInNote(report.message);
        setSignInStatus((held) => ({ ...held, [tool]: report }));
        if (!report.pending || polls >= 120) {
          setPendingSignIn(null);
          return;
        }
        polls += 1;
        timer = window.setTimeout(tick, 1000);
      }, () => { if (active) setPendingSignIn(null); });
    };
    timer = window.setTimeout(tick, 1000);
    return () => { active = false; window.clearTimeout(timer); };
  }, [api, pendingSignIn]);

  const accountRun = async (work: () => Promise<void>) => {
    setAccountError(null);
    try {
      await work();
      setVersion((current) => current + 1);
      window.dispatchEvent(new Event("dream-command-profile"));
    } catch (error) {
      setAccountError(words(error));
    }
  };

  const githubLine = github === null ? "GitHub CLI has not been checked." : github.signed_in ? `GitHub CLI: signed in as ${github.account ?? "an account"}` : "GitHub CLI: not signed in";

  const submitCreate = (event: FormEvent) => {
    event.preventDefault();
    const name = profileName;
    void accountRun(async () => {
      await api.create(name);
      setProfileName("");
    });
  };

  const submitBws = (event: FormEvent) => {
    event.preventDefault();
    const value = bwsToken;
    void accountRun(async () => {
      if (value === "") throw new Error("The token was empty.");
      await api.saveToken("bws-access-token", value);
      setBwsToken("");
      setVaultNote("Bitwarden token is held for this session only. It is not written to the keychain. Unlock secrets in Connections, then choose Bitwarden and give the secret id.");
    });
  };

  const submitOp = (event: FormEvent) => {
    event.preventDefault();
    const value = opToken;
    void accountRun(async () => {
      if (value === "") throw new Error("The token was empty.");
      await api.saveToken("op-service-account-token", value);
      setOpToken("");
      setVaultNote("1Password service-account token is held for this session only. It is not written to the keychain. Unlock secrets in Connections, then choose 1Password and name the vault, item, and field.");
    });
  };

  return createPortal(
    <div
      className="account-overlay"
      onMouseDown={(event) => {
        if (event.target === event.currentTarget) onClose();
      }}
    >
      <div ref={dialogRef} className="account-dialog" role="dialog" aria-modal="true" aria-label="Account" tabIndex={-1}>
        <div className="account-head">
          <h2>Account</h2>
          <button type="button" aria-label="Close account" onClick={onClose}>
            Close
          </button>
        </div>
        <div className="account-pages" role="tablist" aria-label="Account pages">
          <button type="button" role="tab" aria-selected={page === "profile"} onClick={() => setPage("profile")}>
            Profile
          </button>
          <button type="button" role="tab" aria-selected={page === "signin"} onClick={() => setPage("signin")}>
            Sign-in
          </button>
          <button type="button" role="tab" aria-selected={page === "vaults"} onClick={() => setPage("vaults")}>
            Vaults
          </button>
        </div>

        {page === "profile" ? (
          <section className="account-page" aria-label="Account profiles">
            <p className="account-note">Each profile keeps its own Grok, Codex, Claude, GitHub, 1Password, and Antigravity logins, and its own connection secrets. This computer keeps the Grok, Codex, Claude, GitHub, and 1Password logins you already have. Antigravity uses the selected profile&apos;s own folder, including for This computer, and does not use the Gemini login already on this computer. A gate profile on an agent is separate: it only decides what a session is allowed to do.</p>
            <label className="account-field" htmlFor="account-profile">
              Account profile
              <select
                id="account-profile"
                value={accounts?.active ?? ""}
                onChange={(event) => {
                  const id = event.target.value;
                  void accountRun(async () => {
                    await api.select(id);
                    setSignInNote(null);
                  });
                }}
              >
                {(accounts?.profiles ?? []).map((profile) => (
                  <option key={profile.id} value={profile.id}>
                    {profile.name}
                  </option>
                ))}
              </select>
            </label>
            <form className="account-field" onSubmit={submitCreate}>
              <label htmlFor="account-name">New profile name</label>
              <span className="account-inline">
                <input id="account-name" value={profileName} onChange={(event) => setProfileName(event.target.value)} autoComplete="off" />
                <button type="submit">Create profile</button>
              </span>
            </form>
          </section>
        ) : null}

        {page === "signin" ? (
          <section className="account-page" aria-label="CLI sign-in">
            <p className="account-note">Each app shows whether it is already signed in. Sign-in stays in this window. A code, a link, or an error is shown here. The login stays in this profile&apos;s own folder. A token is not copied into Dream Command. Antigravity writes its login into this profile&apos;s folder.</p>
            <div className="account-row">
              {SIGN_IN.map(([id, label]) => (
                <span key={id} className="account-inline">
                  <button type="button" disabled={pendingSignIn === id} onClick={() => void accountRun(async () => {
                    const report = await api.signIn(id);
                    if (isSignInReport(report)) {
                      setSignInNote(report.message);
                      setSignInStatus((held) => ({ ...held, [id]: report }));
                      setPendingSignIn(report.pending ? id : null);
                    } else {
                      setSignInNote(`${label} sign-in ran inside Dream Command.`);
                    }
                  })}>Sign in to {label}</button>
                  {api.toolStatus ? <span>{signInState(signInStatus[id])}</span> : null}
                </span>
              ))}
            </div>
            <p className="account-note">{githubLine}</p>
            {signInNote !== null ? <p className="account-note account-signin-output">{signInNote}</p> : null}
          </section>
        ) : null}

        {page === "vaults" ? (
          <section className="account-page" aria-label="Vault setup">
            <p className="account-note">The Bitwarden token is the Secrets Manager machine-account access token. The 1Password token is the service-account token (it starts with ops_). Each is held in memory for this session and is not written to the keychain. Neither is shown again. Unlock secrets in Connections before a session can use them. Connections then point at bitwarden:SECRET_ID or op:vault/item/field.</p>
            <form className="account-field" onSubmit={submitBws}>
              <label htmlFor="account-bws">Bitwarden machine-account token</label>
              <span className="account-inline">
                <input id="account-bws" type="password" value={bwsToken} onChange={(event) => setBwsToken(event.target.value)} autoComplete="new-password" />
                <button type="submit">Save Bitwarden token</button>
              </span>
            </form>
            <form className="account-field" onSubmit={submitOp}>
              <label htmlFor="account-op">1Password service-account token</label>
              <span className="account-inline">
                <input id="account-op" type="password" value={opToken} onChange={(event) => setOpToken(event.target.value)} autoComplete="new-password" />
                <button type="submit">Save 1Password token</button>
              </span>
            </form>
            {vaultNote !== null ? <p className="account-note">{vaultNote}</p> : null}
          </section>
        ) : null}

        {accountError !== null ? (
          <p className="account-error" role="alert">
            {accountError}
          </p>
        ) : null}
      </div>
    </div>,
    document.body
  );
}
