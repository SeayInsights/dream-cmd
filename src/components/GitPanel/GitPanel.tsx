import { useCallback, useEffect, useRef, useState } from "react";
import { RefreshCw } from "lucide-react";
import "./GitPanel.css";
import { Diff } from "./Diff";
import type { DiffArea, GitClient, GitDiff, GitFile, GitStatus } from "./gitClient";
import { GitActions } from "./GitActions";
import { Notices } from "./Notices";
import { WorktreeList } from "./WorktreeList";
import { tauriGitClient } from "./tauriGit";

type Group = "staged" | "changes" | "conflicts" | "untracked";

interface Selection {
  /** The repository the file was selected in: a selection means nothing for any other. */
  repo: string;
  group: Group;
  path: string;
}

interface DiffState {
  key: string;
  diff: GitDiff | null;
  error: string | null;
}

const GROUPS: Array<{ group: Group; label: string; title: string }> = [
  { group: "conflicts", label: "Conflicts", title: "Conflicts" },
  { group: "staged", label: "Staged changes", title: "Staged" },
  { group: "changes", label: "Changes", title: "Changes" },
  { group: "untracked", label: "Untracked files", title: "Untracked" }
];

const STATUS_NAMES: Record<string, string> = {
  M: "Modified",
  A: "Added",
  D: "Deleted",
  R: "Renamed",
  C: "Copied",
  T: "Type changed",
  U: "Unmerged"
};

const message = (error: unknown) => (error instanceof Error ? error.message : String(error));
/** The start of what the Rust git commands say for a bare repository (commands/git.rs BARE_REPOSITORY): it has no working files, so the panel lists its worktrees in place of a status. */
const BARE_REPOSITORY = "This folder is a bare repository";

function inGroup(file: GitFile, group: Group): boolean {
  switch (group) {
    case "conflicts":
      return file.kind === "unmerged";
    case "untracked":
      return file.kind === "untracked";
    case "staged":
      return file.kind !== "untracked" && file.kind !== "unmerged" && file.index !== null;
    case "changes":
      return file.kind !== "untracked" && file.kind !== "unmerged" && file.worktree !== null;
  }
}

// What git's diff command is asked for each group: a conflicted file is shown against the index, as git does.
const AREA: Record<Group, DiffArea> = { staged: "staged", changes: "unstaged", conflicts: "unstaged", untracked: "untracked" };

function badge(file: GitFile, group: Group): { letter: string; name: string } {
  if (group === "untracked") return { letter: "?", name: "Untracked" };
  if (group === "conflicts") return { letter: "U", name: "Unmerged" };
  const letter = (group === "staged" ? file.index : file.worktree) ?? "?";
  return { letter, name: STATUS_NAMES[letter] ?? `Status ${letter}` };
}

function plural(n: number, one: string, many: string) {
  return `${n} ${n === 1 ? one : many}`;
}

// Whether the owner trusts this repository's filters (see GitClient.status) is remembered in the browser's storage, one
// entry per repository path as it was given to the panel. Storage can be unavailable (a private window, blocked site
// data): then nothing is remembered, and the choice lasts for the session.
const TRUST_KEY = "dream-command.git-trust:";

function readTrust(repo: string): boolean {
  try {
    return localStorage.getItem(`${TRUST_KEY}${repo}`) === "1";
  } catch {
    return false;
  }
}

function writeTrust(repo: string, trusted: boolean): void {
  try {
    if (trusted) localStorage.setItem(`${TRUST_KEY}${repo}`, "1");
    else localStorage.removeItem(`${TRUST_KEY}${repo}`);
  } catch {
    // the choice then lasts only as long as the panel
  }
}

export interface GitPanelProps {
  /** The repository, or any directory inside it. */
  repo: string;
  /** Where git comes from. Defaults to the Rust commands. */
  client?: GitClient;
  /** Show a file in the editor. Absent: no Open button. */
  onOpenFile?: (path: string) => void;
  /** Open a worktree's folder as the project folder. Absent: no Open folder button. */
  onOpenFolder?: (path: string) => void;
}

