import type { GitDiff } from "./gitClient";
import { Notices } from "./Notices";

/** The most diff lines drawn at once; a longer diff shows its beginning and says how long it was. */
export const MAX_RENDERED_LINES = 5000;

type LineKind = "add" | "del" | "context" | "hunk" | "meta";

// A unified diff is a header, then hunks. Inside a hunk a line's first character says what it is, so a removed
// line that happens to start with dashes ("--- a comment") is not mistaken for a file header: file headers are
// only recognised before the first hunk of a file.
function classify(lines: string[]): Array<{ text: string; kind: LineKind }> {
  let inHunk = false;
  return lines.map((text) => {
    if (text.startsWith("diff --git")) {
      inHunk = false;
      return { text, kind: "meta" as const };
    }
    if (text.startsWith("@@")) {
      inHunk = true;
      return { text, kind: "hunk" as const };
    }
    if (!inHunk) return { text, kind: "meta" as const };
    if (text.startsWith("+")) return { text, kind: "add" as const };
    if (text.startsWith("-")) return { text, kind: "del" as const };
    if (text.startsWith("\\")) return { text, kind: "meta" as const };
    return { text, kind: "context" as const };
  });
}

export interface DiffProps {
  path: string;
  diff: GitDiff | null;
  loading: boolean;
  error: string | null;
}

const count = (n: number) => n.toLocaleString("en-US");

// The text of a diff, drawn as text: every line is a child string, never markup.
export function Diff({ path, diff, loading, error }: DiffProps) {
  let body;
  if (error !== null) {
    body = <p role="alert" className="git-note git-error">{`Could not read the diff: ${error}`}</p>;
  } else if (diff === null || (loading && diff === null)) {
    body = <p className="git-note">Loading diff…</p>;
  } else if (diff.binary) {
    body = <p className="git-note">Binary file: no text to show</p>;
  } else {
    const all = diff.text.endsWith("\n") ? diff.text.slice(0, -1).split("\n") : diff.text.split("\n");
    const lines = diff.text === "" ? [] : all;
    if (lines.length === 0) {
      body = <p className="git-note">No textual changes</p>;
    } else {
      const shown = classify(lines.slice(0, MAX_RENDERED_LINES));
      body = (
        <>
          {diff.truncated && (
            <p className="git-note">This diff is larger than the limit and ends here: only its beginning is shown</p>
          )}
          {lines.length > MAX_RENDERED_LINES && (
            <p className="git-note">{`Showing the first ${count(MAX_RENDERED_LINES)} of ${count(lines.length)} lines`}</p>
          )}
          <pre className="git-diff-body">
            {shown.map((line, i) => (
              <div key={i} className={`git-diff-line ${line.kind}`}>
                {line.text}
              </div>
            ))}
          </pre>
        </>
      );
    }
  }
  return (
    <section className="git-diff" aria-label={`Diff of ${path}`}>
      <h3 className="git-diff-title">{path}</h3>
      <Notices notices={diff?.notices ?? []} />
      {body}
    </section>
  );
}
