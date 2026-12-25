import { useState } from "react";
import { RefreshCw } from "lucide-react";
import "../GitPanel/GitPanel.css";
import "./ReviewPanel.css";
import { Diff } from "../GitPanel";
import { Notices } from "../GitPanel/Notices";
import type { GitWorktree, GitWorktrees, ReviewChanges, ReviewFile } from "./reviewClient";
import type { ReviewClient } from "./reviewClient";
import { tauriReviewClient } from "./tauriReview";
import { useRead } from "./useRead";

export interface ReviewPanelProps {
  /** A folder inside the repository whose worktrees are reviewed: the folder open in the window. */
  repo: string;
  /** Defaults to the Rust commands. Tests pass a stand-in. */
  client?: ReviewClient;
}

const STATUS_NAMES: Record<string, string> = { A: "Added", M: "Modified", D: "Deleted", T: "Type changed" };

const plural = (n: number, one: string, many: string) => `${n.toLocaleString("en-US")} ${n === 1 ? one : many}`;
const short = (oid: string) => oid.slice(0, 7);

/** A worktree that can be reviewed: it has a working directory that exists. */
const reviewable = (w: GitWorktree) => !w.bare && !w.prunable;

/** The worktree a review starts on: the first one an agent added, else the repository's own. */
export function defaultWorktree(list: GitWorktree[]): string | null {
  const choices = list.filter(reviewable);
  return (choices.find((w) => !w.main) ?? choices[0])?.path ?? null;
}

function worktreeLabel(w: GitWorktree): string {
  const parts = [`${w.branch ?? "(detached)"} — ${w.path}`];
  if (w.main) parts.push("main working tree");
  if (w.locked) parts.push("locked");
  if (w.prunable) parts.push("directory missing");
  return parts.join(" · ");
}

/**
 * What an agent's worktree changed against a base, file by file, before anything merges (spec FR-011): the
 * worktrees of the repository, what the one chosen has committed that the base lacks, and each changed file's diff,
 * with a mark for the files already read. Everything shown is what git printed for two commits: changes not yet
 * committed in the worktree are counted and said to be left out, and nothing here writes to the repository.
 *
 * The marks live in this panel only. They are for this head and this base: a worktree that has moved on starts with
 * none, because a mark on a file that has changed since would claim a review that did not happen.
 */
export function ReviewPanel({ repo, client = tauriReviewClient }: ReviewPanelProps) {
  // Everything below is about one folder: another folder starts again, with nothing carried over.
  return <Review key={repo} repo={repo} client={client} />;
}

