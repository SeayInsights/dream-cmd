// Fixtures: the small, known worlds a scenario runs against. Each is made from nothing, with fixed content and fixed
// dates, so two runs of a scenario start from the same bytes and a difference in what they see is the app's.
import { execFileSync } from "node:child_process";
import { createHash } from "node:crypto";
import { existsSync, mkdirSync, rmSync, writeFileSync } from "node:fs";
import { dirname, join } from "node:path";

// ---- a small git project --------------------------------------------------------------------------------------

export interface ProjectFixture {
  root: string;
  head: string;
  files: string[];
}

const FIRST_COMMIT: Record<string, string> = {
  "README.md": "# Fixture project\n\nA small project the behavior harness opens.\n",
  "package.json": '{\n  "name": "fixture-project",\n  "version": "1.0.0"\n}\n'
};
const SECOND_COMMIT: Record<string, string> = {
  "src/App.tsx": 'export function App() {\n  return <main>Hello from the fixture</main>;\n}\n',
  "src/util.ts": "export const double = (n: number): number => n * 2;\n"
};
const FILES = [...Object.keys(FIRST_COMMIT), ...Object.keys(SECOND_COMMIT)].sort();

/** Runs git in `cwd` with nothing of this machine's git configuration able to change the result. */
function git(cwd: string, dates: string | null, ...args: string[]): string {
  const env: NodeJS.ProcessEnv = { ...process.env, GIT_CONFIG_NOSYSTEM: "1" };
  if (dates) {
    env.GIT_AUTHOR_DATE = dates;
    env.GIT_COMMITTER_DATE = dates;
  }
  return execFileSync(
    "git",
    [
      "-c", "core.autocrlf=false",
      "-c", "core.safecrlf=false",
      "-c", "core.hooksPath=/dev/null",
      "-c", "commit.gpgsign=false",
      "-c", "user.name=Behavior Harness",
      "-c", "user.email=behavior@example.invalid",
      ...args
    ],
    { cwd, env, encoding: "utf8", windowsHide: true, stdio: ["ignore", "pipe", "pipe"] }
  );
}

function writeAll(root: string, files: Record<string, string>) {
  for (const [name, content] of Object.entries(files)) {
    const path = join(root, name);
    mkdirSync(dirname(path), { recursive: true });
    writeFileSync(path, content);
  }
}

/**
 * Builds the basic project at `root`: a git repository on main with two commits and a clean tree. The same bytes, author
 * and dates every time, so its head commit is the same every time. Refuses a folder that exists, so it can never be
 * pointed at a real project.
 */
export function createProjectBasic(root: string): ProjectFixture {
  if (existsSync(root)) throw new Error(`${root} already exists; a fixture is only ever made in a new folder`);
  mkdirSync(root, { recursive: true });
  git(root, null, "init", "-b", "main");
  writeAll(root, FIRST_COMMIT);
  git(root, null, "add", "-A");
  git(root, "2026-01-01T00:00:00Z", "commit", "-m", "Add the readme and the manifest");
  writeAll(root, SECOND_COMMIT);
  git(root, null, "add", "-A");
  git(root, "2026-01-02T00:00:00Z", "commit", "-m", "Add the app source");
  return { root, head: git(root, null, "rev-parse", "HEAD").trim(), files: FILES };
}

/** An edit made from outside the app: one tracked file changed, one new file. Returns what it did. */
export function applyOutsideEdit(root: string): { modified: string[]; untracked: string[] } {
  writeFileSync(join(root, "README.md"), `${FIRST_COMMIT["README.md"]}\nEdited from outside the app.\n`);
  writeFileSync(join(root, "notes.txt"), "A note added from outside the app.\n");
  return { modified: ["README.md"], untracked: ["notes.txt"] };
}

// ---- the audit log --------------------------------------------------------------------------------------------

export const AUDIT_GENESIS = "0".repeat(64);

export interface AuditFields {
  at: string;
  who: string;
  what: string;
  scope: string;
  decision: string | null;
  detail: string | null;
}

const field = (text: string): Buffer => {
  const body = Buffer.from(text, "utf8");
  const length = Buffer.alloc(8);
  length.writeBigUInt64BE(BigInt(body.length));
  return Buffer.concat([length, body]);
};
const optional = (text: string | null): Buffer => (text === null ? Buffer.alloc(8, 0xff) : field(text));

/**
 * The hash of one audit record, as src-tauri/src/commands/audit_log.rs computes it: SHA-256 over a tag and the fields,
 * each as an 8-byte big-endian length and its bytes, an absent field as eight 0xFF bytes. Written here a second time
 * on purpose, and held to the three vectors the Rust tests pin from an independent script.
 */
export function auditEntryHash(seq: number, record: AuditFields, prev: string): string {
  return createHash("sha256")
    .update(
      Buffer.concat([
        Buffer.from("dream-command-audit-v1\n"),
        field(String(seq)),
        field(record.at),
        field(record.who),
        field(record.what),
        field(record.scope),
        optional(record.decision),
        optional(record.detail),
        field(prev)
      ])
    )
    .digest("hex");
}

function auditRecord(n: number): AuditFields {
  return {
    at: `2026-11-19T12:${String(n % 60).padStart(2, "0")}:${String(n % 7).padStart(2, "0")}Z`,
    who: n % 2 === 0 ? "owner" : "agent:main",
    what: n % 3 === 0 ? "policy.change" : "approval.decision",
    scope: `project:demo-${n}`,
    decision: n % 5 === 0 ? null : n % 2 === 0 ? "deny" : "allow",
    detail: n % 4 === 0 ? null : `detail number ${n}`
  };
}

/** `count` log lines forming one unbroken chain, as JSON text, in the key order the app writes. */
export function auditLines(count: number): string[] {
  const lines: string[] = [];
  let prev = AUDIT_GENESIS;
  for (let seq = 0; seq < count; seq++) {
    const r = auditRecord(seq);
    const hash = auditEntryHash(seq, r, prev);
    lines.push(JSON.stringify({ seq, at: r.at, who: r.who, what: r.what, scope: r.scope, decision: r.decision, detail: r.detail, prev, hash }));
    prev = hash;
  }
  return lines;
}

/** Writes the log where the app reads it (`<app data>/audit/audit.jsonl`), replacing any log that was there. */
export function writeAuditLog(appDataDir: string, lines: string[], options: { endWithNewline?: boolean } = {}): string {
  const dir = join(appDataDir, "audit");
  rmSync(dir, { recursive: true, force: true });
  mkdirSync(dir, { recursive: true });
  const path = join(dir, "audit.jsonl");
  writeFileSync(path, lines.join("\n") + (options.endWithNewline === false ? "" : "\n"));
  return path;
}
