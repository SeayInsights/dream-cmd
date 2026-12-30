import { useCallback, useEffect, useState } from "react";
import type { GitClient, WorktreeRow } from "./gitClient";
import { Skeleton } from "../../shell/Skeleton";

const message = (error: unknown) => (error instanceof Error ? error.message : String(error));

/**
 * A worktree is a second working directory of the same repository on its own branch: one per task keeps agents that work in parallel
 * out of each other's files. This lists them with how many files each has changed, makes a new one, and removes one that is clean. A
 * worktree with changes is never removed from here: git refuses it and its words are shown.
 */
export function WorktreeList({ repo, client, branches, startOpen = false, onOpenFolder }: { repo: string; client: GitClient; branches: string[]; startOpen?: boolean; onOpenFolder?: (path: string) => void }) {
  const [open, setOpen] = useState(startOpen);
  const [rows, setRows] = useState<WorktreeRow[] | null>(null);
  const [branch, setBranch] = useState("");
  const [base, setBase] = useState("");
  const [busy, setBusy] = useState(false);
  const [said, setSaid] = useState<{ tone: "ok" | "error"; words: string } | null>(null);
  const [removing, setRemoving] = useState<string | null>(null);

  const load = useCallback(async () => {
    try {
      setRows(await client.worktrees!(repo));
    } catch (error) {
      setSaid({ tone: "error", words: message(error) });
    }
  }, [client, repo]);

  useEffect(() => { setRows(null); setSaid(null); setRemoving(null); }, [repo]);
  useEffect(() => { if (open && client.worktrees) void load(); }, [open, client, load]);

  if (!client.worktrees || !client.addWorktree) return null;

  const run = async (work: () => Promise<string | void>, done: (result: string | void) => string) => {
    setBusy(true);
    setSaid(null);
    try {
      const result = await work();
      setSaid({ tone: "ok", words: done(result) });
      await load();
      return true;
    } catch (error) {
      setSaid({ tone: "error", words: message(error) });
      return false;
    } finally {
      setBusy(false);
      setRemoving(null);
    }
  };

  const gone = rows?.filter((row) => row.prunable).length ?? 0;
  return (
    <details className="git-worktrees" open={open} onToggle={(event) => setOpen(event.currentTarget.open)}>
      <summary>Worktrees</summary>
      <form
        className="git-branch-form"
        onSubmit={(event) => {
          event.preventDefault();
          void run(() => client.addWorktree!(repo, branch, base || undefined), (path) => `Made a worktree for ${branch.trim()} at ${path}`).then((ok) => { if (ok) setBranch(""); });
        }}
      >
        <label htmlFor="git-wt-branch">Branch for a new worktree</label>
        <input id="git-wt-branch" value={branch} onChange={(event) => setBranch(event.target.value)} spellCheck={false} />
        <label htmlFor="git-wt-base">Start from</label>
        <select id="git-wt-base" value={base} onChange={(event) => setBase(event.target.value)}>
          <option value="">the current commit</option>
          {[...new Set([...branches, ...(rows ?? []).flatMap((row) => (row.branch ? [row.branch] : []))])].map((name) => <option key={name} value={name}>{name}</option>)}
        </select>
        <button type="submit" disabled={busy || branch.trim() === ""}>Make worktree</button>
      </form>
      {rows === null ? <Skeleton label="Reading the worktrees…" /> : (
        <ul aria-label="Worktrees">
          {rows.map((row) => (
            <li key={row.path}>
              <strong>{row.branch ?? (row.detached ? "detached head" : "no branch")}</strong> <code>{row.path}</code>{" "}
              <span className="git-note-inline">
                {row.main ? "this repository" : row.prunable ? "folder is gone" : row.unreadable ? "could not be read" : row.changed === 0 ? "clean" : `${row.changed} changed ${row.changed === 1 ? "file" : "files"}`}
                {row.locked ? ", locked" : ""}
              </span>
              {onOpenFolder && !row.main && !row.prunable && !row.unreadable ? <button type="button" aria-label={`Open ${row.path} as the project folder`} onClick={() => onOpenFolder(row.path)}>Open folder</button> : null}
              {!row.main && !row.prunable && client.removeWorktree ? (
                removing === row.path ? (
                  <span role="alertdialog" aria-label={`Confirm removing ${row.path}`}>
                    {" "}Remove this worktree folder? Its branch stays.{" "}
                    <button type="button" disabled={busy} onClick={() => void run(() => client.removeWorktree!(repo, row.path), () => `Removed ${row.path}`)}>Remove</button>
                    <button type="button" onClick={() => setRemoving(null)}>Cancel</button>
                  </span>
                ) : <button type="button" disabled={busy} onClick={() => setRemoving(row.path)}>Remove</button>
              ) : null}
            </li>
          ))}
        </ul>
      )}
      {gone > 0 && client.pruneWorktrees ? <button type="button" disabled={busy} onClick={() => void run(() => client.pruneWorktrees!(repo).then((n) => `Forgot ${n} ${n === 1 ? "worktree" : "worktrees"} whose folder is gone.`), (words) => String(words))}>Forget {gone} missing</button> : null}
      {said ? <p role={said.tone === "error" ? "alert" : "status"} className={`git-note ${said.tone === "error" ? "git-error" : ""}`}>{said.words}</p> : null}
    </details>
  );
}
