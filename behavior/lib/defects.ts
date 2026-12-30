// Known defects, each written as a small change to the source that puts it back. Replaying one means building the clean
// commit and the commit with the change, running both, and checking that the comparison says the scenario the defect
// touches changed. A defect the comparison cannot see is a result too, and is recorded as one.
import type { Comparison } from "./compare.ts";

export interface Defect {
  id: string;
  /** Where the defect comes from, and whether it really happened. */
  history: string;
  /** Path from the repository root. */
  file: string;
  /** The code to replace. It must be in the file exactly once. */
  find: string;
  replace: string;
  /** The scenario the defect should show up in. */
  expect: { scenario: string };
}

const nl = (text: string, eol: string) => text.replace(/\r\n/g, "\n").split("\n").join(eol);

/** Applies a defect to a file's text, keeping its line endings. Throws unless the code is there exactly once. */
export function applyDefect(text: string, defect: Defect): string {
  const eol = text.includes("\r\n") ? "\r\n" : "\n";
  const find = nl(defect.find, eol);
  const first = text.indexOf(find);
  if (first < 0) throw new Error(`defect ${defect.id}: the code to replace was not found in ${defect.file}`);
  if (text.indexOf(find, first + 1) >= 0) throw new Error(`defect ${defect.id}: the code to replace is in ${defect.file} more than once`);
  return text.slice(0, first) + nl(defect.replace, eol) + text.slice(first + find.length);
}

export interface Judgement {
  caught: boolean;
  /** What the comparison said about the scenario the defect touches, or null when it is not in the comparison. */
  verdict: string | null;
  /** Other scenarios that also differ. */
  other: string[];
}

/** Caught when the scenario the defect touches differs between the clean build and the broken one. */
export function judgeReplay(comparison: Comparison, defect: Defect): Judgement {
  const touched = comparison.scenarios.find((s) => s.scenario === defect.expect.scenario);
  const other = comparison.scenarios.filter((s) => s.scenario !== defect.expect.scenario && s.verdict !== "same").map((s) => s.scenario);
  return { caught: touched !== undefined && touched.verdict !== "same", verdict: touched?.verdict ?? null, other };
}

export const DEFECTS: Defect[] = [
  {
    id: "shell-grows-past-the-window",
    history:
      "Happened: work order 1edabe29 (commit d6102ae). With only a minimum height the page grew to 5203 px under a body that cannot scroll, so the sidebar sat below the window.",
    file: "src/styles.css",
    find: "  grid-template-rows: minmax(0, 1fr) 58px;\n  height: var(--app-height, 100vh);\n}",
    replace: "  grid-template-rows: minmax(0, 1fr) 58px;\n  min-height: var(--app-height, 100vh);\n}",
    expect: { scenario: "files" }
  },
  {
    id: "changes-panel-gives-no-hint",
    history:
      "Happened: work order 48833317 (commit 3120531). The design critique found the Changes panel did not tell the reader to select a file while none was selected.",
    file: "src/components/GitPanel/GitPanel.tsx",
    find: '          {!selection && status.files.length > 0 && (\n            <div className="git-diff-hint">\n              <p>Select a file to see what changed.</p>\n            </div>\n          )}',
    replace: "          {null}",
    expect: { scenario: "changes" }
  },
  {
    id: "audit-check-cannot-see-a-deleted-record",
    history:
      "Modelled, not shipped: commit 82569a9 built the audit log's chain check to find a deleted, changed, reordered or unfinished record. This puts back a check that skips the sequence and previous-hash tests, so a record deleted from the middle passes.",
    file: "src-tauri/src/commands/audit_log.rs",
    find:
      '            } else if record.seq != expected {\n                Some(format!("records are missing or reordered here: record {expected} was expected, and this is record {}", record.seq))\n            } else if record.prev != last_hash {\n                Some("this record does not follow the one before it: it names a different record as its previous one".to_string())\n',
    replace: "",
    expect: { scenario: "audit" }
  }
];
