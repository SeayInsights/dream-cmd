import { useEffect, useRef, useState, type FormEvent } from "react";
import { createPortal } from "react-dom";
import { defaultProfilesClient, type AccountProfileList, type ProfilesClient, type ToolStatus } from "../AgentsPanel/tauriProfiles";
import { SessionCallError } from "../SessionsPanel/sessions";
import "./AccountDialog.css";

export interface AccountDialogProps {
  /** Tests pass a stand-in. The desktop app is used when this is omitted. */
  profiles?: ProfilesClient;
  onClose: () => void;
}

type Page = "profile" | "signin" | "vaults";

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
            <p className="account-note">Each profile keeps its own Grok, Codex, Claude, GitHub, and 1Password logins, and its own connection secrets. This computer keeps the logins you already have. Antigravity still uses this computer&apos;s login. A gate profile on an agent is separate: it only decides what a session is allowed to do.</p>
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
            <p className="account-note">Sign-in opens a console titled Dream Command sign-in. Finish there. The login stays in this profile&apos;s own folder. A token is not copied into Dream Command.</p>
            <div className="account-row">
              <button type="button" onClick={() => void accountRun(async () => { await api.signIn("grok"); setSignInNote("A console opened for Grok. Finish sign-in there, then look again."); })}>Sign in to Grok</button>
              <button type="button" onClick={() => void accountRun(async () => { await api.signIn("codex"); setSignInNote("A console opened for Codex. Finish sign-in there, then look again."); })}>Sign in to Codex</button>
              <button type="button" onClick={() => void accountRun(async () => { await api.signIn("claude"); setSignInNote("A console opened for Claude. Finish sign-in there, then look again."); })}>Sign in to Claude</button>
              <button type="button" onClick={() => void accountRun(async () => { await api.signIn("github"); setSignInNote("A console opened for GitHub. Finish sign-in there, then look again."); })}>Sign in to GitHub</button>
              <button type="button" onClick={() => void accountRun(async () => { await api.signIn("1password"); setSignInNote("A console opened for 1Password. Finish sign-in there. That login is separate from a service-account token."); })}>Sign in to 1Password</button>
            </div>
            <p className="account-note">{githubLine}</p>
            {signInNote !== null ? <p className="account-note">{signInNote}</p> : null}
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
