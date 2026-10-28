import { useCallback, useEffect, useRef, useState } from "react";
import "./GitPanel.css";
import { Diff } from "./Diff";
import type { DiffArea, GitClient, GitDiff, GitFile, GitStatus } from "./gitClient";
import { Notices } from "./Notices";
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
  loading: boolean;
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

export interface GitPanelProps {
  /** The repository, or any directory inside it. */
  repo: string;
  /** Where git comes from. Defaults to the Rust commands. */
  client?: GitClient;
}

// The changed files of a repository, kept current while it is open, and the diff of the one selected. Everything
// shown is what git returned; when a refresh fails the last list stays and is marked out of date.
export function GitPanel({ repo, client = tauriGitClient }: GitPanelProps) {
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
          const next = await client.status(repo);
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
    setDiffState((current) =>
      current && current.key === key ? { ...current, loading: true } : { key, diff: null, error: null, loading: true }
    );
    client.diff(repo, selection.path, area).then(
      (diff) => {
        if (alive) setDiffState({ key, diff, error: null, loading: false });
      },
      (e) => {
        if (alive) setDiffState({ key, diff: null, error: message(e), loading: false });
      }
    );
    return () => {
      alive = false;
    };
  }, [repo, client, selection, version]);

  const toggle = useCallback(
    (group: Group, path: string) => {
      setSelection((current) =>
        current && current.repo === repo && current.group === group && current.path === path ? null : { repo, group, path }
      );
    },
    [repo]
  );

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
        <button type="button" className="git-refresh" onClick={() => refresh.current()}>
          Refresh
        </button>
      </header>

      {status !== null && <Notices notices={status.notices} />}
      {watchError !== null && <p className="git-note">{`Not updating automatically: ${watchError}`}</p>}

      {status === null && error === null && <p className="git-note">Loading changes…</p>}
      {status === null && error !== null && (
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
              loading={diffState?.loading ?? true}
              error={diffState?.error ?? null}
            />
          )}
        </div>
      )}
    </div>
  );
}