function Review({ repo, client }: { repo: string; client: ReviewClient }) {
  const [nonce, setNonce] = useState(0);
  const [chosenWorktree, setChosenWorktree] = useState<string | null>(null);
  const [chosenBase, setChosenBase] = useState<string | null>(null);
  // the row chosen: its path and its place, because two rows can carry the same (approximate) path
  const [chosenFile, setChosenFile] = useState<{ path: string; index: number } | null>(null);
  const [marks, setMarks] = useState<Record<string, string[]>>({});

  const listed = useRead<GitWorktrees>(`${nonce}`, () => client.worktrees(repo));
  const list = listed.state === "ready" ? listed.data : null;

  const choices = list === null ? [] : list.worktrees.filter(reviewable);
  const worktree = list === null ? null : choices.some((w) => w.path === chosenWorktree) ? chosenWorktree : defaultWorktree(list.worktrees);
  // the whole label of the chosen worktree, for a select that cuts a long path short
  const selectedEntry = list?.worktrees.find((w) => w.path === worktree);
  const base = list === null ? null : chosenBase !== null && list.branches.includes(chosenBase) ? chosenBase : list.defaultBase;

  const changed = useRead<ReviewChanges>(worktree !== null && base !== null ? `${nonce}\0${worktree}\0${base}` : null, () =>
    client.changes(worktree as string, base as string)
  );
  const changes = changed.state === "ready" ? changed.data : null;

  const file: ReviewFile | null =
    changes === null
      ? null
      : chosenFile !== null && changes.files[chosenFile.index]?.path === chosenFile.path
        ? changes.files[chosenFile.index]
        : (changes.files.find((f) => f.path === chosenFile?.path) ?? changes.files[0] ?? null);
  // a file whose name is not valid text cannot be asked for, so nothing is read for it
  const diffed = useRead(
    changes !== null && file !== null && file.textName ? `${changes.head}\0${worktree}\0${base}\0${file.path}` : null,
    () => client.diff(worktree as string, base as string, (changes as ReviewChanges).head, (file as ReviewFile).path)
  );

  const markKey = changes === null ? null : `${worktree}\0${base}\0${changes.head}`;
  const marked = markKey === null ? [] : (marks[markKey] ?? []);
  // a mark is for a row, by its place and its path: two rows can carry the same approximate path
  const rowKey = (i: number, path: string) => `${i}\0${path}`;
  const isMarked = (i: number, path: string) => marked.includes(rowKey(i, path));
  // a file whose name is not text is never read here (its diff cannot be asked for), so it cannot be marked as reviewed
  const readable = (f: ReviewFile) => f.textName;
  const toggleMark = (i: number, path: string) => {
    if (markKey === null) return;
    setMarks((all) => {
      const now = all[markKey] ?? [];
      const key = rowKey(i, path);
      return { ...all, [markKey]: now.includes(key) ? now.filter((k) => k !== key) : [...now, key] };
    });
  };

  const index = changes === null || file === null ? -1 : changes.files.indexOf(file);
  const go = (to: number) => {
    if (changes !== null && changes.files[to]) setChosenFile({ path: changes.files[to].path, index: to });
  };
  const reading = listed.state === "loading" || changed.state === "loading";

  return (
    <section className="review-panel" aria-label="Review">
      <div className="rv-header">
        <label className="rv-field">
          <span>Worktree</span>
          <select
            value={worktree ?? ""}
            title={selectedEntry === undefined ? undefined : worktreeLabel(selectedEntry)}
            disabled={choices.length === 0}
            onChange={(e) => {
              setChosenWorktree(e.target.value);
              setChosenFile(null);
            }}>
            {list !== null &&
              list.worktrees
                .filter((w) => !w.bare)
                .map((w) => (
                  <option key={w.path} value={w.path} disabled={!reviewable(w)}>
                    {worktreeLabel(w)}
                  </option>
                ))}
          </select>
        </label>
        <label className="rv-field">
          <span>Compare with</span>
          <select value={base ?? ""} disabled={list === null || list.branches.length === 0} onChange={(e) => {
              setChosenBase(e.target.value);
              setChosenFile(null);
            }}>
            {base === null && <option value="">Choose a branch</option>}
            {list?.branches.map((b) => (
              <option key={b} value={b}>
                {b}
              </option>
            ))}
          </select>
        </label>
        <button type="button" className="rv-refresh icon-button" aria-label="Refresh" title="Read the worktrees again" disabled={reading} onClick={() => setNonce((n) => n + 1)}>
          <RefreshCw size={15} aria-hidden="true" />
        </button>
      </div>

      {listed.state === "loading" && <p className="git-note">Reading the worktrees…</p>}
      {listed.state === "failed" && (
        <p role="alert" className="git-note git-error">{`Could not read the worktrees: ${listed.message}`}</p>
      )}
      {list !== null && <Notices notices={list.notices} />}
      {list !== null && list.truncated && <p className="git-note">There are more branches or worktrees than this list holds: some are not shown.</p>}
      {list !== null && choices.length === 0 && <p className="git-note">This repository has no worktree to review.</p>}
      {list !== null && choices.length > 0 && base === null && (
        <p className="git-note">Nothing says which branch this work started from: choose one to compare with.</p>
      )}

      {changed.state === "loading" && <p className="git-note">Reading the changes…</p>}
      {changed.state === "failed" && (
        <p role="alert" className="git-note git-error">{`Could not read the changes: ${changed.message}`}</p>
      )}

      {changes !== null && (
        <>
          <p className="rv-summary" role="status" aria-label="Summary">
            {summary(changes, marked.length)}
          </p>
          <Notices notices={changes.notices} />
          {changes.files.length === 0 ? (
            <p className="git-note">
              {changes.ahead === 0
                ? `Nothing to review: ${changes.branch ?? "this worktree"} has no commits that ${changes.base} lacks.`
                : `The ${plural(changes.ahead, "commit", "commits")} on ${changes.branch ?? "this worktree"} change no files.`}
            </p>
          ) : (
            <div className="rv-body">
              <div className="rv-list">
                {changes.truncated && (
                  <p className="git-note">{`Showing the first ${changes.files.length.toLocaleString("en-US")} of ${changes.total.toLocaleString("en-US")} changed files.`}</p>
                )}
                <ul aria-label="Changed files">
                  {changes.files.map((f, i) => (
                    <li key={`${i}\0${f.path}`}>
                      <button type="button" className="git-file rv-file" aria-pressed={i === index} onClick={() => setChosenFile({ path: f.path, index: i })}>
                        <span className={`git-badge git-badge-${f.status}`} title={STATUS_NAMES[f.status] ?? f.status}>
                          {f.status}
                        </span>
                        <span className="git-path">{f.path}</span>
                        <span className="rv-counts">{countsText(f)}</span>
                        {isMarked(i, f.path) && <span className="rv-done">reviewed</span>}
                      </button>
                    </li>
                  ))}
                </ul>
              </div>
              <div className="rv-detail">
                {file !== null && (
                  <div className="rv-toolbar">
                    <span className="rv-position">{`File ${index + 1} of ${changes.files.length.toLocaleString("en-US")}`}</span>
                    <button type="button" disabled={index <= 0} onClick={() => go(index - 1)}>
                      Previous file
                    </button>
                    <button type="button" disabled={index >= changes.files.length - 1} onClick={() => go(index + 1)}>
                      Next file
                    </button>
                    <button
                      type="button"
                      aria-pressed={isMarked(index, file.path)}
                      className="rv-mark"
                      disabled={!readable(file)}
                      title={readable(file) ? undefined : "A file whose name is not text cannot be read here, so it cannot be marked as reviewed."}
                      onClick={() => toggleMark(index, file.path)}
                    >
                      {isMarked(index, file.path) ? "Reviewed: undo" : "Mark reviewed"}
                    </button>
                  </div>
                )}
                {file !== null && file.textName && (
                  <Diff
                    path={file.path}
                    diff={diffed.state === "ready" ? diffed.data : null}
                    error={diffed.state === "failed" ? diffed.message : null}
                  />
                )}
                {file !== null && !file.textName && (
                  <section className="git-diff" aria-label={`Diff of ${file.path}`}>
                    <h3 className="git-diff-title">{file.path}</h3>
                    <p className="git-note">This file&apos;s name is not valid text, so git cannot be asked for its diff here.</p>
                  </section>
                )}
              </div>
            </div>
          )}
        </>
      )}
    </section>
  );
}

