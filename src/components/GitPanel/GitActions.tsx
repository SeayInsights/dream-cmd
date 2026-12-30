import { useEffect, useState } from "react";
import type { CommitLine, GitClient, GitStatus } from "./gitClient";
import { WorktreeList } from "./WorktreeList";
import { Skeleton } from "../../shell/Skeleton";
import { Button } from "../../ui";

const message = (error: unknown) => (error instanceof Error ? error.message : String(error));
const DEFAULT_BRANCHES = ["main", "master"];

type Ask = null | { kind: "push" } | { kind: "push-default" } | { kind: "pr" };

/**
 * The things the owner does to a repository from the panel: commit what is staged, make a branch, push, open a pull request, and read
 * the history. Every one that leaves the computer asks first, in words that name the branch; the default branch asks twice. What git
 * or gh said is shown as it said it.
 */
export function GitActions({ repo, client, status, onChanged, onOpenFolder }: { repo: string; client: GitClient; status: GitStatus; onChanged: () => void; onOpenFolder?: (path: string) => void }) {
  const [text, setText] = useState("");
  const [branchName, setBranchName] = useState("");
  const [busy, setBusy] = useState(false);
  const [said, setSaid] = useState<{ tone: "ok" | "error"; words: string } | null>(null);
  const [ask, setAsk] = useState<Ask>(null);
  const [title, setTitle] = useState("");
  const [body, setBody] = useState("");
  const [log, setLog] = useState<CommitLine[] | null>(null);
  const [logOpen, setLogOpen] = useState(false);
  const staged = status.files.filter((f) => f.kind !== "untracked" && f.index !== null).length;
  const head = status.branch.detached ? null : status.branch.head;
  const localBranches = head ? [head] : [];

  useEffect(() => { setAsk(null); setSaid(null); setLog(null); }, [repo]);
  useEffect(() => {
    if (!logOpen || !client.history) return;
    let alive = true;
    client.history(repo, 30).then((lines) => { if (alive) setLog(lines); }, (e) => { if (alive) setSaid({ tone: "error", words: message(e) }); });
    return () => { alive = false; };
  }, [logOpen, client, repo, status.branch.oid]);

  const run = async (work: () => Promise<string | void>, done: (result: string | void) => string): Promise<boolean> => {
    setBusy(true);
    setSaid(null);
    try {
      const result = await work();
      setSaid({ tone: "ok", words: done(result) });
      onChanged();
      return true;
    } catch (error) {
      setSaid({ tone: "error", words: message(error) });
      return false;
    } finally {
      setBusy(false);
      setAsk(null);
    }
  };

  const defaultBranch = head !== null && DEFAULT_BRANCHES.includes(head);

  return (
    <section className="git-actions" aria-label="Commit and share">
      {client.commit ? (
        <form className="git-commit" onSubmit={(event) => { event.preventDefault(); void run(() => client.commit!(repo, text), (hash) => `Committed ${hash}.`).then((ok) => { if (ok) setText(""); }); }}>
          <label htmlFor="git-message">Commit message</label>
          <textarea id="git-message" rows={2} value={text} onChange={(event) => setText(event.target.value)} placeholder={staged === 0 ? "Stage files first" : `Commit ${staged} staged ${staged === 1 ? "file" : "files"}`} />
          <Button type="submit" disabled={busy || staged === 0 || text.trim() === ""} variant="primary">Commit</Button>
          <span className="git-note-inline">Git hooks do not run from here.</span>
        </form>
      ) : null}
      {client.createBranch ? (
        <form className="git-branch-form" onSubmit={(event) => { event.preventDefault(); void run(() => client.createBranch!(repo, branchName), () => `Switched to a new branch ${branchName.trim()}.`).then((ok) => { if (ok) setBranchName(""); }); }}>
          <label htmlFor="git-new-branch">New branch</label>
          <input id="git-new-branch" value={branchName} onChange={(event) => setBranchName(event.target.value)} spellCheck={false} />
          <Button type="submit" disabled={busy || branchName.trim() === ""} variant="primary">Create and switch</Button>
        </form>
      ) : null}
      {client.push && head !== null ? (
        <div className="git-share">
          <Button disabled={busy} onClick={() => setAsk({ kind: defaultBranch ? "push-default" : "push" })}>Push {head}</Button>
          {client.createPullRequest ? <Button disabled={busy} onClick={() => { setTitle(log?.[0]?.subject ?? ""); setAsk({ kind: "pr" }); }}>Open pull request</Button> : null}
        </div>
      ) : null}
      {ask?.kind === "push" || ask?.kind === "push-default" ? (
        <div role="alertdialog" aria-label="Confirm push" className="git-ask">
          <p>
            Send the commits on <strong>{head}</strong> to <code>{status.branch.upstream ?? "origin"}</code>?{" "}
            {ask.kind === "push-default" ? <strong>{head} is the default branch: other people may build on it. </strong> : null}
            This never overwrites work that is already there.
          </p>
          <Button disabled={busy} onClick={() => void run(() => client.push!(repo, head!, ask.kind === "push-default"), (words) => String(words ?? `Pushed ${head}.`))}>{ask.kind === "push-default" ? `Yes, push ${head}` : "Push"}</Button>
          <Button onClick={() => setAsk(null)}>Cancel</Button>
        </div>
      ) : null}
      {ask?.kind === "pr" ? (
        <form role="alertdialog" aria-label="Confirm pull request" className="git-ask" onSubmit={(event) => { event.preventDefault(); void run(() => client.createPullRequest!(repo, title, body), (url) => `Opened ${url}`); }}>
          <p>Open a pull request for <strong>{head}</strong> on GitHub. The branch must already be pushed.</p>
          <label htmlFor="git-pr-title">Title</label>
          <input id="git-pr-title" value={title} onChange={(event) => setTitle(event.target.value)} />
          <label htmlFor="git-pr-body">Description</label>
          <textarea id="git-pr-body" rows={3} value={body} onChange={(event) => setBody(event.target.value)} />
          <Button type="submit" disabled={busy || title.trim() === ""} variant="primary">Open pull request</Button>
          <Button onClick={() => setAsk(null)}>Cancel</Button>
        </form>
      ) : null}
      {said ? <p role={said.tone === "error" ? "alert" : "status"} className={`git-note ${said.tone === "error" ? "git-error" : ""}`}>{said.words}</p> : null}
      {client.history ? (
        <details className="git-history" open={logOpen} onToggle={(event) => setLogOpen(event.currentTarget.open)}>
          <summary>History</summary>
          {log === null ? <Skeleton label="Reading the history…" /> : log.length === 0 ? <p className="git-note">No commits yet.</p> : (
            <ul aria-label="Recent commits">
              {log.map((line) => <li key={line.hash}><code>{line.short}</code> {line.subject} <span className="git-note-inline">{line.author}, {new Date(line.at * 1000).toLocaleDateString()}</span></li>)}
            </ul>
          )}
        </details>
      ) : null}
      <WorktreeList repo={repo} client={client} branches={localBranches} onOpenFolder={onOpenFolder} />
    </section>
  );
}
