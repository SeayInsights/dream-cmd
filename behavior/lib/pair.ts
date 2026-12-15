// Two builds for one comparison: a base commit and a candidate commit, each in its own git worktree, each built, and each
// run once by the Phase 1 runner. Every outside effect is a dependency handed in, so the rules (refuse when low on disk,
// leave no worktree behind, keep each build's exe) are tested without a disk, git or a compiler.
//
// Both builds share one Cargo target folder: the second build reuses what the first compiled, which is what keeps a pair
// from costing two full builds of disk and time. The price is that the second build overwrites the first's exe in that
// folder, so each exe is copied out under its own name right after its build.
import { join as joinPath } from "node:path";

export interface PairDeps {
  /** The full sha a ref names in the repo. */
  revParse(repo: string, ref: string): string;
  /** Bytes free on the disk that holds `path`. */
  freeBytes(path: string): number;
  exists(path: string): boolean;
  git(args: string[], cwd: string): void;
  /** Deletes a folder and everything in it. Used only on a folder this pair made, after git has un-registered it. */
  removeDir(path: string): void;
  /** Optional: changes a worktree right after it is checked out, before its install and build (a replayed defect). */
  prepare?(side: "base" | "candidate", dir: string): void;
  /** Installs the worktree's own dependencies (npm ci). */
  install(dir: string): void;
  /** Builds the behavior build in `dir`, compiling into `targetDir`. */
  build(dir: string, targetDir: string): void;
  /** Deletes the exe an earlier build left in `targetDir`, so a build that makes none cannot be mistaken for one that did. */
  clearBuild(targetDir: string): void;
  /** Copies the exe the last build left in `targetDir` to `to`. Throws if there is none. */
  copyBuild(targetDir: string, to: string): void;
  /** Runs the scenarios against `exe` and writes the run into `out`. */
  run(exe: string, out: string, sha: string): Promise<void>;
}

export interface PairOptions {
  repo: string;
  base: string;
  candidate: string;
  /** Where the two worktrees and the two exes go. Outside the repo. */
  workRoot: string;
  /** Where the two runs are written: `<out>/base` and `<out>/candidate`. */
  out: string;
  /** The shared Cargo target folder. */
  targetDir: string;
  minFreeBytes: number;
}

export interface BuildResult {
  ref: string;
  sha: string;
  exe: string;
  out: string;
}

export interface PairResult {
  base: BuildResult;
  candidate: BuildResult;
  disk: { freeBeforeBytes: number; freeAfterBytes: number; usedBytes: number };
}

// Forward slashes on every platform: Windows, git and node all accept them, and a path then reads the same in a record.
const join = (...parts: string[]) => joinPath(...parts).replace(/\\/g, "/");

const GB = 1024 ** 3;
const gb = (bytes: number) => `${(bytes / GB).toFixed(1)} GB`;

/** Runs a base and a candidate. Throws, after cleaning up, if anything fails; the worktrees never outlive the call. */
export async function runPair(options: PairOptions, deps: PairDeps): Promise<PairResult> {
  const freeBefore = deps.freeBytes(options.workRoot);
  if (freeBefore < options.minFreeBytes) {
    throw new Error(`not enough free disk to build two commits: ${gb(freeBefore)} free, ${gb(options.minFreeBytes)} needed`);
  }
  const sides = [
    { label: "base", ref: options.base },
    { label: "candidate", ref: options.candidate }
  ].map((side) => ({
    ...side,
    sha: "",
    dir: join(options.workRoot, side.label),
    exe: join(options.workRoot, `${side.label}.exe`),
    out: join(options.out, side.label)
  }));
  for (const side of sides) {
    if (deps.exists(side.dir)) throw new Error(`${side.dir} already exists; a pair never reuses or removes a folder it did not make`);
  }

  const added: string[] = [];
  let failure: unknown;
  try {
    for (const side of sides) side.sha = deps.revParse(options.repo, side.ref);
    for (const side of sides) {
      try {
        deps.git(["worktree", "add", "--detach", side.dir, side.sha], options.repo);
      } catch (error) {
        // the add can fail after it made the folder (a path too long to check out): the folder is ours to clean up
        if (deps.exists(side.dir)) added.push(side.dir);
        throw error;
      }
      added.push(side.dir);
      deps.prepare?.(side.label as "base" | "candidate", side.dir);
      deps.install(side.dir);
      deps.clearBuild(options.targetDir);
      deps.build(side.dir, options.targetDir);
      deps.copyBuild(options.targetDir, side.exe);
    }
  } catch (error) {
    failure = error;
  }

  // The builds are the only thing that needs a worktree, so they go before the runs: a run that fails or hangs then
  // leaves nothing behind either.
  const problems: string[] = [];
  for (const dir of [...added].reverse()) {
    try {
      deps.git(["worktree", "remove", "--force", dir], options.repo);
    } catch (error) {
      problems.push(`could not remove the worktree ${dir}: ${error instanceof Error ? error.message : String(error)}`);
      continue;
    }
    // Git can un-register a worktree and leave its folder (on Windows a file in use keeps it). The folder is ours: it did
    // not exist when the pair started, so it is removed here rather than left to make the next pair refuse to start.
    if (deps.exists(dir)) {
      try {
        deps.removeDir(dir);
      } catch (error) {
        problems.push(`could not remove the folder ${dir}: ${error instanceof Error ? error.message : String(error)}`);
      }
    }
  }
  if (failure !== undefined || problems.length > 0) {
    const first = failure === undefined ? [] : [failure instanceof Error ? failure.message : String(failure)];
    throw new Error([...first, ...problems].join("\n"));
  }

  for (const side of sides) await deps.run(side.exe, side.out, side.sha);

  const freeAfter = deps.freeBytes(options.workRoot);
  const [base, candidate] = sides.map((s): BuildResult => ({ ref: s.ref, sha: s.sha, exe: s.exe, out: s.out })) as [BuildResult, BuildResult];
  return { base, candidate, disk: { freeBeforeBytes: freeBefore, freeAfterBytes: freeAfter, usedBytes: freeBefore - freeAfter } };
}