/** What a row says about its lines: nothing is made up where git gave no number. */
function countsText(f: ReviewFile): string {
  if (!f.textName) return "name not text";
  if (f.binary) return "binary";
  if (f.added === null || f.removed === null) return "counts unavailable";
  return `+${f.added} −${f.removed}`;
}

/** The one line that says what this review is: how much changed, how far the branch is from the base, how much is read. */
function summary(c: ReviewChanges, reviewed: number): string {
  const parts: string[] = [];
  parts.push(`${plural(c.total, "file", "files")} changed`);
  // the totals are only said when every row has its numbers: a cut list or a name that is not text leaves some out
  if (!c.truncated && c.files.every((f) => f.textName)) {
    const added = c.files.reduce((n, f) => n + (f.added ?? 0), 0);
    const removed = c.files.reduce((n, f) => n + (f.removed ?? 0), 0);
    parts.push(`+${added.toLocaleString("en-US")} −${removed.toLocaleString("en-US")}`);
  }
  parts.push(`${plural(c.ahead, "commit", "commits")} ahead of ${c.base}, ${c.behind.toLocaleString("en-US")} behind`);
  parts.push(`at ${short(c.head)}`);
  // only the files that can be read count: a name that is not text can never be marked
  const readable = c.files.filter((f) => f.textName).length;
  if (readable > 0) parts.push(`${reviewed.toLocaleString("en-US")} of ${readable.toLocaleString("en-US")} reviewed`);
  return parts.join(" · ");
}