// The changed files of a repository, kept current while it is open, and the diff of the one selected. Everything
// shown is what git returned; when a refresh fails the last list stays and is marked out of date.
export function GitPanel({ repo, client = tauriGitClient, onOpenFile, onOpenFolder }: GitPanelProps) {
  // a file waiting for the owner to confirm throwing its changes away, and the last thing a file action said
  const [discarding, setDiscarding] = useState<string | null>(null);
  const [actionError, setActionError] = useState<string | null>(null);
  const [status, setStatus] = useState<GitStatus | null>(null);
  const [version, setVersion] = useState(0);
  const [error, setError] = useState<string | null>(null);
  const [watchError, setWatchError] = useState<string | null>(null);
  const [chosen, setSelection] = useState<Selection | null>(null);
  // A selection from another repository is not one: nothing may be asked of this repository for its file, even
  // in the moment between the repository changing and the state being reset.
  const selection = chosen !== null && chosen.repo === repo ? chosen : null;
  const [diffState, setDiffState] = useState<DiffState | null>(null);
  const refresh = useRef<() => void>(() => {});
  // The owner's trust of this repository's filters. Like the selection, it belongs to one repository: a choice made
  // for another is not this one's, even in the moment between the repository changing and the state being reset.
  const [trust, setTrust] = useState<{ repo: string; value: boolean }>(() => ({ repo, value: readTrust(repo) }));
  const trusted = trust.repo === repo ? trust.value : readTrust(repo);
  const trustedNow = useRef(trusted);
  trustedNow.current = trusted;
  const [asking, setAsking] = useState(false);

  // Reads the status now and again whenever the files change. Changes that arrive while a read is under way
  // cost one more read, not one each.
  useEffect(() => {
    let alive = true;
    let reading = false;
    let again = false;
    setStatus(null);
    setError(null);
    setWatchError(null);
    setSelection(null);

    const load = async () => {
      if (reading) {
        again = true;
        return;
      }
      reading = true;
      do {
        again = false;
        try {
          const next = await client.status(repo, trustedNow.current);
          if (!alive) return;
          setStatus(next);
          setVersion((v) => v + 1);
          setError(null);
        } catch (e) {
          if (!alive) return;
          setError(message(e));
        }
      } while (again && alive);
      reading = false;
    };
    refresh.current = () => void load();

    let stop: (() => Promise<void>) | null = null;
    client.watch(repo, () => void load()).then(
      (stopWatching) => {
        // A watcher that started after the panel went away is stopped at once.
        if (alive) stop = stopWatching;
        else void stopWatching().catch(() => {});
      },
      (e) => {
        if (alive) setWatchError(message(e));
      }
    );
    void load();

    return () => {
      alive = false;
      if (stop) void stop().catch(() => {});
    };
  }, [repo, client]);

  // A file that is no longer listed in the group it was selected in closes its diff.
  useEffect(() => {
    if (!selection || !status) return;
    if (!status.files.some((f) => f.path === selection.path && inGroup(f, selection.group))) setSelection(null);
  }, [status, selection]);

  // Loads the diff of the selected file, and again when the files change. Only the newest request may answer.
  useEffect(() => {
    if (!selection) {
      setDiffState(null);
      return;
    }
    let alive = true;
    const area = AREA[selection.group];
    const key = `${selection.group}:${selection.path}`;
    // The same file keeps its diff on screen while it is read again; another file starts empty.
    setDiffState((current) => (current && current.key === key ? current : { key, diff: null, error: null }));
    client.diff(repo, selection.path, area, trusted).then(
      (diff) => {
        if (alive) setDiffState({ key, diff, error: null });
      },
      (e) => {
        if (alive) setDiffState({ key, diff: null, error: message(e) });
      }
    );
    return () => {
      alive = false;
    };
  }, [repo, client, selection, version, trusted]);

  // Changing the choice reads the status again (the diff effect above follows `trusted` itself), and closes a question
  // that was about another repository.
  const choose = (value: boolean) => {
    writeTrust(repo, value);
    setTrust({ repo, value });
    setAsking(false);
    trustedNow.current = value;
    refresh.current();
  };

  useEffect(() => setAsking(false), [repo]);

  const toggle = useCallback(
    (group: Group, path: string) => {
      setSelection((current) =>
        current && current.repo === repo && current.group === group && current.path === path ? null : { repo, group, path }
      );
    },
    [repo]
  );

  const act = (work: () => Promise<void>) => {
    setActionError(null);
    work().then(() => refresh.current(), (e) => setActionError(message(e)));
  };
  const branch = status?.branch;
  const headline = branch
    ? branch.detached
      ? `Detached HEAD at ${(branch.oid ?? "").slice(0, 7)}`
      : (branch.head ?? "")
    : "";

  return (
    <div className="git-panel">
      <header className="git-header">
        {branch && (
          <div className="git-branch">
            <span className="git-branch-name">{headline}</span>
            {!branch.detached && branch.oid === null && <span className="git-note-inline">No commits yet</span>}
            {branch.upstream && <span className="git-upstream">{branch.upstream}</span>}
            {branch.ahead !== null && branch.ahead > 0 && (
              <span className="git-count" aria-label={`${plural(branch.ahead, "commit", "commits")} ahead`}>{`↑${branch.ahead}`}</span>
            )}
            {branch.behind !== null && branch.behind > 0 && (
              <span className="git-count" aria-label={`${plural(branch.behind, "commit", "commits")} behind`}>{`↓${branch.behind}`}</span>
            )}
          </div>
        )}
        <button type="button" className="git-refresh icon-button" aria-label="Refresh" title="Read this repository again" onClick={() => refresh.current()}>
          <RefreshCw size={15} aria-hidden="true" />
        </button>
      </header>

      <details className="git-trust-details" open={trusted || asking}>
        <summary>Filters</summary>
      <div className="git-trust">
        <label>
          <input
            type="checkbox"
            checked={trusted}
            onChange={(event) => (event.target.checked ? setAsking(true) : choose(false))}
          />
          Run this repository&apos;s filters
        </label>
        <span className="git-note-inline">{trusted ? "On: git runs the programs its configuration names." : "Off (the default): none of them run."}</span>
      </div>
      </details>
      {asking && (
        <div role="alertdialog" aria-label="Trust this repository" className="git-ask">
          <p>
            Filters are programs that git&apos;s configuration names (this repository&apos;s own, ones it includes, and your own global
            ones, wherever the repository&apos;s attributes select them: git-lfs and keyword expansion are two). With this on,
            git runs them as you whenever the panel reads this repository. Turn it on only for a repository you trust.
          </p>
          <button type="button" onClick={() => choose(true)}>
            Trust this repository
          </button>
          <button type="button" onClick={() => setAsking(false)}>
            Cancel
          </button>
        </div>
      )}

      {status !== null && <Notices notices={status.notices} />}
      {watchError !== null && !error?.startsWith(BARE_REPOSITORY) && <p className="git-note">{`Not updating automatically: ${watchError}`}</p>}

      {status === null && error === null && <p className="git-note">Loading changes…</p>}
      {status === null && error !== null && error.startsWith(BARE_REPOSITORY) && (
        <div>
          <p role="status" className="git-note">{error}</p>
          <WorktreeList repo={repo} client={client} branches={[]} startOpen onOpenFolder={onOpenFolder} />
        </div>
      )}
      {status === null && error !== null && !error.startsWith(BARE_REPOSITORY) && (
        <div>
          <p role="alert" className="git-note git-error">{`Could not read git status: ${error}`}</p>
          <button type="button" onClick={() => refresh.current()}>
            Try again
          </button>
        </div>
      )}
      {status !== null && error !== null && (
        <p role="status" className="git-note git-stale">{`Out of date: could not refresh (${error}). Showing the last known changes.`}</p>
      )}

      {actionError !== null && <p role="alert" className="git-note git-error">{actionError}</p>}
      {status !== null && <GitActions repo={repo} client={client} status={status} onChanged={() => refresh.current()} onOpenFolder={onOpenFolder} />}

      {status !== null && (
        <div className="git-body">
          <div className="git-list">
            {status.files.length === 0 && <p className="git-note">No changes</p>}
            {status.truncated && (
              <p className="git-note">{`Showing ${status.files.length} of ${status.total.toLocaleString("en-US")} changed files`}</p>
            )}
            {GROUPS.map(({ group, label, title }) => {
              const files = status.files.filter((f) => inGroup(f, group));
              if (files.length === 0) return null;
              return (
                <section key={group} className="git-group" aria-label={label}>
                  <h3 className="git-group-title">
                    {title} <span className="git-group-count">{`(${files.length})`}</span>
                  </h3>
                  <ul>
                    {files.map((file) => {
                      const { letter, name } = badge(file, group);
                      const selected = selection?.group === group && selection.path === file.path;
                      return (
                        <li key={`${group}:${file.path}`}>
                          <button type="button" className="git-file" aria-pressed={selected} onClick={() => toggle(group, file.path)}>
                            <span className={`git-badge git-badge-${letter === "?" ? "untracked" : letter}`} aria-label={name} title={name}>
                              {letter}
                            </span>
                            <span className="git-path">{file.path}</span>
                            {file.origPath !== null && <span className="git-orig">{`← ${file.origPath}`}</span>}
                          </button>
                          <span className="git-file-actions">
                            {group === "staged" && client.unstage ? <button type="button" aria-label={`Unstage ${file.path}`} onClick={() => act(() => client.unstage!(repo, [file.path]))}>Unstage</button> : null}
                            {(group === "changes" || group === "untracked") && client.stage ? <button type="button" aria-label={`Stage ${file.path}`} onClick={() => act(() => client.stage!(repo, [file.path]))}>Stage</button> : null}
                            {(group === "changes" || group === "untracked") && client.discard ? <button type="button" aria-label={`Discard changes to ${file.path}`} onClick={() => setDiscarding(file.path)}>Discard</button> : null}
                            {onOpenFile && !(file.worktree === "D" && group !== "staged") ? <button type="button" aria-label={`Open ${file.path} in the editor`} onClick={() => onOpenFile(file.path)}>Open</button> : null}
                          </span>
                          {discarding === file.path ? (
                            <div role="alertdialog" aria-label="Confirm discard" className="git-ask">
                              <p>Throw away your changes to <code>{file.path}</code>? {group === "untracked" ? "The file is deleted." : "It goes back to the last commit."} This cannot be undone.</p>
                              <button type="button" onClick={() => { setDiscarding(null); act(() => client.discard!(repo, file.path)); }}>Discard</button>
                              <button type="button" onClick={() => setDiscarding(null)}>Keep</button>
                            </div>
                          ) : null}
                        </li>
                      );
                    })}
                  </ul>
                </section>
              );
            })}
          </div>
          {!selection && status.files.length > 0 && (
            <div className="git-diff-hint">
              <p>Select a file to see what changed.</p>
            </div>
          )}
          {selection && (
            <Diff
              path={selection.path}
              diff={diffState?.diff ?? null}
              error={diffState?.error ?? null}
            />
          )}
        </div>
      )}
    </div>
  );
}
